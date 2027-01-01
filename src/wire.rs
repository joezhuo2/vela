use crate::codec;
use std::collections::HashMap;
use std::io::{BufRead, Error, ErrorKind, Read, Result, Write};

const LIMIT: u64 = 256 << 20;

pub struct Request {
    pub method: String,
    pub path: String,
    pub head: HashMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn read(r: &mut impl BufRead) -> Result<Self> {
        let mut r = r.take(64 << 10);
        let mut line = String::new();
        r.read_line(&mut line)?;
        let mut first = line.split(' ');
        let (method, path) = (first.next().unwrap_or("").to_owned(), first.next().unwrap_or("").to_owned());
        let mut head = HashMap::new();
        loop {
            let mut l = String::new();
            r.read_line(&mut l)?;
            if !l.ends_with('\n') {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            let Some((k, v)) = l.trim_end().split_once(':') else { break };
            head.insert(k.to_lowercase(), v.trim().to_owned());
        }
        let n: u64 = head.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
        if n > 16 << 20 || head.contains_key("transfer-encoding") {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut body = vec![0; n as usize];
        r.set_limit(n);
        r.read_exact(&mut body)?;
        Ok(Self { method, path, head, body })
    }

    pub fn head(&self, k: &str) -> &str {
        self.head.get(k).map_or("", String::as_str)
    }
}

pub fn respond(w: &mut impl Write, code: &str, head: &str, body: &str) -> Result<()> {
    write!(w, "HTTP/1.1 {code}\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
}

pub fn accept(key: &str) -> String {
    codec::encode(&codec::sha1(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

pub fn message(r: &mut impl Read, pong: impl Fn(&[u8])) -> Result<Vec<u8>> {
    let mut msg = Vec::new();
    loop {
        let mut h = [0u8; 2];
        r.read_exact(&mut h)?;
        let len = match h[1] & 127 {
            126 => {
                let mut b = [0; 2];
                r.read_exact(&mut b)?;
                u64::from(u16::from_be_bytes(b))
            }
            127 => {
                let mut b = [0; 8];
                r.read_exact(&mut b)?;
                u64::from_be_bytes(b)
            }
            n => u64::from(n),
        };
        if len + msg.len() as u64 > LIMIT {
            return Err(Error::other("message too large"));
        }
        let mut mask = [0; 4];
        if h[1] & 128 != 0 {
            r.read_exact(&mut mask)?;
        }
        let at = msg.len();
        msg.resize(at + len as usize, 0);
        r.read_exact(&mut msg[at..])?;
        if mask != [0; 4] {
            for (i, b) in msg[at..].iter_mut().enumerate() {
                *b ^= mask[i % 4];
            }
        }
        match h[0] & 15 {
            8 => return Err(ErrorKind::ConnectionAborted.into()),
            op @ (9 | 10) => {
                if op == 9 {
                    pong(&msg[at..]);
                }
                msg.truncate(at);
                continue;
            }
            _ => {}
        }
        if h[0] & 128 != 0 {
            return Ok(msg);
        }
    }
}

pub fn pack(op: u8, data: &[u8], client: bool) -> Vec<u8> {
    let bit = if client { 128 } else { 0 };
    let mut b = Vec::with_capacity(data.len() + 14);
    b.push(128 | op);
    match data.len() {
        n if n < 126 => b.push(bit | n as u8),
        n if n < 65536 => {
            b.push(bit | 126);
            b.extend((n as u16).to_be_bytes());
        }
        n => {
            b.push(bit | 127);
            b.extend((n as u64).to_be_bytes());
        }
    }
    if client {
        b.extend([0; 4]);
    }
    b.extend(data);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames() {
        for n in [0, 5, 126, 70_000] {
            let data = vec![b'x'; n];
            for client in [true, false] {
                assert_eq!(message(&mut pack(1, &data, client).as_slice(), |_| {}).unwrap(), data);
            }
        }
        let masked = [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58];
        assert_eq!(message(&mut masked.as_slice(), |_| {}).unwrap(), b"Hello");
        let mut two = vec![1, 2, b'a', b'b'];
        two.extend(pack(9, b"hi", false));
        two.extend([0x80, 1, b'c']);
        let pinged = std::cell::RefCell::new(vec![]);
        assert_eq!(message(&mut two.as_slice(), |p| pinged.borrow_mut().extend_from_slice(p)).unwrap(), b"abc");
        assert_eq!(*pinged.borrow(), b"hi");
    }

    #[test]
    fn requests() {
        let q = Request::read(&mut b"POST /mcp HTTP/1.1\r\nHost: a\r\nContent-Length: 3\r\n\r\nabcd".as_slice()).unwrap();
        assert_eq!((q.method.as_str(), q.path.as_str(), q.head("host"), q.body.as_slice()), ("POST", "/mcp", "a", b"abc".as_slice()));
        assert!(Request::read(&mut b"POST / HTTP/1.1\r\nContent-Length: 99999999\r\n\r\n".as_slice()).is_err());
        assert!(Request::read(&mut b"GET / HTTP/1.1\r\nHost".as_slice()).is_err());
    }
}
