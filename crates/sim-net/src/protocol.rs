//! Frames start with "MCN", a version byte, and a big-endian u32 length
//! covering the tag and body. TCP concatenates these frames. WebSocket carries
//! exactly one frame per binary message.
//!
//! Turn bodies use a big-endian tick, an occupancy byte (bit N denotes slot N),
//! then one ten-byte command per set bit in ascending slot order. An optional
//! trailing digest describes shared state after applying that tick.

use std::io;

use serde::{Deserialize, Serialize};
use sim_input::PlayerCommand;
use sim_session::{GameCommand, PARTICIPANT_SLOT_COUNT, RuntimeParticipantId, TurnBatch};

use crate::chat::ChatFrame;
use crate::invalid;

pub const PROTOCOL_VERSION: u8 = 1;
pub const MAX_FRAME_SIZE: usize = 64 * 1024;
pub(crate) const MAGIC: [u8; 4] = [b'M', b'C', b'N', PROTOCOL_VERSION];
const HEADER_SIZE: usize = 8;
const COMMAND_SIZE: usize = 10;
pub const MAX_NAME_BYTES: usize = 64;
pub const MAX_MAP_ID_BYTES: usize = 256;

pub type Digest = [u8; 32];
pub type Roster = Vec<RosterEntry>;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum GameMode {
    Pvp,
    Coop,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct RosterEntry {
    pub slot: u8,
    pub participant_id: RuntimeParticipantId,
    pub name: String,
    pub color: u8,
    pub team_id: u8,
    pub active: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LobbyConfig {
    pub definition_hash: Digest,
    pub package_graph_hash: Digest,
    pub mode: GameMode,
    pub map_id: String,
    pub seed: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LobbyHello {
    pub definition_hash: Digest,
    pub package_graph_hash: Digest,
    pub name: String,
    pub color: u8,
    pub requested_slot: Option<u8>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LobbyWelcome {
    pub config: LobbyConfig,
    pub roster: Roster,
    pub local_slot: u8,
    pub coordinator_slot: u8,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LobbyReady {
    pub definition_hash: Digest,
    pub package_graph_hash: Digest,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct LobbyStart {
    pub config: LobbyConfig,
    pub roster: Roster,
    pub coordinator_slot: u8,
    /// Decimal string so a JavaScript peer can recover the full u64.
    #[serde(with = "decimal_tick")]
    pub first_tick: u64,
}

mod decimal_tick {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    #[allow(clippy::trivially_copy_pass_by_ref)] // Serde passes the field by reference.
    pub fn serialize<S: Serializer>(tick: &u64, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(tick)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum AdmissionRejection {
    DefinitionHash,
    PackageGraphHash,
    Full,
    SlotUnavailable,
    InvalidPlayer,
    AlreadyStarted,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CommandFrame {
    pub tick: u64,
    pub slot: u8,
    pub command: PlayerCommand,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TurnBatchFrame {
    pub tick: u64,
    pub batch: TurnBatch<PlayerCommand>,
    pub digest: Option<StateDigestFrame>,
}

impl TurnBatchFrame {
    /// Converts wire input through the caller's game adapter, preserving slots.
    pub fn game_commands(
        &self,
        mut convert: impl FnMut(usize, PlayerCommand) -> GameCommand,
    ) -> TurnBatch {
        TurnBatch {
            commands: std::array::from_fn(|slot| {
                self.batch.commands[slot].map(|command| convert(slot, command))
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateDigestFrame {
    pub tick: u64,
    pub digest: Digest,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum SessionEnd {
    CoordinatorDisconnected,
    CoordinatorLeft,
    TransportClosed,
    TimedOut,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NetMessage {
    LobbyHello(LobbyHello),
    LobbyWelcome(LobbyWelcome),
    LobbyReady(LobbyReady),
    LobbyStart(LobbyStart),
    LobbyRejected(AdmissionRejection),
    Command(CommandFrame),
    TurnBatch(TurnBatchFrame),
    StateDigest(StateDigestFrame),
    Chat(ChatFrame),
    CoordinatorLeave { next_coordinator_slot: u8 },
    PeerDropped { slot: u8 },
    Heartbeat,
    HeartbeatAck,
    SessionEnded(SessionEnd),
}

impl NetMessage {
    /// # Errors
    /// Returns an error for an invalid message or one exceeding the frame cap.
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::from(MAGIC);
        bytes.extend([0; 4]);
        match self {
            Self::LobbyHello(frame) => json(&mut bytes, 1, frame)?,
            Self::LobbyWelcome(frame) => json(&mut bytes, 2, frame)?,
            Self::LobbyReady(frame) => json(&mut bytes, 3, frame)?,
            Self::LobbyStart(frame) => json(&mut bytes, 4, frame)?,
            Self::LobbyRejected(reason) => json(&mut bytes, 5, reason)?,
            Self::Command(frame) => {
                check_slot(frame.slot)?;
                bytes.push(6);
                bytes.extend(frame.tick.to_be_bytes());
                bytes.push(frame.slot);
                bytes.extend(frame.command.to_bytes());
            }
            Self::TurnBatch(frame) => {
                bytes.push(7);
                bytes.extend(frame.tick.to_be_bytes());
                bytes.push(command_mask(&frame.batch));
                for (_, command) in frame.batch.iter() {
                    bytes.extend(command.to_bytes());
                }
                if let Some(digest) = frame.digest {
                    if digest.tick != frame.tick {
                        return Err(invalid("turn digest tick differs from its batch"));
                    }
                    bytes.extend(digest.digest);
                }
            }
            Self::StateDigest(frame) => {
                bytes.push(8);
                bytes.extend(frame.tick.to_be_bytes());
                bytes.extend(frame.digest);
            }
            Self::Chat(frame) => {
                frame.validate()?;
                json(&mut bytes, 9, frame)?;
            }
            Self::CoordinatorLeave {
                next_coordinator_slot,
            } => {
                check_slot(*next_coordinator_slot)?;
                bytes.extend([10, *next_coordinator_slot]);
            }
            Self::PeerDropped { slot } => {
                check_slot(*slot)?;
                bytes.extend([11, *slot]);
            }
            Self::Heartbeat => bytes.push(12),
            Self::HeartbeatAck => bytes.push(13),
            Self::SessionEnded(reason) => json(&mut bytes, 14, reason)?,
        }
        if bytes.len() > MAX_FRAME_SIZE {
            return Err(invalid("network frame exceeds frame cap"));
        }
        let length = u32::try_from(bytes.len() - HEADER_SIZE)
            .map_err(|_| invalid("network frame exceeds frame cap"))?;
        bytes[4..HEADER_SIZE].copy_from_slice(&length.to_be_bytes());
        Ok(bytes)
    }

    /// # Errors
    /// Returns an error unless the bytes contain one valid, complete frame.
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if framed_len(bytes)? != Some(bytes.len()) {
            return Err(invalid("incorrect network frame length"));
        }
        let tag = bytes[HEADER_SIZE];
        let body = &bytes[HEADER_SIZE + 1..];
        Ok(match (tag, body) {
            (1, _) => Self::LobbyHello(serde_json::from_slice(body)?),
            (2, _) => Self::LobbyWelcome(serde_json::from_slice(body)?),
            (3, _) => Self::LobbyReady(serde_json::from_slice(body)?),
            (4, _) => Self::LobbyStart(serde_json::from_slice(body)?),
            (5, _) => Self::LobbyRejected(serde_json::from_slice(body)?),
            (6, _) if body.len() == 9 + COMMAND_SIZE => {
                let slot = body[8];
                check_slot(slot)?;
                Self::Command(CommandFrame {
                    tick: read_tick(&body[..8])?,
                    slot,
                    command: read_command(&body[9..])?,
                })
            }
            (7, _) => Self::TurnBatch(decode_turn(body)?),
            (8, _) if body.len() == 40 => Self::StateDigest(StateDigestFrame {
                tick: read_tick(&body[..8])?,
                digest: body[8..]
                    .try_into()
                    .map_err(|_| invalid("invalid digest length"))?,
            }),
            (9, _) => {
                let frame: ChatFrame = serde_json::from_slice(body)?;
                frame.validate()?;
                Self::Chat(frame)
            }
            (10, [slot]) => {
                check_slot(*slot)?;
                Self::CoordinatorLeave {
                    next_coordinator_slot: *slot,
                }
            }
            (11, [slot]) => {
                check_slot(*slot)?;
                Self::PeerDropped { slot: *slot }
            }
            (12, []) => Self::Heartbeat,
            (13, []) => Self::HeartbeatAck,
            (14, _) => Self::SessionEnded(serde_json::from_slice(body)?),
            _ => return Err(invalid("invalid message tag or body")),
        })
    }
}

fn json(bytes: &mut Vec<u8>, tag: u8, value: &impl Serialize) -> io::Result<()> {
    // Limit serialized output too, even if a caller constructs an enormous
    // lobby message locally.
    struct Bounded<'a>(&'a mut Vec<u8>);
    impl io::Write for Bounded<'_> {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if bytes.len() > MAX_FRAME_SIZE - self.0.len() {
                return Err(invalid("network frame exceeds frame cap"));
            }
            self.0.extend(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    bytes.push(tag);
    serde_json::to_writer(Bounded(bytes), value)?;
    Ok(())
}

pub(crate) fn framed_len(bytes: &[u8]) -> io::Result<Option<usize>> {
    let Some(header) = bytes.first_chunk::<HEADER_SIZE>() else {
        return Ok(None);
    };
    if header[..4] != MAGIC {
        return Err(invalid("invalid network magic or protocol version"));
    }
    let length = usize::try_from(u32::from_be_bytes([
        header[4], header[5], header[6], header[7],
    ]))
    .map_err(|_| invalid("invalid network frame length"))?;
    if length == 0 || length > MAX_FRAME_SIZE - HEADER_SIZE {
        return Err(invalid("invalid network frame length"));
    }
    Ok(Some(HEADER_SIZE + length))
}

pub(crate) fn slot_bit(slot: u8) -> u8 {
    1_u8.checked_shl(u32::from(slot)).unwrap_or(0)
}

pub(crate) fn check_slot(slot: u8) -> io::Result<()> {
    if usize::from(slot) >= PARTICIPANT_SLOT_COUNT {
        return Err(invalid("invalid participant slot"));
    }
    Ok(())
}

pub(crate) fn active_mask(roster: &[RosterEntry]) -> u8 {
    roster
        .iter()
        .filter(|player| player.active)
        .fold(0, |mask, player| mask | slot_bit(player.slot))
}

pub(crate) fn command_mask(batch: &TurnBatch<PlayerCommand>) -> u8 {
    batch.iter().fold(0, |mask, (slot, _)| mask | (1 << slot))
}

fn read_tick(bytes: &[u8]) -> io::Result<u64> {
    Ok(u64::from_be_bytes(
        bytes
            .try_into()
            .map_err(|_| invalid("invalid tick length"))?,
    ))
}

fn read_command(bytes: &[u8]) -> io::Result<PlayerCommand> {
    Ok(PlayerCommand::from_bytes(
        bytes
            .try_into()
            .map_err(|_| invalid("invalid command length"))?,
    ))
}

fn decode_turn(body: &[u8]) -> io::Result<TurnBatchFrame> {
    let ([tick_bytes @ .., mask], commands) = body
        .split_first_chunk::<9>()
        .ok_or_else(|| invalid("truncated turn header"))?;
    let tick = read_tick(tick_bytes)?;
    let command_bytes = mask.count_ones() as usize * COMMAND_SIZE;
    let (commands, digest) = commands
        .split_at_checked(command_bytes)
        .ok_or_else(|| invalid("truncated turn commands"))?;
    let digest = if digest.is_empty() {
        None
    } else {
        Some(StateDigestFrame {
            tick,
            digest: digest
                .try_into()
                .map_err(|_| invalid("invalid turn digest length"))?,
        })
    };
    let mut batch = TurnBatch::default();
    let slots = batch
        .commands
        .iter_mut()
        .enumerate()
        .filter(|(slot, _)| mask & (1 << slot) != 0);
    for ((_, slot), command) in slots.zip(commands.as_chunks::<COMMAND_SIZE>().0) {
        *slot = Some(PlayerCommand::from_bytes(*command));
    }
    Ok(TurnBatchFrame {
        tick,
        batch,
        digest,
    })
}
