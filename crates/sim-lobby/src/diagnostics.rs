//! Fixed vocabulary for the hosted demo. No URLs, stack text, wall-clock
//! times, connection IDs or lobby codes cross the persistence boundary.
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, time::Instant};

pub(crate) enum Event {
    Count(String),
    Launch(bool, Vec<u64>, Instant),
    Seat(u64, &'static str, Instant),
}

fn stage(s: &str) -> bool {
    matches!(
        s,
        "open" | "intro" | "title" | "menu" | "map" | "load" | "flight"
    )
}

fn coordinate(s: &str) -> bool {
    !s.is_empty() && s.len() <= 7 && !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit())
}

fn frame(s: &str) -> bool {
    let Some((file, position)) = s.split_at_checked(1) else {
        return false;
    };
    matches!(file, "p" | "s" | "w" | "c")
        && position
            .split_once(':')
            .is_some_and(|(line, col)| coordinate(line) && coordinate(col))
}

pub(crate) fn valid(key: &str, hub: bool) -> bool {
    let key = if hub {
        let Some(body) = key.strip_prefix("mp.") else {
            return false;
        };
        body
    } else {
        key
    };
    let mut fields = key.split('.');
    match fields.next() {
        Some("step") if !hub => {
            fields.next().is_some_and(stage)
                && matches!(
                    fields.next(),
                    Some("1" | "3" | "5" | "10" | "30" | "60" | "more")
                )
                && fields.next().is_none()
        }
        Some("exit") if !hub => fields.next().is_some_and(stage) && fields.next().is_none(),
        Some("fault") => {
            matches!(fields.next(), Some("fatal" | "continued" | "unknown"))
                && fields.next().is_some_and(stage)
                && matches!(
                    fields.next(),
                    Some(
                        "wasm"
                            | "graphics"
                            | "network"
                            | "timeout"
                            | "script"
                            | "type"
                            | "range"
                            | "reference"
                            | "storage"
                            | "other"
                    )
                )
                && fields.next().is_some_and(|frames| {
                    frames == "none"
                        || (frames.split(',').count() <= 4 && frames.split(',').all(frame))
                })
                && fields.next().is_none()
        }
        _ => false,
    }
}

// Every diagnostic travels on the lobby socket it describes. A client
// cannot select another seat, invent an exit reason or provide any text.
pub(crate) fn client_step(value: &str) -> Option<&'static str> {
    [
        "loading",
        "admitted",
        "display",
        "module",
        "stream",
        "paint",
        "flight",
        "stalled",
        "failed",
        "script",
        "lost",
        "resumed",
        "hidden",
        "return",
        "complete",
        "session_error",
    ]
    .into_iter()
    .find(|s| *s == value)
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct History(VecDeque<Launch>);

#[derive(Serialize, Deserialize)]
struct Launch {
    day: u64,
    pvp: bool,
    #[serde(skip)]
    start: Option<Instant>,
    seats: Vec<Seat>,
}

#[derive(Serialize, Deserialize)]
struct Seat {
    #[serde(skip)]
    socket: Option<u64>,
    steps: Vec<(String, u64)>,
}

impl History {
    pub(crate) fn launch(&mut self, day: u64, pvp: bool, sockets: Vec<u64>, at: Instant) {
        self.0.push_front(Launch {
            day,
            pvp,
            start: Some(at),
            seats: sockets
                .into_iter()
                .map(|id| Seat {
                    socket: Some(id),
                    steps: vec![("connected".into(), 0)],
                })
                .collect(),
        });
        self.0.truncate(32);
    }

    pub(crate) fn prune(&mut self, day: u64) -> bool {
        let n = self.0.len();
        self.0.retain(|r| r.day.saturating_add(7) > day);
        n != self.0.len()
    }

    pub(crate) fn note(&mut self, id: u64, step: &'static str, at: Instant) -> bool {
        for launch in &mut self.0 {
            let Some(seat) = launch.seats.iter_mut().find(|s| s.socket == Some(id)) else {
                continue;
            };
            if matches!(
                step,
                "leave" | "closed" | "transport" | "shutdown" | "backpressure"
            ) {
                seat.socket = None;
            }
            if seat.steps.iter().any(|(key, _)| key == step) {
                return false;
            }
            let elapsed = launch
                .start
                .map_or(0, |start| at.saturating_duration_since(start).as_millis());
            // Upper bounds in seconds. 0 represents longer than one minute.
            let band = [1, 3, 5, 10, 30, 60]
                .into_iter()
                .find(|s| elapsed <= u128::from(*s) * 1000)
                .unwrap_or(0);
            seat.steps.push((step.to_owned(), band));
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_are_coordinates_only() {
        for ok in [
            "step.load.10",
            "exit.menu",
            "fault.fatal.load.graphics.p15:3602,c3:8,w12:5,s1:1",
            "fault.unknown.map.other.none",
        ] {
            assert!(valid(ok, false));
            assert!(!valid(ok, true));
        }
        assert!(valid("mp.fault.continued.flight.type.p1:2", true));
        for bad in [
            "step.title.12",
            "exit.map.x",
            "fault.fatal.flight.other.p1:2,",
            "fault.fatal.map.type.p0:3",
            "fault.unknown.flight.type.https://user",
            "fault.unknown.open.script.p12:3?sid=5",
            "fault.fatal.flight.other.p1:2,c1:2,s1:2,w1:2,p1:2",
            "fault.fatal.flight.other.p1:23456789",
            "fault.fatal.map.type.é",
            "fault.unknown.map.other.none.extra",
            "mp.fault.fatal.load.network.none",
        ] {
            assert!(!valid(bad, false), "{bad}");
        }
        assert!(client_step("closed").is_none());
    }

    #[test]
    fn sockets_are_transient_and_bound_to_one_slot() {
        let mut h = History::default();
        let start = Instant::now();
        let later = start + std::time::Duration::from_millis(1001);
        h.launch(42, false, vec![883214, 234598], start);
        assert!(h.note(234598, "flight", later));
        assert!(!h.note(234598, "flight", later));
        assert!(h.note(883214, "leave", later));
        assert!(!h.note(883214, "flight", later));
        assert_eq!(h.0[0].seats[1].steps[1], ("flight".into(), 3));
        let data = serde_json::to_string(&h).unwrap();
        assert!(!data.contains("883214") && !data.contains("234598"));
        let mut restored: History = serde_json::from_str(&data).unwrap();
        assert!(!restored.note(234598, "closed", later));
        assert!(restored.prune(49));
        for i in 1..100 {
            h.launch(i, true, vec![i], start);
        }
        assert_eq!(h.0.len(), 32);
    }
}
