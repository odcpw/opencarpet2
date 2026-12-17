//! LAN lockstep exercise using the shared flight simulation and sim-net relay.
use sim_core::{FlightProfile, FlightState, PlayerCommand, state_hash, step_turn};
use sim_net::{
    chat::ChatScope,
    lobby::{HeartbeatConfig, LobbyServer},
    peer::{DIGEST_INTERVAL_TICKS, Peer, PeerEvent},
    protocol::{GameMode, LobbyConfig, LobbyHello, StateDigestFrame},
    websocket::{SocketTransport, WebSocket},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    net::{TcpListener, TcpStream},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(30);
// Identifies this runner's fixed simulation fixture, not a retail asset hash.
const DEFINITION: [u8; 32] = [0x53; 32];
const PACKAGES: [u8; 32] = [0x4e; 32];
fn error(s: impl Into<String>) -> io::Error {
    io::Error::other(s.into())
}
fn heartbeat() -> io::Result<HeartbeatConfig> {
    HeartbeatConfig::new(Duration::from_secs(2), Duration::from_secs(15))
}
fn hello(name: String, host: bool) -> LobbyHello {
    LobbyHello {
        definition_hash: DEFINITION,
        package_graph_hash: PACKAGES,
        name,
        color: 0,
        requested_slot: host.then_some(0),
    }
}
fn options(args: &[String], allowed: &[&str]) -> io::Result<BTreeMap<String, String>> {
    let mut result = BTreeMap::new();
    for pair in args.chunks(2) {
        if pair.len() != 2
            || !allowed.contains(&pair[0].as_str())
            || result.insert(pair[0].clone(), pair[1].clone()).is_some()
        {
            return Err(error("invalid or duplicate option"));
        }
    }
    Ok(result)
}
fn required<'a>(opts: &'a BTreeMap<String, String>, key: &str) -> io::Result<&'a str> {
    opts.get(key)
        .map(String::as_str)
        .ok_or_else(|| error(format!("missing {key}")))
}
fn number<T: std::str::FromStr>(opts: &BTreeMap<String, String>, key: &str) -> io::Result<T> {
    required(opts, key)?
        .parse()
        .map_err(|_| error(format!("invalid {key}")))
}
fn client(stream: TcpStream, addr: &str, transport: &str) -> io::Result<SocketTransport> {
    match transport {
        "tcp" => SocketTransport::tcp(stream),
        "ws" => {
            let mut random = std::fs::File::open("/dev/urandom")?;
            Ok(SocketTransport::from_websocket(WebSocket::connect(
                stream,
                addr,
                "/lockstep",
                TIMEOUT,
                move |b| random.read_exact(b),
            )?))
        }
        _ => Err(error("transport must be tcp or ws")),
    }
}
struct Runner {
    peer: Peer<SocketTransport>,
    relay: Option<LobbyServer>,
    listener: Option<TcpListener>,
    players: usize,
    ticks: u64,
    transport: String,
    start: Instant,
}
impl Runner {
    fn run(mut self) -> io::Result<()> {
        let mut ready = false;
        let mut started = false;
        let mut submitted = false;
        let mut final_tick = 0;
        let mut desyncs = 0u64;
        let mut states: [FlightState; 8] = std::array::from_fn(|_| FlightState::default());
        let mut completed = BTreeSet::new();
        let mut confirmations = BTreeSet::new();
        let mut ack = false;
        let mut sent_done = false;
        let mut sent_confirm = false;
        let mut finish = None;
        let mut last_progress = Instant::now();
        loop {
            let now = Instant::now();
            if now.duration_since(last_progress) > TIMEOUT {
                return Err(error("network session timed out"));
            }
            if let Some(listener) = &self.listener {
                loop {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let socket = SocketTransport::accept(stream, Duration::from_secs(3))?;
                            self.relay.as_mut().unwrap().attach(socket, now)?;
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e),
                    }
                }
            }
            if let Some(relay) = &mut self.relay {
                relay.poll(now, |_, _| true);
                if !started && relay.roster().len() == self.players && relay.can_start() {
                    relay.start(1)?;
                    started = true;
                    last_progress = now;
                }
                if let Some(reason) = relay.end_reason() {
                    return Err(error(format!("relay ended: {reason:?}")));
                }
            }
            for event in self.peer.poll(now)? {
                match event {
                    PeerEvent::Welcome(_) if !ready => {
                        self.peer.ready()?;
                        ready = true;
                        last_progress = now;
                    }
                    PeerEvent::Started(_) => {
                        last_progress = now;
                    }
                    PeerEvent::Turn(frame) => {
                        if frame.tick != final_tick + 1 || frame.tick > self.ticks {
                            return Err(error("unexpected turn"));
                        }
                        for (slot, command) in frame.batch.iter() {
                            step_turn(
                                &mut states[slot],
                                *command,
                                FlightProfile::OUTDOOR,
                                &super::FlatWorld,
                            );
                        }
                        final_tick = frame.tick;
                        submitted = false;
                        last_progress = now;
                        if final_tick % DIGEST_INTERVAL_TICKS == 0 || final_tick == self.ticks {
                            // Mix each slot in order; simple XOR would cancel equal states.
                            let mut digest = [0; 32];
                            for lane in 0..4 {
                                let mut hash = 0xcbf29ce484222325u64 ^ lane as u64;
                                for state in &states {
                                    for byte in state_hash(state).to_be_bytes() {
                                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
                                    }
                                }
                                digest[lane * 8..lane * 8 + 8].copy_from_slice(&hash.to_be_bytes());
                            }
                            if self
                                .peer
                                .report_digest(StateDigestFrame {
                                    tick: final_tick,
                                    digest,
                                })?
                                .is_some()
                            {
                                desyncs += 1;
                            }
                        }
                    }
                    PeerEvent::Desync(_) => {
                        desyncs += 1;
                    }
                    PeerEvent::Chat(frame)
                        if self.relay.is_some() && frame.text == "runner:done" =>
                    {
                        completed.insert(frame.sender_slot);
                        last_progress = now;
                    }
                    PeerEvent::Chat(frame)
                        if self.relay.is_some() && frame.text.starts_with("runner:confirm:") =>
                    {
                        if confirmations.insert(frame.sender_slot) {
                            desyncs += frame.text[15..]
                                .parse::<u64>()
                                .map_err(|_| error("bad confirmation"))?;
                        }
                        last_progress = now;
                    }
                    PeerEvent::Chat(frame)
                        if self.relay.is_none() && frame.text == "runner:ack" =>
                    {
                        ack = true;
                        last_progress = now;
                    }
                    PeerEvent::Rejected(reason) => {
                        return Err(error(format!("lobby rejected: {reason:?}")));
                    }
                    PeerEvent::Ended(reason) => {
                        if sent_confirm {
                            break;
                        }
                        return Err(error(format!("session ended: {reason:?}")));
                    }
                    PeerEvent::Dropped { .. } => {
                        if finish.is_some() {
                            break;
                        }
                        return Err(error("peer dropped"));
                    }
                    _ => {}
                }
            }
            if self.peer.next_tick().is_some() && final_tick < self.ticks && !submitted {
                self.peer.submit(final_tick + 1, PlayerCommand::default())?;
                submitted = true;
            }
            if final_tick == self.ticks && !sent_done && self.relay.is_none() {
                self.peer.chat(ChatScope::All, "runner:done".into())?;
                sent_done = true;
            }
            if self.relay.is_some()
                && final_tick == self.ticks
                && completed.len() == self.players - 1
                && !ack
            {
                self.peer.chat(ChatScope::All, "runner:ack".into())?;
                ack = true;
            }
            if self.relay.is_none() && ack && !sent_confirm {
                self.peer
                    .chat(ChatScope::All, format!("runner:confirm:{desyncs}"))?;
                sent_confirm = true;
                finish = Some(now + Duration::from_millis(200));
            }
            if self.relay.is_some() && confirmations.len() == self.players - 1 && ack {
                finish.get_or_insert(now + Duration::from_millis(200));
            }
            if finish.is_some_and(|end| now >= end) {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let lobby = self.peer.lobby().ok_or_else(|| error("lost lobby"))?;
        let mode = match lobby.config.mode {
            GameMode::Pvp => "pvp",
            GameMode::Coop => "coop",
        };
        println!(
            "{{\"mode\":\"{mode}\",\"players\":{},\"ticks\":{},\"final_tick\":{final_tick},\"desyncs\":{desyncs},\"transport\":\"{}\",\"elapsed_ms\":{}}}",
            lobby.roster.len(),
            self.ticks,
            self.transport,
            self.start.elapsed().as_millis()
        );
        if desyncs != 0 {
            return Err(error("desynchronization detected"));
        }
        Ok(())
    }
}
fn execute(args: &[String]) -> io::Result<()> {
    let start = Instant::now();
    match args.first().map(String::as_str) {
        Some("host") => {
            let o = options(
                &args[1..],
                &[
                    "--bind",
                    "--mode",
                    "--players",
                    "--map",
                    "--ticks",
                    "--seed",
                    "--name",
                ],
            )?;
            let players: usize = number(&o, "--players")?;
            let ticks: u64 = number(&o, "--ticks")?;
            if !(2..=8).contains(&players) || ticks == 0 || ticks == u64::MAX {
                return Err(error("players must be 2..8 and ticks must be positive"));
            }
            let mode = match required(&o, "--mode")? {
                "pvp" => GameMode::Pvp,
                "coop" => GameMode::Coop,
                _ => return Err(error("mode must be pvp or coop")),
            };
            let config = LobbyConfig {
                definition_hash: DEFINITION,
                package_graph_hash: PACKAGES,
                mode,
                map_id: required(&o, "--map")?.to_string(),
                seed: number(&o, "--seed")?,
            };
            let listener = TcpListener::bind(required(&o, "--bind")?)?;
            listener.set_nonblocking(true)?;
            let local = TcpListener::bind("127.0.0.1:0")?;
            let stream = TcpStream::connect(local.local_addr()?)?;
            let (server, _) = local.accept()?;
            let peer = Peer::connect(
                SocketTransport::tcp(stream)?,
                hello(required(&o, "--name")?.to_string(), true),
                heartbeat()?,
                start,
            )?;
            let mut relay = LobbyServer::new(config, 0, heartbeat()?, start)?;
            relay.attach_coordinator(SocketTransport::tcp(server)?, start)?;
            Runner {
                peer,
                relay: Some(relay),
                listener: Some(listener),
                players,
                ticks,
                transport: "tcp/ws".into(),
                start,
            }
            .run()
        }
        Some("join") => {
            let o = options(&args[1..], &["--addr", "--transport", "--name", "--ticks"])?;
            let ticks: u64 = number(&o, "--ticks")?;
            if ticks == 0 || ticks == u64::MAX {
                return Err(error("ticks must be positive"));
            }
            let addr = required(&o, "--addr")?;
            let transport = required(&o, "--transport")?;
            let socket = client(TcpStream::connect(addr)?, addr, transport)?;
            let peer = Peer::connect(
                socket,
                hello(required(&o, "--name")?.to_string(), false),
                heartbeat()?,
                start,
            )?;
            Runner {
                peer,
                relay: None,
                listener: None,
                players: 0,
                ticks,
                transport: transport.into(),
                start,
            }
            .run()
        }
        _ => Err(error(
            "usage: sim-cli net host --bind ADDR --mode pvp|coop --players N --map ID --ticks T --seed S --name NAME | sim-cli net join --addr ADDR --transport tcp|ws --name NAME --ticks T",
        )),
    }
}
pub fn run() -> ExitCode {
    match execute(&std::env::args().skip(2).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("net: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lan_host_and_join_tcp_and_websocket() {
        for transport in ["tcp", "ws"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap().to_string();
            drop(listener);
            let host_addr = addr.clone();
            let host = thread::spawn(move || {
                execute(&[
                    "host".into(),
                    "--bind".into(),
                    host_addr,
                    "--mode".into(),
                    "coop".into(),
                    "--players".into(),
                    "2".into(),
                    "--map".into(),
                    "50".into(),
                    "--ticks".into(),
                    "25".into(),
                    "--seed".into(),
                    "42".into(),
                    "--name".into(),
                    "host".into(),
                ])
            });
            // Wait for the host's listener rather than depending on a fixed delay.
            let deadline = Instant::now() + Duration::from_secs(5);
            let result = loop {
                let result = execute(&[
                    "join".into(),
                    "--addr".into(),
                    addr.clone(),
                    "--transport".into(),
                    transport.into(),
                    "--name".into(),
                    "peer".into(),
                    "--ticks".into(),
                    "25".into(),
                ]);
                match result {
                    Err(ref e)
                        if e.kind() == io::ErrorKind::ConnectionRefused
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(10));
                    }
                    other => break other,
                }
            };
            assert!(result.is_ok(), "{transport}: {result:?}");
            let result = host.join().unwrap();
            assert!(result.is_ok(), "{transport}: {result:?}");
        }
    }
}
