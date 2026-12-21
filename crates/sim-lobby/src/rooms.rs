use crate::leaderboard::player_key;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct CreateRoom {
    pub test_room: bool,
    pub name: String,
    pub host: String,
    pub game: String,
    pub mode: String,
    pub map: String,
    pub max_players: u8,
    pub ai_tier: String,
    pub wingmen: u8,
    pub friendly_fire: String,
    pub public: bool,
}
impl CreateRoom {
    pub(crate) fn is_demo_map(&self) -> bool {
        self.game == "OpenCarpet2"
            && match self.mode.as_str() {
                "Co-op Campaign" => matches!(self.map.as_str(), "1" | "2" | "3" | "4" | "5"),
                "Original MC2 PvP" => matches!(self.map.as_str(), "50" | "51" | "52" | "53" | "54"),
                _ => false,
            }
    }
}
impl Default for CreateRoom {
    fn default() -> Self {
        Self {
            test_room: false,
            name: "New room".into(),
            host: "Host".into(),
            game: "OpenCarpet2".into(),
            mode: "Co-op Campaign".into(),
            map: "1".into(),
            max_players: 4,
            ai_tier: "Classic 1995 FSM".into(),
            wingmen: 0,
            friendly_fire: "Off".into(),
            public: true,
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct Player {
    pub slot: u8,
    pub name: String,
    pub ready: bool,
    pub host: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct RoomInfo {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub test_room: bool,
    pub code: String,
    pub name: String,
    pub host: String,
    pub game: String,
    pub mode: String,
    pub map: String,
    pub max_players: u8,
    pub player_count: usize,
    pub ai_tier: String,
    pub wingmen: u8,
    pub friendly_fire: String,
    pub state: String,
    pub public: bool,
}
impl RoomInfo {
    pub(crate) fn is_pvp(&self) -> bool {
        self.mode.to_ascii_lowercase().contains("pvp")
    }

    pub(crate) fn is_mc2_coop(&self) -> bool {
        self.game == "OpenCarpet2" && matches!(self.mode.as_str(), "Co-op Campaign" | "coop")
    }

    pub(crate) fn lobby_activity(&self, host: bool) -> String {
        let room = if self.public {
            format!("Room {}", self.code)
        } else {
            "Private Room".into()
        };
        if host {
            format!("Hosting {room}")
        } else {
            format!("In {room}")
        }
    }

    pub(crate) fn launch_activity(&self) -> String {
        if self.is_pvp() {
            "In PvP Arena".into()
        } else if self.public {
            format!("Co-op · Room {}", self.code)
        } else {
            "Co-op · Private Room".into()
        }
    }
}
#[derive(Clone, Debug)]
pub enum Outbound {
    Text(String),
    Binary(Vec<u8>),
}
#[derive(Clone, Debug)]
pub(crate) struct PeerSender {
    pub tx: SyncSender<Outbound>,
    pub failed: Arc<AtomicBool>,
}
impl PeerSender {
    fn send(&self, item: Outbound) {
        if self.tx.try_send(item).is_err() {
            self.failed.store(true, Ordering::Relaxed);
        }
    }
}
struct Peer {
    player: Player,
    tx: PeerSender,
}
struct Room {
    info: RoomInfo,
    peers: BTreeMap<u64, Peer>,
    relay: BTreeMap<u64, PeerSender>,
    relay_seats: usize,
    empty_since: Instant,
}
impl Room {
    fn roster(&self) -> Vec<Player> {
        let mut p: Vec<_> = self.peers.values().map(|p| p.player.clone()).collect();
        p.sort_by_key(|p| p.slot);
        p
    }
    fn sync_info(&mut self) {
        self.info.player_count = self.peers.len();
        if let Some(p) = self.peers.values().find(|p| p.player.host) {
            self.info.host.clone_from(&p.player.name);
        }
    }
    fn state(&self) {
        let roster = self.roster();
        for peer in self.peers.values() {
            let msg = json!({"type":"state", "room":self.info, "roster":roster, "your_slot":peer.player.slot}).to_string();
            peer.tx.send(Outbound::Text(msg));
        }
    }
    fn broadcast(&self, msg: &Value) {
        let s = msg.to_string();
        for peer in self.peers.values() {
            peer.tx.send(Outbound::Text(s.clone()));
        }
    }
}
pub(crate) struct Rooms {
    entries: BTreeMap<String, Room>,
    next_code: u64,
    ttl: Duration,
}
impl Rooms {
    pub fn new(ttl: Duration) -> Self {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let seed = time.as_secs() ^ u64::from(time.subsec_nanos());
        Self {
            entries: BTreeMap::new(),
            next_code: seed,
            ttl,
        }
    }
    pub fn cleanup(&mut self) {
        let ttl = self.ttl;
        self.entries.retain(|_, r| {
            !r.peers.is_empty() || !r.relay.is_empty() || r.empty_since.elapsed() < ttl
        });
    }
    pub fn counts(&self) -> (usize, usize) {
        (
            self.entries.len(),
            self.entries.values().map(|r| r.peers.len()).sum(),
        )
    }
    // Operational health must still count test seats for deployment and
    // capacity checks. Only the anonymous player report uses this view.
    pub(crate) fn demo_activity(&self) -> (usize, usize) {
        self.entries
            .values()
            .filter(|room| !room.info.test_room && !room.peers.is_empty())
            .fold((0, 0), |(players, matches), room| {
                (
                    players + room.peers.len(),
                    matches + usize::from(room.info.state == "in_game"),
                )
            })
    }
    pub fn list(&self) -> Vec<RoomInfo> {
        self.entries
            .values()
            .filter(|r| r.info.public && r.info.state == "lobby")
            .map(|r| r.info.clone())
            .collect()
    }
    pub fn details(&self, code: &str) -> Option<Value> {
        self.entries.get(code).map(|r| {
            let mut v = serde_json::to_value(&r.info).expect("room serializes");
            v["roster"] = json!(r.roster());
            v
        })
    }
    pub fn create(&mut self, c: CreateRoom) -> Result<RoomInfo, &'static str> {
        if !(2..=4).contains(&c.max_players)
            || c.wingmen > 3
            || [
                &c.name,
                &c.host,
                &c.game,
                &c.mode,
                &c.map,
                &c.ai_tier,
                &c.friendly_fire,
            ]
            .iter()
            .any(|s| s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control))
        {
            return Err("invalid room settings");
        }
        let count = ALPHABET.len().pow(4);
        let code = (0..count)
            .find_map(|_| {
                let code = make_code(self.next_code);
                self.next_code = self.next_code.wrapping_add(1);
                (!self.entries.contains_key(&code)).then_some(code)
            })
            .ok_or("room codes exhausted")?;
        let info = RoomInfo {
            test_room: c.test_room && !c.public,
            code: code.clone(),
            name: c.name,
            host: c.host,
            game: c.game,
            mode: c.mode,
            map: c.map,
            max_players: c.max_players,
            player_count: 0,
            ai_tier: c.ai_tier,
            wingmen: c.wingmen,
            friendly_fire: c.friendly_fire,
            state: "lobby".into(),
            public: c.public,
        };
        self.entries.insert(
            code,
            Room {
                info: info.clone(),
                peers: BTreeMap::new(),
                relay: BTreeMap::new(),
                relay_seats: 0,
                empty_since: Instant::now(),
            },
        );
        Ok(info)
    }
    pub fn exists(&self, code: &str) -> bool {
        self.entries.contains_key(code)
    }
    pub fn info(&self, code: &str) -> Option<&RoomInfo> {
        self.entries.get(code).map(|r| &r.info)
    }
    pub fn activity_for(&self, name: &str) -> Option<(&str, String)> {
        let key = player_key(name);
        self.entries.values().find_map(|room| {
            let player = room
                .peers
                .values()
                .find(|p| player_key(&p.player.name) == key)?;
            let activity = if room.info.state == "lobby" {
                room.info.lobby_activity(player.player.host)
            } else {
                room.info.launch_activity()
            };
            Some((room.info.code.as_str(), activity))
        })
    }
    pub fn join(
        &mut self,
        code: &str,
        id: u64,
        name: &str,
        tx: PeerSender,
    ) -> Result<Player, &'static str> {
        let r = self.entries.get_mut(code).ok_or("room not found")?;
        if r.info.state != "lobby" {
            return Err("match already launched");
        }
        let name = name.trim();
        if name.is_empty() || name.len() > 64 || name.chars().any(char::is_control) {
            return Err("invalid name");
        }
        let slot = (0..r.info.max_players)
            .find(|s| !r.peers.values().any(|p| p.player.slot == *s))
            .ok_or("room full")?;
        let host = r.peers.is_empty();
        let player = Player {
            slot,
            name: name.into(),
            ready: false,
            host,
        };
        r.peers.insert(
            id,
            Peer {
                player: player.clone(),
                tx,
            },
        );
        r.sync_info();
        r.state();
        Ok(player)
    }
    pub fn ready(&mut self, code: &str, id: u64, ready: bool) {
        if let Some(r) = self.entries.get_mut(code)
            && let Some(p) = r.peers.get_mut(&id)
        {
            p.player.ready = ready;
            r.state();
        }
    }
    pub fn chat(&self, code: &str, id: u64, text: &str) {
        if let Some(r) = self.entries.get(code)
            && let Some(p) = r.peers.get(&id)
        {
            let text = text.trim();
            if !text.is_empty() && text.len() <= 2000 {
                r.broadcast(
                    &json!({"type":"chat","slot":p.player.slot,"name":p.player.name,"text":text}),
                );
            }
        }
    }
    pub(crate) fn launch_sockets(&self, code: &str) -> Vec<u64> {
        let Some(r) = self.entries.get(code) else {
            return vec![];
        };
        let mut sockets: Vec<_> = r.peers.iter().map(|(&id, p)| (p.player.slot, id)).collect();
        sockets.sort_unstable();
        sockets.into_iter().map(|(_, id)| id).collect()
    }

    pub fn launch(&mut self, code: &str, id: u64) -> Result<Vec<Player>, &'static str> {
        let r = self.entries.get_mut(code).ok_or("room not found")?;
        if !r.peers.get(&id).is_some_and(|p| p.player.host) {
            return Err("only the host can launch");
        }
        if r.info.state != "lobby" {
            return Err("already launched");
        }
        if r.info.game == "Five Gates"
            && (r.peers.len() < 2 || r.peers.values().any(|p| !p.player.ready))
        {
            return Err("At least two pilots must be present and everyone must be ready.");
        }
        r.relay_seats = r.peers.len();
        r.info.state = "in_game".into();
        let roster = r.roster();
        r.broadcast(
            &json!({"type":"launched","relay_path":format!("/ws/relay/{code}"),"room":r.info,"roster":roster}),
        );
        Ok(roster)
    }
    pub fn leave(&mut self, code: &str, id: u64) -> Option<Player> {
        let r = self.entries.get_mut(code)?;
        let player = r.peers.remove(&id)?.player;
        if player.host
            && let Some(p) = r.peers.values_mut().min_by_key(|p| p.player.slot)
        {
            p.player.host = true;
        }
        if r.peers.is_empty() && r.relay.is_empty() {
            r.empty_since = Instant::now();
        }
        r.sync_info();
        r.state();
        Some(player)
    }
    pub fn relay_join(&mut self, code: &str, id: u64, tx: PeerSender) -> bool {
        if let Some(r) = self.entries.get_mut(code) {
            if r.info.game == "Five Gates" && r.relay.len() >= r.relay_seats {
                return false;
            }
            r.relay.insert(id, tx);
            true
        } else {
            false
        }
    }
    pub fn relay(&self, code: &str, id: u64, bytes: &[u8]) {
        if let Some(r) = self.entries.get(code) {
            for (other, tx) in &r.relay {
                if *other != id {
                    tx.send(Outbound::Binary(bytes.to_vec()));
                }
            }
        }
    }
    pub fn relay_leave(&mut self, code: &str, id: u64) {
        if let Some(r) = self.entries.get_mut(code) {
            r.relay.remove(&id);
            if r.peers.is_empty() && r.relay.is_empty() {
                r.empty_since = Instant::now();
            }
        }
    }
}
fn make_code(mut n: u64) -> String {
    let base = ALPHABET.len() as u64;
    let mut code = [b'2'; 4];
    for c in &mut code {
        *c = ALPHABET[usize::try_from(n % base).expect("alphabet index fits")];
        n /= base;
    }
    String::from_utf8(code.to_vec()).expect("ASCII alphabet")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_are_unique_and_unambiguous() {
        let mut s = std::collections::HashSet::new();
        for n in 0..10_000 {
            let c = make_code(n);
            assert!(c.bytes().all(|b| ALPHABET.contains(&b)));
            assert!(s.insert(c));
        }
    }
    #[test]
    fn unlisted_and_slow_peers() {
        let mut rooms = Rooms::new(Duration::from_secs(10));
        let room = rooms
            .create(CreateRoom {
                public: false,
                ..CreateRoom::default()
            })
            .unwrap();
        assert!(rooms.list().is_empty());
        assert!(rooms.details(&room.code).is_some());
        let (tx, _rx) = std::sync::mpsc::sync_channel(1);
        let failed = Arc::new(AtomicBool::new(false));
        let sender = PeerSender {
            tx,
            failed: Arc::clone(&failed),
        };
        sender.send(Outbound::Binary(vec![1]));
        assert!(!failed.load(Ordering::Relaxed));
        sender.send(Outbound::Binary(vec![2]));
        assert!(failed.load(Ordering::Relaxed));
    }
    #[test]
    fn lifecycle_and_promotion() {
        let mut r = Rooms::new(Duration::from_secs(0));
        let code = r.create(CreateRoom::default()).unwrap().code;
        let (a, _) = std::sync::mpsc::sync_channel(8);
        let a = PeerSender {
            tx: a,
            failed: Arc::new(AtomicBool::new(false)),
        };
        let (b, _) = std::sync::mpsc::sync_channel(8);
        let b = PeerSender {
            tx: b,
            failed: Arc::new(AtomicBool::new(false)),
        };
        assert_eq!(r.join(&code, 1, "A", a).unwrap().slot, 0);
        assert_eq!(r.join(&code, 2, "B", b).unwrap().slot, 1);
        assert!(r.launch(&code, 2).is_err());
        r.leave(&code, 1);
        assert_eq!(r.details(&code).unwrap()["roster"][0]["host"], true);
        r.leave(&code, 2);
        r.cleanup();
        assert!(!r.exists(&code));
    }
}
