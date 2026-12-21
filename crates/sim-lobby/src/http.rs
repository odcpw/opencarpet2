//! Bounded HTTP request parsing and routing.
use crate::{
    Shared, feedback,
    leaderboard::{self, Change, RankedPlayer, StatsEvent},
    mc2_pool::SessionRequest,
    presence,
    rooms::CreateRoom,
    ws_relay,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::{Component, Path, PathBuf},
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};
const LIMIT: usize = 64 * 1024;
const FEEDBACK_BODY_LIMIT: usize = 4 * 1024 * 1024;
// Shared by the lobby and old bookmarks to the local feedback dashboard.
// Keep invitations, server addresses and the player's identity out of this link.
const ISSUE_URL: &str = concat!(
    "https://github.com/odcpw/opencarpet2/issues/new?title=%5BBug%5D+Multiplayer+lobby",
    "&amp;body=%23%23+What+happened%0A%0A%23%23+Steps+to+reproduce%0A1.+%0A%0A",
    "%23%23+Expected+behavior%0A%0A%23%23+Game+details%0A-+Multiplayer+lobby",
    "%0A-+Mode+and+map%3A+%0A-+Browser%3A+%0A%0APlease+omit+room+links+and+passwords."
);

#[derive(Debug)]
struct Request {
    method: String,
    target: String,
    body_len: usize,
    headers: BTreeMap<String, String>,
}
fn parse_header(bytes: &[u8]) -> Result<Request, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "invalid headers")?;
    let mut lines = text.split("\r\n");
    let mut first = lines
        .next()
        .ok_or("missing request")?
        .split_ascii_whitespace();
    let method = first.next().ok_or("missing method")?.to_owned();
    let target = first.next().ok_or("missing target")?.to_owned();
    if first.next() != Some("HTTP/1.1")
        || first.next().is_some()
        || !target.starts_with('/')
        || target.bytes().any(|b| b < 0x21 || b == 0x7f)
    {
        return Err("invalid request line");
    }
    let mut headers = BTreeMap::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (key, value) = line.split_once(':').ok_or("invalid header")?;
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return Err("invalid header name");
        }
        if value.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) {
            return Err("invalid header value");
        }
        if headers
            .insert(key.to_ascii_lowercase(), value.trim().to_owned())
            .is_some()
        {
            return Err("duplicate header");
        }
    }
    if headers.contains_key("transfer-encoding") {
        return Err("transfer encoding unsupported");
    }
    let body_len = headers.get("content-length").map_or(Ok(0), |s| {
        s.parse::<usize>().map_err(|_| "invalid content length")
    })?;
    let path = target.split('?').next().unwrap_or("");
    let max_body = if method == "POST" && path == "/api/feedback" {
        FEEDBACK_BODY_LIMIT
    } else {
        LIMIT.saturating_sub(bytes.len())
    };
    if body_len > max_body {
        return Err("request too large");
    }
    Ok(Request {
        method,
        target,
        body_len,
        headers,
    })
}
fn safe_path(root: &Path, target: &str) -> Option<PathBuf> {
    let raw = target.split('?').next()?;
    let bytes = raw.as_bytes();
    let mut decoded = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let pair = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            decoded.push(u8::from_str_radix(pair, 16).ok()?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let text = std::str::from_utf8(&decoded).ok()?;
    if text.contains('\\') || text.contains('\0') {
        return None;
    }
    let relative = text.strip_prefix('/')?;
    let path = Path::new(relative);
    if path
        .components()
        .any(|c| !matches!(c, Component::Normal(_)))
        || relative.split('/').any(|c| c == "." || c == "..")
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    file.starts_with(root).then_some(file)
}
fn content_type(file: &Path) -> &'static str {
    match file.extension().and_then(|s| s.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("svg") => "image/svg+xml",
        // Includes neural policy `.carpetai` assets.
        _ => "application/octet-stream",
    }
}
fn respond(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> io::Result<()> {
    respond_with_headers(stream, status, content_type, body, "")
}
fn respond_with_headers(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &[u8],
    extra: &str,
) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n{extra}Connection: close\r\nX-Content-Type-Options: nosniff\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}
fn reply_json(stream: &mut TcpStream, status: &str, value: &serde_json::Value) -> io::Result<()> {
    respond(
        stream,
        status,
        "application/json; charset=utf-8",
        value.to_string().as_bytes(),
    )
}
// HTTP Basic authentication lets a browser retain the invite code for page, API,
// assets and WebSocket requests without placing it in URLs or application logs.
fn authorized(req: &Request, secret: &str) -> bool {
    let Some(encoded) = req
        .headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Basic "))
    else {
        return false;
    };
    let mut decoded = Vec::new();
    let mut bits = 0_u32;
    let mut count = 0;
    for b in encoded.bytes() {
        if b == b'=' {
            break;
        }
        let n = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return false,
        };
        bits = (bits << 6) | u32::from(n);
        count += 6;
        if count >= 8 {
            count -= 8;
            let Ok(byte) = u8::try_from(bits >> count) else {
                return false;
            };
            decoded.push(byte);
            bits &= (1 << count) - 1;
        }
    }
    decoded
        .iter()
        .position(|b| *b == b':')
        .is_some_and(|index| &decoded[index + 1..] == secret.as_bytes())
}
fn proxy_target(target: &str) -> String {
    let target = target.strip_prefix("/mc2").unwrap_or(target);
    if target.is_empty() || target == "/" || target.starts_with('?') || target.starts_with("/?") {
        format!("/original.html{}", target.trim_start_matches('/'))
    } else {
        target.to_owned()
    }
}
fn same_origin(req: &Request, origin: &str) -> bool {
    let authority = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    authority.is_some() && authority == req.headers.get("host").map(String::as_str)
}

fn proxy_origin(req: &Request, address: &str) -> Option<String> {
    req.headers.get("origin").map(|origin| {
        if same_origin(req, origin) {
            format!("http://{address}")
        } else {
            origin.clone()
        }
    })
}
fn proxy(stream: &mut TcpStream, req: &Request, body: &[u8], upstream: &str) -> io::Result<()> {
    let address = upstream.strip_prefix("http://").unwrap_or(upstream);
    if address.contains('/')
        || address.contains('@')
        || address.contains('\r')
        || address.contains('\n')
    {
        return reply_json(
            stream,
            "502 Bad Gateway",
            &json!({"error":"invalid upstream"}),
        );
    }
    let Ok(mut server) = TcpStream::connect(address) else {
        return reply_json(
            stream,
            "502 Bad Gateway",
            &json!({"error":"original game unavailable"}),
        );
    };
    forward(stream, req, body, &mut server, address, None)
}

fn query_sid(target: &str) -> Option<&str> {
    target
        .split_once('?')?
        .1
        .split('&')
        .find_map(|param| param.strip_prefix("sid="))
}

fn cookie<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers.get("cookie")?.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key == name).then_some(value)
    })
}

fn session_cookie(sid: &str) -> String {
    format!("Set-Cookie: mc2_session={sid}; Path=/; SameSite=Lax; HttpOnly\r\n")
}

fn forward(
    stream: &mut TcpStream,
    req: &Request,
    body: &[u8],
    server: &mut TcpStream,
    address: &str,
    sid: Option<&str>,
) -> io::Result<()> {
    server.set_read_timeout(Some(Duration::from_secs(180)))?;
    server.set_write_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(180)))?;
    let target = proxy_target(&req.target);
    let upgrade = req.method == "GET"
        && target.split('?').next() == Some("/original-api/stream")
        && req
            .headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
        && req.headers.get("connection").is_some_and(|v| {
            v.split(',')
                .any(|t| t.trim().eq_ignore_ascii_case("upgrade"))
        });
    if upgrade {
        if !req
            .headers
            .get("origin")
            .is_some_and(|v| same_origin(req, v))
            || !body.is_empty()
        {
            return reply_json(
                stream,
                "403 Forbidden",
                &json!({"error":"same-origin stream required"}),
            );
        }
        write!(
            server,
            "GET {target} HTTP/1.1\r\nHost: {address}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n"
        )?;
    } else {
        write!(
            server,
            "{} {target} HTTP/1.0\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\n",
            req.method,
            body.len()
        )?;
    }
    for (key, value) in &req.headers {
        if key == "cookie"
            && let Some(id) = sid
        {
            if let Some(token) = cookie(req, &format!("mc_original_{id}")) {
                write!(server, "Cookie: mc_original={token}\r\n")?;
            }
            continue;
        }
        if !matches!(
            key.as_str(),
            "host"
                | "upgrade"
                | "connection"
                | "content-length"
                | "authorization"
                | "proxy-authorization"
                | "origin"
        ) {
            write!(server, "{key}: {value}\r\n")?;
        }
    }
    if let Some(origin) = proxy_origin(req, address) {
        write!(server, "Origin: {origin}\r\n")?;
    }
    server.write_all(b"\r\n")?;
    server.write_all(body)?;
    if sid.is_some() || upgrade {
        let navigation = req.method == "GET"
            && (req.target.starts_with("/mc2/") || req.target.starts_with("/mc2?"))
            && query_sid(&req.target) == sid;
        return bridge_response(stream, server, sid, navigation, upgrade);
    }
    io::copy(server, stream)?;
    Ok(())
}
// Keep controller tokens from different bridges independent in the browser.
// Rewrite only the header block. Frames, compressed assets and range responses stream verbatim.
fn bridge_response(
    stream: &mut TcpStream,
    server: &mut TcpStream,
    sid: Option<&str>,
    navigation: bool,
    upgrade: bool,
) -> io::Result<()> {
    let mut reader = BufReader::new(server);
    let mut header = Vec::new();
    let mut limited = (&mut reader).take(LIMIT as u64);
    loop {
        let start = header.len();
        if limited.read_until(b'\n', &mut header)? == 0 {
            return reply_json(
                stream,
                "502 Bad Gateway",
                &json!({"error":"invalid bridge response"}),
            );
        }
        if &header[start..] == b"\r\n" {
            break;
        }
    }
    for line in header.split_inclusive(|&b| b == b'\n') {
        if line == b"\r\n"
            && navigation
            && let Some(sid) = sid
        {
            stream.write_all(session_cookie(sid).as_bytes())?;
        }
        if let Some(sid) = sid
            && let Some(colon) = line.iter().position(|&b| b == b':')
            && line[..colon].eq_ignore_ascii_case(b"set-cookie")
            && let Some(value) = line[colon + 1..]
                .trim_ascii_start()
                .strip_prefix(b"mc_original=")
        {
            write!(stream, "Set-Cookie: mc_original_{sid}=")?;
            stream.write_all(value)?;
        } else {
            stream.write_all(line)?;
        }
    }
    if upgrade && header.starts_with(b"HTTP/1.1 101 ") {
        let upstream = reader.get_ref();
        upstream.set_nodelay(true)?;
        stream.set_nodelay(true)?;
        upstream.set_read_timeout(None)?;
        stream.set_read_timeout(None)?;
        let mut input = stream.try_clone()?;
        let mut send = upstream.try_clone()?;
        return thread::scope(|scope| {
            scope.spawn(move || {
                let _ = io::copy(&mut input, &mut send);
                let _ = send.shutdown(std::net::Shutdown::Both);
            });
            let result = io::copy(&mut reader, stream);
            let _ = stream.shutdown(std::net::Shutdown::Both);
            result.map(|_| ())
        });
    }
    io::copy(&mut reader, stream)?;
    Ok(())
}

fn acquire_session(
    stream: &mut TcpStream,
    req: &Request,
    body: &[u8],
    shared: &Shared,
) -> io::Result<()> {
    if req
        .headers
        .get("origin")
        .is_some_and(|origin| !same_origin(req, origin))
    {
        return reply_json(
            stream,
            "403 Forbidden",
            &json!({"error":"same-origin request required"}),
        );
    }
    let Ok(request) = serde_json::from_slice::<SessionRequest>(body) else {
        return reply_json(
            stream,
            "400 Bad Request",
            &json!({"error":"invalid MC2 session request"}),
        );
    };
    if shared.config.mc2_demo {
        let admitted = match &request {
            SessionRequest::Coop { room, .. } => shared
                .rooms
                .lock()
                .expect("rooms lock")
                .exists(&room.trim().to_ascii_uppercase()),
            SessionRequest::Demo { .. } | SessionRequest::Solo { .. } => false,
        };
        if !admitted {
            return reply_json(
                stream,
                "403 Forbidden",
                &json!({"error":"Join a multiplayer demo room first."}),
            );
        }
    }
    let player = match &request {
        SessionRequest::Demo { .. } => None,
        SessionRequest::Solo { player } => Some(player.as_deref().unwrap_or("player")),
        SessionRequest::Coop { player, .. } => player.as_deref(),
    };
    if player
        .is_some_and(|name| !name.trim().is_empty() && leaderboard::player_name(name).is_none())
    {
        return reply_json(
            stream,
            "400 Bad Request",
            &json!({"error":"invalid player name"}),
        );
    }
    let Some(pool) = &shared.mc2_pool else {
        if shared.config.mc2_upstream.is_none() {
            return reply_json(
                stream,
                "503 Service Unavailable",
                &json!({"error":"MC2 campaigns are unavailable on this hub."}),
            );
        }
        if let Err(error) = request.validate() {
            let (status, reason) = error.response();
            return reply_json(stream, status, &json!({"error":reason}));
        }
        record_session(shared, &request, player);
        return reply_json(
            stream,
            "200 OK",
            &json!({"ok":true,"sid":"default","reused":true,"active":1,"max":1}),
        );
    };
    // A room can preview only the installed map chosen at creation. The
    // final roster (and therefore the PvP package) can still change.
    let preview = match &request {
        SessionRequest::Coop { room, .. } => shared
            .rooms
            .lock()
            .expect("rooms lock")
            .info(&room.trim().to_ascii_uppercase())
            .and_then(|info| {
                let map = info
                    .map
                    .trim()
                    .trim_start_matches("Mission ")
                    .parse::<u8>()
                    .ok()?;
                Some((map, info.max_players))
            }),
        _ => None,
    };
    match pool.acquire(&request, &shared.stop, preview) {
        Ok((sid, reused, active)) => {
            record_session(shared, &request, player);
            let body = json!({"ok":true,"sid":sid,"reused":reused,"active":active,"max":shared.config.mc2_pool.max});
            respond_with_headers(
                stream,
                "200 OK",
                "application/json",
                body.to_string().as_bytes(),
                &session_cookie(&sid),
            )
        }
        Err(error) => {
            let (status, reason) = error.response();
            reply_json(stream, status, &json!({"error":reason}))
        }
    }
}

fn record_session(shared: &Shared, request: &SessionRequest, player: Option<&str>) {
    match request {
        SessionRequest::Demo { .. } => {}
        SessionRequest::Solo { .. } => {
            let name = player
                .and_then(leaderboard::player_name)
                .unwrap_or("player");
            shared.observe(
                &[name],
                Change::Launch { coop: false },
                Some("Solo · MC2"),
                None,
            );
        }
        SessionRequest::Coop { room, .. } => {
            if let Some(name) = player.and_then(leaderboard::player_name) {
                let code = room.trim().to_ascii_uppercase();
                let rooms = shared.rooms.lock().expect("rooms lock");
                let info = rooms.info(&code);
                if info.is_some_and(|room| room.mode == "Original MC2 PvP") {
                    // The room launch already recorded every PvP participant.
                    return;
                }
                let activity = if info.is_some_and(|room| !room.public) {
                    "Co-op · Private Room".to_owned()
                } else {
                    format!("Co-op · Room {code}")
                };
                shared.observe(
                    &[name],
                    Change::Launch { coop: true },
                    Some(&activity),
                    Some(&code),
                );
            }
        }
    }
}

fn leaderboard_reply(stream: &mut TcpStream, shared: &Shared) -> io::Result<()> {
    let stats = shared.stats.lock().expect("stats lock");
    let presence = shared.presence.lock().expect("presence lock");
    let online = presence.online();
    let players: Vec<_> = stats
        .ranked()
        .into_iter()
        .map(|stats| {
            let activity = online
                .get(leaderboard::player_key(&stats.name).as_str())
                .map(|player| player.activity.as_str());
            RankedPlayer {
                stats,
                score: stats.score(),
                badges: leaderboard::compute_badges(stats),
                activity,
                online: activity.is_some(),
            }
        })
        .collect();
    let body = json!({"players":players,"online":online.values().collect::<Vec<_>>()});
    drop(presence);
    drop(stats);
    reply_json(stream, "200 OK", &body)
}

fn stats_event(
    stream: &mut TcpStream,
    req: &Request,
    body: &[u8],
    shared: &Shared,
) -> io::Result<()> {
    if req
        .headers
        .get("origin")
        .is_some_and(|origin| !same_origin(req, origin))
    {
        return reply_json(
            stream,
            "403 Forbidden",
            &json!({"error":"same-origin request required"}),
        );
    }
    let Ok(event) = serde_json::from_slice::<StatsEvent>(body) else {
        return reply_json(
            stream,
            "400 Bad Request",
            &json!({"error":"invalid stats event"}),
        );
    };
    let change = match event.change() {
        Ok(change) => change,
        Err(error) => return reply_json(stream, "400 Bad Request", &json!({"error":error})),
    };
    let activity = event
        .activity
        .as_deref()
        .and_then(leaderboard::activity_label);
    if let Err(error) = shared.record_stats(&[&event.player], change, activity, None) {
        eprintln!("sim-lobby: could not save stats event: {error}");
        return reply_json(
            stream,
            "500 Internal Server Error",
            &json!({"error":"could not save stats"}),
        );
    }
    reply_json(stream, "200 OK", &json!({"ok":true}))
}

fn is_game_asset(shared: &Shared, req: &Request, path: &str) -> bool {
    if !path.starts_with("/assets/") {
        return false;
    }
    if shared.mc2_pool.is_some() {
        let referer = req.headers.get("referer");
        if path.starts_with("/assets/visual-pack/")
            || query_sid(&req.target).is_some()
            || referer.is_some_and(|r| query_sid(r).is_some())
            || (cookie(req, "mc2_session").is_some() && referer.is_none())
        {
            return true;
        }
    }
    // The arena also loads its own hashed modules from /assets/ on this origin.
    !shared
        .config
        .web_dir
        .as_ref()
        .and_then(|root| safe_path(root, path))
        .is_some_and(|p| p.is_file())
}

fn game_request(
    stream: &mut TcpStream,
    req: &Request,
    path: &str,
    body: &[u8],
    shared: &Shared,
) -> io::Result<()> {
    if let Some(pool) = &shared.mc2_pool {
        let referer_sid = req.headers.get("referer").and_then(|referer| {
            let (scheme, path) = referer.split_once("://")?;
            let (host, _) = path.split_once('/')?;
            same_origin(req, &format!("{scheme}://{host}"))
                .then(|| query_sid(referer))
                .flatten()
        });
        let game_asset = path.starts_with("/original-api/") || path.starts_with("/assets/");
        let sid = query_sid(&req.target)
            .or(if game_asset { referer_sid } else { None })
            .or_else(|| cookie(req, "mc2_session"))
            .or(referer_sid);
        if let Some(sid) = sid {
            match pool.connect(sid) {
                Ok(Some(mut connection)) => {
                    return forward(
                        stream,
                        req,
                        body,
                        &mut connection.stream,
                        &connection.addr.to_string(),
                        Some(sid),
                    );
                }
                Ok(None) => (),
                Err(_) => {
                    return reply_json(
                        stream,
                        "502 Bad Gateway",
                        &json!({"error":"MC2 bridge unavailable"}),
                    );
                }
            }
        }
        if req.method == "GET"
            && (path == "/mc2" || path.starts_with("/mc2/") || path.starts_with("/assets/"))
        {
            return respond_with_headers(
                stream,
                "302 Found",
                "text/plain",
                b"",
                "Location: /\r\nCache-Control: no-store\r\n",
            );
        }
        return reply_json(
            stream,
            "409 Conflict",
            &json!({"error":"Your MC2 session has expired. Return to the hub to reconnect."}),
        );
    }
    proxy(
        stream,
        req,
        body,
        shared
            .config
            .mc2_upstream
            .as_deref()
            .expect("configured game upstream"),
    )
}

#[allow(clippy::too_many_lines)]
pub(crate) fn serve(mut stream: TcpStream, shared: &Arc<Shared>) -> io::Result<()> {
    // On Windows an accepted socket can inherit the listener's nonblocking
    // mode. Each worker uses blocking reads with bounded timeouts.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(250)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    // Peek so the existing sim-net upgrade can consume and validate its own handshake.
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buf = vec![0; LIMIT];
    let (len, req, buffered) = loop {
        if shared.stop.load(Ordering::Relaxed) || Instant::now() >= deadline {
            return Ok(());
        }
        match stream.peek(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => {
                if let Some(end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
                    let len = end + 4;
                    match parse_header(&buf[..len]) {
                        Ok(r) => break (len, r, n),
                        Err(e) => {
                            return reply_json(&mut stream, "400 Bad Request", &json!({"error":e}));
                        }
                    }
                }
                if n == LIMIT {
                    return reply_json(
                        &mut stream,
                        "431 Request Header Fields Too Large",
                        &json!({"error":"request too large"}),
                    );
                }
                thread::sleep(Duration::from_millis(5));
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => return Err(e),
        }
    };
    if let Some(secret) = &shared.config.invite_code
        && !(req.method == "OPTIONS" && req.target.split('?').next() == Some("/api/feedback"))
        && !authorized(&req, secret)
    {
        // Dropping a socket with unread request bytes can reset the connection
        // before a browser gets the Basic challenge. Consume only what peek
        // already saw, without waiting for an unauthenticated request body.
        stream.read_exact(&mut buf[..buffered])?;
        stream.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"Playtest invite code\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
        return Ok(());
    }
    let path = req.target.split('?').next().unwrap_or("");
    if path == "/api/count" {
        // Never proxy this endpoint, even when the collector is disabled.
        let valid = shared.usage.is_some()
            && req.target == path
            && req.method == "POST"
            && (1..=112).contains(&req.body_len)
            && req
                .headers
                .get("content-type")
                .is_some_and(|t| t.split(';').next() == Some("text/plain"));
        if !valid {
            stream.read_exact(&mut buf[..buffered])?;
            return respond(&mut stream, "404 Not Found", "text/plain", b"");
        }
        stream.read_exact(&mut buf[..len])?;
        let body = &mut buf[..req.body_len];
        stream.read_exact(body)?;
        let accepted = req.headers.get("origin").is_some_and(|origin| {
            let Some(key) = std::str::from_utf8(body).ok() else {
                return false;
            };
            shared
                .usage
                .as_ref()
                .is_some_and(|u| u.receive(origin, shared.config.public_url.as_deref(), key))
        });
        return respond(
            &mut stream,
            if accepted {
                "204 No Content"
            } else {
                "403 Forbidden"
            },
            "text/plain",
            b"",
        );
    }
    if shared.config.gates_only {
        if req.method == "GET" && path == "/" {
            stream.read_exact(&mut buf[..buffered])?;
            return respond_with_headers(
                &mut stream,
                "302 Found",
                "text/plain",
                b"",
                "Location: /gates.html?friends=1\r\n",
            );
        }
        let allowed = match req.method.as_str() {
            "GET" => {
                matches!(path, "/gates.html" | "/arena.html" | "/sim_arena_wasm.wasm")
                    || path.starts_with("/assets/")
                    || path.starts_with("/ws/room/")
                    || path.starts_with("/ws/relay/")
                    || path.starts_with("/api/rooms/")
            }
            "POST" => path == "/api/rooms" && req.body_len <= 2048,
            _ => false,
        };
        let origin = req.headers.get("origin");
        let needs_origin = req.method == "POST" || path.starts_with("/ws/");
        if !allowed
            || (needs_origin && origin.is_none())
            || origin.is_some_and(|o| !same_origin(&req, o))
        {
            stream.read_exact(&mut buf[..buffered])?;
            return reply_json(
                &mut stream,
                "403 Forbidden",
                &json!({"error":"Unavailable on this relay"}),
            );
        }
    }
    if req.method == "GET" && path == "/ws/presence" {
        return presence::serve(stream, shared);
    }
    if req.method == "GET" && (path.starts_with("/ws/room/") || path.starts_with("/ws/relay/")) {
        let (relay, code) = if let Some(c) = path.strip_prefix("/ws/room/") {
            (false, c)
        } else {
            (true, path.strip_prefix("/ws/relay/").unwrap_or(""))
        };
        if !shared.rooms.lock().expect("rooms lock").exists(code) {
            return reply_json(
                &mut stream,
                "404 Not Found",
                &json!({"error":"room not found"}),
            );
        }
        return ws_relay::serve(stream, shared, code, relay);
    }
    stream.read_exact(&mut buf[..len])?;
    if req.body_len > 0 {
        stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    }
    let mut body = vec![0; req.body_len];
    stream.read_exact(&mut body)?;
    if req.method == "GET"
        && let Some(filename) = path.strip_prefix("/api/feedback/screenshots/")
    {
        return match feedback::read_screenshot(&shared.config.feedback_dir, filename) {
            Some((mime, bytes)) => {
                stream.set_write_timeout(Some(Duration::from_secs(10)))?;
                respond(&mut stream, "200 OK", mime, &bytes)
            }
            None => reply_json(
                &mut stream,
                "404 Not Found",
                &json!({"error":"screenshot not found"}),
            ),
        };
    }
    if path == "/api/feedback" {
        return match req.method.as_str() {
            "OPTIONS" => respond(&mut stream, "204 No Content", "text/plain", b""),
            "GET" => {
                let _guard = shared.feedback_lock.lock().expect("feedback lock");
                match feedback::list(&shared.config.feedback_dir) {
                    Ok(reports) => reply_json(&mut stream, "200 OK", &json!(reports)),
                    Err(_) => reply_json(
                        &mut stream,
                        "500 Internal Server Error",
                        &json!({"error":"feedback unavailable"}),
                    ),
                }
            }
            "POST" => match serde_json::from_slice::<feedback::Submission>(&body) {
                Ok(submission) => match submission.validate() {
                    Ok(()) => {
                        let result = {
                            let _guard = shared.feedback_lock.lock().expect("feedback lock");
                            feedback::save(&shared.config.feedback_dir, submission)
                        };
                        match result {
                            Ok(report) => {
                                shared.observe(&[report.author()], Change::BugReport, None, None);
                                let queued = shared.config.github_repo.is_some();
                                if let Some(repo) = &shared.config.github_repo {
                                    feedback::queue_issue(
                                        repo.clone(),
                                        shared.config.feedback_dir.clone(),
                                        &report,
                                    );
                                }
                                reply_json(
                                    &mut stream,
                                    "201 Created",
                                    &feedback::saved(&report, queued),
                                )
                            }
                            Err(_) => reply_json(
                                &mut stream,
                                "500 Internal Server Error",
                                &json!({"error":"could not save feedback"}),
                            ),
                        }
                    }
                    Err(error) => {
                        reply_json(&mut stream, "400 Bad Request", &json!({"error":error}))
                    }
                },
                Err(_) => reply_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({"error":"invalid JSON"}),
                ),
            },
            _ => reply_json(
                &mut stream,
                "405 Method Not Allowed",
                &json!({"error":"method not allowed"}),
            ),
        };
    }
    if req.method == "GET" && path == "/feedback" {
        return respond(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            include_str!("feedback.html")
                .replace("{{issue_url}}", ISSUE_URL)
                .as_bytes(),
        );
    }
    if req.method == "POST" && path == "/api/mc2/session" {
        return acquire_session(&mut stream, &req, &body, shared);
    }
    if req.method == "GET" && path == "/api/leaderboard" {
        return leaderboard_reply(&mut stream, shared);
    }
    if req.method == "POST" && path == "/api/stats/event" {
        return stats_event(&mut stream, &req, &body, shared);
    }
    if (shared.mc2_pool.is_some() || shared.config.mc2_upstream.is_some())
        && (path == "/mc2"
            || path.starts_with("/mc2/")
            || path.starts_with("/original-api/")
            || path == "/api/boot/catalog"
            || is_game_asset(shared, &req, path))
    {
        return game_request(&mut stream, &req, path, &body, shared);
    }
    if req.method == "GET" && path == "/api/presence" {
        let players = shared.presence.lock().expect("presence lock").list();
        return reply_json(&mut stream, "200 OK", &json!(players));
    }
    let mut rooms = shared.rooms.lock().expect("rooms lock");
    rooms.cleanup();
    match (req.method.as_str(), path) {
        ("GET", "/api/health") => {
            let (room_count, players) = rooms.counts();
            let (demo_players, matches) = rooms.demo_activity();
            reply_json(
                &mut stream,
                "200 OK",
                &json!({
                    "ok": true, "rooms": room_count, "players": players,
                    "demo_activity": {"players": demo_players, "matches": matches},
                    "title": shared.config.title, "public_url": shared.config.public_url, "play_url": shared.config.play_url,
                    "web_available": shared.config.web_dir.as_ref().is_some_and(|p| p.join("index.html").is_file()),
                    "arena_available": shared.config.web_dir.as_ref().is_some_and(|p| p.join("arena.html").is_file()),
                    "mc2_available": shared.mc2_pool.is_some() || shared.config.mc2_upstream.is_some(),
                    "campaign_only": shared.config.campaign_only,
                    "mc2_demo": shared.config.mc2_demo,
                    "mc2_pool": {
                        "enabled": shared.mc2_pool.is_some(),
                        "active": shared.mc2_pool.as_ref().map_or(0, crate::Mc2Pool::active),
                        "max": shared.config.mc2_pool.max,
                    }
                }),
            )
        }
        ("OPTIONS", "/api/rooms") if shared.config.mc2_demo => {
            respond(&mut stream, "204 No Content", "text/plain", b"")
        }
        ("GET", "/api/rooms") => reply_json(&mut stream, "200 OK", &json!(rooms.list())),
        ("POST", "/api/rooms") => match serde_json::from_slice::<CreateRoom>(&body) {
            Ok(c) if shared.config.mc2_demo && !c.is_demo_map() => reply_json(
                &mut stream,
                "400 Bad Request",
                &json!({"error":"Choose one of the five demo maps for this mode."}),
            ),
            Ok(c)
                if shared.config.gates_only
                    && (rooms.counts().0 >= 64
                        || c.game != "Five Gates"
                        || c.public
                        || !matches!(c.mode.as_str(), "pvp" | "coop")
                        || !matches!(c.map.as_str(), "1" | "2" | "3" | "4" | "5")
                        || c.wingmen != 0) =>
            {
                reply_json(
                    &mut stream,
                    "400 Bad Request",
                    &json!({"error":"Room unavailable"}),
                )
            }
            Ok(c) => match rooms.create(CreateRoom {
                test_room: shared.config.mc2_demo && c.test_room,
                ..c
            }) {
                Ok(room) => {
                    let code = &room.code;
                    shared.observe(
                        &[&room.host],
                        Change::Seen,
                        Some(&room.lobby_activity(true)),
                        Some(code),
                    );
                    reply_json(
                        &mut stream,
                        "201 Created",
                        &json!({"code":code,"invite_path":format!("/?room={code}"),"ws_path":format!("/ws/room/{code}"),"relay_path":format!("/ws/relay/{code}"),"room":room}),
                    )
                }
                Err(e) => reply_json(&mut stream, "400 Bad Request", &json!({"error":e})),
            },
            Err(_) => reply_json(
                &mut stream,
                "400 Bad Request",
                &json!({"error":"invalid JSON"}),
            ),
        },
        ("GET", p) if p.starts_with("/api/rooms/") => match rooms.details(&p[11..]) {
            Some(r) => reply_json(&mut stream, "200 OK", &r),
            None => reply_json(
                &mut stream,
                "404 Not Found",
                &json!({"error":"room not found"}),
            ),
        },
        ("GET", "/") => {
            const HOME: &str = include_str!("homepage.html");
            drop(rooms);
            let demo;
            let html = if shared.config.mc2_demo {
                demo = HOME.replacen("<html ", "<html data-mc2-demo ", 1).replace(
                    "</head>",
                    if shared.usage.is_some() {
                        concat!(
                            "<script data-counts='hub'>",
                            include_str!("usage.js"),
                            "</script></head>"
                        )
                    } else {
                        "</head>"
                    },
                );
                demo.as_str()
            } else {
                HOME
            };
            respond(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                html.replace("{{issue_url}}", ISSUE_URL).as_bytes(),
            )
        }
        ("GET", p) => {
            drop(rooms);
            if let Some(file) = shared.config.web_dir.as_ref().and_then(|r| safe_path(r, p))
                && let Ok(data) = fs::read(&file)
            {
                return respond(&mut stream, "200 OK", content_type(&file), &data);
            }
            reply_json(&mut stream, "404 Not Found", &json!({"error":"not found"}))
        }
        _ => reply_json(&mut stream, "404 Not Found", &json!({"error":"not found"})),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_caps_requests() {
        let r = parse_header(b"POST /api/rooms HTTP/1.1\r\nContent-Length: 2\r\n\r\n").unwrap();
        assert_eq!(r.body_len, 2);
        assert!(parse_header(b"POST / HTTP/1.1\r\nContent-Length: 65536\r\n\r\n").is_err());
        assert!(parse_header(b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n").is_err());
        let fb = parse_header(b"POST /api/feedback HTTP/1.1\r\nContent-Length: 2097152\r\n\r\n")
            .unwrap();
        assert_eq!(fb.body_len, 2_097_152);
        assert!(
            parse_header(b"POST /api/feedback HTTP/1.1\r\nContent-Length: 4194305\r\n\r\n")
                .is_err()
        );
    }
    #[test]
    fn invite_code_checks_basic_password() {
        let request =
            parse_header(b"GET / HTTP/1.1\r\nAuthorization: Basic d2l6YXJkOnNlY3JldA==\r\n\r\n")
                .unwrap();
        assert!(authorized(&request, "secret"));
        assert!(!authorized(&request, "wrong"));
        let missing = parse_header(b"GET / HTTP/1.1\r\n\r\n").unwrap();
        assert!(!authorized(&missing, "secret"));
    }
    #[test]
    fn proxy_routes_game_and_preserves_origin_boundary() {
        assert_eq!(
            proxy_target("/mc2/?visual=repainted"),
            "/original.html?visual=repainted"
        );
        assert_eq!(
            proxy_target("/original-api/control"),
            "/original-api/control"
        );
        let same = parse_header(b"POST /original-api/control HTTP/1.1\r\nHost: play.example\r\nOrigin: https://play.example\r\n\r\n").unwrap();
        assert_eq!(
            proxy_origin(&same, "127.0.0.1:8088").as_deref(),
            Some("http://127.0.0.1:8088")
        );
        let foreign = parse_header(b"POST /original-api/control HTTP/1.1\r\nHost: play.example\r\nOrigin: https://evil.example\r\n\r\n").unwrap();
        assert_eq!(
            proxy_origin(&foreign, "127.0.0.1:8088").as_deref(),
            Some("https://evil.example")
        );
    }
    #[test]
    fn serves_arena_asset_media_types() {
        assert_eq!(
            content_type(Path::new("sim_arena_wasm.wasm")),
            "application/wasm"
        );
        assert_eq!(
            content_type(Path::new("duelist.carpetai")),
            "application/octet-stream"
        );
    }
    #[test]
    fn rejects_traversal() {
        let root = std::env::temp_dir();
        for p in [
            "/../etc/passwd",
            "/%2e%2e/etc/passwd",
            "/foo%2f..%2fetc",
            "/foo\\bar",
            "/%00",
        ] {
            assert!(safe_path(&root, p).is_none(), "{p}");
        }
    }
}
