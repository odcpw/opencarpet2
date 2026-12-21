//! Optional daily totals and short, anonymous room histories for the hosted demo.
use crate::diagnostics::{self, Event, History};
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Days = BTreeMap<u64, BTreeMap<String, u64>>;

pub(crate) struct Usage {
    origin: String,
    queue: SyncSender<Event>,
}

fn allowed(key: &str, from_hub: bool) -> bool {
    if diagnostics::valid(key, from_hub) {
        return true;
    }
    if from_hub {
        return matches!(
            key,
            "mp.flight" | "mp.load_error" | "mp.crash" | "mp.complete"
        );
    }
    match key.split_once('.') {
        Some(("visit" | "direct", source)) => matches!(
            source,
            "reddit" | "hn" | "github" | "search" | "social" | "none" | "other"
        ),
        Some(("first" | "start" | "clear", number)) => {
            matches!(number, "1" | "2" | "3" | "4" | "5")
        }
        Some(("download", platform)) => {
            matches!(platform, "windows" | "mac_arm" | "mac_intel" | "linux")
        }
        _ => matches!(key, "play" | "multi" | "open" | "load_error" | "crash"),
    }
}

impl Usage {
    pub(crate) fn open(dir: &Path) -> io::Result<Option<Self>> {
        let origin = match fs::read_to_string(dir.join("usage-origin")) {
            Ok(value) => value.trim().to_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        if !origin.strip_prefix("https://").is_some_and(|s| {
            !s.is_empty()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        }) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid Pages origin",
            ));
        }
        let path = dir.join("usage.json");
        let days: Days = match fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Days::new(),
            Err(e) => return Err(e),
        };
        let (queue, rx) = mpsc::sync_channel(512);
        thread::Builder::new()
            .name("demo-counts".into())
            .spawn(move || write_batches(&rx, &path, days))?;
        Ok(Some(Self { origin, queue }))
    }

    pub(crate) fn receive(&self, origin: &str, hub: Option<&str>, key: &str) -> bool {
        let from_hub = Some(origin) == hub;
        if !(from_hub || origin == self.origin) || !allowed(key, from_hub) {
            return false;
        }
        self.queue.try_send(Event::Count(key.to_owned())).is_ok()
    }

    pub(crate) fn launch(&self, pvp: bool, sockets: Vec<u64>) {
        if (1..=4).contains(&sockets.len()) {
            let _ = self
                .queue
                .try_send(Event::Launch(pvp, sockets, Instant::now()));
        }
    }

    pub(crate) fn seat(&self, socket: u64, step: &'static str) {
        let _ = self
            .queue
            .try_send(Event::Seat(socket, step, Instant::now()));
    }
}

fn day() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400
}

fn increment(days: &mut Days, date: u64, key: String) {
    let counts = days.entry(date).or_default();
    // Coordinates have many valid combinations. Bound distinct signatures,
    // while preserving category totals if more arrive on a busy day.
    let key = if (key.starts_with("fault.") || key.starts_with("mp.fault."))
        && !counts.contains_key(&key)
        && counts
            .keys()
            .filter(|k| k.starts_with("fault.") || k.starts_with("mp.fault."))
            .count()
            >= 48
    {
        let (prefix, rest) = key
            .strip_prefix("mp.")
            .map_or(("", key.as_str()), |s| ("mp.", s));
        format!(
            "{}overflow.{}",
            prefix,
            rest.split('.').nth(1).unwrap_or("unknown")
        )
    } else {
        key
    };
    let value = counts.entry(key).or_default();
    *value = value.saturating_add(1);
}

fn persist(path: &Path, data: &impl serde::Serialize) {
    let temp = path.with_extension("tmp");
    if let Err(err) = fs::write(&temp, serde_json::to_vec(data).expect("demo counters"))
        .and_then(|()| fs::rename(&temp, path))
    {
        eprintln!("sim-lobby: cannot persist demo counts: {err}");
    }
}

// Bound both memory and writes under load. A slow disk never blocks a game worker.
fn write_batches(rx: &mpsc::Receiver<Event>, path: &Path, mut days: Days) {
    let rooms = path.with_file_name("usage-rooms.json");
    let mut history: History = fs::read(&rooms)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    while let Ok(first) = rx.recv() {
        let mut changed = history.prune(day());
        let mut totals = false;
        let mut apply = |event| match event {
            Event::Count(key) => {
                increment(&mut days, day(), key);
                totals = true;
            }
            Event::Launch(pvp, sockets, at) => {
                let mode = if pvp { "pvp" } else { "coop" };
                increment(&mut days, day(), format!("{mode}.{}", sockets.len()));
                history.launch(day(), pvp, sockets, at);
                changed = true;
                totals = true;
            }
            Event::Seat(socket, step, at) => changed |= history.note(socket, step, at),
        };
        apply(first);
        thread::sleep(Duration::from_millis(500));
        for event in rx.try_iter().take(512) {
            apply(event);
        }
        if totals {
            let today = day();
            days.retain(|d, _| d.saturating_add(90) > today);
            persist(path, &days);
        }
        if changed {
            persist(&rooms, &history);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_bounded_buckets_from_the_right_source() {
        let (queue, rx) = mpsc::sync_channel(8);
        let usage = Usage {
            origin: "https://pages.test".into(),
            queue,
        };
        let hub = Some("https://hub.test");
        for invalid in [
            "first.0",
            "start.01",
            "clear.6",
            "visit.foo",
            "open\n",
            "coop.2",
            "mp.flight",
            "play.personal",
            "download.mac",
        ] {
            assert!(!usage.receive("https://pages.test", hub, invalid));
        }
        assert!(!usage.receive("https://other.test", hub, "play"));
        assert!(!usage.receive("https://hub.test", hub, "pvp.2"));
        assert!(usage.receive("https://hub.test", hub, "mp.flight"));
        assert!(usage.receive("https://pages.test", hub, "first.3"));
        usage.launch(false, vec![1]);
        usage.launch(true, vec![2, 3, 4, 5]);
        usage.launch(true, vec![0; 5]);
        assert!(matches!(rx.try_recv(),Ok(Event::Count(s)) if s=="mp.flight"));
        assert!(matches!(rx.try_recv(),Ok(Event::Count(s)) if s=="first.3"));
        assert!(matches!(rx.try_recv(),Ok(Event::Launch(false,s,_)) if s.len()==1));
        assert!(matches!(rx.try_recv(),Ok(Event::Launch(true,s,_)) if s.len()==4));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn trace_cardinality_is_bounded() {
        let mut days = Days::new();
        for x in 1..=200 {
            increment(&mut days, 1, format!("fault.fatal.load.script.p1:{x}"));
        }
        assert_eq!(days[&1].len(), 49);
        assert_eq!(days[&1]["overflow.fatal"], 152);
    }
}
