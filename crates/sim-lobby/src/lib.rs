//! Single-port lobby and WebSocket relay. Game simulation remains in the peers.
#![forbid(unsafe_code)]

mod diagnostics;
mod feedback;
mod http;
mod leaderboard;
mod mc2_pool;
mod presence;
mod rooms;
mod usage;
mod ws_relay;
use mc2_pool::Mc2Pool;
pub use mc2_pool::Mc2PoolConfig;
use rooms::Rooms;
use std::{
    io,
    net::{SocketAddr, TcpListener, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

#[derive(Clone, Debug)]
pub struct LobbyConfig {
    pub title: String,
    pub web_dir: Option<PathBuf>,
    pub public_url: Option<String>,
    pub play_url: Option<String>,
    pub idle_ttl: Duration,
    pub feedback_dir: PathBuf,
    pub stats_dir: PathBuf,
    pub github_repo: Option<String>,
    pub mc2_upstream: Option<String>,
    pub mc2_pool: Mc2PoolConfig,
    /// The host installed the campaign without the separate retail arena banks.
    pub campaign_only: bool,
    /// Restrict the public multiplayer demo to its dedicated map set and room sessions.
    pub mc2_demo: bool,
    /// Serve just the self-contained Five Gates client and unlisted rooms.
    pub gates_only: bool,
    pub invite_code: Option<String>,
}
impl Default for LobbyConfig {
    fn default() -> Self {
        Self {
            title: "OpenCarpet2 Playtest Hub".into(),
            web_dir: None,
            public_url: None,
            play_url: None,
            idle_ttl: Duration::from_secs(3600),
            feedback_dir: "private/playtest-feedback".into(),
            stats_dir: "private/playtest-stats".into(),
            github_repo: None,
            mc2_upstream: None,
            mc2_pool: Mc2PoolConfig::default(),
            campaign_only: false,
            mc2_demo: false,
            gates_only: false,
            invite_code: None,
        }
    }
}
pub(crate) struct Shared {
    rooms: Mutex<Rooms>,
    presence: Mutex<presence::Presence>,
    stats: Mutex<leaderboard::Store>,
    usage: Option<usage::Usage>,
    config: LobbyConfig,
    mc2_pool: Option<Mc2Pool>,
    stop: AtomicBool,
    next_id: AtomicU64,
    feedback_lock: Mutex<()>,
}
impl Shared {
    fn mc2_available(&self) -> bool {
        self.mc2_pool.is_some() || self.config.mc2_upstream.is_some()
    }

    // When locks are nested, room state precedes stats, then presence.
    fn record_stats(
        &self,
        names: &[&str],
        change: leaderboard::Change,
        activity: Option<&str>,
        room: Option<&str>,
    ) -> io::Result<()> {
        let mut stats = self.stats.lock().expect("stats lock");
        stats.record(names, change)?;
        self.presence
            .lock()
            .expect("presence lock")
            .sync(Some(&stats), names, activity, room);
        Ok(())
    }

    fn observe(
        &self,
        names: &[&str],
        change: leaderboard::Change,
        activity: Option<&str>,
        room: Option<&str>,
    ) {
        if self.config.gates_only {
            return;
        }
        if let Err(error) = self.record_stats(names, change, activity, room) {
            eprintln!("sim-lobby: could not save player stats: {error}");
            if let Some(activity) = activity {
                self.presence
                    .lock()
                    .expect("presence lock")
                    .set_activity(names, activity, room);
            }
        }
    }
}
pub struct LobbyServer {
    addr: SocketAddr,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    reaper: Option<JoinHandle<()>>,
}
impl LobbyServer {
    /// Bind the listener and start its accept loop.
    ///
    /// # Errors
    /// Returns an error if the listener, MC2 pool, or stats store cannot be initialized.
    ///
    /// # Panics
    /// Panics if the room mutex has been poisoned.
    pub fn bind(addr: impl ToSocketAddrs, mut config: LobbyConfig) -> io::Result<Self> {
        if config.mc2_demo {
            if config.mc2_pool.max == 0
                || config.mc2_upstream.is_some()
                || config.campaign_only
                || config.gates_only
                || config.web_dir.is_some()
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "The MC2 demo requires a dedicated bridge pool without an upstream or arena site",
                ));
            }
            // Require each bridge to verify its content before serving any player.
            config.mc2_pool.spawn_args.push("--mc2-demo".into());
        }
        if config.gates_only
            && (config.mc2_upstream.is_some()
                || config.mc2_pool.max > 0
                || config.web_dir.as_ref().is_none_or(|dir| {
                    ["gates.html", "arena.html", "sim_arena_wasm.wasm"]
                        .iter()
                        .any(|file| !dir.join(file).is_file())
                }))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Five Gates needs the standalone web build without a campaign backend",
            ));
        }
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let shared = Arc::new(Shared {
            rooms: Mutex::new(Rooms::new(config.idle_ttl)),
            presence: Mutex::new(presence::Presence::default()),
            stats: Mutex::new(leaderboard::Store::open(&config.stats_dir)?),
            usage: if config.mc2_demo {
                usage::Usage::open(&config.stats_dir).unwrap_or_else(|err| {
                    eprintln!("sim-lobby: demo counts disabled: {err}");
                    None
                })
            } else {
                None
            },
            mc2_pool: Mc2Pool::new(&config.mc2_pool)?,
            config,
            stop: AtomicBool::new(false),
            next_id: AtomicU64::new(1),
            feedback_lock: Mutex::new(()),
        });
        let reaper = shared.mc2_pool.as_ref().map(|_| {
            let state = Arc::clone(&shared);
            thread::spawn(move || {
                let interval = state
                    .config
                    .mc2_pool
                    .idle_timeout
                    .min(Duration::from_secs(15));
                while !state.stop.load(Ordering::Relaxed) {
                    thread::park_timeout(interval);
                    state.mc2_pool.as_ref().expect("pool enabled").reap();
                }
            })
        });
        let state = Arc::clone(&shared);
        let thread = thread::spawn(move || {
            let mut workers: Vec<JoinHandle<()>> = Vec::new();
            while !state.stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((_, _)) if state.config.gates_only && workers.len() >= 128 => {}
                    Ok((stream, _)) => {
                        let state = Arc::clone(&state);
                        workers.push(thread::spawn(move || {
                            let _ = http::serve(stream, &state);
                        }));
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        state.rooms.lock().expect("rooms lock").cleanup();
                        thread::sleep(Duration::from_millis(25));
                    }
                    Err(_) => break,
                }
                let mut i = 0;
                while i < workers.len() {
                    if workers[i].is_finished() {
                        let _ = workers.swap_remove(i).join();
                    } else {
                        i += 1;
                    }
                }
            }
            for worker in workers {
                let _ = worker.join();
            }
        });
        Ok(Self {
            addr,
            shared,
            thread: Some(thread),
            reaper,
        })
    }
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
    pub fn shutdown(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(reaper) = self.reaper.take() {
            reaper.thread().unpark();
            let _ = reaper.join();
        }
        // Closing bridges also wakes workers waiting for startup or a long game response.
        if let Some(pool) = &self.shared.mc2_pool {
            pool.clear();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Drop for LobbyServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
