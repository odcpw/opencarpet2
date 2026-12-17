//! A peer consumes committed turns in order and can take over the barrier on
//! the existing connection when elected.

use std::{collections::BTreeMap, io, time::Instant};

use sim_input::PlayerCommand;

use crate::chat::{ChatFrame, ChatScope};
use crate::coordinator::{Coordinator, successor};
use crate::lobby::{HeartbeatConfig, POLL_BUDGET};
use crate::protocol::{
    AdmissionRejection, CommandFrame, Digest, LobbyConfig, LobbyHello, LobbyReady, LobbyStart,
    LobbyWelcome, NetMessage, SessionEnd, StateDigestFrame, TurnBatchFrame, active_mask,
    check_slot, command_mask,
};
use crate::{TurnTransport, invalid};

/// Suggested interval at the standard 20 Hz simulation rate. Report a digest
/// after applying the corresponding turn.
pub const DIGEST_INTERVAL_TICKS: u64 = 20;
const DIGEST_HISTORY_TICKS: u64 = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Desync {
    pub tick: u64,
    pub local: Digest,
    pub coordinator: Digest,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PeerEvent {
    Welcome(LobbyWelcome),
    Started(LobbyStart),
    Rejected(AdmissionRejection),
    Turn(TurnBatchFrame),
    Desync(Desync),
    Chat(ChatFrame),
    CoordinatorChanged { departed: u8, coordinator: u8 },
    Dropped { slot: u8 },
    Ended(SessionEnd),
}

#[derive(Default)]
struct DigestRecord {
    local: Option<Digest>,
    coordinator: Option<Digest>,
    checked: bool,
}

impl DigestRecord {
    fn compare(&mut self, tick: u64) -> Option<Desync> {
        let (local, coordinator) = (self.local?, self.coordinator?);
        if self.checked {
            return None;
        }
        self.checked = true;
        (local != coordinator).then_some(Desync {
            tick,
            local,
            coordinator,
        })
    }
}

struct Game {
    first_tick: u64,
    next_tick: u64,
    submitted: bool,
    coordinator: Option<Coordinator>,
    proposed: bool,
    digests: BTreeMap<u64, DigestRecord>,
}

impl Game {
    fn digest_record(&mut self, tick: u64) -> Option<&mut DigestRecord> {
        (tick >= self.first_tick
            && tick < self.next_tick
            && tick >= self.next_tick.saturating_sub(DIGEST_HISTORY_TICKS))
        .then(|| self.digests.entry(tick).or_default())
    }
}

pub struct Peer<T> {
    transport: T,
    hello: LobbyHello,
    welcome: Option<LobbyWelcome>,
    game: Option<Game>,
    heartbeat: HeartbeatConfig,
    last_seen: Instant,
    closed: bool,
    leaving: bool,
}

impl<T: TurnTransport> Peer<T> {
    /// # Errors
    /// Returns an error if the hello message cannot be sent.
    pub fn connect(
        mut transport: T,
        hello: LobbyHello,
        heartbeat: HeartbeatConfig,
        now: Instant,
    ) -> io::Result<Self> {
        transport.send(&NetMessage::LobbyHello(hello.clone()))?;
        Ok(Self {
            transport,
            hello,
            welcome: None,
            game: None,
            heartbeat,
            last_seen: now,
            closed: false,
            leaving: false,
        })
    }

    #[must_use]
    pub fn lobby(&self) -> Option<&LobbyWelcome> {
        self.welcome.as_ref()
    }

    #[must_use]
    pub fn next_tick(&self) -> Option<u64> {
        self.game
            .as_ref()
            .filter(|_| !self.closed && !self.leaving)
            .map(|game| game.next_tick)
    }

    /// # Errors
    /// Returns an error outside the admitted lobby or if the send fails.
    pub fn ready(&mut self) -> io::Result<()> {
        self.open_lobby()?;
        if self.game.is_some() {
            return Err(invalid("game already started"));
        }
        self.transport.send(&NetMessage::LobbyReady(LobbyReady {
            definition_hash: self.hello.definition_hash,
            package_graph_hash: self.hello.package_graph_hash,
        }))
    }

    /// Submit once for the current tick. Wait for its committed turn before
    /// sampling input for the next tick.
    ///
    /// # Errors
    /// Returns an error if the tick is unavailable or the send fails.
    pub fn submit(&mut self, tick: u64, command: PlayerCommand) -> io::Result<()> {
        let slot = self.open_lobby()?.local_slot;
        let game = self
            .game
            .as_mut()
            .ok_or_else(|| invalid("game has not started"))?;
        if game.next_tick != tick || game.submitted {
            return Err(invalid("tick unavailable for local input"));
        }
        self.transport.send(&NetMessage::Command(CommandFrame {
            tick,
            slot,
            command,
        }))?;
        game.submitted = true;
        Ok(())
    }

    /// Store this peer's shared gameplay digest after applying a turn. The
    /// coordinator also publishes its digest to all peers. If its digest
    /// arrived first, this call can return the desync immediately.
    ///
    /// # Errors
    /// Returns an error for an unavailable tick, changed digest, or send failure.
    pub fn report_digest(&mut self, frame: StateDigestFrame) -> io::Result<Option<Desync>> {
        self.open_lobby()?;
        let game = self
            .game
            .as_mut()
            .ok_or_else(|| invalid("game has not started"))?;
        let is_coordinator = game.coordinator.is_some();
        let record = game
            .digest_record(frame.tick)
            .ok_or_else(|| invalid("digest tick unavailable"))?;
        if let Some(previous) = record.local {
            if previous != frame.digest {
                return Err(invalid("local digest already recorded"));
            }
        } else {
            if is_coordinator {
                self.transport.send(&NetMessage::StateDigest(frame))?;
            }
            record.local = Some(frame.digest);
        }
        Ok(record.compare(frame.tick))
    }

    /// The caller can display its own chat locally after sending.
    ///
    /// # Errors
    /// Returns an error if the message is invalid or cannot be sent.
    pub fn chat(&mut self, scope: ChatScope, text: String) -> io::Result<()> {
        let sender_slot = self.open_lobby()?.local_slot;
        let frame = ChatFrame {
            sender_slot,
            scope,
            text,
        };
        frame.validate()?;
        self.transport.send(&NetMessage::Chat(frame))
    }

    /// # Errors
    /// Returns an error unless this peer coordinates a running game, or the
    /// leave request fails to send.
    pub fn leave_coordinator(&mut self) -> io::Result<()> {
        let lobby = self.open_lobby()?;
        if self.game.is_none() || lobby.local_slot != lobby.coordinator_slot {
            return Err(invalid("only the running coordinator can hand off"));
        }
        let message = successor(&lobby.roster, lobby.local_slot).map_or(
            NetMessage::SessionEnded(SessionEnd::CoordinatorLeft),
            |next_coordinator_slot| NetMessage::CoordinatorLeave {
                next_coordinator_slot,
            },
        );
        self.transport.send(&message)?;
        self.leaving = true;
        Ok(())
    }

    /// Pumps bounded network work. A closed or silent relay ends the local
    /// session, which releases the caller from waiting on a turn.
    ///
    /// # Errors
    /// Returns an error if the relay sends an invalid state transition.
    pub fn poll(&mut self, now: Instant) -> io::Result<Vec<PeerEvent>> {
        let mut events = Vec::new();
        for _ in 0..POLL_BUDGET {
            if self.closed {
                break;
            }
            match self.transport.try_recv() {
                Ok(Some(message)) => {
                    self.last_seen = now;
                    if let Err(error) = self.receive(message, &mut events) {
                        if error.kind() == io::ErrorKind::InvalidData {
                            self.close();
                            return Err(error);
                        }
                        self.end(SessionEnd::TransportClosed, &mut events);
                    }
                }
                Ok(None) => break,
                Err(_) => self.end(SessionEnd::TransportClosed, &mut events),
            }
        }
        if !self.closed && self.heartbeat.expired(now, self.last_seen) {
            self.end(SessionEnd::TimedOut, &mut events);
        }
        Ok(events)
    }

    fn open_lobby(&self) -> io::Result<&LobbyWelcome> {
        self.welcome
            .as_ref()
            .filter(|_| !self.closed && !self.leaving)
            .ok_or_else(|| invalid("peer has no open lobby"))
    }

    fn check_config(&self, config: &LobbyConfig) -> io::Result<()> {
        if config.definition_hash != self.hello.definition_hash
            || config.package_graph_hash != self.hello.package_graph_hash
        {
            return Err(invalid("relay hashes differ from local installation"));
        }
        Ok(())
    }

    fn receive(&mut self, message: NetMessage, events: &mut Vec<PeerEvent>) -> io::Result<()> {
        match message {
            NetMessage::Heartbeat => self.transport.send(&NetMessage::HeartbeatAck)?,
            NetMessage::LobbyWelcome(welcome) if self.game.is_none() => {
                self.check_config(&welcome.config)?;
                validate_welcome(&welcome)?;
                if self.welcome.as_ref().is_some_and(|previous| {
                    previous.local_slot != welcome.local_slot || previous.config != welcome.config
                }) {
                    return Err(invalid("lobby changed local slot or configuration"));
                }
                self.welcome = Some(welcome.clone());
                events.push(PeerEvent::Welcome(welcome));
            }
            NetMessage::LobbyRejected(reason) if self.game.is_none() => {
                self.close();
                events.push(PeerEvent::Rejected(reason));
            }
            NetMessage::LobbyStart(start) if self.game.is_none() => {
                let lobby = self.open_lobby()?;
                if start.config != lobby.config
                    || start.roster != lobby.roster
                    || start.coordinator_slot != lobby.coordinator_slot
                    || start.first_tick == u64::MAX
                {
                    return Err(invalid("game start differs from admitted lobby"));
                }
                self.game = Some(Game {
                    first_tick: start.first_tick,
                    next_tick: start.first_tick,
                    submitted: false,
                    coordinator: (lobby.local_slot == lobby.coordinator_slot)
                        .then(|| Coordinator::new(start.first_tick, &lobby.roster)),
                    proposed: false,
                    digests: BTreeMap::new(),
                });
                events.push(PeerEvent::Started(start));
            }
            NetMessage::Command(frame) => {
                let game = self
                    .game
                    .as_mut()
                    .ok_or_else(|| invalid("game has not started"))?;
                game.coordinator
                    .as_mut()
                    .ok_or_else(|| invalid("input sent to a non-coordinator"))?
                    .submit(frame)?;
                self.propose()?;
            }
            NetMessage::TurnBatch(frame) => {
                self.apply_turn(frame, events)?;
            }
            NetMessage::StateDigest(frame) => self.receive_digest(frame, events)?,
            NetMessage::Chat(frame) => {
                let lobby = self
                    .welcome
                    .as_ref()
                    .ok_or_else(|| invalid("peer is not admitted"))?;
                if frame.sender_slot != lobby.local_slot {
                    events.push(PeerEvent::Chat(frame));
                }
            }
            NetMessage::CoordinatorLeave {
                next_coordinator_slot,
            } => {
                self.handoff(next_coordinator_slot, events)?;
            }
            NetMessage::PeerDropped { slot } => {
                let lobby = self
                    .welcome
                    .as_mut()
                    .ok_or_else(|| invalid("peer is not admitted"))?;
                let game = self
                    .game
                    .as_mut()
                    .ok_or_else(|| invalid("game has not started"))?;
                if slot == lobby.local_slot || slot == lobby.coordinator_slot {
                    return Err(invalid("invalid slot to drop"));
                }
                deactivate(lobby, slot)?;
                if let Some(coordinator) = &mut game.coordinator {
                    coordinator.drop_slot(slot);
                    game.proposed = false;
                }
                events.push(PeerEvent::Dropped { slot });
                self.propose()?;
            }
            NetMessage::SessionEnded(reason) => self.end(reason, events),
            _ => return Err(invalid("unexpected message from relay")),
        }
        Ok(())
    }

    fn apply_turn(&mut self, frame: TurnBatchFrame, events: &mut Vec<PeerEvent>) -> io::Result<()> {
        let lobby = self
            .welcome
            .as_ref()
            .ok_or_else(|| invalid("peer is not admitted"))?;
        let game = self
            .game
            .as_mut()
            .ok_or_else(|| invalid("game has not started"))?;
        if frame.tick != game.next_tick || command_mask(&frame.batch) != active_mask(&lobby.roster)
        {
            return Err(invalid("unexpected turn tick or slots"));
        }
        if let Some(coordinator) = &mut game.coordinator {
            coordinator.commit(&frame)?;
        }
        game.next_tick = game
            .next_tick
            .checked_add(1)
            .ok_or_else(|| invalid("tick counter exhausted"))?;
        game.submitted = false;
        game.proposed = false;
        let oldest = game.next_tick.saturating_sub(DIGEST_HISTORY_TICKS);
        while game
            .digests
            .first_key_value()
            .is_some_and(|(&tick, _)| tick < oldest)
        {
            game.digests.pop_first();
        }
        let digest = frame.digest;
        events.push(PeerEvent::Turn(frame));
        if let Some(digest) = digest {
            self.receive_digest(digest, events)?;
        }
        Ok(())
    }

    fn receive_digest(
        &mut self,
        frame: StateDigestFrame,
        events: &mut Vec<PeerEvent>,
    ) -> io::Result<()> {
        let game = self
            .game
            .as_mut()
            .ok_or_else(|| invalid("game has not started"))?;
        if frame.tick >= game.next_tick || frame.tick < game.first_tick {
            return Err(invalid("digest must describe a committed tick"));
        }
        if let Some(record) = game.digest_record(frame.tick) {
            if record
                .coordinator
                .is_some_and(|digest| digest != frame.digest)
            {
                return Err(invalid("coordinator sent conflicting digests"));
            }
            record.coordinator = Some(frame.digest);
            if let Some(desync) = record.compare(frame.tick) {
                events.push(PeerEvent::Desync(desync));
            }
        }
        Ok(())
    }

    fn handoff(&mut self, next: u8, events: &mut Vec<PeerEvent>) -> io::Result<()> {
        let lobby = self
            .welcome
            .as_mut()
            .ok_or_else(|| invalid("peer is not admitted"))?;
        let game = self
            .game
            .as_mut()
            .ok_or_else(|| invalid("game has not started"))?;
        let departed = lobby.coordinator_slot;
        if departed == lobby.local_slot || successor(&lobby.roster, departed) != Some(next) {
            return Err(invalid("invalid coordinator handoff"));
        }
        deactivate(lobby, departed)?;
        lobby.coordinator_slot = next;
        if next == lobby.local_slot {
            game.coordinator = Some(Coordinator::new(game.next_tick, &lobby.roster));
            if let Some((&tick, digest)) = game.digests.iter().rev().find_map(|(tick, record)| {
                record
                    .local
                    .filter(|_| record.coordinator.is_none())
                    .map(|digest| (tick, digest))
            }) {
                self.transport
                    .send(&NetMessage::StateDigest(StateDigestFrame { tick, digest }))?;
            }
        }
        events.push(PeerEvent::CoordinatorChanged {
            departed,
            coordinator: next,
        });
        Ok(())
    }

    fn propose(&mut self) -> io::Result<()> {
        if !self.leaving
            && let Some(game) = &mut self.game
            && !game.proposed
            && let Some(frame) = game.coordinator.as_ref().and_then(Coordinator::ready_batch)
        {
            self.transport.send(&NetMessage::TurnBatch(frame))?;
            game.proposed = true;
        }
        Ok(())
    }

    fn end(&mut self, reason: SessionEnd, events: &mut Vec<PeerEvent>) {
        self.close();
        events.push(PeerEvent::Ended(reason));
    }

    fn close(&mut self) {
        self.closed = true;
        self.transport.disconnect();
    }
}

fn validate_welcome(lobby: &LobbyWelcome) -> io::Result<()> {
    check_slot(lobby.local_slot)?;
    check_slot(lobby.coordinator_slot)?;
    let mut occupied = 0;
    for entry in &lobby.roster {
        check_slot(entry.slot)?;
        let bit = 1 << entry.slot;
        if occupied & bit != 0 {
            return Err(invalid("roster repeats a participant slot"));
        }
        occupied |= bit;
    }
    // Peers can join before the coordinator's local link has been admitted.
    if active_mask(&lobby.roster) & (1 << lobby.local_slot) == 0 {
        return Err(invalid("local slot is not active"));
    }
    Ok(())
}

fn deactivate(lobby: &mut LobbyWelcome, slot: u8) -> io::Result<()> {
    let entry = lobby
        .roster
        .iter_mut()
        .find(|entry| entry.slot == slot && entry.active)
        .ok_or_else(|| invalid("slot is not active"))?;
    entry.active = false;
    Ok(())
}
