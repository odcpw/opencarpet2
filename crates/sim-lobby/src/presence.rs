//! Live presence and invitations, independent of room and relay connections.
use crate::{
    Shared,
    leaderboard::{
        Badge, Change, DEFAULT_ACTIVITY, Store, activity_label, compute_badges, player_key,
        player_name,
    },
    rooms::{CreateRoom, Outbound, PeerSender, Rooms},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sim_net::websocket::{WebSocket, WebSocketFrame};
use std::{
    collections::BTreeMap,
    io,
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum PresenceStatus {
    Browsing,
    PlayingSolo,
    #[default]
    InLobby,
    InGame,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Player {
    id: String,
    pub(crate) name: String,
    status: PresenceStatus,
    pub(crate) activity: String,
    badges: Vec<Badge>,
    open_to_coop: bool,
    dnd: bool,
}

struct Peer {
    key: String,
    player: Player,
    sender: PeerSender,
    room: Option<String>,
}

struct Invite {
    from: String,
    to: String,
    game: String,
    mode: String,
    map: String,
}

#[derive(Default)]
pub(crate) struct Presence {
    players: BTreeMap<String, Peer>,
    invites: BTreeMap<String, Invite>,
    next_invite: u64,
}

fn send(peer: &PeerSender, message: &Value) {
    if peer
        .tx
        .try_send(Outbound::Text(message.to_string()))
        .is_err()
    {
        peer.failed.store(true, Ordering::Relaxed);
    }
}

fn valid_text(text: &str, max: usize, empty: bool) -> bool {
    (empty || !text.trim().is_empty()) && text.len() <= max && !text.chars().any(char::is_control)
}

impl Presence {
    pub(crate) fn list(&self) -> Vec<Player> {
        self.players.values().map(|p| p.player.clone()).collect()
    }

    pub(crate) fn online(&self) -> BTreeMap<&str, &Player> {
        let mut online = BTreeMap::new();
        for peer in self.players.values() {
            let player = online.entry(peer.key.as_str()).or_insert(&peer.player);
            if player.activity == DEFAULT_ACTIVITY {
                *player = &peer.player;
            }
        }
        online
    }

    fn broadcast(&self) {
        let message = json!({"type":"presence", "players":self.list()});
        for peer in self.players.values() {
            send(&peer.sender, &message);
        }
    }

    fn join(&mut self, player: Player, sender: PeerSender, room: Option<String>) {
        send(&sender, &json!({"type":"welcome", "id":player.id}));
        self.players.insert(
            player.id.clone(),
            Peer {
                key: player_key(&player.name),
                player,
                sender,
                room,
            },
        );
        self.broadcast();
    }

    fn leave(&mut self, id: &str) -> Option<String> {
        self.players.remove(id).map(|peer| {
            self.invites
                .retain(|_, invite| invite.from != id && invite.to != id);
            self.broadcast();
            peer.player.name
        })
    }

    pub(crate) fn sync(
        &mut self,
        store: Option<&Store>,
        names: &[&str],
        activity: Option<&str>,
        room: Option<&str>,
    ) {
        let mut changed = false;
        for key in names.iter().map(|name| player_key(name)) {
            let badges = store.and_then(|stats| stats.get(&key)).map(compute_badges);
            for peer in self.players.values_mut().filter(|p| p.key == key) {
                if let Some(badges) = &badges {
                    peer.player.badges.clone_from(badges);
                }
                if let Some(label) = activity {
                    label.clone_into(&mut peer.player.activity);
                    peer.room = room.map(str::to_owned);
                }
                changed = true;
            }
        }
        if changed {
            self.broadcast();
        }
    }

    pub(crate) fn set_activity(&mut self, names: &[&str], label: &str, room: Option<&str>) {
        self.sync(None, names, Some(label), room);
    }

    pub(crate) fn leave_room(&mut self, name: &str, code: &str) {
        let key = player_key(name);
        let mut changed = false;
        for peer in self
            .players
            .values_mut()
            .filter(|p| p.key == key && p.room.as_deref() == Some(code))
        {
            DEFAULT_ACTIVITY.clone_into(&mut peer.player.activity);
            peer.room = None;
            changed = true;
        }
        if changed {
            self.broadcast();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn message(&mut self, id: &str, message: Incoming, rooms: &mut Rooms) {
        match message {
            Incoming::Hello { .. } => self.error(id, "invalid_message"),
            Incoming::Status {
                status,
                activity,
                open_to_coop,
                dnd,
            } => {
                if activity
                    .as_deref()
                    .is_some_and(|s| activity_label(s).is_none())
                {
                    self.error(id, "invalid_message");
                    return;
                }
                if let Some(peer) = self.players.get_mut(id) {
                    peer.player.status = status;
                    if let Some(label) = activity.as_deref().and_then(activity_label) {
                        label.clone_into(&mut peer.player.activity);
                        peer.room = None;
                    }
                    peer.player.open_to_coop = open_to_coop;
                    peer.player.dnd = dnd;
                    self.broadcast();
                }
            }
            Incoming::Activity { activity } => {
                if let Some(label) = activity_label(&activity) {
                    if let Some(peer) = self.players.get_mut(id) {
                        label.clone_into(&mut peer.player.activity);
                        peer.room = None;
                        self.broadcast();
                    }
                } else {
                    self.error(id, "invalid_message");
                }
            }
            Incoming::Invite {
                to_id,
                kind,
                game,
                mode,
                map,
                message,
            } => {
                if !matches!(kind.as_str(), "join_coop" | "propose_match")
                    || !matches!(mode.as_str(), "coop" | "pvp")
                    || !valid_text(&game, 128, false)
                    || !valid_text(&map, 128, false)
                    || !valid_text(&message, 2000, true)
                    || to_id == id
                {
                    self.error(id, "invalid_message");
                    return;
                }
                let Some(target) = self.players.get(&to_id) else {
                    self.error(id, "offline");
                    return;
                };
                if target.player.dnd {
                    self.error(id, "player_busy");
                    return;
                }
                let Some(sender) = self.players.get(id) else {
                    return;
                };
                self.next_invite = self
                    .next_invite
                    .checked_add(1)
                    .expect("invite IDs exhausted");
                let invite_id = self.next_invite.to_string();
                send(
                    &target.sender,
                    &json!({"type":"invite_received", "invite_id":invite_id,
                    "from_id":id, "from_name":sender.player.name, "kind":kind,
                    "game":game, "mode":mode, "map":map, "message":message}),
                );
                send(
                    &sender.sender,
                    &json!({"type":"invite_sent", "invite_id":invite_id}),
                );
                self.invites.insert(
                    invite_id,
                    Invite {
                        from: id.to_owned(),
                        to: to_id,
                        game,
                        mode,
                        map,
                    },
                );
            }
            Incoming::Respond { invite_id, accept } => {
                if self
                    .invites
                    .get(&invite_id)
                    .is_none_or(|invite| invite.to != id)
                {
                    self.error(id, "invalid_invite");
                    return;
                }
                let invite = self.invites.remove(&invite_id).expect("invite exists");
                let (Some(sender), Some(target)) =
                    (self.players.get(&invite.from), self.players.get(id))
                else {
                    self.error(id, "offline");
                    return;
                };
                if !accept {
                    send(
                        &sender.sender,
                        &json!({"type":"invite_declined", "invite_id":invite_id, "by_name":target.player.name}),
                    );
                    return;
                }
                let mut name = format!("{} + {}", sender.player.name, target.player.name);
                while name.len() > 128 {
                    name.pop();
                }
                let settings = CreateRoom {
                    name,
                    host: sender.player.name.clone(),
                    game: invite.game,
                    mode: invite.mode,
                    map: invite.map,
                    ..CreateRoom::default()
                };
                if let Ok(room) = rooms.create(settings) {
                    let response = json!({"type":"invite_accepted", "invite_id":invite_id,
                        "code":room.code, "invite_path":format!("/?room={}", room.code)});
                    send(&sender.sender, &response);
                    send(&target.sender, &response);
                    self.set_activity(&[&room.host], &room.lobby_activity(true), Some(&room.code));
                } else {
                    self.error(id, "room_creation_failed");
                    self.error(&invite.from, "room_creation_failed");
                }
            }
        }
    }

    fn error(&self, id: &str, reason: &str) {
        if let Some(peer) = self.players.get(id) {
            send(
                &peer.sender,
                &json!({"type":"invite_error", "reason":reason}),
            );
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Incoming {
    Hello {
        name: String,
        #[serde(default)]
        status: PresenceStatus,
        activity: Option<String>,
        #[serde(default)]
        open_to_coop: bool,
        #[serde(default)]
        dnd: bool,
    },
    Status {
        status: PresenceStatus,
        activity: Option<String>,
        open_to_coop: bool,
        dnd: bool,
    },
    Activity {
        activity: String,
    },
    Invite {
        to_id: String,
        kind: String,
        game: String,
        mode: String,
        map: String,
        message: String,
    },
    Respond {
        invite_id: String,
        accept: bool,
    },
}

pub(crate) fn serve(stream: TcpStream, shared: &Arc<Shared>) -> io::Result<()> {
    let id = shared.next_id.fetch_add(1, Ordering::Relaxed).to_string();
    let (tx, rx) = mpsc::sync_channel(128);
    let failed = Arc::new(AtomicBool::new(false));
    let sender = PeerSender {
        tx,
        failed: Arc::clone(&failed),
    };
    let mut socket = WebSocket::accept(stream, Duration::from_secs(5))?;
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut joined = false;
    'connection: while !shared.stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) {
        while let Ok(outbound) = rx.try_recv() {
            if let Outbound::Text(text) = outbound
                && socket.send_text(&text).is_err()
            {
                break 'connection;
            }
        }
        match socket.try_recv() {
            Ok(Some(WebSocketFrame::Text(text))) => match serde_json::from_str::<Incoming>(&text) {
                Ok(Incoming::Hello {
                    name,
                    status,
                    activity,
                    open_to_coop,
                    dnd,
                }) if !joined => {
                    let activity = activity_label(activity.as_deref().unwrap_or(DEFAULT_ACTIVITY));
                    if let (Some(name), Some(activity)) = (player_name(&name), activity) {
                        let player = Player {
                            id: id.clone(),
                            name: name.into(),
                            status,
                            activity: activity.into(),
                            badges: Vec::new(),
                            open_to_coop,
                            dnd,
                        };
                        register(shared, player, sender.clone());
                        joined = true;
                    } else {
                        let _ = socket.send_text(
                            &json!({"type":"error", "message":"invalid presence"}).to_string(),
                        );
                    }
                }
                Ok(message) if joined => {
                    let mut rooms = shared.rooms.lock().expect("rooms lock");
                    let mut presence = shared.presence.lock().expect("presence lock");
                    presence.message(&id, message, &mut rooms);
                }
                _ => {
                    let _ = socket.send_text(
                        &json!({"type":"error", "message":"invalid message"}).to_string(),
                    );
                }
            },
            Ok(Some(WebSocketFrame::Close(_))) | Err(_) => break,
            _ => {}
        }
        if !joined && Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    if joined {
        let name = shared.presence.lock().expect("presence lock").leave(&id);
        if let Some(name) = name {
            shared.observe(&[&name], Change::Seen, None, None);
        }
    }
    Ok(())
}

fn register(shared: &Shared, mut player: Player, sender: PeerSender) {
    let rooms = shared.rooms.lock().expect("rooms lock");
    let room = if player.activity == DEFAULT_ACTIVITY {
        rooms.activity_for(&player.name).map(|(code, activity)| {
            player.activity = activity;
            code.to_owned()
        })
    } else {
        None
    };
    let mut stats = shared.stats.lock().expect("stats lock");
    if let Err(error) = stats.record(&[&player.name], Change::Seen) {
        eprintln!("sim-lobby: could not save player stats: {error}");
    }
    if let Some(stats) = stats.get(&player_key(&player.name)) {
        player.badges = compute_badges(stats);
    }
    shared
        .presence
        .lock()
        .expect("presence lock")
        .join(player, sender, room);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn add(presence: &mut Presence, id: &str, name: &str, dnd: bool) -> Receiver<Outbound> {
        let (tx, rx) = mpsc::sync_channel(128);
        let sender = PeerSender {
            tx,
            failed: Arc::new(AtomicBool::new(false)),
        };
        presence.join(
            Player {
                id: id.into(),
                name: name.into(),
                status: PresenceStatus::Browsing,
                activity: "Hub".into(),
                badges: Vec::new(),
                open_to_coop: !dnd,
                dnd,
            },
            sender,
            None,
        );
        rx
    }
    fn read(rx: &Receiver<Outbound>, kind: &str) -> Value {
        while let Ok(Outbound::Text(text)) = rx.try_recv() {
            let message: Value = serde_json::from_str(&text).unwrap();
            if message["type"] == kind {
                return message;
            }
        }
        panic!("missing {kind}");
    }
    fn invite(to: &str) -> Incoming {
        Incoming::Invite {
            to_id: to.into(),
            kind: "join_coop".into(),
            game: "OpenCarpet2".into(),
            mode: "coop".into(),
            map: "Mission 1".into(),
            message: "Hello".into(),
        }
    }
    #[test]
    fn join_update_and_disconnect() {
        let mut presence = Presence::default();
        let mut rooms = Rooms::new(Duration::from_secs(60));
        let a = add(&mut presence, "1", "Alice", false);
        assert_eq!(read(&a, "welcome")["id"], "1");
        let b = add(&mut presence, "2", "Bob", false);
        assert_eq!(presence.list().len(), 2);
        presence.message(
            "2",
            Incoming::Status {
                status: PresenceStatus::PlayingSolo,
                activity: Some("Mission 1".into()),
                open_to_coop: true,
                dnd: false,
            },
            &mut rooms,
        );
        let updated = read(&b, "presence");
        // The queue also contains the initial snapshot.
        assert_eq!(updated["players"].as_array().unwrap().len(), 2);
        let updated = read(&b, "presence");
        assert_eq!(updated["players"][1]["status"], "playing_solo");
        while a.try_recv().is_ok() {}
        presence.leave("2");
        assert_eq!(presence.list().len(), 1);
        assert_eq!(read(&a, "presence")["players"].as_array().unwrap().len(), 1);
    }
    #[test]
    fn rejects_busy_and_offline() {
        let mut presence = Presence::default();
        let mut rooms = Rooms::new(Duration::from_secs(60));
        let a = add(&mut presence, "1", "Alice", false);
        let _b = add(&mut presence, "2", "Bob", true);
        presence.message("1", invite("2"), &mut rooms);
        assert_eq!(read(&a, "invite_error")["reason"], "player_busy");
        presence.message("1", invite("3"), &mut rooms);
        assert_eq!(read(&a, "invite_error")["reason"], "offline");
    }
    #[test]
    fn decline_and_disconnect_clear_invites() {
        let mut presence = Presence::default();
        let mut rooms = Rooms::new(Duration::from_secs(60));
        let a = add(&mut presence, "1", "Alice", false);
        let b = add(&mut presence, "2", "Bob", false);
        presence.message("1", invite("2"), &mut rooms);
        let id = read(&b, "invite_received")["invite_id"]
            .as_str()
            .unwrap()
            .to_owned();
        presence.message(
            "2",
            Incoming::Respond {
                invite_id: id,
                accept: false,
            },
            &mut rooms,
        );
        assert_eq!(read(&a, "invite_declined")["by_name"], "Bob");
        assert!(rooms.list().is_empty());
        presence.message("1", invite("2"), &mut rooms);
        let id = read(&b, "invite_received")["invite_id"]
            .as_str()
            .unwrap()
            .to_owned();
        presence.leave("1");
        presence.message(
            "2",
            Incoming::Respond {
                invite_id: id,
                accept: true,
            },
            &mut rooms,
        );
        assert_eq!(read(&b, "invite_error")["reason"], "invalid_invite");
        assert!(rooms.list().is_empty());
    }
    #[test]
    fn accept_creates_room_and_notifies_both_once() {
        let mut presence = Presence::default();
        let mut rooms = Rooms::new(Duration::from_secs(60));
        let a = add(&mut presence, "1", "Alice", false);
        let b = add(&mut presence, "2", "Bob", false);
        presence.message("1", invite("2"), &mut rooms);
        let id = read(&b, "invite_received")["invite_id"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(read(&a, "invite_sent")["invite_id"], id);
        presence.message(
            "1",
            Incoming::Respond {
                invite_id: id.clone(),
                accept: true,
            },
            &mut rooms,
        );
        assert_eq!(read(&a, "invite_error")["reason"], "invalid_invite");
        presence.message(
            "2",
            Incoming::Respond {
                invite_id: id.clone(),
                accept: true,
            },
            &mut rooms,
        );
        let accepted = read(&a, "invite_accepted");
        assert_eq!(read(&b, "invite_accepted"), accepted);
        let room = rooms.details(accepted["code"].as_str().unwrap()).unwrap();
        assert_eq!(room["name"], "Alice + Bob");
        assert_eq!(room["game"], "OpenCarpet2");
        assert_eq!(room["mode"], "coop");
        assert_eq!(room["map"], "Mission 1");
        presence.message(
            "2",
            Incoming::Respond {
                invite_id: id,
                accept: true,
            },
            &mut rooms,
        );
        assert_eq!(read(&b, "invite_error")["reason"], "invalid_invite");
    }
}
