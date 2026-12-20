use std::{
    array,
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sha2::{Digest as _, Sha256};
use sim_input::PlayerCommand;
use sim_net::{
    chat::{ChatFrame, ChatScope, in_geometric_range},
    lobby::{HeartbeatConfig, LobbyServer},
    peer::{DIGEST_INTERVAL_TICKS, Desync, Peer, PeerEvent},
    protocol::{
        AdmissionRejection, Digest, GameMode, LobbyConfig, LobbyHello, SessionEnd,
        StateDigestFrame, TurnBatchFrame,
    },
    websocket::{SocketTransport, WebSocket},
};
use sim_session::{PARTICIPANT_SLOT_COUNT, RuntimeParticipantId};

const SOCKET_DEADLINE: Duration = Duration::from_secs(3);
const HEARTBEAT_INTERVAL: Duration = Duration::from_millis(100);
const HEARTBEAT_TIMEOUT: Duration = Duration::from_millis(400);

fn heartbeat() -> HeartbeatConfig {
    HeartbeatConfig::new(HEARTBEAT_INTERVAL, HEARTBEAT_TIMEOUT).unwrap()
}

fn config(mode: GameMode) -> LobbyConfig {
    LobbyConfig {
        definition_hash: [0x12; 32],
        package_graph_hash: [0x34; 32],
        mode,
        map_id: "test-arena".into(),
        seed: 0x1234_5678,
    }
}

fn hello(config: &LobbyConfig, slot: u8) -> LobbyHello {
    LobbyHello {
        definition_hash: config.definition_hash,
        package_graph_hash: config.package_graph_hash,
        name: format!("Wizard {slot}"),
        color: slot,
        requested_slot: Some(slot),
    }
}

fn command(slot: u8, tick: u64) -> PlayerCommand {
    PlayerCommand {
        argument_1: slot.cast_signed(),
        roll: -12,
        pitch: 32,
        flags: -128,
        argument_6: u16::try_from(tick).unwrap(),
        argument_8: 0xfedc,
        ..PlayerCommand::default()
    }
}

type EventLog = [Vec<PeerEvent>; PARTICIPANT_SLOT_COUNT];

struct Room {
    listener: TcpListener,
    relay: LobbyServer,
    peers: [Option<Peer<SocketTransport>>; PARTICIPANT_SLOT_COUNT],
    config: LobbyConfig,
    now: Instant,
    coordinator: u8,
}

impl Room {
    fn new(coordinator: u8, mode: GameMode) -> Self {
        let now = Instant::now();
        let config = config(mode);
        Self {
            listener: TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap(),
            relay: LobbyServer::new(config.clone(), coordinator, heartbeat(), now).unwrap(),
            peers: array::from_fn(|_| None),
            config,
            now,
            coordinator,
        }
    }

    fn add(&mut self, slot: u8, websocket: bool) {
        self.add_with_hello(slot, websocket, hello(&self.config, slot));
    }

    fn add_with_hello(&mut self, slot: u8, websocket: bool, hello: LobbyHello) {
        let address = self.listener.local_addr().unwrap();
        let stream = TcpStream::connect_timeout(&address, SOCKET_DEADLINE).unwrap();
        let (accepted, source) = self.listener.accept().unwrap();
        assert_eq!(source.ip(), Ipv4Addr::LOCALHOST);
        let (client, server) = if websocket {
            // Test entropy is deterministic. A native production client must
            // supply secure entropy, while browsers mask frames themselves.
            thread::scope(|scope| {
                let client = scope.spawn(move || {
                    let mut mask = 0_u8;
                    let socket = WebSocket::connect(
                        stream,
                        &address.to_string(),
                        "/lockstep",
                        SOCKET_DEADLINE,
                        move |bytes| {
                            mask = mask.wrapping_add(1);
                            bytes.fill(mask);
                            Ok(())
                        },
                    )
                    .unwrap();
                    SocketTransport::from_websocket(socket)
                });
                let server = SocketTransport::accept(accepted, SOCKET_DEADLINE).unwrap();
                let peer =
                    Peer::connect(client.join().unwrap(), hello, heartbeat(), self.now).unwrap();
                (peer, server)
            })
        } else {
            let client = SocketTransport::tcp(stream).unwrap();
            let peer = Peer::connect(client, hello, heartbeat(), self.now).unwrap();
            let server = SocketTransport::accept(accepted, SOCKET_DEADLINE).unwrap();
            (peer, server)
        };
        if slot == self.coordinator {
            self.relay.attach_coordinator(server, self.now).unwrap();
        } else {
            self.relay.attach(server, self.now).unwrap();
        }
        self.peers[usize::from(slot)] = Some(client);
    }

    fn peer(&mut self, slot: u8) -> &mut Peer<SocketTransport> {
        self.peers[usize::from(slot)].as_mut().unwrap()
    }

    fn pump(&mut self, events: &mut EventLog) {
        self.relay.poll(self.now, |sender, receiver| {
            in_geometric_range(u32::from(sender.abs_diff(receiver)) * 2000, 0xff)
        });
        for (peer, events) in self.peers.iter_mut().zip(events) {
            if let Some(peer) = peer {
                events.extend(peer.poll(self.now).unwrap());
            }
        }
    }

    fn until(&mut self, done: impl Fn(&Self, &EventLog) -> bool) -> EventLog {
        let deadline = Instant::now() + SOCKET_DEADLINE;
        let mut events = EventLog::default();
        loop {
            self.pump(&mut events);
            if done(self, &events) {
                return events;
            }
            assert!(
                Instant::now() < deadline,
                "lockstep deadline passed, coordinator={}, events={events:?}",
                self.relay.coordinator_slot()
            );
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn start(&mut self, slots: &[u8], tick: u64) {
        self.until(|room, _| {
            slots.iter().all(|&slot| {
                room.peers[usize::from(slot)]
                    .as_ref()
                    .unwrap()
                    .lobby()
                    .is_some_and(|lobby| lobby.roster.len() == slots.len())
            })
        });
        assert!(!self.relay.can_start());
        for &slot in slots {
            self.peer(slot).ready().unwrap();
        }
        self.until(|room, _| room.relay.can_start());
        self.relay.start(tick).unwrap();
        let config = self.config.clone();
        self.until(|_, events| {
            slots.iter().all(|&slot| {
                events[usize::from(slot)].iter().any(|event| {
                    matches!(event, PeerEvent::Started(start)
                if start.first_tick == tick && start.config == config)
                })
            })
        });
    }

    fn submit(&mut self, slot: u8, tick: u64) {
        self.peer(slot).submit(tick, command(slot, tick)).unwrap();
    }
}

fn turn(events: &[PeerEvent]) -> &TurnBatchFrame {
    let mut frames = events.iter().filter_map(|event| {
        if let PeerEvent::Turn(frame) = event {
            Some(frame)
        } else {
            None
        }
    });
    let frame = frames.next().expect("expected committed turn");
    assert!(frames.next().is_none());
    frame
}

fn has_turn(events: &[PeerEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, PeerEvent::Turn(_)))
}

#[test]
fn lobby_admits_matching_hashes_and_rejects_each_mismatch() {
    let mut room = Room::new(0, GameMode::Coop);
    room.add(0, false);
    room.add(2, false);
    let mut bad_definition = hello(&room.config, 3);
    bad_definition.definition_hash[0] ^= 1;
    room.add_with_hello(3, false, bad_definition);
    let mut bad_packages = hello(&room.config, 4);
    bad_packages.package_graph_hash[31] ^= 1;
    room.add_with_hello(4, true, bad_packages);
    let events = room.until(|_, events| {
        events[3].contains(&PeerEvent::Rejected(AdmissionRejection::DefinitionHash))
            && events[4].contains(&PeerEvent::Rejected(AdmissionRejection::PackageGraphHash))
    });
    assert!(
        events[3]
            .iter()
            .all(|event| !matches!(event, PeerEvent::Welcome(_)))
    );
    assert!(
        events[4]
            .iter()
            .all(|event| !matches!(event, PeerEvent::Welcome(_)))
    );
    assert_eq!(
        room.relay
            .roster()
            .iter()
            .map(|entry| entry.slot)
            .collect::<Vec<_>>(),
        [0, 2]
    );
    assert_ne!(
        room.relay.roster()[0].participant_id,
        room.relay.roster()[1].participant_id
    );
    room.start(&[0, 2], 42);
    let expected = room.config.clone();
    assert_eq!(room.peer(2).lobby().unwrap().config, expected);
    assert_eq!(room.peer(2).next_tick(), Some(42));
}

fn shared_gameplay_digest(previous: Digest, frame: &TurnBatchFrame) -> Digest {
    let mut hash = Sha256::new();
    hash.update(previous);
    hash.update(frame.tick.to_be_bytes());
    for (slot, input) in frame.batch.iter() {
        hash.update([u8::try_from(slot).unwrap()]);
        hash.update(input.to_bytes());
    }
    hash.finalize().into()
}

#[test]
fn mixed_three_peer_lockstep_runs_twenty_ticks_and_detects_desync() {
    let mut room = Room::new(0, GameMode::Coop);
    let slots = [0, 2, 7];
    for slot in slots {
        room.add(slot, slot == 2);
    }
    room.start(&slots, 1);
    let mut states = [[0; 32]; PARTICIPANT_SLOT_COUNT];
    for tick in 1..=DIGEST_INTERVAL_TICKS {
        // Submissions can arrive in any order. Two peers are insufficient.
        room.submit(7, tick);
        room.submit(0, tick);
        let mut partial = EventLog::default();
        room.pump(&mut partial);
        room.pump(&mut partial);
        assert!(partial.iter().all(|events| !has_turn(events)));
        room.submit(2, tick);
        let events = room.until(|_, events| {
            slots
                .iter()
                .all(|&slot| has_turn(&events[usize::from(slot)]))
        });
        let expected = turn(&events[0]);
        assert_eq!(expected.tick, tick);
        assert_eq!(
            expected
                .batch
                .iter()
                .map(|(slot, &cmd)| (slot, cmd))
                .collect::<Vec<_>>(),
            slots.map(|slot| (usize::from(slot), command(slot, tick)))
        );
        for slot in slots.map(usize::from) {
            let received = turn(&events[slot]);
            assert_eq!(received, expected);
            states[slot] = shared_gameplay_digest(states[slot], received);
        }
    }
    let tick = DIGEST_INTERVAL_TICKS;
    let expected = states[0];
    assert_eq!(states[2], expected);
    assert_eq!(states[7], expected);
    let mut injected = expected;
    injected[8] ^= 0x80;
    assert_eq!(
        room.peer(7)
            .report_digest(StateDigestFrame {
                tick,
                digest: injected
            })
            .unwrap(),
        None
    );
    assert_eq!(
        room.peer(0)
            .report_digest(StateDigestFrame {
                tick,
                digest: expected
            })
            .unwrap(),
        None
    );
    let fence = PeerEvent::Chat(ChatFrame {
        sender_slot: 0,
        scope: ChatScope::Direct(2),
        text: "digest sent".into(),
    });
    room.peer(0)
        .chat(ChatScope::Direct(2), "digest sent".into())
        .unwrap();
    let mismatch = PeerEvent::Desync(Desync {
        tick,
        local: injected,
        coordinator: expected,
    });
    let events =
        room.until(|_, events| events[7].contains(&mismatch) && events[2].contains(&fence));
    assert_eq!(
        events[7].iter().filter(|event| **event == mismatch).count(),
        1
    );

    // This peer receives the reference before it reports its local state.
    assert_eq!(
        room.peer(2)
            .report_digest(StateDigestFrame {
                tick,
                digest: injected
            })
            .unwrap(),
        Some(Desync {
            tick,
            local: injected,
            coordinator: expected
        })
    );
}

#[test]
fn graceful_handoff_promotes_lowest_sparse_websocket_slot_with_input_in_flight() {
    let mut room = Room::new(0, GameMode::Pvp);
    for slot in [0, 3, 6] {
        room.add(slot, slot == 3);
    }
    room.start(&[0, 3, 6], 10);
    for slot in [0, 3, 6] {
        room.submit(slot, 10);
    }
    room.until(|_, events| {
        [0, 3, 6]
            .iter()
            .all(|&slot| turn_if_ready(&events[slot], 10))
    });

    room.submit(0, 11);
    room.submit(6, 11);
    room.pump(&mut EventLog::default());
    room.peer(0).leave_coordinator().unwrap();
    let changed = PeerEvent::CoordinatorChanged {
        departed: 0,
        coordinator: 3,
    };
    let departure = PeerEvent::Ended(SessionEnd::CoordinatorLeft);
    room.until(|room, events| {
        room.relay.coordinator_slot() == 3
            && events[0].contains(&departure)
            && events[3].contains(&changed)
            && events[6].contains(&changed)
    });
    assert_eq!(room.peer(3).next_tick(), Some(11));
    room.submit(3, 11);

    for tick in 11..=14 {
        if tick != 11 {
            room.submit(3, tick);
            room.submit(6, tick);
        }
        let events = room
            .until(|_, events| turn_if_ready(&events[3], tick) && turn_if_ready(&events[6], tick));
        assert_eq!(turn(&events[3]), turn(&events[6]));
        assert_eq!(
            turn(&events[3])
                .batch
                .iter()
                .map(|(slot, _)| slot)
                .collect::<Vec<_>>(),
            [3, 6]
        );
    }
    let roster = &room.peer(6).lobby().unwrap().roster;
    assert_eq!(
        roster
            .iter()
            .map(|entry| (entry.slot, entry.active))
            .collect::<Vec<_>>(),
        [(0, false), (3, true), (6, true)]
    );
}

fn turn_if_ready(events: &[PeerEvent], tick: u64) -> bool {
    events
        .iter()
        .any(|event| matches!(event, PeerEvent::Turn(frame) if frame.tick == tick))
}

#[test]
fn disconnect_during_handoff_skips_the_lost_nominee() {
    let mut room = Room::new(0, GameMode::Pvp);
    for slot in [0, 3, 6] {
        room.add(slot, false);
    }
    room.start(&[0, 3, 6], 1);
    room.peer(0).leave_coordinator().unwrap();
    room.peers[3] = None;
    let events = room.until(|_, events| {
        events[6].contains(&PeerEvent::CoordinatorChanged {
            departed: 0,
            coordinator: 6,
        })
    });
    assert!(events[6].contains(&PeerEvent::Dropped { slot: 3 }));
    room.submit(6, 1);
    room.until(|_, events| turn_if_ready(&events[6], 1));
}

#[test]
fn abrupt_peer_close_releases_barrier_and_coordinator_close_ends_session() {
    let mut room = Room::new(0, GameMode::Pvp);
    for slot in [0, 1, 4] {
        room.add(slot, false);
    }
    room.start(&[0, 1, 4], 10);
    room.submit(0, 10);
    room.submit(4, 10);
    room.peers[1] = None;
    let events =
        room.until(|_, events| turn_if_ready(&events[0], 10) && turn_if_ready(&events[4], 10));
    assert!(events[4].contains(&PeerEvent::Dropped { slot: 1 }));
    assert_eq!(
        turn(&events[4])
            .batch
            .iter()
            .map(|(slot, _)| slot)
            .collect::<Vec<_>>(),
        [0, 4]
    );

    room.submit(4, 11);
    room.peers[0] = None;
    let ended = PeerEvent::Ended(SessionEnd::CoordinatorDisconnected);
    let events = room.until(|_, events| events[4].contains(&ended));
    assert!(!has_turn(&events[4]));
    assert_eq!(room.peer(4).next_tick(), None);
    assert_eq!(
        room.relay.end_reason(),
        Some(SessionEnd::CoordinatorDisconnected)
    );
}

#[test]
fn silent_sockets_time_out_with_open_tcp_connections() {
    let mut room = Room::new(0, GameMode::Pvp);
    for slot in [0, 1, 4] {
        room.add(slot, false);
    }
    room.start(&[0, 1, 4], 1);
    // Keep the socket alive but stop pumping its peer, so it misses heartbeats.
    let mut silent = room.peers[1].take().unwrap();
    room.now += HEARTBEAT_INTERVAL;
    room.pump(&mut EventLog::default());
    room.until(|_, _| true);
    room.now += HEARTBEAT_TIMEOUT.checked_sub(HEARTBEAT_INTERVAL).unwrap();
    room.submit(0, 1);
    room.submit(4, 1);
    let events =
        room.until(|_, events| turn_if_ready(&events[0], 1) && turn_if_ready(&events[4], 1));
    assert!(events[4].contains(&PeerEvent::Dropped { slot: 1 }));
    assert_eq!(room.relay.end_reason(), None);
    let silent_events = silent.poll(room.now).unwrap();
    assert!(
        silent_events
            .iter()
            .any(|event| matches!(event, PeerEvent::Ended(_)))
    );

    // The inverse case is a peer with an open but unresponsive relay.
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let upstream =
        TcpStream::connect_timeout(&listener.local_addr().unwrap(), SOCKET_DEADLINE).unwrap();
    let (_silent_relay, _) = listener.accept().unwrap();
    let mut peer = Peer::connect(
        SocketTransport::tcp(upstream).unwrap(),
        hello(&room.config, 0),
        heartbeat(),
        room.now,
    )
    .unwrap();
    assert_eq!(
        peer.poll(room.now + HEARTBEAT_TIMEOUT).unwrap(),
        [PeerEvent::Ended(SessionEnd::TimedOut)]
    );
    assert!(peer.poll(room.now + HEARTBEAT_TIMEOUT).unwrap().is_empty());
}

#[test]
fn eight_slot_chat_routes_all_team_direct_and_geometric_without_echo() {
    let mut room = Room::new(0, GameMode::Coop);
    let slots = [0, 1, 2, 3, 4, 5, 6, 7];
    for slot in slots {
        room.add(slot, slot == 4);
    }
    room.start(&slots, 1);
    let cases = [
        (ChatScope::All, "all", vec![0, 1, 2, 3, 5, 6, 7]),
        (ChatScope::Team, "team", vec![0, 1, 2, 3, 5, 6, 7]),
        (ChatScope::Direct(7), "whisper", vec![7]),
        (ChatScope::Geometric, "near", vec![2, 3, 5, 6]),
        (ChatScope::Direct(4), "self", vec![]),
    ];
    for (scope, text, recipients) in cases {
        let frame = ChatFrame {
            sender_slot: 4,
            scope,
            text: text.into(),
        };
        // The follow-up is an ordering fence sent over the same connection.
        // It proves the relay processed the tested message, even for no targets.
        room.peer(4).chat(scope, text.into()).unwrap();
        room.peer(4).chat(ChatScope::All, "fence".into()).unwrap();
        let fence = PeerEvent::Chat(ChatFrame {
            sender_slot: 4,
            scope: ChatScope::All,
            text: "fence".into(),
        });
        let events = room.until(|_, events| {
            slots
                .into_iter()
                .filter(|&slot| slot != 4)
                .all(|slot| events[usize::from(slot)].contains(&fence))
        });
        let delivered: Vec<_> = slots
            .into_iter()
            .filter(|&slot| events[usize::from(slot)].contains(&PeerEvent::Chat(frame.clone())))
            .collect();
        assert_eq!(delivered, recipients);
        assert!(
            events[4]
                .iter()
                .all(|event| !matches!(event, PeerEvent::Chat(_)))
        );
    }

    // Exercise selective team routing over a roster with opposing teams.
    let mut roster = room.relay.roster().to_vec();
    roster[1].team_id = 1;
    roster[6].team_id = 1;
    roster[6].active = false;
    roster[3].team_id = 1;
    roster[1].participant_id = RuntimeParticipantId(99999);
    let team = ChatFrame {
        sender_slot: 1,
        scope: ChatScope::Team,
        text: "allies".into(),
    };
    assert_eq!(team.recipients(&roster, |_, _| false).unwrap(), [3]);
    assert!(!in_geometric_range(5376, 0));
    assert!(!in_geometric_range(0, 0x100));
}
