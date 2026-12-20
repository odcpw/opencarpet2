//! Optional daily counters for the hosted demo. No request metadata, identifiers
//! or event log. Only the game server can count a match or its human seats.
use std::{
    collections::BTreeMap,
    fs, io,
    path::Path,
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Days = BTreeMap<u64, BTreeMap<String, u64>>;

pub(crate) struct Usage {
    origin: String,
    queue: SyncSender<String>,
}

fn allowed(key: &str, from_hub: bool) -> bool {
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
        self.queue.try_send(key.to_owned()).is_ok()
    }

    pub(crate) fn launch(&self, pvp: bool, humans: usize) {
        if (1..=4).contains(&humans) {
            let mode = if pvp { "pvp" } else { "coop" };
            let _ = self.queue.try_send(format!("{mode}.{humans}"));
        }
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
    let value = counts.entry(key).or_default();
    *value = value.saturating_add(1);
}

// Bound both memory and writes under load. A slow disk never blocks a game worker.
fn write_batches(rx: &mpsc::Receiver<String>, path: &Path, mut days: Days) {
    let temp = path.with_extension("tmp");
    while let Ok(key) = rx.recv() {
        let today = day();
        increment(&mut days, today, key);
        thread::sleep(Duration::from_millis(500));
        for key in rx.try_iter().take(512) {
            increment(&mut days, day(), key);
        }
        days.retain(|d, _| d.saturating_add(90) > today);
        if let Err(err) = fs::write(&temp, serde_json::to_vec(&days).expect("counter map"))
            .and_then(|()| fs::rename(&temp, path))
        {
            eprintln!("sim-lobby: cannot persist aggregate counts: {err}");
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
        usage.launch(false, 1);
        usage.launch(true, 4);
        usage.launch(true, 5);
        assert_eq!(
            rx.try_iter().collect::<Vec<_>>(),
            ["mp.flight", "first.3", "coop.1", "pvp.4"]
        );
    }
}
