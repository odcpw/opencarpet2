//! A shared TCP listener can pass each accepted stream to
//! [`SocketTransport::accept`]. Native peers send the binary protocol directly.
//! Browsers upgrade the same listener and send one protocol frame per binary
//! WebSocket message.

use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::protocol::{MAGIC, MAX_FRAME_SIZE, NetMessage, framed_len};
use crate::{TurnTransport, invalid};

const HTTP_LIMIT: usize = 8192;
const SEND_LIMIT: usize = 4 * MAX_FRAME_SIZE;
const IO_CHUNK: usize = 8192;
const CONTROL_LIMIT: usize = 125;
const WS_GUID: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub struct SocketTransport {
    inner: SocketKind,
}

enum SocketKind {
    Tcp(BufferedSocket),
    WebSocket(WebSocket),
}

impl SocketTransport {
    /// # Errors
    /// Returns an error if the stream cannot be configured for nonblocking I/O.
    pub fn tcp(stream: TcpStream) -> io::Result<Self> {
        Ok(Self {
            inner: SocketKind::Tcp(BufferedSocket::new(stream, Vec::new())?),
        })
    }

    #[must_use]
    pub fn from_websocket(socket: WebSocket) -> Self {
        Self {
            inner: SocketKind::WebSocket(socket),
        }
    }

    /// Sniffs the first four bytes, preserving them for native TCP decoding.
    /// Complete this bounded handshake before attaching the socket to the lobby
    /// pump. A listener can handle handshakes separately from the game loop.
    ///
    /// # Errors
    /// Returns an error for an invalid preface, failed upgrade, or timeout.
    pub fn accept(mut stream: TcpStream, timeout: Duration) -> io::Result<Self> {
        let deadline = handshake_deadline(&stream, timeout)?;
        let mut prefix = [0; 4];
        read_before(&mut stream, &mut prefix, deadline)?;
        match prefix {
            MAGIC => Ok(Self {
                inner: SocketKind::Tcp(BufferedSocket::new(stream, prefix.to_vec())?),
            }),
            [b'G', b'E', b'T', b' '] => Ok(Self::from_websocket(WebSocket::upgrade(
                stream, &prefix, deadline,
            )?)),
            _ => Err(invalid("unknown connection preface")),
        }
    }
}

impl TurnTransport for SocketTransport {
    fn send(&mut self, message: &NetMessage) -> io::Result<()> {
        let frame = message.encode()?;
        match &mut self.inner {
            SocketKind::Tcp(socket) => socket.queue(&frame),
            SocketKind::WebSocket(socket) => socket.send_binary(&frame),
        }
    }

    fn try_recv(&mut self) -> io::Result<Option<NetMessage>> {
        match &mut self.inner {
            SocketKind::Tcp(socket) => {
                socket.flush()?;
                let mut length = framed_len(&socket.input)?;
                if length.is_none_or(|length| socket.input.len() < length) {
                    socket.read_more()?;
                    length = framed_len(&socket.input)?;
                }
                let Some(length) = length.filter(|&length| socket.input.len() >= length) else {
                    return Ok(None);
                };
                let message = NetMessage::decode(&socket.input[..length])?;
                socket.input.drain(..length);
                Ok(Some(message))
            }
            SocketKind::WebSocket(socket) => match socket.try_recv()? {
                Some(WebSocketFrame::Binary(bytes)) => NetMessage::decode(&bytes).map(Some),
                Some(WebSocketFrame::Text(_)) => {
                    Err(invalid("lockstep uses binary WebSocket messages"))
                }
                Some(WebSocketFrame::Close(_)) if socket.socket.output.is_empty() => Err(closed()),
                _ => Ok(None),
            },
        }
    }

    fn disconnect(&mut self) {
        let socket = match &self.inner {
            SocketKind::Tcp(socket) => socket,
            SocketKind::WebSocket(socket) => &socket.socket,
        };
        let _ = socket.stream.shutdown(Shutdown::Both);
    }
}

struct BufferedSocket {
    stream: TcpStream,
    input: Vec<u8>,
    output: Vec<u8>,
    written: usize,
}

impl BufferedSocket {
    fn new(stream: TcpStream, input: Vec<u8>) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            input,
            output: Vec::new(),
            written: 0,
        })
    }

    fn queue(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.written != 0 {
            self.output.drain(..self.written);
            self.written = 0;
        }
        if bytes.len() > SEND_LIMIT - self.output.len() {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "socket send queue is full",
            ));
        }
        self.output.extend_from_slice(bytes);
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        while self.written < self.output.len() {
            match self.stream.write(&self.output[self.written..]) {
                Ok(0) => return Err(closed()),
                Ok(count) => self.written += count,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        self.output.clear();
        self.written = 0;
        Ok(())
    }

    fn read_more(&mut self) -> io::Result<()> {
        let mut bytes = [0; IO_CHUNK];
        match self.stream.read(&mut bytes) {
            Ok(0) => Err(closed()),
            Ok(count) => {
                self.input.extend_from_slice(&bytes[..count]);
                Ok(())
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                Ok(())
            }
            Err(error) => Err(error),
        }
    }
}

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, "connection closed")
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WebSocketFrame {
    Binary(Vec<u8>),
    Text(String),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close(Vec<u8>),
}

type Entropy = Box<dyn FnMut(&mut [u8]) -> io::Result<()> + Send>;

pub struct WebSocket {
    socket: BufferedSocket,
    // The accepting side never masks. A native client supplies an entropy
    // source for a fresh key per frame, including automatic control replies.
    entropy: Option<Entropy>,
    fragmented: Option<(u8, Vec<u8>)>,
    close_sent: bool,
    close_received: bool,
}

impl WebSocket {
    /// Opens a native RFC 6455 client over an already connected TCP stream.
    /// `entropy` must fill the slice from a cryptographically secure random
    /// source. Browser clients use their built-in WebSocket implementation.
    ///
    /// # Errors
    /// Returns an error for an invalid request, invalid upgrade, or I/O failure.
    pub fn connect(
        mut stream: TcpStream,
        host: &str,
        path: &str,
        timeout: Duration,
        mut entropy: impl FnMut(&mut [u8]) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        if host.is_empty()
            || !path.starts_with('/')
            || !host
                .bytes()
                .chain(path.bytes())
                .all(|byte| byte.is_ascii_graphic())
            || host.len().saturating_add(path.len()) > HTTP_LIMIT - 256
        {
            return Err(invalid("invalid WebSocket host or target"));
        }
        let deadline = handshake_deadline(&stream, timeout)?;
        let mut nonce = [0; 16];
        entropy(&mut nonce)?;
        let key = STANDARD.encode(nonce);
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        write_before(&mut stream, request.as_bytes(), deadline)?;
        let response = read_http(&mut stream, &[], deadline)?;
        let headers = Headers::parse(&response)?;
        let mut status = headers.first.split_ascii_whitespace();
        if status.next() != Some("HTTP/1.1")
            || status.next() != Some("101")
            || !headers.token("upgrade", "websocket")
            || !headers.token("connection", "upgrade")
            || headers.single("sec-websocket-accept")? != Some(websocket_accept(&key).as_str())
            || headers.single("sec-websocket-extensions")?.is_some()
            || headers.single("sec-websocket-protocol")?.is_some()
        {
            return Err(invalid("invalid WebSocket upgrade response"));
        }
        Self::new(stream, Some(Box::new(entropy)))
    }

    /// # Errors
    /// Returns an error for an invalid upgrade request or I/O failure.
    pub fn accept(stream: TcpStream, timeout: Duration) -> io::Result<Self> {
        let deadline = handshake_deadline(&stream, timeout)?;
        Self::upgrade(stream, &[], deadline)
    }

    fn upgrade(mut stream: TcpStream, prefix: &[u8], deadline: Instant) -> io::Result<Self> {
        let request = read_http(&mut stream, prefix, deadline)?;
        let headers = Headers::parse(&request)?;
        let mut line = headers.first.split_ascii_whitespace();
        if line.next() != Some("GET")
            || !line.next().is_some_and(|path| path.starts_with('/'))
            || line.next() != Some("HTTP/1.1")
            || line.next().is_some()
            || headers.single("host")?.is_none_or(str::is_empty)
            || !headers.token("upgrade", "websocket")
            || !headers.token("connection", "upgrade")
            || headers.single("sec-websocket-version")? != Some("13")
        {
            return Err(invalid("invalid WebSocket upgrade request"));
        }
        let key = headers
            .single("sec-websocket-key")?
            .ok_or_else(|| invalid("missing WebSocket key"))?;
        if key.len() != 24 || STANDARD.decode(key).map_or(true, |value| value.len() != 16) {
            return Err(invalid("invalid WebSocket key"));
        }
        let accept = websocket_accept(key);
        let response = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        write_before(&mut stream, response.as_bytes(), deadline)?;
        Self::new(stream, None)
    }

    fn new(stream: TcpStream, entropy: Option<Entropy>) -> io::Result<Self> {
        Ok(Self {
            socket: BufferedSocket::new(stream, Vec::new())?,
            entropy,
            fragmented: None,
            close_sent: false,
            close_received: false,
        })
    }

    /// # Errors
    /// Returns an error if the message exceeds the cap or cannot be queued.
    pub fn send_binary(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.send(2, bytes)
    }

    /// # Errors
    /// Returns an error if the message exceeds the cap or cannot be queued.
    pub fn send_text(&mut self, text: &str) -> io::Result<()> {
        self.send(1, text.as_bytes())
    }

    /// # Errors
    /// Returns an error if the control payload is too large or cannot be queued.
    pub fn ping(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.send(9, bytes)
    }

    /// Starts the closing handshake. Continue polling for the response.
    ///
    /// # Errors
    /// Returns an error for an invalid code, reason, or write.
    pub fn close(&mut self, code: u16, reason: &str) -> io::Result<()> {
        if reason.len() > CONTROL_LIMIT - 2 {
            return Err(invalid("WebSocket close reason too long"));
        }
        let mut bytes = Vec::from(code.to_be_bytes());
        bytes.extend(reason.as_bytes());
        validate_close(&bytes)?;
        self.send(8, &bytes)?;
        self.close_sent = true;
        Ok(())
    }

    fn send(&mut self, opcode: u8, bytes: &[u8]) -> io::Result<()> {
        if self.close_sent {
            return Err(closed());
        }
        if bytes.len() > MAX_FRAME_SIZE || (opcode >= 8 && bytes.len() > CONTROL_LIMIT) {
            return Err(invalid("WebSocket payload too large"));
        }
        let mut frame = Vec::with_capacity(bytes.len() + 14);
        frame.push(0x80 | opcode);
        let masked = u8::from(self.entropy.is_some()) << 7;
        match bytes.len() {
            0..=125 => frame
                .push(masked | u8::try_from(bytes.len()).map_err(|_| invalid("WebSocket length"))?),
            126..=65535 => {
                frame.push(masked | 0x7e);
                frame.extend(
                    u16::try_from(bytes.len())
                        .map_err(|_| invalid("WebSocket length"))?
                        .to_be_bytes(),
                );
            }
            _ => {
                frame.push(masked | 0x7f);
                frame.extend((bytes.len() as u64).to_be_bytes());
            }
        }
        if let Some(entropy) = &mut self.entropy {
            let mut key = [0; 4];
            entropy(&mut key)?;
            frame.extend(key);
            frame.extend(
                bytes
                    .iter()
                    .zip(key.iter().cycle())
                    .map(|(byte, mask)| byte ^ mask),
            );
        } else {
            frame.extend(bytes);
        }
        self.socket.queue(&frame)
    }

    /// Receives a complete message or control frame. Ping and close are
    /// answered automatically. Fragments can be interleaved with controls.
    ///
    /// # Errors
    /// Returns an error for a protocol violation, I/O failure, or closed stream.
    pub fn try_recv(&mut self) -> io::Result<Option<WebSocketFrame>> {
        self.socket.flush()?;
        if self.close_received {
            return if self.socket.output.is_empty() {
                Err(closed())
            } else {
                Ok(None)
            };
        }
        let from_client = self.entropy.is_none();
        let mut frame = Incoming::parse(&self.socket.input, from_client)?;
        if frame.is_none() {
            self.socket.read_more()?;
            frame = Incoming::parse(&self.socket.input, from_client)?;
        }
        let Some(frame) = frame else { return Ok(None) };
        let mut data = self.socket.input[frame.start..frame.end].to_vec();
        self.socket.input.drain(..frame.end);
        if let Some(key) = frame.key {
            for (byte, mask) in data.iter_mut().zip(key.iter().cycle()) {
                *byte ^= mask;
            }
        }
        match frame.opcode {
            0 => {
                let (opcode, message) = self
                    .fragmented
                    .as_mut()
                    .ok_or_else(|| invalid("unexpected WebSocket continuation"))?;
                if data.len() > MAX_FRAME_SIZE - message.len() {
                    return Err(invalid("fragmented WebSocket message exceeds cap"));
                }
                message.append(&mut data);
                if frame.fin {
                    let opcode = *opcode;
                    let data = std::mem::take(message);
                    self.fragmented = None;
                    data_frame(opcode, data).map(Some)
                } else {
                    Ok(None)
                }
            }
            1 | 2 => {
                if self.fragmented.is_some() {
                    return Err(invalid("new message during WebSocket fragmentation"));
                }
                if frame.fin {
                    data_frame(frame.opcode, data).map(Some)
                } else {
                    self.fragmented = Some((frame.opcode, data));
                    Ok(None)
                }
            }
            8 => {
                validate_close(&data)?;
                if !self.close_sent {
                    self.send(8, &data)?;
                    self.close_sent = true;
                }
                self.close_received = true;
                Ok(Some(WebSocketFrame::Close(data)))
            }
            9 => {
                if !self.close_sent {
                    self.send(10, &data)?;
                }
                Ok(Some(WebSocketFrame::Ping(data)))
            }
            10 => Ok(Some(WebSocketFrame::Pong(data))),
            _ => Err(invalid("invalid WebSocket opcode")),
        }
    }
}

fn data_frame(opcode: u8, data: Vec<u8>) -> io::Result<WebSocketFrame> {
    if opcode == 1 {
        String::from_utf8(data)
            .map(WebSocketFrame::Text)
            .map_err(|_| invalid("invalid WebSocket UTF-8"))
    } else {
        Ok(WebSocketFrame::Binary(data))
    }
}

fn validate_close(data: &[u8]) -> io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let Some((code, reason)) = data.split_first_chunk::<2>() else {
        return Err(invalid("invalid WebSocket close payload"));
    };
    if !matches!(u16::from_be_bytes(*code), 1000..=1003 | 1007..=1014 | 3000..=4999)
        || std::str::from_utf8(reason).is_err()
    {
        return Err(invalid("invalid WebSocket close code or reason"));
    }
    Ok(())
}

struct Incoming {
    opcode: u8,
    fin: bool,
    key: Option<[u8; 4]>,
    start: usize,
    end: usize,
}

impl Incoming {
    fn parse(bytes: &[u8], from_client: bool) -> io::Result<Option<Self>> {
        let Some((&[first, second], rest)) = bytes.split_first_chunk::<2>() else {
            return Ok(None);
        };
        let opcode = first & 0x0f;
        let fin = first & 0x80 != 0;
        let short_length = second & 0x7f;
        if first & 0x70 != 0
            || !matches!(opcode, 0..=2 | 8..=10)
            || (second & 0x80 != 0) != from_client
            || (opcode >= 8 && (!fin || usize::from(short_length) > CONTROL_LIMIT))
        {
            return Err(invalid("invalid WebSocket frame header"));
        }
        let (length, rest) = match short_length {
            126 => {
                let Some((bytes, rest)) = rest.split_first_chunk::<2>() else {
                    return Ok(None);
                };
                (u64::from(u16::from_be_bytes(*bytes)), rest)
            }
            127 => {
                let Some((bytes, rest)) = rest.split_first_chunk::<8>() else {
                    return Ok(None);
                };
                (u64::from_be_bytes(*bytes), rest)
            }
            length => (u64::from(length), rest),
        };
        if (short_length == 126 && length < 126)
            || (short_length == 127 && length <= 65535)
            || length > MAX_FRAME_SIZE as u64
        {
            return Err(invalid("invalid WebSocket payload length"));
        }
        let (key, payload) = if from_client {
            let Some((key, rest)) = rest.split_first_chunk::<4>() else {
                return Ok(None);
            };
            (Some(*key), rest)
        } else {
            (None, rest)
        };
        let length = usize::try_from(length).map_err(|_| invalid("WebSocket length"))?;
        if payload.len() < length {
            return Ok(None);
        }
        let start = bytes.len() - payload.len();
        Ok(Some(Self {
            opcode,
            fin,
            key,
            start,
            end: start + length,
        }))
    }
}

struct Headers<'a> {
    first: &'a str,
    fields: Vec<(&'a str, &'a str)>,
}

impl<'a> Headers<'a> {
    fn parse(bytes: &'a [u8]) -> io::Result<Self> {
        let text = std::str::from_utf8(bytes).map_err(|_| invalid("invalid HTTP headers"))?;
        let mut lines = text.split("\r\n");
        let first = lines
            .next()
            .ok_or_else(|| invalid("missing HTTP start line"))?;
        let mut fields = Vec::new();
        for line in lines.take_while(|line| !line.is_empty()) {
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| invalid("invalid HTTP header"))?;
            if name.is_empty()
                || !name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
                || value
                    .bytes()
                    .any(|byte| byte.is_ascii_control() && byte != b'\t')
            {
                return Err(invalid("invalid HTTP header"));
            }
            fields.push((name, value.trim_matches([' ', '\t'])));
        }
        Ok(Self { first, fields })
    }

    fn single(&self, name: &str) -> io::Result<Option<&'a str>> {
        let mut values = self
            .fields
            .iter()
            .filter(|(field, _)| field.eq_ignore_ascii_case(name));
        let first = values.next().map(|(_, value)| *value);
        if values.next().is_some() {
            return Err(invalid("duplicate HTTP header"));
        }
        Ok(first)
    }

    fn token(&self, name: &str, token: &str) -> bool {
        self.fields
            .iter()
            .filter(|(field, _)| field.eq_ignore_ascii_case(name))
            .any(|(_, value)| {
                value
                    .split(',')
                    .any(|value| value.trim().eq_ignore_ascii_case(token))
            })
    }
}

fn handshake_deadline(stream: &TcpStream, timeout: Duration) -> io::Result<Instant> {
    stream.set_nonblocking(false)?;
    Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| invalid("invalid handshake timeout"))
}

fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "WebSocket handshake timed out"))
}

fn read_before(stream: &mut TcpStream, mut bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        stream.set_read_timeout(Some(remaining(deadline)?))?;
        match stream.read(bytes) {
            Ok(0) => return Err(closed()),
            Ok(count) => bytes = &mut bytes[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn write_before(stream: &mut TcpStream, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        stream.set_write_timeout(Some(remaining(deadline)?))?;
        match stream.write(bytes) {
            Ok(0) => return Err(closed()),
            Ok(count) => bytes = &bytes[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn read_http(stream: &mut TcpStream, prefix: &[u8], deadline: Instant) -> io::Result<Vec<u8>> {
    let mut header = prefix.to_vec();
    while header.len() < HTTP_LIMIT {
        let mut byte = [0];
        read_before(stream, &mut byte, deadline)?;
        header.push(byte[0]);
        if header.ends_with(b"\r\n\r\n") {
            return Ok(header);
        }
    }
    Err(invalid("WebSocket upgrade headers exceed cap"))
}

fn websocket_accept(key: &str) -> String {
    let mut input = Vec::from(key.as_bytes());
    input.extend(WS_GUID);
    STANDARD.encode(sha1(&input))
}

// SHA-1 is used only for the RFC 6455 accept value. It is unrelated to content
// identity or integrity checks for the simulation.
#[allow(clippy::many_single_char_names)] // SHA-1's round registers are named a through e.
fn sha1(input: &[u8]) -> [u8; 20] {
    let mut padded = input.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend(((input.len() as u64) * 8).to_be_bytes());
    let mut state = [
        0x6745_2301_u32,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    for block in padded.as_chunks::<64>().0 {
        let mut words = [0; 80];
        for (word, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for i in 16..80 {
            words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, word) in words.into_iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5a82_7999),
                20..=39 => (b ^ c ^ d, 0x6ed9_eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
                _ => (b ^ c ^ d, 0xca62_c1d6),
            };
            let sum = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(word);
            [a, b, c, d, e] = [sum, a, b.rotate_left(30), c, d];
        }
        for (state, value) in state.iter_mut().zip([a, b, c, d, e]) {
            *state = state.wrapping_add(value);
        }
    }
    let mut digest = [0; 20];
    for (bytes, word) in digest.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *bytes = word.to_be_bytes();
    }
    digest
}
