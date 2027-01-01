use crate::wire;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Reply = Result<Value, String>;
type Sink = Box<dyn Fn(&str, &str, &Value) + Send + Sync>;

pub const DIALOG: &str = "a dialog opened";
pub const CLOSED: &str = "Chrome was closed";

pub struct Cdp {
    out: Mutex<TcpStream>,
    next: AtomicU64,
    pending: Mutex<HashMap<u64, (String, Sender<Reply>)>>,
    pub alive: AtomicBool,
}

pub fn http_get(port: u16, path: &str) -> std::io::Result<String> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(500))?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")?;
    let mut r = BufReader::new(s);
    let mut len = 0;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

impl Cdp {
    pub fn connect(port: u16, path: &str) -> std::io::Result<(Arc<Self>, BufReader<TcpStream>)> {
        let mut s = TcpStream::connect(("127.0.0.1", port))?;
        crate::ipc::private(&s);
        s.set_nodelay(true)?;
        write!(
            s,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dmVsYS1icm93c2VyLTAwMQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        )?;
        let mut r = BufReader::with_capacity(1 << 16, s.try_clone().inspect(crate::ipc::private)?);
        let mut first = String::new();
        r.read_line(&mut first)?;
        if !first.contains("101") {
            return Err(std::io::Error::other(format!("Chrome refused the connection: {}", first.trim())));
        }
        loop {
            let mut line = String::new();
            if r.read_line(&mut line)? == 0 || line == "\r\n" {
                break;
            }
        }
        let cdp = Self { out: Mutex::new(s), next: AtomicU64::new(1), pending: Mutex::default(), alive: AtomicBool::new(true) };
        Ok((Arc::new(cdp), r))
    }

    pub fn pump(self: &Arc<Self>, mut r: BufReader<TcpStream>, sink: Sink) {
        let me = self.clone();
        std::thread::spawn(move || {
            while let Ok(text) = me.frame(&mut r) {
                let Ok(mut v) = serde_json::from_slice::<Value>(&text) else { continue };
                if let Some(id) = v["id"].as_u64() {
                    if let Some((_, tx)) = me.pending.lock().unwrap().remove(&id) {
                        let e = v["error"]["message"].as_str().map(str::to_owned);
                        let _ = tx.send(e.map_or_else(|| Ok(v["result"].take()), Err));
                    }
                } else if let Some(m) = v["method"].as_str() {
                    let sid = v["sessionId"].as_str().unwrap_or("");
                    if m == "Page.javascriptDialogOpening" {
                        me.abort(sid, DIALOG);
                    }
                    sink(sid, m, &v["params"]);
                }
            }
            me.alive.store(false, Ordering::SeqCst);
            for (_, (_, tx)) in me.pending.lock().unwrap().drain() {
                let _ = tx.send(Err(CLOSED.into()));
            }
            sink("", "closed", &Value::Null);
        });
    }

    pub fn abort(&self, sid: &str, why: &str) {
        self.pending.lock().unwrap().retain(|_, (s, tx)| {
            let hit = s == sid;
            if hit {
                let _ = tx.send(Err(why.into()));
            }
            !hit
        });
    }

    pub fn frame(&self, r: &mut BufReader<TcpStream>) -> std::io::Result<Vec<u8>> {
        wire::message(r, |p| self.write(10, p))
    }

    fn write(&self, op: u8, data: &[u8]) {
        if self.out.lock().unwrap().write_all(&wire::pack(op, data, true)).is_err() {
            self.alive.store(false, Ordering::SeqCst);
        }
    }

    pub fn raw(&self, data: &[u8]) {
        self.write(1, data);
    }

    pub fn send(&self, sid: &str, method: &str, params: Value) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.post(id, sid, method, params);
        id
    }

    pub fn post(&self, id: u64, sid: &str, method: &str, params: Value) {
        let mut m = json!({"id": id, "method": method, "params": params});
        if !sid.is_empty() {
            m["sessionId"] = sid.into();
        }
        self.write(1, m.to_string().as_bytes());
    }

    pub fn call_for(&self, sid: &str, method: &str, params: Value, secs: u64) -> Reply {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = channel();
        self.pending.lock().unwrap().insert(id, (sid.into(), tx));
        if !self.alive.load(Ordering::SeqCst) {
            self.pending.lock().unwrap().remove(&id);
            return Err(CLOSED.into());
        }
        self.post(id, sid, method, params);
        rx.recv_timeout(Duration::from_secs(secs)).unwrap_or_else(|_| {
            self.pending.lock().unwrap().remove(&id);
            Err(format!("the page did not answer within {secs} s"))
        })
    }

    pub fn call(&self, sid: &str, method: &str, params: Value) -> Reply {
        self.call_for(sid, method, params, 20)
    }

    pub fn close(&self) {
        let _ = self.out.lock().unwrap().shutdown(Shutdown::Both);
    }
}
