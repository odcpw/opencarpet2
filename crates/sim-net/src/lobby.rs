//! Admission and ordered relay. Socket identities are bound to slots when
//! admitted, so peers behind the same IP remain independent.

use std::{
    io,
    time::{Duration, Instant},
};

use sim_session::{PARTICIPANT_SLOT_COUNT, RuntimeParticipantId};

use crate::coordinator::{Coordinator, successor};
use crate::protocol::{
    AdmissionRejection, GameMode, LobbyConfig, LobbyHello, LobbyReady, LobbyStart, LobbyWelcome,
    MAX_MAP_ID_BYTES, MAX_NAME_BYTES, NetMessage, Roster, RosterEntry, SessionEnd, active_mask,
    check_slot, command_mask,
};
use crate::{TurnTransport, invalid};

pub(crate) const POLL_BUDGET: usize = 32;

#[derive(Clone, Copy, Debug)]
pub struct HeartbeatConfig {
    interval: Duration,
    timeout: Duration,
}

impl HeartbeatConfig {
    /// # Errors
    /// Returns an error unless the interval is positive and shorter than the timeout.
    pub fn new(interval: Duration, timeout: Duration) -> io::Result<Self> {
        if interval.is_zero() || interval >= timeout {
            return Err(invalid("invalid heartbeat intervals"));
        }
        Ok(Self { interval, timeout })
    }

    pub(crate) fn expired(self, now: Instant, last_seen: Instant) -> bool {
        now.saturating_duration_since(last_seen) >= self.timeout
    }
}

impl Default for HeartbeatConfig {
    fn default() -> Self {
        Self {
            interval: Duration::from_secs(1),
            timeout: Duration::from_secs(5),
        }
    }
}

struct Connection {
    link: Box<dyn TurnTransport + Send>,
    last_seen: Instant,
    failed: bool,
    ready: bool,
}

impl Connection {
    fn new(link: impl TurnTransport + Send + 'static, now: Instant) -> Self {
        Self {
            link: Box::new(link),
            last_seen: now,
            failed: false,
            ready: false,
        }
    }

    fn send(&mut self, message: &NetMessage) {
        if !self.failed && self.link.send(message).is_err() {
            self.failed = true;
        }
    }
}

/// The relay owns admission, socket identity and the ordering of accepted
/// turns and roster changes. The elected peer gathers input and proposes
/// each turn. The relay keeps that tick's input until it commits so it can
/// replay in-flight input to the successor.
pub struct LobbyServer {
    config: LobbyConfig,
    roster: Roster,
    coordinator_slot: u8,
    next_participant: u64,
    pending: Vec<(Connection, bool)>,
    peers: [Option<Connection>; PARTICIPANT_SLOT_COUNT],
    barrier: Option<Coordinator>,
    first_tick: u64,
    latest_digest: Option<u64>,
    leave_requested: bool,
    end: Option<SessionEnd>,
    heartbeat: HeartbeatConfig,
    last_heartbeat: Instant,
}

impl LobbyServer {
    /// # Errors
    /// Returns an error for an invalid coordinator slot or map identifier.
    pub fn new(
        config: LobbyConfig,
        coordinator_slot: u8,
        heartbeat: HeartbeatConfig,
        now: Instant,
    ) -> io::Result<Self> {
        check_slot(coordinator_slot)?;
        if config.map_id.is_empty() || config.map_id.len() > MAX_MAP_ID_BYTES {
            return Err(invalid("invalid map identifier"));
        }
        Ok(Self {
            config,
            roster: Vec::new(),
            coordinator_slot,
            next_participant: 1,
            pending: Vec::new(),
            peers: std::array::from_fn(|_| None),
            barrier: None,
            first_tick: 0,
            latest_digest: None,
            leave_requested: false,
            end: None,
            heartbeat,
            last_heartbeat: now,
        })
    }

    /// Attaches a connection from the shared TCP / WebSocket listener.
    ///
    /// # Errors
    /// Returns an error if the pending connection limit was reached.
    pub fn attach(
        &mut self,
        link: impl TurnTransport + Send + 'static,
        now: Instant,
    ) -> io::Result<()> {
        self.attach_link(Connection::new(link, now), false)
    }

    /// Attaches the host's trusted local connection to the reserved slot.
    ///
    /// # Errors
    /// Returns an error if the lobby has started or the slot is occupied.
    pub fn attach_coordinator(
        &mut self,
        link: impl TurnTransport + Send + 'static,
        now: Instant,
    ) -> io::Result<()> {
        if self.barrier.is_some()
            || self.end.is_some()
            || self.peers[usize::from(self.coordinator_slot)].is_some()
            || self.pending.iter().any(|(_, coordinator)| *coordinator)
        {
            return Err(invalid("coordinator already attached or lobby closed"));
        }
        self.attach_link(Connection::new(link, now), true)
    }

    fn attach_link(&mut self, mut connection: Connection, coordinator: bool) -> io::Result<()> {
        if self.barrier.is_some() || self.end.is_some() {
            connection.link.send(&NetMessage::LobbyRejected(
                AdmissionRejection::AlreadyStarted,
            ))?;
        } else {
            let remote_pending = self.pending.iter().filter(|(_, host)| !host).count();
            if !coordinator && remote_pending >= PARTICIPANT_SLOT_COUNT - 1 {
                connection
                    .link
                    .send(&NetMessage::LobbyRejected(AdmissionRejection::Full))?;
            } else {
                self.pending.push((connection, coordinator));
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn roster(&self) -> &[RosterEntry] {
        &self.roster
    }

    #[must_use]
    pub fn coordinator_slot(&self) -> u8 {
        self.coordinator_slot
    }

    #[must_use]
    pub fn end_reason(&self) -> Option<SessionEnd> {
        self.end
    }

    #[must_use]
    pub fn can_start(&self) -> bool {
        self.barrier.is_none()
            && self.end.is_none()
            && self.pending.is_empty()
            && self.peers[usize::from(self.coordinator_slot)].is_some()
            && self
                .peers
                .iter()
                .flatten()
                .all(|peer| peer.ready && !peer.failed)
    }

    /// # Errors
    /// Returns an error until every admitted player is ready.
    pub fn start(&mut self, first_tick: u64) -> io::Result<()> {
        if !self.can_start() || first_tick == u64::MAX {
            return Err(invalid("lobby cannot start"));
        }
        self.first_tick = first_tick;
        self.barrier = Some(Coordinator::new(first_tick, &self.roster));
        self.broadcast(&NetMessage::LobbyStart(LobbyStart {
            config: self.config.clone(),
            roster: self.roster.clone(),
            coordinator_slot: self.coordinator_slot,
            first_tick,
        }));
        Ok(())
    }

    /// Pumps bounded work for each connection. Call regularly with monotonic
    /// time. `visible` resolves geometric chat using shared simulation state.
    pub fn poll(&mut self, now: Instant, mut visible: impl FnMut(u8, u8) -> bool) {
        if self.end.is_some() {
            return;
        }
        self.poll_admissions(now);
        for (sender, slot) in (0_u8..).zip(0..self.peers.len()) {
            for _ in 0..POLL_BUDGET {
                if self.leave_requested && slot == usize::from(self.coordinator_slot) {
                    break;
                }
                let Some(peer) = self.peers[slot].as_mut().filter(|peer| !peer.failed) else {
                    break;
                };
                let message = match peer.link.try_recv() {
                    Ok(Some(message)) => message,
                    Ok(None) => break,
                    Err(_) => {
                        peer.failed = true;
                        break;
                    }
                };
                peer.last_seen = now;
                if self.handle(sender, message, &mut visible).is_err()
                    && let Some(peer) = &mut self.peers[slot]
                {
                    peer.failed = true;
                }
            }
        }
        self.remove_failed(now);
        if self.leave_requested && self.end.is_none() {
            self.leave_requested = false;
            if let Some(next) = successor(&self.roster, self.coordinator_slot) {
                self.handoff(self.coordinator_slot, next);
            } else {
                self.end(SessionEnd::CoordinatorLeft);
            }
        }
        if self.end.is_none()
            && now.saturating_duration_since(self.last_heartbeat) >= self.heartbeat.interval
        {
            self.last_heartbeat = now;
            self.broadcast(&NetMessage::Heartbeat);
        }
    }

    fn poll_admissions(&mut self, now: Instant) {
        for (mut peer, host) in std::mem::take(&mut self.pending) {
            match peer.link.try_recv() {
                Ok(Some(NetMessage::LobbyHello(hello))) => match self.admit(hello, host) {
                    Ok(slot) => {
                        peer.last_seen = now;
                        self.peers[usize::from(slot)] = Some(peer);
                        self.publish_roster();
                    }
                    Err(reason) => peer.send(&NetMessage::LobbyRejected(reason)),
                },
                Ok(None) if !self.heartbeat.expired(now, peer.last_seen) => {
                    self.pending.push((peer, host));
                }
                _ => {}
            }
        }
    }

    fn admit(&mut self, hello: LobbyHello, host: bool) -> Result<u8, AdmissionRejection> {
        self.check_hashes(hello.definition_hash, hello.package_graph_hash)?;
        if hello.name.trim().is_empty() || hello.name.len() > MAX_NAME_BYTES {
            return Err(AdmissionRejection::InvalidPlayer);
        }
        let free = |slot| {
            check_slot(slot).is_ok()
                && slot != self.coordinator_slot
                && self.peers[usize::from(slot)].is_none()
        };
        let slot = match (host, hello.requested_slot) {
            (true, _) => self.coordinator_slot,
            (false, Some(slot)) if free(slot) => slot,
            (false, Some(_)) => return Err(AdmissionRejection::SlotUnavailable),
            (false, None) => (0..u8::try_from(PARTICIPANT_SLOT_COUNT).expect("slot count fits"))
                .find(|&slot| free(slot))
                .ok_or(AdmissionRejection::Full)?,
        };
        let participant_id = RuntimeParticipantId(self.next_participant);
        self.next_participant = self
            .next_participant
            .checked_add(1)
            .ok_or(AdmissionRejection::Full)?;
        self.roster.retain(|entry| entry.slot != slot);
        self.roster.push(RosterEntry {
            slot,
            participant_id,
            name: hello.name,
            color: hello.color,
            team_id: match self.config.mode {
                GameMode::Coop => 0,
                GameMode::Pvp => slot,
            },
            active: true,
        });
        self.roster.sort_unstable_by_key(|entry| entry.slot);
        Ok(slot)
    }

    fn check_hashes(
        &self,
        definition_hash: [u8; 32],
        package_graph_hash: [u8; 32],
    ) -> Result<(), AdmissionRejection> {
        if definition_hash != self.config.definition_hash {
            return Err(AdmissionRejection::DefinitionHash);
        }
        if package_graph_hash != self.config.package_graph_hash {
            return Err(AdmissionRejection::PackageGraphHash);
        }
        Ok(())
    }

    fn publish_roster(&mut self) {
        for (slot, peer) in self.peers.iter_mut().enumerate() {
            if let Some(peer) = peer {
                peer.send(&NetMessage::LobbyWelcome(LobbyWelcome {
                    config: self.config.clone(),
                    roster: self.roster.clone(),
                    local_slot: u8::try_from(slot).expect("supported slot fits in a byte"),
                    coordinator_slot: self.coordinator_slot,
                }));
            }
        }
    }

    fn send_to(&mut self, slot: u8, message: &NetMessage) {
        if let Some(peer) = &mut self.peers[usize::from(slot)] {
            peer.send(message);
        }
    }

    fn broadcast(&mut self, message: &NetMessage) {
        for peer in self.peers.iter_mut().flatten() {
            peer.send(message);
        }
    }

    fn handle(
        &mut self,
        sender: u8,
        message: NetMessage,
        visible: &mut impl FnMut(u8, u8) -> bool,
    ) -> io::Result<()> {
        match message {
            NetMessage::HeartbeatAck => {}
            NetMessage::LobbyReady(LobbyReady {
                definition_hash,
                package_graph_hash,
            }) if self.barrier.is_none() => {
                if let Err(reason) = self.check_hashes(definition_hash, package_graph_hash) {
                    self.send_to(sender, &NetMessage::LobbyRejected(reason));
                    return Err(invalid("lobby ready hashes differ"));
                }
                if let Some(peer) = &mut self.peers[usize::from(sender)] {
                    peer.ready = true;
                }
            }
            NetMessage::Chat(frame) if frame.sender_slot == sender => {
                for slot in frame.recipients(&self.roster, visible)? {
                    self.send_to(slot, &NetMessage::Chat(frame.clone()));
                }
            }
            NetMessage::Command(frame) if frame.slot == sender => {
                self.barrier
                    .as_mut()
                    .ok_or_else(|| invalid("game has not started"))?
                    .submit(frame)?;
                self.send_to(self.coordinator_slot, &NetMessage::Command(frame));
            }
            NetMessage::TurnBatch(frame) if sender == self.coordinator_slot => {
                let barrier = self
                    .barrier
                    .as_mut()
                    .ok_or_else(|| invalid("game has not started"))?;
                // An old proposal can cross a relay-to-coordinator drop notice.
                // Only a proposal for the current roster can be published.
                let active = active_mask(&self.roster);
                let proposed = command_mask(&frame.batch);
                if proposed != active && proposed & active == active {
                    return Ok(());
                }
                barrier.commit(&frame)?;
                self.broadcast(&NetMessage::TurnBatch(frame));
            }
            NetMessage::StateDigest(frame) if sender == self.coordinator_slot => {
                let barrier = self
                    .barrier
                    .as_ref()
                    .ok_or_else(|| invalid("game has not started"))?;
                if frame.tick < self.first_tick || frame.tick >= barrier.next_tick() {
                    return Err(invalid("digest must describe a committed tick"));
                }
                if self.latest_digest.is_none_or(|tick| tick < frame.tick) {
                    self.latest_digest = Some(frame.tick);
                    self.broadcast(&NetMessage::StateDigest(frame));
                }
            }
            NetMessage::CoordinatorLeave {
                next_coordinator_slot,
            } if sender == self.coordinator_slot && self.barrier.is_some() => {
                check_slot(next_coordinator_slot)?;
                if sender == next_coordinator_slot {
                    return Err(invalid("coordinator cannot nominate itself"));
                }
                // A disconnect can cross the nomination in transit. Resolve
                // against the roster after processing this poll's link losses.
                self.leave_requested = true;
            }
            NetMessage::SessionEnded(SessionEnd::CoordinatorLeft)
                if sender == self.coordinator_slot
                    && self.barrier.is_some()
                    && successor(&self.roster, sender).is_none() =>
            {
                self.leave_requested = true;
            }
            _ => return Err(invalid("message is not valid from this connection")),
        }
        Ok(())
    }

    fn handoff(&mut self, departing: u8, next: u8) {
        self.send_to(
            departing,
            &NetMessage::SessionEnded(SessionEnd::CoordinatorLeft),
        );
        self.deactivate(departing);
        self.coordinator_slot = next;
        self.broadcast(&NetMessage::CoordinatorLeave {
            next_coordinator_slot: next,
        });
        let pending: Vec<_> = self.barrier.iter().flat_map(Coordinator::pending).collect();
        for frame in pending {
            self.send_to(next, &NetMessage::Command(frame));
        }
    }

    fn deactivate(&mut self, slot: u8) {
        self.peers[usize::from(slot)] = None;
        if let Some(entry) = self.roster.iter_mut().find(|entry| entry.slot == slot) {
            entry.active = false;
        }
        if let Some(barrier) = &mut self.barrier {
            barrier.drop_slot(slot);
        }
    }

    fn remove_failed(&mut self, now: Instant) {
        for slot in 0..self.peers.len() {
            if self.leave_requested && slot == usize::from(self.coordinator_slot) {
                continue;
            }
            if self.peers[slot]
                .as_ref()
                .is_some_and(|peer| peer.failed || self.heartbeat.expired(now, peer.last_seen))
            {
                let slot = u8::try_from(slot).expect("supported slot fits in a byte");
                self.deactivate(slot);
                if slot == self.coordinator_slot {
                    self.end(SessionEnd::CoordinatorDisconnected);
                    return;
                }
                if self.barrier.is_some() {
                    self.broadcast(&NetMessage::PeerDropped { slot });
                } else {
                    self.publish_roster();
                }
            }
        }
    }

    fn end(&mut self, reason: SessionEnd) {
        self.end = Some(reason);
        self.broadcast(&NetMessage::SessionEnded(reason));
        self.peers = std::array::from_fn(|_| None);
        self.pending.clear();
    }
}
