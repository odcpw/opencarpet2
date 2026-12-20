//! On-demand MC2 bridge processes. Only successful admission or routed game traffic
//! renews a campaign's idle timer. Inspecting lobby health never keeps a game alive.
use serde::Deserialize;
use std::{
    fmt::Write as _,
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct Mc2PoolConfig {
    pub max: usize,
    pub base_port: u16,
    pub idle_timeout: Duration,
    pub profile_root: PathBuf,
    pub spawn_bin: Option<PathBuf>,
    pub spawn_args: Vec<String>,
}

impl Default for Mc2PoolConfig {
    fn default() -> Self {
        Self {
            max: 0,
            base_port: 18100,
            idle_timeout: Duration::from_mins(30),
            profile_root: "private/mc2-profiles".into(),
            spawn_bin: None,
            spawn_args: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum SessionRequest {
    Demo {
        nonce: String,
    },
    Solo {
        player: Option<String>,
    },
    Coop {
        room: String,
        player: Option<String>,
    },
}

#[derive(PartialEq, Eq)]
enum SessionKey {
    Demo(String),
    Solo(String),
    Coop(String),
}

impl SessionRequest {
    pub(crate) fn validate(&self) -> Result<(), PoolError> {
        self.key().map(drop)
    }

    fn key(&self) -> Result<SessionKey, PoolError> {
        match self {
            Self::Demo { nonce } => {
                if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                    return Err(PoolError::Invalid("Invalid demo session."));
                }
                Ok(SessionKey::Demo(nonce.clone()))
            }
            Self::Solo { player } => {
                let name = player.as_deref().unwrap_or_default().trim();
                let mut slug = String::new();
                for c in name.chars() {
                    if c.is_alphanumeric() || matches!(c, '-' | '_') {
                        slug.push(c.to_ascii_lowercase());
                    } else {
                        for byte in c.encode_utf8(&mut [0; 4]).bytes() {
                            write!(slug, "~{byte:02x}").expect("write to string");
                        }
                    }
                }
                if slug.len() > 240 {
                    return Err(PoolError::Invalid("Player name is too long."));
                }
                if slug.is_empty() {
                    slug.push_str("player");
                }
                Ok(SessionKey::Solo(slug))
            }
            Self::Coop { room, .. } => {
                let code = room.trim().to_ascii_uppercase();
                if code.len() != 4 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return Err(PoolError::Invalid(
                        "Enter a four-character co-op room code.",
                    ));
                }
                Ok(SessionKey::Coop(format!("coop-{code}")))
            }
        }
    }
}

#[derive(Debug)]
pub(crate) enum PoolError {
    Invalid(&'static str),
    Full,
    Startup,
}

impl PoolError {
    pub(crate) fn response(&self) -> (&'static str, &'static str) {
        match self {
            Self::Invalid(reason) => ("400 Bad Request", reason),
            Self::Full => (
                "503 Service Unavailable",
                "All MC2 campaign servers are currently in use. Try again shortly or play 3D PvP Arena!",
            ),
            Self::Startup => (
                "502 Bad Gateway",
                "The MC2 campaign server could not start. Please try again.",
            ),
        }
    }
}

struct Session {
    id: String,
    owner_key: SessionKey,
    port: u16,
    child: Child,
    last_active: Instant,
    startup_limit: Duration,
    in_flight: usize,
    // Room membership and game streams are independent connections.
    // Only shorten the idle window once the last room member leaves.
    vacant_timeout: Option<Duration>,
    ready: bool,
    profile_dir: PathBuf,
}

impl Session {
    fn is_idle(&self, timeout: Duration) -> bool {
        // Live streams hold a lease. Reclaim disconnected previews quickly
        // without shortening the reconnect window for normal campaigns.
        let timeout = if matches!(self.owner_key, SessionKey::Demo(_)) {
            timeout.min(Duration::from_secs(90))
        } else {
            timeout
        };
        let timeout = self
            .vacant_timeout
            .map_or(timeout, |limit| timeout.min(limit));
        self.ready && self.in_flight == 0 && self.last_active.elapsed() >= timeout
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // A launcher such as uv may have started the actual bridge as a descendant.
        #[cfg(unix)]
        let _ = Command::new("kill")
            .args(["-KILL", "--", &format!("-{}", self.child.id())])
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        if let Err(error) = self.child.wait() {
            eprintln!("MC2 bridge on port {}: wait failed: {error}", self.port);
        }
    }
}

pub(crate) struct Mc2Pool {
    config: Mc2PoolConfig,
    last_port: u16,
    sessions: Mutex<Vec<Session>>,
}

pub(crate) struct BridgeConnection<'a> {
    pub stream: TcpStream,
    pub addr: SocketAddr,
    pool: &'a Mc2Pool,
    id: &'a str,
}

impl Drop for BridgeConnection<'_> {
    fn drop(&mut self) {
        let mut sessions = self.pool.sessions.lock().expect("MC2 pool lock");
        if let Some(index) = sessions.iter().position(|s| s.id == self.id) {
            let session = &mut sessions[index];
            session.in_flight -= 1;
            session.last_active = Instant::now();
            if session.in_flight == 0 && session.vacant_timeout == Some(Duration::ZERO) {
                let finished = sessions.swap_remove(index);
                drop(sessions);
                drop(finished);
            }
        }
    }
}

impl Mc2Pool {
    pub(crate) fn new(config: &Mc2PoolConfig) -> io::Result<Option<Self>> {
        if config.max == 0 {
            return Ok(None);
        }
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        if config
            .spawn_bin
            .as_ref()
            .is_none_or(|p| p.as_os_str().is_empty())
        {
            return Err(invalid("--mc2-pool-max requires --mc2-spawn-bin"));
        }
        if config.base_port == 0 || config.idle_timeout.is_zero() {
            return Err(invalid("MC2 base port and idle timeout must be positive"));
        }
        let last_port = config
            .max
            .checked_mul(4)
            .and_then(|n| u16::try_from(n - 1).ok())
            .and_then(|offset| config.base_port.checked_add(offset))
            .ok_or_else(|| invalid("MC2 pool port range exceeds 65535"))?;
        Ok(Some(Self {
            config: config.clone(),
            last_port,
            sessions: Mutex::default(),
        }))
    }

    pub(crate) fn active(&self) -> usize {
        self.sessions.lock().expect("MC2 pool lock").len()
    }

    // Allow a running game to recover from loss of the room socket. Live
    // streams and subsequent requests still renew the lease. An explicit
    // return to the hub can release the bridge as soon as the streams close.
    pub(crate) fn room_empty(&self, code: &str, allow_reconnect: bool) {
        let key = SessionKey::Coop(format!("coop-{code}"));
        let mut sessions = self.sessions.lock().expect("MC2 pool lock");
        let Some(index) = sessions.iter().position(|s| s.owner_key == key) else {
            return;
        };
        let session = &mut sessions[index];
        if allow_reconnect {
            session.last_active = Instant::now();
            session.vacant_timeout = Some(Duration::from_secs(30));
        } else if session.in_flight == 0 {
            let session = sessions.swap_remove(index);
            drop(sessions);
            drop(session);
        } else {
            session.vacant_timeout = Some(Duration::ZERO);
        }
    }

    fn remove_inactive(&self, sessions: &mut Vec<Session>) {
        sessions.retain_mut(|s| {
            matches!(s.child.try_wait(), Ok(None)) && !s.is_idle(self.config.idle_timeout)
        });
    }

    pub(crate) fn reap(&self) {
        self.remove_inactive(&mut self.sessions.lock().expect("MC2 pool lock"));
    }

    pub(crate) fn clear(&self) {
        self.sessions.lock().expect("MC2 pool lock").clear();
    }

    fn spawn(
        &self,
        owner_key: SessionKey,
        sessions: &[Session],
        preview: Option<(u8, u8)>,
    ) -> io::Result<Session> {
        let port = (self.config.base_port..=self.last_port)
            .find(|port| {
                !sessions.iter().any(|s| s.port == *port)
                    && TcpListener::bind((Ipv4Addr::LOCALHOST, *port)).is_ok()
            })
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::AddrInUse, "no available MC2 pool port")
            })?;
        let profile = match &owner_key {
            SessionKey::Solo(slug) => self.config.profile_root.join(slug),
            SessionKey::Demo(key) => self.config.profile_root.join(".demo").join(key),
            SessionKey::Coop(key) => self.config.profile_root.join(".rooms").join(key),
        };
        fs::create_dir_all(&profile)?;
        let profile_dir = profile.canonicalize()?;
        let mut token = [0; 16];
        getrandom::fill(&mut token).map_err(|error| io::Error::other(error.to_string()))?;
        let id = format!("{:032x}", u128::from_ne_bytes(token));
        let bin = self.config.spawn_bin.as_ref().expect("validated binary");
        let mut command = Command::new(bin);
        command.stdin(Stdio::null());
        for arg in &self.config.spawn_args {
            command.arg(
                arg.replace("{port}", &port.to_string())
                    .replace("{profile}", &profile_dir.to_string_lossy()),
            );
        }
        if bin.ends_with("original_bridge.py")
            || self
                .config
                .spawn_args
                .iter()
                .any(|arg| Path::new(arg).ends_with("original_bridge.py"))
        {
            command.env_remove("MC2_ROOM_PREVIEW");
            if let Some((map, seats)) = preview {
                command.env("MC2_ROOM_PREVIEW", format!("{map}/{seats}"));
            }
            // Keep the write end in Child. Even if the lobby crashes and
            // Session::drop cannot run, EOF tells the bridge to shut down.
            command.env("MC2_SERVER_PIPE", "1").stdin(Stdio::piped());
            let has_flag = |name: &str| {
                self.config
                    .spawn_args
                    .iter()
                    .any(|arg| arg.split_once('=').map_or(arg.as_str(), |(flag, _)| flag) == name)
            };
            // The bridge stores named slots beside --save, independently of --profile.
            if !has_flag("--save") {
                command.arg("--save").arg(profile_dir.join("save.json"));
            }
            // With --game, the bridge derives both paths from the XDG data directory.
            if has_flag("--game") {
                command.env("XDG_DATA_HOME", &profile_dir);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let child = command.spawn()?;
        Ok(Session {
            id,
            owner_key,
            port,
            child,
            last_active: Instant::now(),
            startup_limit: Duration::from_secs(25),
            in_flight: 0,
            vacant_timeout: None,
            ready: false,
            profile_dir,
        })
    }

    pub(crate) fn acquire(
        &self,
        request: &SessionRequest,
        stopping: &AtomicBool,
        preview: Option<(u8, u8)>,
    ) -> Result<(String, bool, usize), PoolError> {
        let key = request.key()?;
        let (id, port, reused) = {
            let mut sessions = self.sessions.lock().expect("MC2 pool lock");
            if stopping.load(Ordering::Relaxed) {
                return Err(PoolError::Startup);
            }
            self.remove_inactive(&mut sessions);
            if let Some(s) = sessions.iter_mut().find(|s| s.owner_key == key) {
                s.vacant_timeout = None;
                if s.ready {
                    s.last_active = Instant::now();
                    return Ok((s.id.clone(), true, sessions.len()));
                }
                (s.id.clone(), s.port, true)
            } else {
                if sessions.len() >= self.config.max {
                    return Err(PoolError::Full);
                }
                let session = self.spawn(key, &sessions, preview).map_err(|err| {
                    eprintln!("Cannot spawn MC2 bridge: {err}");
                    PoolError::Startup
                })?;
                let result = (session.id.clone(), session.port, false);
                sessions.push(session);
                result
            }
        };
        // Only the creating request probes. Concurrent room/solo joins wait for
        // that same generation, without blocking traffic to other bridges.
        loop {
            let progress = if reused { None } else { probe(port).ok() };
            {
                let mut sessions = self.sessions.lock().expect("MC2 pool lock");
                let index = sessions
                    .iter()
                    .position(|s| s.id == id)
                    .ok_or(PoolError::Startup)?;
                let session = &mut sessions[index];
                if !matches!(session.child.try_wait(), Ok(None)) {
                    eprintln!("MC2 bridge exited during startup on port {port}");
                    sessions.swap_remove(index);
                    return Err(PoolError::Startup);
                }
                if progress == Some(Startup::Failed) {
                    sessions.swap_remove(index);
                    return Err(PoolError::Startup);
                }
                if progress == Some(Startup::Ready) || session.ready {
                    session.ready = true;
                    session.last_active = Instant::now();
                    return Ok((id, reused, sessions.len()));
                }
                if progress == Some(Startup::Loading) {
                    // The listener is up. Native admission still has to check
                    // 30 missions and up to 30 PvP resets on the host's disk.
                    // Share one bounded deadline across all players in this room.
                    session.startup_limit = Duration::from_secs(120);
                }
                if session.last_active.elapsed() >= session.startup_limit {
                    if !reused {
                        eprintln!(
                            "MC2 bridge startup timed out for {}",
                            session.profile_dir.display()
                        );
                        sessions.swap_remove(index);
                    }
                    return Err(PoolError::Startup);
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub(crate) fn connect<'a>(&'a self, id: &'a str) -> io::Result<Option<BridgeConnection<'a>>> {
        let mut sessions = self.sessions.lock().expect("MC2 pool lock");
        let Some(s) = sessions.iter_mut().find(|s| s.ready && s.id == id) else {
            return Ok(None);
        };
        if s.child.try_wait()?.is_some() || s.is_idle(self.config.idle_timeout) {
            return Ok(None);
        }
        // Establish the connection before the port can be reaped and reassigned.
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, s.port));
        let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(500))?;
        s.last_active = Instant::now();
        s.in_flight += 1;
        Ok(Some(BridgeConnection {
            stream,
            addr,
            pool: self,
            id,
        }))
    }
}

#[derive(Debug, PartialEq)]
enum Startup {
    Loading,
    Ready,
    Failed,
}

fn startup_status(body: &[u8]) -> io::Result<Startup> {
    let status: serde_json::Value = serde_json::from_slice(body)?;
    Ok(if !status["error"].is_null() {
        Startup::Failed
    } else if status["ready"].as_bool() == Some(false) {
        Startup::Loading
    } else {
        Startup::Ready
    })
}

fn probe(port: u16) -> io::Result<Startup> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let timeout = Some(Duration::from_millis(400));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(400))?;
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    write!(
        stream,
        "GET /original-api/status HTTP/1.0\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )?;
    let mut response = Vec::new();
    stream.take(256 * 1024).read_to_end(&mut response)?;
    let Some(end) = response.windows(4).position(|s| s == b"\r\n\r\n") else {
        return Err(io::Error::other("incomplete bridge status"));
    };
    let head = String::from_utf8_lossy(&response[..end]);
    if head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        != Some("200")
    {
        return Err(io::Error::other("bridge status unavailable"));
    }
    // The retail bridge starts its HTTP listener while its native owner is still loading.
    startup_status(&response[end + 4..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_live_loading_bridge_gets_the_extended_startup_window() {
        assert_eq!(
            startup_status(br#"{"ready":false,"error":null}"#).unwrap(),
            Startup::Loading
        );
        assert_eq!(
            startup_status(br#"{"ready":true}"#).unwrap(),
            Startup::Ready
        );
        assert_eq!(
            startup_status(br#"{"ready":false,"error":"invalid game"}"#).unwrap(),
            Startup::Failed
        );
        assert!(startup_status(b"truncated").is_err());
    }

    #[test]
    fn demo_tabs_do_not_share_a_named_campaign_or_a_room() {
        let id = "0123456789abcdef".repeat(2);
        let demo = |nonce: &str| {
            SessionRequest::Demo {
                nonce: nonce.into(),
            }
            .key()
        };
        let key = demo(&id).unwrap();
        assert!(key == demo(&id).unwrap());
        assert!(key != demo(&"a".repeat(32)).unwrap());
        assert!(key != SessionRequest::Solo { player: Some(id) }.key().unwrap());
        for invalid in ["", "room", &"../.".repeat(8), &"g".repeat(32)] {
            assert!(demo(invalid).is_err());
        }
    }

    #[test]
    fn persistent_keys_are_safe_distinct_and_stable() {
        fn solo(name: &str) -> String {
            let Ok(SessionKey::Solo(slug)) = (SessionRequest::Solo {
                player: Some(name.into()),
            })
            .key() else {
                panic!("valid solo key");
            };
            slug
        }
        assert_eq!(solo("  Alice "), solo("alice"));
        assert_eq!(solo("  "), "player");
        assert_eq!(solo("李"), "李");
        assert!(!solo("../Bob").contains(['/', '.']));
        assert_ne!(solo("Ann Marie"), solo("Ann-Marie"));
        assert_ne!(solo("A/B"), solo("A~2fB"));
        assert!(
            matches!(SessionRequest::Coop { room: "r2kx".into(), player: None }.key(), Ok(SessionKey::Coop(key)) if key == "coop-R2KX")
        );
        assert!(
            SessionRequest::Coop {
                room: "../x".into(),
                player: None,
            }
            .key()
            .is_err()
        );
    }

    #[test]
    fn enabled_pool_validates_port_range_before_spawning() {
        let mut config = Mc2PoolConfig {
            base_port: 65532,
            max: 1,
            ..Mc2PoolConfig::default()
        };
        assert!(Mc2Pool::new(&config).is_err());
        config.spawn_bin = Some("python3".into());
        assert_eq!(Mc2Pool::new(&config).unwrap().unwrap().last_port, 65535);
        config.max = usize::MAX;
        assert!(Mc2Pool::new(&config).is_err());
        config.max = 0;
        assert!(Mc2Pool::new(&config).unwrap().is_none());
    }
}
