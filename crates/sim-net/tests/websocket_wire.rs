use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use sim_input::PlayerCommand;
use sim_net::{
    TurnTransport,
    protocol::{MAX_FRAME_SIZE, NetMessage, PROTOCOL_VERSION, StateDigestFrame, TurnBatchFrame},
    websocket::{SocketTransport, WebSocket, WebSocketFrame},
};
use sim_session::TurnBatch;

const TIMEOUT: Duration = Duration::from_secs(3);
const RFC_ACCEPT: &str = "Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n";

fn connect(listener: &TcpListener) -> TcpStream {
    let stream = TcpStream::connect_timeout(&listener.local_addr().unwrap(), TIMEOUT).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
    stream.set_nodelay(true).unwrap();
    stream
}

fn wait_for<T>(mut receive: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(value) = receive() {
            return value;
        }
        assert!(Instant::now() < deadline, "socket did not produce a frame");
        thread::sleep(Duration::from_millis(1));
    }
}

// Independent browser-side handshake and RFC 6455 framing, using the RFC
// example key. No sim-net WebSocket client code constructs these bytes.
fn upgrade(stream: &mut TcpStream) {
    let host = stream.peer_addr().unwrap();
    write!(
        stream,
        "GET /room HTTP/1.1\r\nHost: {host}\r\nOrigin: http://{host}\r\n\
         Upgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .unwrap();
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0; 1];
        stream.read_exact(&mut byte).unwrap();
        header.extend(byte);
        assert!(header.len() < 1024);
    }
    let header = String::from_utf8(header).unwrap();
    assert!(header.starts_with("HTTP/1.1 101 Switching Protocols\r\n"));
    assert!(header.contains(RFC_ACCEPT));
}

fn write_masked(stream: &mut TcpStream, header: u8, payload: &[u8]) {
    let mut wire = vec![header];
    if payload.len() < 126 {
        wire.push(0x80 | u8::try_from(payload.len()).unwrap());
    } else if let Ok(length) = u16::try_from(payload.len()) {
        wire.push(0xfe);
        wire.extend(length.to_be_bytes());
    } else {
        wire.push(0xff);
        wire.extend(u64::try_from(payload.len()).unwrap().to_be_bytes());
    }
    // Fixture key, also taken from the RFC example frame.
    let key = [0x37, 0xfa, 0x21, 0x3d];
    wire.extend(key);
    wire.extend(
        payload
            .iter()
            .zip(key.into_iter().cycle())
            .map(|(byte, mask)| byte ^ mask),
    );
    stream.write_all(&wire).unwrap();
}

fn read_unmasked(stream: &mut TcpStream, expected_header: u8) -> Vec<u8> {
    let mut header = [0; 2];
    stream.read_exact(&mut header).unwrap();
    assert_eq!(header[0], expected_header);
    assert_eq!(header[1] & 0x80, 0);
    let length = match header[1] {
        126 => {
            let mut bytes = [0; 2];
            stream.read_exact(&mut bytes).unwrap();
            usize::from(u16::from_be_bytes(bytes))
        }
        127 => {
            let mut bytes = [0; 8];
            stream.read_exact(&mut bytes).unwrap();
            usize::try_from(u64::from_be_bytes(bytes)).unwrap()
        }
        len => usize::from(len),
    };
    assert!(length <= MAX_FRAME_SIZE);
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).unwrap();
    bytes
}

fn full_turn(digest: bool) -> NetMessage {
    let tick = (1 << 53) + 37;
    let batch = TurnBatch {
        commands: std::array::from_fn(|slot| {
            Some(PlayerCommand {
                opcode: -50,
                argument_1: i8::try_from(slot).unwrap(),
                argument_6: 0x1234,
                ..PlayerCommand::default()
            })
        }),
    };
    NetMessage::TurnBatch(TurnBatchFrame {
        tick,
        batch,
        digest: digest.then_some(StateDigestFrame {
            tick,
            digest: [0x5a; 32],
        }),
    })
}

#[test]
fn browser_upgrade_and_masked_binary_turn_round_trip() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut browser = connect(&listener);
    let (stream, _) = listener.accept().unwrap();
    let message = full_turn(true);
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut connection = SocketTransport::accept(stream, TIMEOUT).unwrap();
            let received = wait_for(|| connection.try_recv().unwrap());
            assert_eq!(received, message);
            connection.send(&received).unwrap();
        });
        upgrade(&mut browser);
        let framed_turn = message.encode().unwrap();
        assert_eq!(framed_turn.len(), 130);
        assert_eq!(framed_turn[3], PROTOCOL_VERSION);
        write_masked(&mut browser, 0x82, &framed_turn);
        let echo = read_unmasked(&mut browser, 0x82);
        assert_eq!(echo, framed_turn);
        assert_eq!(NetMessage::decode(&echo).unwrap(), message);
    });
}

#[test]
fn fragmented_text_and_control_frames_follow_rfc6455() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut browser = connect(&listener);
    let (stream, _) = listener.accept().unwrap();
    thread::scope(|scope| {
        scope.spawn(|| {
            let mut connection = WebSocket::accept(stream, TIMEOUT).unwrap();
            assert_eq!(
                wait_for(|| connection.try_recv().unwrap()),
                WebSocketFrame::Ping(b"ping".to_vec())
            );
            assert_eq!(
                wait_for(|| connection.try_recv().unwrap()),
                WebSocketFrame::Text("héllo".into())
            );
            connection.send_text("ready").unwrap();
            connection.ping(b"client pong").unwrap();
            assert_eq!(
                wait_for(|| connection.try_recv().unwrap()),
                WebSocketFrame::Pong(b"client pong".to_vec())
            );
            assert_eq!(
                wait_for(|| connection.try_recv().unwrap()),
                WebSocketFrame::Binary(vec![0x5a; MAX_FRAME_SIZE])
            );
            assert_eq!(
                wait_for(|| connection.try_recv().unwrap()),
                WebSocketFrame::Close(1000_u16.to_be_bytes().to_vec())
            );
        });

        upgrade(&mut browser);
        write_masked(&mut browser, 0x01, b"h\xc3");
        write_masked(&mut browser, 0x89, b"ping");
        write_masked(&mut browser, 0x80, b"\xa9llo");
        assert_eq!(read_unmasked(&mut browser, 0x8a), b"ping");
        assert_eq!(read_unmasked(&mut browser, 0x81), b"ready");
        let ping = read_unmasked(&mut browser, 0x89);
        write_masked(&mut browser, 0x8a, &ping);
        write_masked(&mut browser, 0x82, &vec![0x5a; MAX_FRAME_SIZE]);
        let close = 1000_u16.to_be_bytes();
        write_masked(&mut browser, 0x88, &close);
        assert_eq!(read_unmasked(&mut browser, 0x88), close);
    });
}

#[test]
fn compact_turn_and_bounded_versioned_frame_lengths() {
    let turn = full_turn(false);
    let bytes = turn.encode().unwrap();
    assert_eq!(bytes.len(), 98);
    assert_eq!(bytes[17], 0xff);
    assert_eq!(NetMessage::decode(&bytes).unwrap(), turn);
    assert!(NetMessage::decode(&bytes[..bytes.len() - 1]).is_err());
    assert!(NetMessage::decode(&[bytes.clone(), vec![0]].concat()).is_err());
    let mut wrong_version = bytes.clone();
    wrong_version[3] = PROTOCOL_VERSION + 1;
    assert!(NetMessage::decode(&wrong_version).is_err());
    let mut invalid_mask = bytes.clone();
    invalid_mask[17] = 0b1000_0001;
    assert!(NetMessage::decode(&invalid_mask).is_err());
}

#[test]
fn tcp_rejects_oversized_length_before_reading_the_body() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut client = connect(&listener);
    let (stream, _) = listener.accept().unwrap();
    // Declare an oversized frame using only its header.
    let mut oversized = full_turn(false).encode().unwrap()[..8].to_vec();
    oversized[4..].copy_from_slice(&u32::try_from(MAX_FRAME_SIZE).unwrap().to_be_bytes());
    client.write_all(&oversized).unwrap();
    let mut connection = SocketTransport::accept(stream, TIMEOUT).unwrap();
    let error = wait_for(|| connection.try_recv().err());
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}
