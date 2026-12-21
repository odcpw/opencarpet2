use crate::{
    Shared,
    leaderboard::Change,
    rooms::{Outbound, PeerSender},
};
use serde_json::{Value, json};
use sim_net::websocket::{WebSocket, WebSocketFrame};
use std::{
    io,
    net::TcpStream,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self},
    },
    thread,
    time::{Duration, Instant},
};

#[allow(clippy::too_many_lines)]
pub(crate) fn serve(
    stream: TcpStream,
    shared: &Arc<Shared>,
    code: &str,
    relay: bool,
) -> io::Result<()> {
    let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::sync_channel(128);
    let failed = Arc::new(AtomicBool::new(false));
    let tx = PeerSender {
        tx,
        failed: Arc::clone(&failed),
    };
    let mut joined = false;
    let mut left = false;
    let mut closed = false;
    if relay {
        joined = shared
            .rooms
            .lock()
            .expect("rooms lock")
            .relay_join(code, id, tx.clone());
        if !joined {
            return Err(io::Error::new(io::ErrorKind::NotFound, "room not found"));
        }
    }
    // Register relay peers before sending the upgrade response so an open
    // connection is already eligible to receive messages from other peers.
    let mut socket = match WebSocket::accept(stream, Duration::from_secs(5)) {
        Ok(socket) => socket,
        Err(error) => {
            if joined {
                shared
                    .rooms
                    .lock()
                    .expect("rooms lock")
                    .relay_leave(code, id);
            }
            return Err(error);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(15);
    'connection: while !shared.stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) {
        loop {
            match rx.try_recv() {
                Ok(Outbound::Text(s)) => {
                    if socket.send_text(&s).is_err() {
                        break 'connection;
                    }
                }
                Ok(Outbound::Binary(b)) => {
                    if socket.send_binary(&b).is_err() {
                        break 'connection;
                    }
                }
                Err(_) => break,
            }
        }
        match socket.try_recv() {
            Ok(Some(WebSocketFrame::Text(s))) if !relay => {
                let message = serde_json::from_str::<Value>(&s).unwrap_or(Value::Null);
                let kind = message.get("type").and_then(Value::as_str).unwrap_or("");
                let error = match kind {
                    "join" if !joined => {
                        let mut rooms = shared.rooms.lock().expect("rooms lock");
                        match rooms.join(
                            code,
                            id,
                            message.get("name").and_then(Value::as_str).unwrap_or(""),
                            tx.clone(),
                        ) {
                            Ok(player) => {
                                joined = true;
                                let room = rooms.info(code).expect("joined room");
                                shared.observe(
                                    &[&player.name],
                                    Change::Seen,
                                    Some(&room.lobby_activity(player.host)),
                                    Some(code),
                                );
                                None
                            }
                            Err(e) => Some(e),
                        }
                    }
                    "ready" if joined => {
                        if let Some(ready) = message.get("ready").and_then(Value::as_bool) {
                            shared
                                .rooms
                                .lock()
                                .expect("rooms lock")
                                .ready(code, id, ready);
                            None
                        } else {
                            Some("invalid ready value")
                        }
                    }
                    "diagnostic" if joined => {
                        if let Some(usage) = &shared.usage
                            && let Some(step) = message
                                .get("step")
                                .and_then(Value::as_str)
                                .and_then(crate::diagnostics::client_step)
                        {
                            // Serialize against launch so fast clients cannot race the roster.
                            let rooms = shared.rooms.lock().expect("rooms lock");
                            if rooms.info(code).is_some_and(|room| room.state == "in_game") {
                                usage.seat(id, step);
                            }
                        }
                        None
                    }
                    "chat" if joined => {
                        shared.rooms.lock().expect("rooms lock").chat(
                            code,
                            id,
                            message.get("text").and_then(Value::as_str).unwrap_or(""),
                        );
                        None
                    }
                    "launch" if joined => launch_room(shared, code, id).err(),
                    "leave" if joined => {
                        left = true;
                        break 'connection;
                    }
                    _ => Some("invalid message"),
                };
                if let Some(e) = error {
                    let _ = socket.send_text(&json!({"type":"error","message":e}).to_string());
                }
            }
            Ok(Some(WebSocketFrame::Binary(bytes))) if relay && joined => shared
                .rooms
                .lock()
                .expect("rooms lock")
                .relay(code, id, &bytes),
            Ok(Some(WebSocketFrame::Close(_))) => {
                closed = true;
                break;
            }
            Err(_) => break,
            Ok(_) => {}
        }
        if !joined && Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    if joined {
        let mut rooms = shared.rooms.lock().expect("rooms lock");
        if relay {
            rooms.relay_leave(code, id);
        } else if let Some(player) = rooms.leave(code, id) {
            if let Some(usage) = &shared.usage {
                usage.seat(
                    id,
                    if left {
                        "leave"
                    } else if closed {
                        "closed"
                    } else if shared.stop.load(Ordering::Relaxed) {
                        "shutdown"
                    } else if failed.load(Ordering::Relaxed) {
                        "backpressure"
                    } else {
                        "transport"
                    },
                );
            }
            if let Some(pool) = &shared.mc2_pool
                && let Some(room) = rooms.info(code)
                && room.player_count == 0
            {
                pool.room_empty(code, !left && room.state == "in_game");
            }
            let mut presence = shared.presence.lock().expect("presence lock");
            presence.leave_room(&player.name, code);
            if player.host
                && let Some(room) = rooms.info(code)
                && room.state == "lobby"
                && room.player_count > 0
            {
                presence.set_activity(&[&room.host], &room.lobby_activity(true), Some(code));
            }
        }
    }
    Ok(())
}

fn launch_room(shared: &Shared, code: &str, id: u64) -> Result<(), &'static str> {
    let mut rooms = shared.rooms.lock().expect("rooms lock");
    let roster = rooms.launch(code, id)?;
    let room = rooms.info(code).expect("launched room");
    if let Some(usage) = &shared.usage
        && !room.test_room
    {
        usage.launch(room.is_pvp(), rooms.launch_sockets(code));
    }
    let names: Vec<_> = roster.iter().map(|p| p.name.as_str()).collect();
    // MC2 campaign admission records each participant's launch in the session API.
    let retail_pvp = shared.mc2_available() && room.mode == "Original MC2 PvP";
    let arena = shared
        .config
        .web_dir
        .as_ref()
        .is_some_and(|p| p.join("arena.html").is_file());
    let change = if !retail_pvp && (arena || shared.mc2_available() && room.is_mc2_coop()) {
        Change::Seen
    } else {
        Change::Launch {
            coop: !room.is_pvp(),
        }
    };
    shared.observe(&names, change, Some(&room.launch_activity()), Some(code));
    Ok(())
}
