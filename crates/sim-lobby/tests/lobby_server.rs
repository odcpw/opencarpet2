use serde_json::{Value, json};
use sim_lobby::{LobbyConfig, LobbyServer, Mc2PoolConfig};
use sim_net::websocket::{WebSocket, WebSocketFrame};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

fn request(addr: SocketAddr, method: &str, path: &str, body: &str) -> (u16, String) {
    let (status, _, body) = request_with_headers(addr, method, path, "", body);
    (status, body)
}

fn request_with_headers(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &str,
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{headers}Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    (
        head.split_whitespace().nth(1).unwrap().parse().unwrap(),
        head.to_owned(),
        body.to_owned(),
    )
}
fn connect(addr: SocketAddr, path: &str) -> WebSocket {
    WebSocket::connect(
        TcpStream::connect(addr).unwrap(),
        "localhost",
        path,
        Duration::from_secs(3),
        |bytes| {
            bytes.fill(42);
            Ok(())
        },
    )
    .unwrap()
}
fn send(ws: &mut WebSocket, value: &Value) {
    ws.send_text(&value.to_string()).unwrap();
}
fn receive(ws: &mut WebSocket, kind: &str) -> Value {
    receive_matching(ws, kind, |_| true)
}
fn receive_matching(
    ws: &mut WebSocket,
    kind: &str,
    mut predicate: impl FnMut(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(Instant::now() < deadline, "timed out waiting for {kind}");
        if let Some(WebSocketFrame::Text(s)) = ws.try_recv().unwrap() {
            let v: Value = serde_json::from_str(&s).unwrap();
            if v["type"] == kind && predicate(&v) {
                return v;
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}
fn until(ws: &mut WebSocket, mut pred: impl FnMut(&Value) -> bool) -> Value {
    loop {
        let v = receive(ws, "state");
        if pred(&v) {
            return v;
        }
    }
}
#[test]
fn private_host_delivers_the_browser_challenge_before_closing() {
    let directory = ProfileDirectory::test("challenge");
    let mut config = directory.config();
    config.invite_code = Some("secret".into());
    let server = LobbyServer::bind("127.0.0.1:0", config).unwrap();
    let addr = server.local_addr();
    for path in ["/", "/api/health"] {
        let (status, headers, body) = request_with_headers(addr, "GET", path, "", "");
        assert_eq!(status, 401);
        assert!(headers.contains("WWW-Authenticate: Basic "));
        assert!(body.is_empty());
        let auth = "Authorization: Basic d2l6YXJkOnNlY3JldA==\r\n";
        assert_eq!(request_with_headers(addr, "GET", path, auth, "").0, 200);
    }
}

#[test]
fn http_lobby_and_binary_relay() {
    let directory = ProfileDirectory::test("relay");
    let mut server = LobbyServer::bind("127.0.0.1:0", directory.config()).unwrap();
    let addr = server.local_addr();
    let (status, home) = request(addr, "GET", "/", "");
    assert_eq!(status, 200);
    assert!(home.contains("Create a room"));
    let (status, created) = request(
        addr,
        "POST",
        "/api/rooms",
        &json!({"name":"Test", "host":"Alice"}).to_string(),
    );
    assert_eq!(status, 201);
    let created: Value = serde_json::from_str(&created).unwrap();
    let code = created["code"].as_str().unwrap();
    let (_, list) = request(addr, "GET", "/api/rooms", "");
    assert_eq!(
        serde_json::from_str::<Value>(&list).unwrap()[0]["code"],
        code
    );
    let mut alice = connect(addr, &format!("/ws/room/{code}"));
    send(&mut alice, &json!({"type":"join","name":"Alice"}));
    assert_eq!(receive(&mut alice, "state")["your_slot"], 0);
    let mut bob = connect(addr, &format!("/ws/room/{code}"));
    send(&mut bob, &json!({"type":"join","name":"Bob"}));
    assert_eq!(receive(&mut bob, "state")["your_slot"], 1);
    until(&mut alice, |v| v["roster"].as_array().unwrap().len() == 2);
    send(&mut bob, &json!({"type":"ready","ready":true}));
    until(&mut alice, |v| v["roster"][1]["ready"] == true);
    send(&mut bob, &json!({"type":"chat","text":"Hello"}));
    assert_eq!(receive(&mut alice, "chat")["text"], "Hello");
    send(&mut bob, &json!({"type":"launch"}));
    assert_eq!(
        receive(&mut bob, "error")["message"],
        "only the host can launch"
    );
    send(&mut alice, &json!({"type":"launch"}));
    assert_eq!(
        receive(&mut bob, "launched")["relay_path"],
        format!("/ws/relay/{code}")
    );
    receive(&mut alice, "launched");
    let board = leaderboard(addr);
    for entry in board["players"].as_array().unwrap() {
        assert_eq!(entry["sessions_started"], 1);
        assert_eq!(entry["coop_runs"], 1);
    }
    let mut relay_a = connect(addr, &format!("/ws/relay/{code}"));
    let mut relay_b = connect(addr, &format!("/ws/relay/{code}"));
    let payload = b"MCN\x01 binary test";
    relay_a.send_binary(payload).unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        assert!(Instant::now() < deadline);
        if let Some(WebSocketFrame::Binary(data)) = relay_b.try_recv().unwrap() {
            assert_eq!(data, payload);
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    drop(alice);
    let promoted = until(&mut bob, |v| v["roster"].as_array().unwrap().len() == 1);
    assert_eq!(promoted["roster"][0]["host"], true);
    drop((bob, relay_a, relay_b));
    server.shutdown();
}

#[test]
fn presence_solo_invite_creates_shared_room() {
    let directory = ProfileDirectory::test("presence");
    let mut server = LobbyServer::bind("127.0.0.1:0", directory.config()).unwrap();
    let addr = server.local_addr();
    let mut alice = connect(addr, "/ws/presence");
    send(
        &mut alice,
        &json!({"type":"hello","name":"Alice","status":"browsing","activity":"Hub","open_to_coop":true,"dnd":false}),
    );
    let alice_id = receive(&mut alice, "welcome")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut bob = connect(addr, "/ws/presence");
    send(
        &mut bob,
        &json!({"type":"hello","name":"Bob","status":"browsing","activity":"Hub","open_to_coop":true,"dnd":false}),
    );
    let bob_id = receive(&mut bob, "welcome")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    send(
        &mut bob,
        &json!({"type":"status","status":"playing_solo","activity":"Mission 1","open_to_coop":true,"dnd":false}),
    );
    loop {
        let update = receive(&mut alice, "presence");
        if update["players"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == bob_id && p["status"] == "playing_solo")
        {
            break;
        }
    }
    let (_, list) = request(addr, "GET", "/api/presence", "");
    assert_eq!(
        serde_json::from_str::<Value>(&list)
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        2
    );
    send(
        &mut alice,
        &json!({"type":"invite","to_id":bob_id,"kind":"join_coop","game":"OpenCarpet2","mode":"coop","map":"Mission 1","message":"Join?"}),
    );
    let received = receive(&mut bob, "invite_received");
    assert_eq!(received["from_id"], alice_id);
    let id = received["invite_id"].as_str().unwrap();
    assert_eq!(receive(&mut alice, "invite_sent")["invite_id"], id);
    send(
        &mut bob,
        &json!({"type":"respond","invite_id":id,"accept":true}),
    );
    let a = receive(&mut alice, "invite_accepted");
    let b = receive(&mut bob, "invite_accepted");
    assert_eq!(a, b);
    let code = a["code"].as_str().unwrap();
    assert_eq!(a["invite_path"], format!("/?room={code}"));
    let (status, room) = request(addr, "GET", &format!("/api/rooms/{code}"), "");
    assert_eq!(status, 200);
    let room: Value = serde_json::from_str(&room).unwrap();
    assert_eq!(room["game"], "OpenCarpet2");
    assert_eq!(room["mode"], "coop");
    assert_eq!(room["map"], "Mission 1");
    let mut room_a = connect(addr, &format!("/ws/room/{code}"));
    let mut room_b = connect(addr, &format!("/ws/room/{code}"));
    send(&mut room_a, &json!({"type":"join","name":"Alice"}));
    receive(&mut room_a, "state");
    send(&mut room_b, &json!({"type":"join","name":"Bob"}));
    assert_eq!(
        receive(&mut room_b, "state")["roster"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    drop((alice, bob, room_a, room_b));
    server.shutdown();
}

#[test]
fn feedback_api_and_dashboard_roundtrip() {
    let directory =
        std::env::temp_dir().join(format!("lobby-feedback-integration-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    let config = LobbyConfig {
        feedback_dir: directory.clone(),
        stats_dir: directory.join("stats"),
        ..LobbyConfig::default()
    };
    let mut server = LobbyServer::bind("127.0.0.1:0", config).unwrap();
    let addr = server.local_addr();
    let (status, _) = request(addr, "OPTIONS", "/api/feedback", "");
    assert_eq!(status, 204);
    let (status, _) = request(
        addr,
        "POST",
        "/api/feedback",
        r#"{"title":" ","description":"details"}"#,
    );
    assert_eq!(status, 400);
    let (status, body) = request(addr, "POST", "/api/feedback", &json!({"author":"Alice","category":"Bug","title":"Broken","description":"Steps","context":{"tick":42}}).to_string());
    assert_eq!(status, 201);
    let saved: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(saved["id"], "fb-0001");
    assert_eq!(saved["github_queued"], false);
    let (status, body) = request(addr, "GET", "/api/feedback", "");
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap()[0]["context"]["tick"],
        42
    );
    let (status, dashboard) = request(addr, "GET", "/feedback", "");
    assert_eq!(status, 200);
    assert!(dashboard.contains("Playtest Feedback Dashboard"));
    assert!(dashboard.contains("screenshot"));
    let (_, home) = request(addr, "GET", "/", "");
    for page in [home, dashboard] {
        assert!(page.contains("github.com/odcpw/opencarpet2/issues/new?title="));
        assert!(page.contains("&amp;body="));
        assert!(page.contains(r#"target="_blank" rel="noopener noreferrer""#));
        assert!(!page.contains("{{issue_url}}"));
        assert!(!page.contains("Submit feedback"));
    }

    // Screenshot upload, serving, and traversal rejection.
    let jpeg_data_url = "data:image/jpeg;base64,/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/2wBDAQkJCQwLDBgNDRgyIRwhMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjIyMjL/wAARCAABAAEDASIAAhEBAxEB/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/xAAUAQEAAAAAAAAAAAAAAAAAAAAA/8QAFBEBAAAAAAAAAAAAAAAAAAAAAP/aAAwDAQACEQMRAD8AKwA//9k=";
    let (status, body) = request(
        addr,
        "POST",
        "/api/feedback",
        &json!({
            "author": "Bob",
            "category": "Visual / Art",
            "title": "Black sky",
            "description": "See screenshot",
            "context": {"tick": 99},
            "screenshot_data_url": jpeg_data_url
        })
        .to_string(),
    );
    assert_eq!(status, 201);
    let saved: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(saved["id"], "fb-0002");
    assert_eq!(saved["screenshot_file"], "fb-0002.jpg");
    assert_eq!(
        saved["screenshot_url"],
        "/api/feedback/screenshots/fb-0002.jpg"
    );

    let (status, body) = request(addr, "GET", "/api/feedback", "");
    assert_eq!(status, 200);
    let reports: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reports[0]["screenshot_file"], "fb-0002.jpg");

    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .write_all(b"GET /api/feedback/screenshots/fb-0002.jpg HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&raw[..sep]);
    assert!(head.starts_with("HTTP/1.1 200 OK"));
    assert!(head.contains("Content-Type: image/jpeg"));
    assert!(raw[sep + 4..].starts_with(&[0xff, 0xd8, 0xff]));

    let (status, _) = request(
        addr,
        "GET",
        "/api/feedback/screenshots/../feedback.jsonl",
        "",
    );
    assert_eq!(status, 404);
    let (status, _) = request(addr, "GET", "/api/feedback/screenshots/fb-9999.jpg", "");
    assert_eq!(status, 404);

    server.shutdown();
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn original_proxy_preserves_controller_and_checks_origin() {
    use std::net::TcpListener;
    let directory = ProfileDirectory::test("proxy");
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    let upstream_addr = upstream.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let (mut stream, _) = upstream.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut buffer = [0; 4096];
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n{}") {
            let count = stream.read(&mut buffer).unwrap();
            assert_ne!(count, 0, "upstream request ended prematurely");
            bytes.extend_from_slice(&buffer[..count]);
        }
        let request = String::from_utf8_lossy(&bytes);
        assert!(request.starts_with("POST /original-api/control HTTP/1.0\r\n"));
        assert!(request.contains("cookie: mc_original=controller"));
        assert!(request.contains(&format!("Origin: http://{upstream_addr}")));
        stream
            .write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 2\r\n\r\n{}")
            .unwrap();
    });
    let config = LobbyConfig {
        mc2_upstream: Some(format!("http://{upstream_addr}")),
        ..directory.config()
    };
    let mut server = LobbyServer::bind("127.0.0.1:0", config).unwrap();
    let (status, body) = request(
        server.local_addr(),
        "POST",
        "/api/mc2/session",
        r#"{"kind":"solo"}"#,
    );
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_str::<Value>(&body).unwrap(),
        json!({"ok":true,"sid":"default","reused":true,"active":1,"max":1})
    );
    let (_, health) = request(server.local_addr(), "GET", "/api/health", "");
    assert_eq!(
        serde_json::from_str::<Value>(&health).unwrap()["mc2_pool"],
        json!({"enabled":false,"active":0,"max":0})
    );
    let mut stream = TcpStream::connect(server.local_addr()).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream.write_all(b"POST /original-api/control HTTP/1.1\r\nHost: public.example\r\nOrigin: https://public.example\r\nCookie: mc_original=controller\r\nContent-Length: 2\r\n\r\n{}").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.0 200"));
    worker.join().unwrap();
    server.shutdown();
}

const BRIDGE_STUB: &str = r#"
import argparse, json, os, sys, time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--port", type=int, required=True)
parser.add_argument("--profile", type=Path, required=True)
parser.add_argument("--save", type=Path, required=True)
parser.add_argument("--mc2-demo", action="store_true")
args = parser.parse_args()
port, profile, save = args.port, args.profile, args.save
if profile.name == "broken":
    sys.exit(42)
ready_at = time.monotonic() + 0.15

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass
    def do_GET(self):
        if self.headers.get("Host") != f"127.0.0.1:{port}":
            self.send_error(403)
            return
        if self.path.startswith("/original-api/stream?"):
            if (self.request_version != "HTTP/1.1" or self.headers.get("Upgrade") != "websocket"
                    or self.headers.get("Origin") != f"http://127.0.0.1:{port}"
                    or self.headers.get("Cookie") != f"mc_original=control-{port}"):
                self.send_error(403)
                return
            self.wfile.write(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n" + b"\x81\x02hi")
            self.wfile.write(self.rfile.read(8))
            return
        if self.path.startswith("/original-api/slow?"):
            time.sleep(0.9)
        body = json.dumps(dict(port=port, pid=os.getpid(), profile=str(profile), path=self.path,
                               save=save.read_text() if save.exists() else None,
                               ready=time.monotonic() >= ready_at)).encode()
        self.send_response(200)
        self.send_header("Set-Cookie", f"mc_original=control-{port}; Path=/; HttpOnly")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def do_POST(self):
        if self.headers.get("Origin") != f"http://127.0.0.1:{port}" or self.headers.get("Cookie") != f"mc_original=control-{port}":
            self.send_error(403)
            return
        save.write_bytes(self.rfile.read(int(self.headers["Content-Length"])))
        self.do_GET()

HTTPServer(("127.0.0.1", port), Handler).serve_forever()
"#;

struct ProfileDirectory(std::path::PathBuf);

impl ProfileDirectory {
    fn test(label: &str) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("lobby-{label}-{}-{id}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn config(&self) -> LobbyConfig {
        LobbyConfig {
            feedback_dir: self.0.join("feedback"),
            stats_dir: self.0.join("stats"),
            ..LobbyConfig::default()
        }
    }
}

impl Drop for ProfileDirectory {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

struct PoolFixture {
    server: LobbyServer,
    profiles: ProfileDirectory,
}
impl PoolFixture {
    fn new(max: usize, idle_timeout: Duration) -> Self {
        Self::with_demo(max, idle_timeout, false)
    }

    fn with_demo(max: usize, idle_timeout: Duration, mc2_demo: bool) -> Self {
        Self::with_usage(max, idle_timeout, mc2_demo, false)
    }

    fn with_usage(max: usize, idle_timeout: Duration, mc2_demo: bool, counts: bool) -> Self {
        let base = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base_port = base.local_addr().unwrap().port();
        let profiles = ProfileDirectory::test("MC2 pool");
        let root = &profiles.0;
        let script = root.join("original_bridge.py");
        std::fs::write(&script, BRIDGE_STUB).unwrap();
        if counts {
            std::fs::create_dir(root.join("stats")).unwrap();
            std::fs::write(root.join("stats/usage-origin"), "https://pages.test\n").unwrap();
        }
        let config = LobbyConfig {
            stats_dir: root.join("stats"),
            public_url: counts.then(|| "https://hub.test".into()),
            mc2_demo,
            mc2_pool: Mc2PoolConfig {
                max,
                base_port,
                idle_timeout,
                profile_root: root.clone(),
                spawn_bin: Some("python3".into()),
                spawn_args: [
                    script.to_str().unwrap(),
                    "--port",
                    "{port}",
                    "--profile",
                    "{profile}",
                ]
                .map(str::to_owned)
                .into(),
            },
            ..LobbyConfig::default()
        };
        let server = LobbyServer::bind("127.0.0.1:0", config).unwrap();
        drop(base);
        Self { server, profiles }
    }

    fn acquire(&self, body: &Value) -> (String, bool) {
        let (status, header, body) = request_with_headers(
            self.server.local_addr(),
            "POST",
            "/api/mc2/session",
            "",
            &body.to_string(),
        );
        assert_eq!(status, 200, "{body}");
        let result: Value = serde_json::from_str(&body).unwrap();
        let sid = result["sid"].as_str().unwrap();
        assert!(header.contains(&format!(
            "Set-Cookie: mc2_session={sid}; Path=/; SameSite=Lax; HttpOnly"
        )));
        (sid.to_owned(), result["reused"].as_bool().unwrap())
    }

    fn get(&self, path: &str, headers: &str) -> (String, Value) {
        let (status, head, body) =
            request_with_headers(self.server.local_addr(), "GET", path, headers, "");
        assert_eq!(status, 200, "{body}");
        (head, serde_json::from_str(&body).unwrap())
    }
}

#[test]
fn only_an_opted_in_demo_collects_daily_totals_and_never_serves_them() {
    let post = |f: &PoolFixture, origin: &str, key: &str| {
        let headers = format!(
            "Origin: https://{origin}.test\r\nContent-Type: text/plain;charset=UTF-8\r\nX-Forwarded-For: 192.0.2.1\r\n"
        );
        request_with_headers(f.server.local_addr(), "POST", "/api/count", &headers, key).0
    };
    for (demo, counts) in [(true, false), (false, true)] {
        let f = PoolFixture::with_usage(1, Duration::from_secs(30), demo, counts);
        assert_eq!(post(&f, "pages", "first.1"), 404);
        assert!(
            !request(f.server.local_addr(), "GET", "/", "")
                .1
                .contains("data-counts=")
        );
    }
    let f = PoolFixture::with_usage(1, Duration::from_secs(30), true, true);
    let addr = f.server.local_addr();
    assert!(
        request(addr, "GET", "/", "")
            .1
            .contains("data-counts='hub'")
    );
    assert_eq!(request(addr, "GET", "/api/count", "").0, 404);
    assert_eq!(post(&f, "other", "first.1"), 403);
    assert_eq!(post(&f, "pages", "first.1/user"), 403);
    assert_eq!(post(&f, "hub", "coop.2"), 403);
    assert_eq!(post(&f, "hub", "mp.flight"), 204);
    assert_eq!(post(&f, "pages", "first.1"), 204);
    assert_eq!(post(&f, "pages", "first.1"), 204);
    let path = f.profiles.0.join("stats/usage.json");
    let until = Instant::now() + Duration::from_secs(4);
    loop {
        if let Ok(bytes) = std::fs::read(&path) {
            let days: std::collections::BTreeMap<u64, std::collections::BTreeMap<String, u64>> =
                serde_json::from_slice(&bytes).unwrap();
            let mut totals = std::collections::BTreeMap::new();
            for day in days.into_values() {
                for (key, value) in day {
                    *totals.entry(key).or_insert(0u64) += value;
                }
            }
            if json!(totals) == json!({"mp.flight": 1, "first.1": 2}) {
                break;
            }
        }
        assert!(
            Instant::now() < until,
            "expected only the accepted counters"
        );
        thread::sleep(Duration::from_millis(30));
    }
}

#[test]
fn multiplayer_demo_requires_an_existing_room_and_only_offers_demo_maps() {
    let f = PoolFixture::with_demo(1, Duration::from_secs(30), true);
    let addr = f.server.local_addr();
    assert!(
        request(addr, "GET", "/", "")
            .1
            .contains("<html data-mc2-demo ")
    );
    assert_eq!(f.get("/api/health", "").1["mc2_demo"], true);
    assert_eq!(request(addr, "OPTIONS", "/api/rooms", "").0, 204);
    for session in [
        json!({"kind":"solo", "player":"Pilot"}),
        json!({"kind":"demo", "nonce":"0123456789abcdef0123456789abcdef"}),
        json!({"kind":"coop", "room":"AB23"}),
    ] {
        assert_eq!(
            request(addr, "POST", "/api/mc2/session", &session.to_string()).0,
            403
        );
    }
    assert_eq!(f.get("/api/health", "").1["mc2_pool"]["active"], 0);
    let mut room = Value::Null;
    for (mode, map, expected) in [
        ("Co-op Campaign", "0", 400),
        ("Co-op Campaign", "6", 400),
        ("Co-op Campaign", "50", 400),
        ("Original MC2 PvP", "5", 400),
        ("Original MC2 PvP", "55", 400),
        ("pvp", "1", 400),
        ("Original MC2 PvP", "50", 201),
        ("Original MC2 PvP", "54", 201),
        ("Co-op Campaign", "1", 201),
        ("Co-op Campaign", "5", 201),
    ] {
        let payload = json!({"mode":mode,"map":map});
        let (status, body) = request(addr, "POST", "/api/rooms", &payload.to_string());
        assert_eq!(status, expected, "{payload}");
        room = serde_json::from_str(&body).unwrap();
    }
    f.acquire(&json!({"kind":"coop","room":room["code"]}));
}

#[test]
fn private_host_keeps_full_map_selection() {
    let f = PoolFixture::new(1, Duration::from_secs(30));
    let addr = f.server.local_addr();
    assert!(
        !request(addr, "GET", "/", "")
            .1
            .contains("<html data-mc2-demo ")
    );
    assert_eq!(f.get("/api/health", "").1["mc2_demo"], false);
    for payload in [
        json!({"map":"25"}),
        json!({"mode":"Original MC2 PvP","map":"59"}),
    ] {
        assert_eq!(
            request(addr, "POST", "/api/rooms", &payload.to_string()).0,
            201
        );
    }
    f.acquire(&json!({"kind":"solo","player":"Pilot"}));
}
fn open_game_stream(addr: SocketAddr, sid: &str, headers: &str) -> TcpStream {
    let mut tunnel = TcpStream::connect(addr).unwrap();
    tunnel
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(tunnel, "GET /original-api/stream?slot=1&sid={sid} HTTP/1.1\r\nHost: localhost\r\n{headers}Connection: Upgrade\r\nUpgrade: websocket\r\n\r\n").unwrap();
    let mut greeting = Vec::new();
    while !greeting.ends_with(b"\x81\x02hi") {
        let mut byte = [0];
        tunnel.read_exact(&mut byte).unwrap();
        greeting.push(byte[0]);
    }
    assert!(greeting.starts_with(b"HTTP/1.1 101 "));
    tunnel
}

#[test]
fn concurrent_solo_campaigns_route_to_isolated_profiles() {
    let f = PoolFixture::new(2, Duration::from_secs(30));
    let addr = f.server.local_addr();
    let ((alice, reused_a), (bob, reused_b)) = thread::scope(|scope| {
        let a = scope.spawn(|| f.acquire(&json!({"kind":"solo","player":"Alice"})));
        let b = f.acquire(&json!({"kind":"solo","player":"Bob"}));
        (a.join().unwrap(), b)
    });
    assert!(!reused_a && !reused_b);
    assert_ne!(alice, bob);
    assert_eq!(
        f.acquire(&json!({"kind":"solo","player":" alice "})),
        (alice.clone(), true)
    );

    let alice_cookie = format!("Cookie: other=1; mc2_session={alice}\r\n");
    let (_, a) = f.get("/original-api/status", &alice_cookie);
    let (head, b) = f.get(&format!("/mc2/?visual=repainted&sid={bob}"), &alice_cookie);
    assert_eq!(a["ready"], true);
    assert_eq!(a["profile"], f.profiles.0.join("alice").to_str().unwrap());
    assert_eq!(b["profile"], f.profiles.0.join("bob").to_str().unwrap());
    assert_ne!(a["port"], b["port"]);
    assert!(head.contains(&format!(
        "Set-Cookie: mc2_session={bob}; Path=/; SameSite=Lax; HttpOnly"
    )));
    assert!(b["path"].as_str().unwrap().starts_with("/original.html?"));
    let port = b["port"].as_u64().unwrap();
    assert!(head.contains(&format!(
        "Set-Cookie: mc_original_{bob}=control-{port}; Path=/; HttpOnly"
    )));
    let bob_ref = format!("Referer: https://localhost/mc2/?visual=repainted&sid={bob}\r\n");
    assert_eq!(
        f.get("/assets/visual-pack/pack.json", &bob_ref).1["port"],
        port
    );
    assert_eq!(
        f.get("/api/boot/catalog", &(alice_cookie.clone() + &bob_ref))
            .1["port"],
        a["port"]
    );
    assert_eq!(
        f.get("/mc2/assets/test.js", &alice_cookie).1["path"],
        "/assets/test.js"
    );

    let headers = format!(
        "Origin: https://localhost\r\nCookie: mc2_session={bob}; mc_original_{bob}=control-{port}; mc_original_{alice}=other\r\n"
    );
    assert_eq!(
        request_with_headers(addr, "POST", "/original-api/control", &headers, "mission-3").0,
        200
    );
    assert_eq!(
        f.get("/original-api/status", &bob_ref).1["save"],
        "mission-3"
    );
    assert!(f.get("/original-api/status", &alice_cookie).1["save"].is_null());
    // An upgrade must preserve both bytes prefetched with the 101 and bytes
    // sent by the browser after the handshake. The bridge checks its scoped cookie.
    let mut tunnel = open_game_stream(addr, &bob, &headers);
    let masked = [0x81, 0x82, 1, 2, 3, 4, b'o' ^ 1, b'k' ^ 2];
    tunnel.write_all(&masked).unwrap();
    let mut echo = [0; 8];
    tunnel.read_exact(&mut echo).unwrap();
    assert_eq!(echo, masked);
    drop(tunnel);
    let (status, full) = request(
        addr,
        "POST",
        "/api/mc2/session",
        r#"{"kind":"solo","player":"Carol"}"#,
    );
    assert_eq!(status, 503);
    assert!(full.contains("All MC2 campaign servers are currently in use."));
    assert_eq!(
        f.get("/api/health", "").1["mc2_pool"],
        json!({"enabled":true,"active":2,"max":2})
    );

    let (status, header, _) = request_with_headers(addr, "GET", "/mc2/", "", "");
    assert_eq!(status, 302);
    assert!(header.contains("Location: /\r\n"));
    drop(f);
    for game in [a, b] {
        let port = u16::try_from(game["port"].as_u64().unwrap()).unwrap();
        assert!(
            TcpStream::connect(("127.0.0.1", port)).is_err(),
            "bridge survived lobby shutdown"
        );
        #[cfg(target_os = "linux")]
        assert!(!std::path::Path::new(&format!("/proc/{}", game["pid"])).exists());
    }
}

#[test]
fn abandoning_a_waiting_room_frees_its_preloaded_bridge() {
    let f = PoolFixture::new(1, Duration::from_secs(30));
    let addr = f.server.local_addr();
    let (status, created) = request(
        addr,
        "POST",
        "/api/rooms",
        &json!({"name":"Waiting", "host":"Alice"}).to_string(),
    );
    assert_eq!(status, 201);
    let created: Value = serde_json::from_str(&created).unwrap();
    let code = created["code"].as_str().unwrap();
    let mut alice = connect(addr, &format!("/ws/room/{code}"));
    send(&mut alice, &json!({"type":"join","name":"Alice"}));
    receive(&mut alice, "state");
    let launch = json!({"kind":"coop", "room":code});
    let (sid, reused) = f.acquire(&launch);
    assert!(!reused);
    assert_eq!(f.acquire(&launch), (sid, true));
    drop(alice);
    let until = Instant::now() + Duration::from_secs(4);
    while f.get("/api/health", "").1["mc2_pool"]["active"] != 0 {
        assert!(Instant::now() < until, "empty room retained a bridge");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!f.acquire(&json!({"kind":"solo","player":"next"})).1);
}

#[test]
fn launched_room_releases_capacity_only_after_members_and_streams_leave() {
    let f = PoolFixture::new(1, Duration::from_secs(1800));
    let addr = f.server.local_addr();
    let (_, body) = request(
        addr,
        "POST",
        "/api/rooms",
        r#"{"name":"Round one","host":"Alice"}"#,
    );
    let room: Value = serde_json::from_str(&body).unwrap();
    let code = room["code"].as_str().unwrap();
    let path = format!("/ws/room/{code}");
    let mut host = connect(addr, &path);
    send(&mut host, &json!({"type":"join","name":"Alice"}));
    receive(&mut host, "state");
    let mut guest = connect(addr, &path);
    send(&mut guest, &json!({"type":"join","name":"Bob"}));
    receive(&mut guest, "state");
    send(&mut guest, &json!({"type":"ready","ready":true}));
    until(&mut host, |v| v["roster"][1]["ready"] == true);
    let (sid, _) = f.acquire(&json!({"kind":"coop","room":code}));
    send(&mut host, &json!({"type":"launch"}));
    receive(&mut guest, "launched");
    send(&mut host, &json!({"type":"leave"}));
    until(&mut guest, |v| {
        v["roster"].as_array().is_some_and(|r| r.len() == 1)
    });
    let (_, game) = f.get(&format!("/original-api/status?sid={sid}"), "");
    let port = game["port"].as_u64().unwrap();
    let headers = format!(
        "Origin: https://localhost\r\nCookie: mc2_session={sid}; mc_original_{sid}=control-{port}\r\n"
    );
    let stream = open_game_stream(addr, &sid, &headers);
    send(&mut guest, &json!({"type":"leave"}));
    let deadline = Instant::now() + Duration::from_secs(4);
    while f.get("/api/health", "").1["players"] != 0 {
        assert!(Instant::now() < deadline, "room still has members");
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(f.get("/api/health", "").1["mc2_pool"]["active"], 1);
    drop(stream);
    let deadline = Instant::now() + Duration::from_secs(4);
    while f.get("/api/health", "").1["mc2_pool"]["active"] != 0 {
        assert!(Instant::now() < deadline, "last stream retained the bridge");
        thread::sleep(Duration::from_millis(20));
    }
    assert!(!f.acquire(&json!({"kind":"coop","room":"AQ97"})).1);
}

#[test]
fn simultaneous_room_members_join_one_bridge() {
    let f = PoolFixture::new(1, Duration::from_secs(30));
    let ((host, reused_host), (guest, reused_guest)) = thread::scope(|scope| {
        let host =
            scope.spawn(|| f.acquire(&json!({"kind":"coop","room":"AB23","player":"Alice"})));
        let guest = f.acquire(&json!({"kind":"coop","room":"ab23","player":"Bob"}));
        (host.join().unwrap(), guest)
    });
    assert_eq!(host, guest);
    assert_ne!(reused_host, reused_guest);
    let (_, h) = f.get(&format!("/original-api/status?slot=0&sid={host}"), "");
    let (_, g) = f.get(&format!("/original-api/status?slot=1&sid={guest}"), "");
    assert_eq!(h["pid"], g["pid"]);
    assert_eq!(
        h["profile"],
        f.profiles.0.join(".rooms/coop-AB23").to_str().unwrap()
    );
    assert_eq!(f.get("/api/health", "").1["mc2_pool"]["active"], 1);
    let (_, board) = f.get("/api/leaderboard", "");
    let players = board["players"].as_array().unwrap();
    assert_eq!(players.len(), 2);
    for (p, name) in players.iter().zip(["Alice", "Bob"]) {
        assert_eq!(p["name"], name);
        assert_eq!(p["sessions_started"], 1);
        assert_eq!(p["coop_runs"], 1);
        assert_eq!(p["score"], 20);
    }
}

#[test]
fn idle_bridge_is_reaped_without_requests_and_profile_survives_respawn() {
    let f = PoolFixture::new(1, Duration::from_millis(400));
    let addr = f.server.local_addr();
    let solo = json!({"kind":"solo"});
    let (sid, _) = f.acquire(&solo);
    let (_, game) = f.get(&format!("/original-api/status?sid={sid}"), "");
    let port = u16::try_from(game["port"].as_u64().unwrap()).unwrap();
    let headers = format!(
        "Origin: http://localhost\r\nCookie: mc2_session={sid}; mc_original_{sid}=control-{port}\r\n"
    );
    assert_eq!(
        request_with_headers(addr, "POST", "/original-api/control", &headers, "mission-7").0,
        200
    );
    // Long bridge operations are active until their response finishes streaming.
    assert_eq!(
        f.get(&format!("/original-api/slow?sid={sid}"), "").1["pid"],
        game["pid"]
    );
    // Keep playing beyond one idle interval. Health checks alone must then let it expire.
    for _ in 0..4 {
        thread::sleep(Duration::from_millis(130));
        assert_eq!(
            f.get(&format!("/original-api/status?sid={sid}"), "").1["pid"],
            game["pid"]
        );
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    while f.get("/api/health", "").1["mc2_pool"]["active"] != 0 {
        assert!(
            Instant::now() < deadline,
            "background reaper did not release slot"
        );
        thread::sleep(Duration::from_millis(50));
    }
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    let (new_sid, reused) = f.acquire(&solo);
    assert!(!reused);
    assert_ne!(sid, new_sid);
    assert_eq!(
        f.get(&format!("/original-api/status?sid={new_sid}"), "").1["save"],
        "mission-7"
    );
    assert_eq!(
        request(
            addr,
            "POST",
            &format!("/original-api/control?sid={sid}"),
            ""
        )
        .0,
        409
    );
}

#[test]
fn failed_start_releases_capacity_for_next_player() {
    let f = PoolFixture::new(1, Duration::from_secs(30));
    let (status, _) = request(
        f.server.local_addr(),
        "POST",
        "/api/mc2/session",
        r#"{"kind":"solo","player":"broken"}"#,
    );
    assert_eq!(status, 502);
    assert_eq!(f.get("/api/health", "").1["mc2_pool"]["active"], 0);
    assert_eq!(leaderboard(f.server.local_addr())["players"], json!([]));
    let (sid, _) = f.acquire(&json!({"kind":"solo"}));
    let game = f.get(&format!("/original-api/status?sid={sid}"), "").1;
    let pid = game["pid"].as_u64().unwrap().to_string();
    assert!(
        std::process::Command::new("kill")
            .args(["-KILL", &pid])
            .status()
            .unwrap()
            .success()
    );
    let port = u16::try_from(game["port"].as_u64().unwrap()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(2);
    while TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
    }
    // Admission must reap a bridge that crashed after becoming ready, immediately.
    assert!(!f.acquire(&json!({"kind":"solo","player":"next"})).1);
}

fn leaderboard(addr: SocketAddr) -> Value {
    let (status, body) = request(addr, "GET", "/api/leaderboard", "");
    assert_eq!(status, 200);
    serde_json::from_str(&body).unwrap()
}

fn post_json(addr: SocketAddr, path: &str, value: &Value) -> (u16, Value) {
    let (status, body) = request(addr, "POST", path, &value.to_string());
    (status, serde_json::from_str(&body).unwrap())
}

fn watch_activity(ws: &mut WebSocket, name: &str, activity: &str) -> Value {
    let roster = receive_matching(ws, "presence", |message| {
        message["players"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == name && p["activity"] == activity)
    });
    roster["players"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap()
        .clone()
}

fn badge(player: &Value, id: &str) -> bool {
    player["badges"]
        .as_array()
        .unwrap()
        .iter()
        .any(|badge| badge["id"] == id)
}

#[test]
fn leaderboard_events_feedback_and_presence_roundtrip() {
    let directory = ProfileDirectory::test("leaderboard");
    let mut server = LobbyServer::bind("127.0.0.1:0", directory.config()).unwrap();
    let addr = server.local_addr();
    assert_eq!(leaderboard(addr), json!({"players":[],"online":[]}));
    let mut alice = connect(addr, "/ws/presence");
    send(&mut alice, &json!({"type":"hello","name":"Alice"}));
    assert!(badge(
        &watch_activity(&mut alice, "Alice", "In Lobby"),
        "pioneer"
    ));
    let mut bob = connect(addr, "/ws/presence");
    send(&mut bob, &json!({"type":"hello","name":"Bob"}));
    receive(&mut bob, "welcome");

    send(
        &mut alice,
        &json!({"type":"activity","activity":"Practicing Turns"}),
    );
    watch_activity(&mut bob, "Alice", "Practicing Turns");
    assert_eq!(
        post_json(
            addr,
            "/api/stats/event",
            &json!({"player":"alice","event":"mission_clear","mission":999})
        )
        .0,
        400
    );
    assert_eq!(post_json(addr, "/api/stats/event", &json!({"player":" alice ","event":"mission_clear","mission":7,"activity":"Mission 7 cleared"})).0, 200);
    assert!(badge(
        &watch_activity(&mut bob, "Alice", "Mission 7 cleared"),
        "campaign"
    ));
    assert_eq!(post_json(addr, "/api/feedback", &json!({"author":"ALICE","title":"Terrain seam","description":"Visible near the castle","category":"Bug"})).0, 201);
    let roster = receive_matching(&mut bob, "presence", |m| {
        m["players"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Alice" && badge(p, "bug_hunter"))
    });
    assert_eq!(roster["players"].as_array().unwrap().len(), 2);
    assert_eq!(
        post_json(
            addr,
            "/api/stats/event",
            &json!({"player":"Bob","event":"pvp_match"})
        )
        .0,
        200
    );
    assert_eq!(
        post_json(
            addr,
            "/api/stats/event",
            &json!({"player":"Bob","event":"pvp_win"})
        )
        .0,
        200
    );

    let board = leaderboard(addr);
    let ranked = &board["players"];
    assert_eq!(ranked[0]["name"], "Alice");
    assert_eq!(ranked[0]["activity"], "Mission 7 cleared");
    assert_eq!(ranked[0]["online"], true);
    assert_eq!(ranked[0]["missions_cleared"], 1);
    assert_eq!(ranked[0]["highest_mission"], 7);
    assert_eq!(ranked[0]["bug_reports"], 1);
    assert_eq!(ranked[0]["score"], 75);
    assert!(badge(&ranked[0], "bug_hunter"));
    assert_eq!(ranked[1]["pvp_matches"], 1);
    assert_eq!(ranked[1]["pvp_wins"], 1);
    assert_eq!(ranked[1]["score"], 40);
    assert_eq!(board["online"].as_array().unwrap().len(), 2);

    drop((alice, bob));
    server.shutdown();
    let server = LobbyServer::bind("127.0.0.1:0", directory.config()).unwrap();
    let reopened = leaderboard(server.local_addr());
    assert_eq!(reopened["online"], json!([]));
    assert_eq!(reopened["players"][0]["online"], false);
    assert_eq!(reopened["players"][0]["activity"], Value::Null);
    assert_eq!(reopened["players"][0]["score"], 75);
}

#[test]
fn session_and_room_activity_sync_without_leaking_private_codes() {
    let directory = ProfileDirectory::test("activity");
    let mut config = directory.config();
    // The legacy upstream is only contacted when navigating to the game.
    config.mc2_upstream = Some("http://localhost:1".into());
    let server = LobbyServer::bind("127.0.0.1:0", config).unwrap();
    let addr = server.local_addr();
    let mut alice = connect(addr, "/ws/presence");
    send(&mut alice, &json!({"type":"hello","name":"Alice"}));
    watch_activity(&mut alice, "Alice", "In Lobby");

    assert_eq!(
        post_json(
            addr,
            "/api/mc2/session",
            &json!({"kind":"solo","player":"alice"})
        )
        .0,
        200
    );
    assert!(badge(
        &watch_activity(&mut alice, "Alice", "Solo · MC2"),
        "first_flight"
    ));

    let (status, created) = post_json(
        addr,
        "/api/rooms",
        &json!({"host":"Alice","mode":"coop","public":false}),
    );
    assert_eq!(status, 201);
    let code = created["code"].as_str().unwrap();
    watch_activity(&mut alice, "Alice", "Hosting Private Room");
    let mut room = connect(addr, created["ws_path"].as_str().unwrap());
    send(&mut room, &json!({"type":"join","name":"Alice"}));
    receive(&mut room, "state");
    send(&mut room, &json!({"type":"launch"}));
    receive(&mut room, "launched");
    watch_activity(&mut alice, "Alice", "Co-op · Private Room");
    // Preparing the bridge and admitting one named player are distinct requests.
    assert_eq!(
        post_json(
            addr,
            "/api/mc2/session",
            &json!({"kind":"coop","room":code})
        )
        .0,
        200
    );
    assert_eq!(
        post_json(
            addr,
            "/api/mc2/session",
            &json!({"kind":"coop","room":code,"player":"ALICE"})
        )
        .0,
        200
    );
    assert!(badge(
        &watch_activity(&mut alice, "Alice", "Co-op · Private Room"),
        "first_flight"
    ));
    let board = leaderboard(addr);
    assert_eq!(board["players"][0]["sessions_started"], 2);
    assert_eq!(board["players"][0]["coop_runs"], 1);
    assert!(!board.to_string().contains(code));
    drop(room);
    watch_activity(&mut alice, "Alice", "In Lobby");
}

#[test]
fn gates_server_isolates_rooms_from_campaign_and_feedback() {
    let dir = ProfileDirectory::test("gates");
    for name in [
        "gates.html",
        "arena.html",
        "sim_arena_wasm.wasm",
        "other.txt",
    ] {
        std::fs::write(dir.0.join(name), "test").unwrap();
    }
    let server = LobbyServer::bind(
        "127.0.0.1:0",
        LobbyConfig {
            gates_only: true,
            web_dir: Some(dir.0.clone()),
            ..dir.config()
        },
    )
    .unwrap();
    let addr = server.local_addr();
    assert_eq!(request(addr, "GET", "/", "").0, 302);
    assert_eq!(request(addr, "GET", "/gates.html?friends=1", "").0, 200);
    for path in [
        "/other.txt",
        "/api/rooms",
        "/api/feedback",
        "/feedback",
        "/mc2/",
        "/api/leaderboard",
    ] {
        assert_eq!(request(addr, "GET", path, "").0, 403);
    }
    let create =
        |origin: &str, body: &str| request_with_headers(addr, "POST", "/api/rooms", origin, body).0;
    let body = r#"{"game":"Five Gates","mode":"coop","map":"4","public":false}"#;
    let local = "Origin: http://localhost\r\n";
    assert_eq!(create("", body), 403);
    assert_eq!(create("Origin: https://example.org\r\n", body), 403);
    assert_eq!(create(local, "{}"), 400);
    assert_eq!(create(local, &body.replace('4', "6")), 400);
    assert_eq!(create(local, body), 201);
}

#[test]
fn private_demo_tests_use_capacity_without_counting_as_players() {
    let f = PoolFixture::with_usage(2, Duration::from_secs(30), true, true);
    let addr = f.server.local_addr();
    let launch = |test: bool| {
        let (status, created) = post_json(
            addr,
            "/api/rooms",
            &json!({"public":false,"test_room":test}),
        );
        assert_eq!(status, 201);
        let mut client = connect(addr, created["ws_path"].as_str().unwrap());
        send(&mut client, &json!({"type":"join", "name":"Pilot"}));
        receive(&mut client, "state");
        send(&mut client, &json!({"type":"launch"}));
        let state = receive(&mut client, "launched");
        assert_eq!(state["room"]["test_room"].as_bool().unwrap_or(false), test);
        client
    };
    let health = || {
        serde_json::from_str::<serde_json::Value>(&request(addr, "GET", "/api/health", "").1)
            .unwrap()
    };
    let _test = launch(true);
    let first = health();
    assert_eq!(first["players"], 1);
    assert_eq!(first["demo_activity"], json!({"players":0,"matches":0}));
    let _normal = launch(false);
    let both = health();
    assert_eq!(both["players"], 2);
    assert_eq!(both["demo_activity"], json!({"players":1,"matches":1}));
    let stats = f.profiles.0.join("stats");
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let (Ok(bytes), Ok(room_bytes)) = (
            std::fs::read(stats.join("usage.json")),
            std::fs::read(stats.join("usage-rooms.json")),
        ) {
            let days: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let rooms: Vec<serde_json::Value> = serde_json::from_slice(&room_bytes).unwrap();
            assert_eq!(
                days.as_object().unwrap().values().next().unwrap()["coop.1"],
                1
            );
            assert_eq!(rooms.len(), 1);
            break;
        }
        assert!(Instant::now() < until, "usage did not flush");
        std::thread::sleep(Duration::from_millis(50));
    }
}
