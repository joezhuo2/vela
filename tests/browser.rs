use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

fn serve() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut b = [0; 4096];
                let mut q = String::new();
                loop {
                    let n = s.read(&mut b).unwrap_or(0);
                    q += &String::from_utf8_lossy(&b[..n]);
                    let size = q.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    if n == 0 || q.split_once("\r\n\r\n").is_some_and(|(_, body)| body.len() >= size) {
                        break;
                    }
                }
                if q.split(' ').nth(1).is_some_and(|p| p.starts_with("/auth")) {
                    return auth(&mut s, &q);
                }
                let path = q.split(' ').nth(1).unwrap_or("/").split('?').next().unwrap_or("").trim_start_matches('/').to_owned();
                let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/site").join(&path);
                let (code, body) = std::fs::read(&file).map_or((404, b"missing".to_vec()), |b| (200, b));
                let kind = if path.ends_with(".html") { "text/html; charset=utf-8" } else { "text/csv" };
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(&body);
            });
        }
    });
    port
}

static PHONE: AtomicBool = AtomicBool::new(false);
static HIT: AtomicBool = AtomicBool::new(false);

fn auth(s: &mut TcpStream, q: &str) {
    let path = q.split(' ').nth(1).unwrap();
    let body = q.split_once("\r\n\r\n").map_or("", |x| x.1);
    let has = |c: &str| q.lines().any(|l| l.to_lowercase().starts_with("cookie:") && l.contains(c));
    let page = |t: &str, b: &str| ("200 OK", String::new(), format!("<!doctype html><title>{t}</title><h1>{t}</h1>{b}"));
    let go = |to: &str, set: &str| ("303 See Other", format!("Location: {to}\r\n{set}"), String::new());
    let kind = if path.contains("short") { "short" } else { "long" };
    let form = format!("<form method=post action=/auth/{kind}><label>User <input name=u></label><label>Password <input name=p type=password></label><button>Sign in</button></form>");
    let (code, head, body) = match path {
        "/auth/check" if has("half=1") => go("/auth/code", ""),
        "/auth/phone" => {
            PHONE.store(true, Relaxed);
            page("ok", "")
        }
        "/auth/hit" => {
            HIT.store(true, Relaxed);
            page("Hit", "<p>Private words</p>")
        }
        "/auth/ok" => page(if PHONE.load(Relaxed) { "yes" } else { "no" }, ""),
        "/auth/approve" if PHONE.load(Relaxed) => go("/auth/account", "Set-Cookie: long=1; Max-Age=86400; Path=/\r\n"),
        "/auth/code" => page("Enter your code", "<label>Code <input autocomplete=one-time-code></label><script>setInterval(async()=>{if((await(await fetch('/auth/ok')).text()).includes('yes'))location='/auth/approve'},300)</script>"),
        "/auth/account" if has("long=1") || has("short=1") => page("Account of ada", "<p>Balance 42</p><a href=/auth/out>Sign out</a>"),
        "/auth/account" => go("/auth/long", ""),
        _ if body == "u=ada&p=test-pass-1" && kind == "long" => go("/auth/check", "Set-Cookie: half=1; Path=/\r\n"),
        _ if body == "u=ada&p=test-pass-1" => go("/auth/account", "Set-Cookie: short=1; Path=/\r\n"),
        _ if !body.is_empty() => page("Sign in", &format!("<p>Wrong password</p>{form}")),
        _ => page("Sign in", &form),
    };
    let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: text/html\r\n{head}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
}

struct Agent {
    p: Child,
    i: ChildStdin,
    o: Receiver<String>,
    home: PathBuf,
    port: u16,
    n: u64,
}

impl Agent {
    fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("vela-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        Self::at(home, serve())
    }

    fn at(home: PathBuf, port: u16) -> Self {
        let mut p = Command::new(env!("CARGO_BIN_EXE_vela"))
            .arg("mcp")
            .env("VELA_HOME", &home)
            .env("VELA_NO_APP", "1")
            .env("VELA_TEST_WINDOW", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (i, out) = (p.stdin.take().unwrap(), p.stdout.take().unwrap());
        let (tx, o) = channel();
        std::thread::spawn(move || BufReader::new(out).lines().map_while(Result::ok).try_for_each(|l| tx.send(l)));
        let mut a = Self { p, i, o, home, port, n: 0 };
        let r = a.rpc("initialize", json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": "test"}}));
        assert_eq!(r["result"]["serverInfo"]["name"], "vela");
        a
    }

    fn send(&mut self, method: &str, params: Value) -> u64 {
        self.n += 1;
        writeln!(self.i, "{}", json!({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params})).unwrap();
        self.n
    }

    fn read(&mut self) -> Value {
        serde_json::from_str(&self.o.recv_timeout(Duration::from_secs(40)).expect("no answer")).unwrap()
    }

    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.send(method, params);
        self.read()
    }

    fn call(&mut self, tool: &str, args: Value) -> (bool, String) {
        let r = self.rpc("tools/call", json!({"name": tool, "arguments": args}));
        let c = r["result"]["content"].as_array().unwrap();
        (r["result"]["isError"] == false, c.last().unwrap()["text"].as_str().unwrap().to_owned())
    }

    fn open(&mut self, page: &str) -> String {
        self.open_on("127.0.0.1", page)
    }

    fn open_on(&mut self, host: &str, page: &str) -> String {
        let url = format!("http://{host}:{}/{page}", self.port);
        let (ok, t) = self.call("open", json!({"url": url}));
        assert!(ok, "{t}");
        t
    }

    fn act(&mut self, steps: Value) -> (bool, String) {
        self.call("act", json!({"steps": steps}))
    }

    fn good(&mut self, steps: Value, want: &str) -> String {
        let (ok, t) = self.act(steps);
        assert!(ok && t.contains(want), "wanted {want:?} in:\n{t}");
        t
    }

    fn app(&self) -> App {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(self.home.join("hub.json")).unwrap()).unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", v["port"].as_u64().unwrap() as u16)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        writeln!(s, "{}\n{}", v["token"].as_str().unwrap(), json!({"cmd": "watch"})).unwrap();
        App { r: BufReader::new(s.try_clone().unwrap()), s }
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = Command::new(env!("CARGO_BIN_EXE_vela")).arg("stop").env("VELA_HOME", &self.home).output();
        let _ = self.p.kill();
        let _ = self.p.wait();
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.home).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
}

struct App {
    r: BufReader<TcpStream>,
    s: TcpStream,
}

impl App {
    fn until(&mut self, f: impl Fn(&Value) -> bool) -> Value {
        loop {
            let mut l = String::new();
            assert!(self.r.read_line(&mut l).unwrap() > 0);
            let v = serde_json::from_str(&l).unwrap();
            if f(&v) {
                return v;
            }
        }
    }

    fn send(&mut self, v: Value) {
        writeln!(self.s, "{v}").unwrap();
    }

    fn answer(&mut self, yes: bool, always: bool) -> Value {
        let a = self.until(|v| v["asks"].as_array().is_some_and(|a| !a.is_empty()))["asks"][0].clone();
        self.send(json!({"cmd": "answer", "ask": a["id"], "yes": yes, "always": always}));
        self.until(|v| v["asks"].as_array().is_some_and(Vec::is_empty));
        a
    }
}

#[test]
fn forms() {
    let mut a = Agent::new("forms");
    let t = a.open("form.html");
    assert!(t.contains("[e3 textbox Full name; required]") && t.contains("radio Pro plan; unchecked") && !t.contains("Tiny hidden") && !t.contains("Screen reader only"), "{t}");
    a.good(
        json!([
            {"do": "fill", "on": "e3", "text": "Ada Lovelace"},
            {"do": "fill", "on": "Phone", "text": "4165551234"},
            {"do": "select", "on": "Country", "text": "canada"},
            {"do": "check", "on": "Pro plan"},
            {"do": "check", "on": "I agree"},
            {"do": "fill", "on": "Start", "text": "2026-02-03"},
            {"do": "fill", "on": "Notes", "text": "a long note ".repeat(12).trim()},
            {"do": "fill", "on": "Bio", "text": "Hi é there"},
            {"do": "fill", "on": "Search city", "text": "par"},
            {"do": "click", "on": "option \"Paris\""},
            {"do": "click", "on": "Save profile"}
        ]),
        "\"name\":\"Ada Lovelace\",\"phone\":\"(416) 555-1234\",\"country\":\"ca\",\"plan\":\"pro\",\"terms\":\"on\",\"start\":\"2026-02-03\"",
    );
    a.good(json!([{"do": "fill", "on": "Full name", "text": "Bob"}, {"do": "uncheck", "on": "I agree"}]), "textbox Full name = \"Bob\"");
    let (ok, t) = a.act(json!([{"do": "select", "on": "Country", "text": "Mars"}]));
    assert!(!ok && t.contains("Canada | United States"), "{t}");
    let (ok, t) = a.act(json!([{"do": "fill", "on": "Password", "text": "hunter2"}]));
    assert!(ok && !t.contains("hunter2"), "{t}");
    let log = std::fs::read_dir(a.home.join("logs")).unwrap().flatten().map(|f| std::fs::read_to_string(f.path()).unwrap()).collect::<String>();
    assert!(log.contains("Ada Lovelace") && !log.contains("hunter2"));
}

#[test]
fn moving_covered_and_redrawn() {
    let mut a = Agent::new("hard");
    a.open("hard.html");
    let (ok, t) = a.act(json!([{"do": "click", "on": "Start job"}]));
    assert!(!ok && t.contains("covered by") && t.contains("cookies"), "{t}");
    a.good(json!([{"do": "click", "on": "Accept all"}, {"do": "click", "on": "Start job"}, {"do": "click", "on": "Moving"}]), "Started moved");
    a.good(json!([{"do": "click", "on": "Later"}, {"do": "click", "on": "Add 2"}, {"do": "click", "on": "Add 3"}]), "count 5");
    a.good(json!([{"do": "click", "on": "Open 3"}]), "opened 3");
    a.good(json!([{"do": "click", "on": "Bottom button"}]), "Bottom");
    a.good(json!([{"do": "click", "on": "Slow"}]), "Slow done");
    std::thread::sleep(Duration::from_millis(900));
    a.good(json!([{"do": "click", "on": "e4"}]), "count 6");
}

#[test]
fn frames_and_shadow() {
    let mut a = Agent::new("frames");
    a.open("frames.html");
    let t = a.good(
        json!([{"do": "fill", "on": "Code", "text": "x9"}, {"do": "click", "on": "Check code"}, {"do": "click", "on": "Deep"}, {"do": "click", "on": "Shadow button"}]),
        "Shadow clicked",
    );
    assert!(t.contains("Code is x9") && t.contains("Deep done"), "{t}");
    let (_, t) = a.call("look", json!({"find": "check code"}));
    let r = t.split('[').nth(1).unwrap().split(' ').next().unwrap().to_owned();
    assert!(r.starts_with('f'), "{t}");
    a.good(json!([{"do": "fill", "on": "Code", "text": "z1"}, {"do": "click", "on": r}]), "Code is z1");
}

#[test]
fn reading_scripts() {
    let mut a = Agent::new("reading");
    let page = a.open("list.html");
    assert!(page.contains("star-rating Three"), "{page}");
    let mut js = |code: &str| a.call("look", json!({"js": code}));
    let (ok, t) = js("[...document.querySelectorAll('.item')].filter(e => e.querySelector('.Five')).map(e => e.querySelector('h3').innerText).join('|')");
    assert!(ok && t.contains("Book 4|Book 9") && t.contains("<page-"), "{t}");
    let (ok, t) = js("const n = document.querySelectorAll('.item').length; return {n}");
    assert!(ok && t.contains("{\"n\":30}"), "{t}");
    for bad in ["document.querySelector('button').click()", "document.title = 'x'", "fetch('/list.html')", "localStorage.setItem('a', 'b')", "location.href = '/form.html'", "document.body.remove()"] {
        let (ok, t) = js(bad);
        assert!(!ok && t.contains("only read"), "{bad}: {t}");
    }
    let (ok, t) = js("document.title");
    assert!(ok && t.contains("Books"), "{t}");
    let (ok, t) = js("nope.x");
    assert!(!ok && t.contains("nope is not defined"), "{t}");
}

#[test]
fn awkward_sites() {
    let mut a = Agent::new("awkward");
    let page = a.open("awkward.html");
    assert!(page.matches("hover for more]").count() == 2 && !page.contains("Secret menu"), "{page}");
    a.good(json!([{"do": "fill", "on": "Quantity", "text": "3"}]), "Quantity = \"3\"");
    a.good(json!([{"do": "fill", "on": "Born", "text": "10 Dec 1995"}]), "Born = \"10 Dec 1995\"");
    let e = page.split("[e").find(|l| l.contains("hover for more]")).unwrap().split(' ').next().unwrap();
    a.good(json!([{"do": "hover", "on": format!("e{e}")}]), "Secret menu");
    let (_, t) = a.act(json!([{"do": "fill", "on": "Born", "text": ""}]));
    assert!(t.contains("went blank"), "{t}");
    let page = a.open("late.html");
    assert!(page.contains("Second try"), "{page}");
}

#[test]
fn any_target_and_repeats() {
    let mut a = Agent::new("targets");
    let page = a.open("more.html");
    assert!(page.contains("draggable Drag me]") && page.contains("(fa-star) x2 (fa-star-o)"), "{page}");
    a.good(json!([{"do": "double_click", "on": "pay rent"}]), "editing");
    a.good(json!([{"do": "right_click", "on": "#said"}]), "menu");
    a.good(json!([{"do": "drag", "on": "draggable \"Drag me\"", "to": "Drop here"}]), "Dropped!");
    a.good(json!([{"do": "click", "on": "More", "to": "gone"}]), "clicked 7 times until it was gone");
    a.good(json!([{"do": "scroll", "text": "end"}]), "nothing more loads");
    let (_, t) = a.call("look", json!({"js": "l.children.length + ' rows, ' + feed.children.length + ' posts'"}));
    assert!(t.contains("21 rows, 5 posts"), "{t}");
    let (ok, t) = a.act(json!([{"do": "click", "on": "button \"pay rent\""}]));
    assert!(!ok, "{t}");
}

#[test]
fn live_picture_of_still_pages() {
    let mut a = Agent::new("live");
    a.open("list.html");
    let (ok, t) = a.call("open", json!({"url": format!("http://localhost:{}/form.html", a.port), "session": "second"}));
    assert!(ok, "{t}");
    std::thread::sleep(Duration::from_millis(1200));
    let mut app = a.app();
    app.send(json!({"cmd": "view", "session": null}));
    let st = app.until(|v| v["ev"] == "state");
    let names: Vec<Value> = st["sessions"].as_array().unwrap().iter().map(|s| s["name"].clone()).collect();
    assert_eq!(names.len(), 2);
    for n in names.iter().chain(&names) {
        app.send(json!({"cmd": "view", "session": n}));
        let f = app.until(|v| v["ev"] == "frame" && v["session"] == *n);
        assert!(f["data"].as_str().unwrap().len() > 2000);
    }
}

#[test]
fn logins() {
    let mut a = Agent::new("login");
    let page = a.open_on("shop.localhost", "auth/account");
    assert!(page.contains("asks for a sign-in") && page.contains("Password"), "{page}");
    let mut app = a.app();
    let fill = |a: &mut Agent, p: &str| a.send("tools/call", json!({"name": "act", "arguments": {"steps": [{"do": "fill", "on": "User", "text": "ada"}, {"do": "fill", "on": "Password", "text": p, "to": "enter"}]}}));
    fill(&mut a, "test-pass-1");
    assert_eq!(app.answer(false, false)["kind"], "password");
    assert!(a.read().to_string().contains("said no"));
    fill(&mut a, "nope");
    app.answer(true, false);
    let t = a.read().to_string();
    assert!(t.contains("Wrong password"), "{t}");
    fill(&mut a, "test-pass-1");
    app.answer(true, false);
    let t = a.read().to_string();
    assert!(t.contains("Enter your code") && t.contains("asks for a sign-in"), "{t}");
    a.send("tools/call", json!({"name": "user", "arguments": {"ask": "Enter the code"}}));
    let v = app.until(|v| v["sessions"][0]["held"] == "Enter the code");
    let name = v["sessions"][0]["name"].clone();
    app.send(json!({"cmd": "take", "session": name}));
    let mut phone = TcpStream::connect(("127.0.0.1", a.port)).unwrap();
    write!(phone, "GET /auth/phone HTTP/1.1\r\n\r\n").unwrap();
    let _ = phone.read(&mut [0; 64]);
    std::thread::sleep(Duration::from_secs(2));
    app.send(json!({"cmd": "release", "session": name}));
    let t = a.read().to_string();
    assert!(t.contains("Account of ada") && t.contains("Balance 42"), "{t}");
    let log = std::fs::read_dir(a.home.join("logs")).unwrap().flatten().map(|f| std::fs::read_to_string(f.path()).unwrap_or_default()).collect::<String>();
    assert!(log.contains("Password") && !log.contains("test-pass-1"), "{log}");

    let at = |a: &Agent, p: &str| format!("http://shop.localhost:{}/{p}", a.port);
    let u = at(&a, "auth/account");
    let (_, t) = a.call("open", json!({"url": u, "session": "other"}));
    assert!(t.contains("Balance 42"), "{t}");
    let (_, t) = a.call("open", json!({"url": u, "session": "alone", "isolated": true}));
    assert!(t.contains("Password") && !t.contains("Balance"), "{t}");

    let u2 = format!("http://bank.localhost:{}/auth/short", a.port);
    a.call("open", json!({"url": u2, "session": "bank"}));
    a.send("tools/call", json!({"name": "act", "arguments": {"session": "bank", "steps": [{"do": "fill", "on": "User", "text": "ada"}, {"do": "fill", "on": "Password", "text": "test-pass-1", "to": "enter"}]}}));
    app.answer(true, false);
    assert!(a.read().to_string().contains("Balance 42"));
    drop(app);
    Command::new(env!("CARGO_BIN_EXE_vela")).arg("stop").env("VELA_HOME", &a.home).output().unwrap();
    std::thread::sleep(Duration::from_millis(800));
    let (_, t) = a.call("open", json!({"url": u, "session": "later"}));
    assert!(t.contains("Balance 42"), "lasting login lost: {t}");
    let (_, t) = a.call("open", json!({"url": u2.replace("short", "account"), "session": "later2"}));
    assert!(t.contains("Balance 42"), "session login lost: {t}");
    let pages = |a: &Agent| {
        let c: Value = serde_json::from_str(&std::fs::read_to_string(a.home.join("chrome.json")).unwrap()).unwrap();
        let mut s = TcpStream::connect(("127.0.0.1", c["port"].as_u64().unwrap() as u16)).unwrap();
        write!(s, "GET /json/list HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let (mut t, mut b) = (String::new(), [0; 4096]);
        while let Ok(n @ 1..) = s.read(&mut b) {
            t += &String::from_utf8_lossy(&b[..n]);
        }
        (t.matches("\"type\": \"page\"").count(), c["pid"].as_u64().unwrap(), t)
    };
    let (n, pid, t) = pages(&a);
    assert_eq!(n, 2, "after a stop: {t}");
    Command::new("taskkill").args(["/F", "/T", "/PID", &pid.to_string()]).output().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let (_, t) = a.call("open", json!({"url": u2.replace("short", "account"), "session": "after"}));
    assert!(t.contains("Balance 42"), "login lost after a crash: {t}");
    std::thread::sleep(Duration::from_secs(1));
    let (n, _, t) = pages(&a);
    assert_eq!(n, 1, "after a crash: {t}");
}

#[test]
fn your_own_browser() {
    let mut a = Agent::new("own");
    let port = a.port;
    let at = |h: &str, p: &str| format!("http://{h}.localhost:{port}/{p}");
    let (shop, bank) = (at("shop", "form.html"), at("bank", "list.html"));
    let hop = format!("http://127.0.0.1:{}/hop.html?{bank}", a.port);
    let status = |a: &Agent| -> Value {
        let out = Command::new(env!("CARGO_BIN_EXE_vela")).arg("status").env("VELA_HOME", &a.home).output().unwrap();
        serde_json::from_slice(&out.stdout).unwrap()
    };
    a.call("tabs", json!({}));
    let mut app = a.app();
    app.send(json!({"cmd": "browse", "url": shop}));
    app.until(|v| v["yours"] == 1);
    app.send(json!({"cmd": "browse", "url": bank}));
    app.until(|v| v["yours"] == 2);

    let open = |a: &mut Agent, url: &str| a.send("tools/call", json!({"name": "open", "arguments": {"url": url}}));
    open(&mut a, &shop);
    let q = app.answer(false, false);
    assert!(q["kind"] == "login" && q["site"] == "shop.localhost", "{q}");
    assert!(a.read().to_string().contains("said no"));
    open(&mut a, &shop);
    app.answer(true, false);
    assert!(a.read().to_string().contains("Full name"));
    let (ok, t) = a.call("open", json!({"url": shop}));
    assert!(ok && t.contains("Search city"), "asked twice: {t}");
    let (ok, t) = a.call("open", json!({"url": bank, "session": "alone", "isolated": true}));
    assert!(ok && t.contains("Books"), "{t}");

    a.call("open", json!({"url": hop}));
    a.good(json!([{"do": "click", "on": "Go"}]), "bank.localhost was stopped");
    let (_, t) = a.call("look", json!({}));
    assert!(t.contains("Go") && !t.contains("Book"), "{t}");
    app.send(json!({"cmd": "settings", "settings": {"block": ["bad.localhost"]}}));
    app.until(|v| v["settings"]["block"][0] == "bad.localhost");
    for (host, why) in [("bank", "bank.localhost was stopped"), ("bad", "does not allow")] {
        for on in ["Go", "Script", "Sized", "Post"] {
            a.call("open", json!({"url": format!("http://127.0.0.1:{}/hop.html?new?{}", a.port, at(host, "auth/hit")), "new_tab": true}));
            let t = a.good(json!([{"do": "click", "on": format!("#{}", on.to_lowercase())}]), why);
            let (_, u) = a.call("look", json!({}));
            assert!(!t.contains("Private") && !u.contains("Private") && !HIT.load(Relaxed), "{host} {on}: {t}\n{u}");
        }
    }
    app.send(json!({"cmd": "browse", "url": bank.replace("list", "more")}));
    app.until(|v| v["yours"] == 3);

    let st = status(&a);
    std::thread::sleep(Duration::from_millis(1500));
    Command::new("taskkill").args(["/F", "/PID", &st["hub_pid"].to_string()]).output().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    a.call("tabs", json!({}));
    let mut app = a.app();
    app.send(json!({"cmd": "browse", "url": ""}));
    app.until(|v| v["yours"] == 3);
    std::thread::sleep(Duration::from_secs(24));
    let now = status(&a);
    assert_eq!(now["chrome_pid"], st["chrome_pid"], "closed or doubled while in use");

    drop(app);
    Command::new(env!("CARGO_BIN_EXE_vela")).arg("stop").env("VELA_HOME", &a.home).output().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    a.call("tabs", json!({}));
    let mut app = a.app();
    app.send(json!({"cmd": "browse", "url": ""}));
    app.send(json!({"cmd": "browse", "url": ""}));
    app.until(|v| v["yours"] == 3);
    std::thread::sleep(Duration::from_millis(1500));
    let saved: Value = serde_json::from_str(&std::fs::read_to_string(a.home.join("browser.json")).unwrap()).unwrap();
    assert_eq!(saved["tabs"], json!([shop, bank, bank.replace("list", "more")]), "{saved}");
}

#[test]
fn human_checks() {
    let mut a = Agent::new("wall");
    let page = a.open_on("shop.localhost", "wall.html?3");
    assert!(page.contains("Real page") && !page.contains("human check"), "{page}");
    let page = a.open_on("shop.localhost", "wall.html?no");
    assert!(page.contains("refused the browser"), "{page}");
    let page = a.open_on("shop.localhost", "wall.html?form");
    assert!(page.contains("a form here has a human check") && page.contains("Comment"), "{page}");
    let page = a.open_on("shop.localhost", "wall.html?splash");
    assert!(page.contains("Email") && page.contains("asks for a sign-in"), "{page}");
    let page = a.open_on("shop.localhost", "wall.html?11");
    assert!(page.contains("wants a human check"), "{page}");
    let (ok, t) = a.call("look", json!({}));
    assert!(ok && t.contains("Real page"), "{t}");
}

#[test]
fn dialogs_tabs_and_files() {
    let mut a = Agent::new("shop");
    let t = a.open("shop.html");
    assert!(t.contains("Warning: this page has text") && t.contains("Red mug | $12 | [e1 button Add to cart]"), "{t}");
    let (ok, t) = a.act(json!([{"do": "click", "on": "Add to cart"}]));
    assert!(!ok && t.contains("2 things match"), "{t}");
    a.good(json!([{"do": "click", "on": "Open dialog"}]), "A dialog is open");
    a.good(json!([{"do": "click", "on": "Medium"}]), "Size M");
    a.good(json!([{"do": "click", "on": "Greet"}]), "Hello there");
    a.good(json!([{"do": "click", "on": "Clean up"}]), "confirm dialog: \"Delete everything?\"");
    a.good(json!([{"do": "dialog", "text": "dismiss"}]), "Kept");
    a.good(json!([{"do": "click", "on": "Clean up"}, {"do": "dialog", "text": "accept"}]), "Deleted");
    a.good(json!([{"do": "click", "on": "Get file"}, {"do": "wait", "text": "1"}]), "data.csv finished");
    let f = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
    a.good(json!([{"do": "upload", "on": "Resume", "text": f}]), "Cargo.toml");
    a.good(json!([{"do": "click", "on": "Open form in new tab"}]), "Sign up");
    let (_, t) = a.call("tabs", json!({}));
    assert!(t.contains("2* Form"), "{t}");
    let (_, t) = a.call("tabs", json!({"close": 2}));
    assert!(t.contains("1* Shop") && !t.contains("Form"), "{t}");
    let r = a.rpc("tools/call", json!({"name": "look", "arguments": {"screenshot": true}}));
    assert!(r["result"]["content"][0]["data"].as_str().unwrap().len() > 5000);
}

#[test]
fn approvals_and_takeover() {
    let mut a = Agent::new("safe");
    a.open_on("shop.localhost", "shop.html");
    let mut app = a.app();
    let ask = |a: &mut Agent, on: &str| a.send("tools/call", json!({"name": "act", "arguments": {"steps": [{"do": "click", "on": on}]}}));
    ask(&mut a, "Buy now");
    let q = app.answer(false, false);
    assert!(q["kind"] == "purchase" && q["site"] == "shop.localhost", "{q}");
    let r = a.read()["result"].clone();
    assert!(r["isError"] == true && r.to_string().contains("said no") && !r.to_string().contains("Order placed"), "{r}");
    ask(&mut a, "Buy now");
    app.answer(true, true);
    assert!(a.read().to_string().contains("Order placed"));
    ask(&mut a, "Buy now");
    app.answer(false, false);
    a.read();
    ask(&mut a, "Send");
    app.answer(true, true);
    assert!(a.read().to_string().contains("Message sent"));
    a.good(json!([{"do": "click", "on": "Send"}]), "");
    a.send("tools/call", json!({"name": "act", "arguments": {"steps": [{"do": "dialog"}, {"do": "wait"}]}}));
    assert!(a.read().to_string().contains("no dialog is open"));

    let id = a.send("tools/call", json!({"name": "user", "arguments": {"ask": "Sign in"}}));
    let v = app.until(|v| v["sessions"][0]["held"] == "Sign in");
    let name = v["sessions"][0]["name"].clone();
    app.send(json!({"cmd": "release", "session": name}));
    let r = a.read();
    assert!(r["id"] == id && r.to_string().contains("gave control back"), "{r}");

    a.good(json!([{"do": "open", "text": format!("127.0.0.1:{}/frames.html", a.port)}, {"do": "wait", "text": "Inside frame"}]), "Outer");
    app.send(json!({"cmd": "settings", "settings": {"block": ["other.localhost"]}}));
    app.until(|v| v["settings"]["block"][0] == "other.localhost");
    let (ok, t) = a.call("open", json!({"url": format!("http://x.other.localhost:{}/form.html", a.port)}));
    assert!(!ok && t.contains("blocked list"), "{t}");
    let (ok, _) = a.call("open", json!({"url": "file:///C:/Windows/win.ini"}));
    assert!(!ok);
}

#[test]
fn sessions_flows_and_restart() {
    let mut a = Agent::new("flow");
    let url = |p: u16, f: &str| format!("http://127.0.0.1:{p}/{f}");
    let port = a.port;
    let (ok, t) = a.call("open", json!({"url": url(port, "form.html"), "session": "one"}));
    assert!(ok, "{t}");
    let (ok, t) = a.call("open", json!({"url": url(port, "shop.html"), "session": "two", "isolated": true}));
    assert!(ok, "{t}");
    for (i, s) in ["one", "two", "one", "two"].iter().enumerate() {
        let on = if *s == "one" { "Full name" } else { "Message" };
        a.send("tools/call", json!({"name": "act", "arguments": {"session": s, "steps": [{"do": "fill", "on": on, "text": format!("text {i}")}]}}));
    }
    let all = (0..4).map(|_| a.read().to_string()).collect::<String>();
    assert!(!all.contains("isError\":true"), "{all}");
    let (_, one) = a.call("look", json!({"session": "one"}));
    let (_, two) = a.call("look", json!({"session": "two"}));
    assert!(one.contains("Full name = \"text ") && two.contains("Message = \"text "), "{one}\n{two}");

    let (ok, t) = a.call("flow", json!({"session": "one", "save": "Sign Up", "params": {"who": "text 2"}}));
    assert!(ok, "{t}");
    let (ok, t) = a.call("flow", json!({"session": "three", "run": "sign up"}));
    assert!(!ok && t.contains("needs params: who"), "{t}");
    let (ok, t) = a.call("flow", json!({"session": "three", "run": "sign up", "params": {"who": "Zoe"}}));
    assert!(ok && t.contains("Ran sign-up") && t.contains("Full name = \"Zoe\""), "{t}");

    let hub: Value = serde_json::from_str(&a.call("tabs", json!({"session": "one"})).1).unwrap_or(Value::Null);
    assert!(hub.is_null());
    let out = Command::new(env!("CARGO_BIN_EXE_vela")).arg("status").env("VELA_HOME", &a.home).output().unwrap();
    let st: Value = serde_json::from_slice(&out.stdout).unwrap();
    let pid = st["chrome_pid"].to_string();
    Command::new("taskkill").args(["/F", "/PID", &pid]).output().unwrap();
    let (ok, t) = a.call("look", json!({"session": "one"}));
    assert!(ok && t.contains("opened again") && t.contains("Sign up"), "{t}");
    let hub = st["hub_pid"].to_string();
    Command::new("taskkill").args(["/F", "/PID", &hub]).output().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let (ok, t) = a.call("open", json!({"url": url(port, "shop.html"), "session": "one"}));
    assert!(ok || a.call("open", json!({"url": url(port, "shop.html"), "session": "one"})).0, "{t}");
}
