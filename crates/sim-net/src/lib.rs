//! Lockstep networking for the shared game session.
//!
//! Drive the relay and peers regularly, independently of rendering. Submit
//! input for the next simulation tick and advance the simulation only on
//! `PeerEvent::Turn`. The relay can outlive its first coordinator, allowing a
//! TCP or WebSocket client to take over on the same connection.

#![forbid(unsafe_code)]

pub mod chat;
pub mod coordinator;
pub mod lobby;
pub mod peer;
pub mod protocol;
pub mod websocket;

use std::io;

use protocol::NetMessage;

/// A bounded, ordered connection. Implementations should enqueue sends and
/// return promptly from both calls. An idle receive returns `Ok(None)`; a
/// closed or failed connection returns an error.
pub trait TurnTransport {
    /// # Errors
    /// Returns an error if the message cannot be queued or the link failed.
    fn send(&mut self, message: &NetMessage) -> io::Result<()>;

    /// # Errors
    /// Returns an error on a malformed frame or closed connection.
    fn try_recv(&mut self) -> io::Result<Option<NetMessage>>;

    /// Releases the connection when the local session ends.
    fn disconnect(&mut self) {}
}

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}
