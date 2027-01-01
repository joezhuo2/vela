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

#[test]
fn other_ways_to_read() {
    let mut a = Agent::new("ways");
    a.open("doc.html");
    let mut look = |q: Value| a.call("look", q);
    let (ok, t) = look(json!({"as": "markdown"}));
    for want in ["# Main *title*", "Some **bold** and [a link](http://127.0.0.1", "`x = 1`.", "- One\n  - Inner\n- Two", "3. Three", "| Name | Price |\n| --- | --- |\n| Tea | 3 \\| 4 |", "```\na\n\n  b\n```", "> Quoted", "Inside frame"] {
        assert!(ok && t.contains(want), "{want}\n{t}");
    }
    assert!(!t.contains("Hidden words") && !t.contains("Email"), "{t}");
    let (_, t) = look(json!({"as": "markdown", "on": "#join"}));
    assert!(t.contains("Email") && !t.contains("Main title"), "{t}");
    let (ok, t) = look(json!({"extract": {"title": "h1", "links": {"selector": "main a", "attr": "href", "all": true}, "rows": {"selector": ".it", "all": true, "fields": {"name": "h3", "to": {"selector": "a", "attr": "href"}}}, "pw": {"selector": "[name=pw]", "attr": "value"}}}));
    let v: Value = serde_json::from_str(&t[t.find('{').unwrap()..=t.rfind('}').unwrap()]).unwrap();
    assert!(ok && v["title"] == "Main title" && v["links"].as_array().unwrap().len() == 2 && v["links"][0].as_str().unwrap().ends_with("/form.html"), "{t}");
    assert!(v["rows"][0]["name"] == "Tea" && v["rows"][1] == json!({"name": "Milk", "to": null}) && v["pw"].is_null(), "{t}");
    let (ok, t) = look(json!({"extract": {"x": "h1["}}));
    assert!(!ok && t.contains("not a CSS selector"), "{t}");
    let (_, t) = look(json!({"as": "meta"}));
    assert!(t.contains("A test page") && t.contains("Doc card") && t.contains("\"headline\": \"Hello\"") && !t.contains("hide-me"), "{t}");
    let (_, t) = look(json!({"as": "links"}));
    assert!(t.matches("/list.html").count() == 1 && t.contains("Books | http"), "{t}");
    let (_, t) = look(json!({"as": "forms"}));
    assert!(t.contains("form join POST http") && t.contains("name=email type=email required") && t.contains("options: S | L") && t.contains("hidden name=csrf"), "{t}");
    assert!(!t.contains("me@x.com") && !t.contains("hide-me") && !t.contains("pw-attr"), "{t}");
    let (_, t) = look(json!({"as": "html", "on": "#join"}));
    assert!(t.contains("<form id=\"join\"") && !t.contains("pw-attr"), "{t}");
    let (ok, t) = look(json!({"as": "soup"}));
    assert!(!ok && t.contains("use text, markdown"), "{t}");
}

fn saved(t: &str) -> Vec<u8> {
    std::fs::read(t.split_once("Saved to ").expect(t).1.trim()).unwrap()
}

#[test]
fn files_and_network() {
    let mut a = Agent::new("files");
    a.open("doc.html");
    let (ok, t) = a.call("look", json!({"as": "pdf"}));
    assert!(ok && saved(&t).starts_with(b"%PDF"), "{t}");
    let r = a.rpc("tools/call", json!({"name": "look", "arguments": {"as": "full_screenshot"}}));
    let t = r["result"]["content"][1]["text"].as_str().unwrap();
    let high: u32 = t.split('x').nth(1).unwrap().split('.').next().unwrap().parse().unwrap();
    assert!(high > 2500 && r["result"]["content"][0]["data"].as_str().unwrap().len() > 5000, "{t}");
    a.good(json!([{"do": "click", "on": "Load data"}, {"do": "click", "on": "Set cookie"}, {"do": "reload"}]), "");
    let (ok, t) = a.call("look", json!({"as": "har"}));
    let raw = String::from_utf8(saved(&t)).unwrap();
    let h: Value = serde_json::from_str(&raw).unwrap();
    let e = h["log"]["entries"].as_array().unwrap();
    assert!(ok && e.iter().any(|e| e["request"]["url"].as_str().unwrap().ends_with("/data.csv?token=removed") && e["response"]["status"] == 200 && e["time"].as_f64().unwrap() > 0.0), "{raw}");
    assert!(!raw.contains("abc123") && !raw.contains("seen=1"), "{raw}");
    let (_, t) = a.call("look", json!({"as": "cookies"}));
    assert!(t.contains("seen | 127.0.0.1/ | until the browser closes") && !t.contains("seen=1"), "{t}");
    let (ok, t) = a.act(json!([{"do": "clear_cookies"}]));
    assert!(!ok && t.contains("only an isolated session"), "{t}");
}

#[test]
fn rules_size_and_proxy() {
    let mut a = Agent::new("rules");
    let url = format!("http://127.0.0.1:{}/doc.html", a.port);
    let data = format!("http://127.0.0.1:{}/data.csv*", a.port);
    let open = |a: &mut Agent, more: Value| {
        let mut q = json!({"url": url, "session": "r"});
        q.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        a.call("open", q)
    };
    let load = json!({"session": "r", "steps": [{"do": "click", "on": "Load data"}]});
    for (rule, want) in [
        (json!([{"url": "*data.csv*", "block": true}]), "failed"),
        (json!([{"url": data, "answer": {"body": "made up"}}]), "got made up"),
        (json!([{"url": data, "change": {"url": format!("http://127.0.0.1:{}/late.html", a.port)}}]), "got <!doctype"),
        (json!([]), "got a,b"),
    ] {
        let (ok, t) = open(&mut a, json!({"rules": rule, "size": "390x700"}));
        assert!(ok, "{t}");
        let (_, t) = a.call("act", load.clone());
        assert!(t.contains(want), "{want}: {t}");
    }
    let (_, t) = a.call("look", json!({"session": "r", "js": "innerWidth + ' by ' + innerHeight"}));
    assert!(t.contains("390 by 700") || t.contains("375 by 700"), "{t}");
    for (bad, why) in [(json!({"rules": [{"url": "*x*", "answer": {}}]}), "must name one site"), (json!({"size": "9x9"}), "390x844"), (json!({"proxy": "http://a:1"}), "isolated")] {
        let (ok, t) = open(&mut a, bad);
        assert!(!ok && t.contains(why), "{t}");
    }

    let mut app = a.app();
    a.send("tools/call", json!({"name": "open", "arguments": {"session": "r", "url": url, "rules": [{"url": "https://bank.test/*", "answer": {"body": "x"}}]}}));
    let ask = app.answer(false, false);
    assert!(ask["kind"] == "rewrite" && ask["site"] == "bank.test", "{ask}");
    assert!(a.read().to_string().contains("said no"));

    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut b = [0; 4096];
            let n = s.read(&mut b).unwrap_or(0);
            let first = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_owned();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nSet-Cookie: via=1\r\nConnection: close\r\n\r\n<title>P</title><p>Proxy saw {first}</p>");
        }
    });
    let q = json!({"session": "p", "url": "http://shop.test/x", "isolated": true, "proxy": format!("http://127.0.0.1:{port}")});
    let (ok, t) = a.call("open", q);
    assert!(ok && t.contains("Proxy saw GET http://shop.test/x"), "{t}");
    let (_, t) = a.call("look", json!({"session": "p", "as": "cookies"}));
    assert!(t.contains("via | shop.test/"), "{t}");
    let (ok, t) = a.call("act", json!({"session": "p", "steps": [{"do": "clear_cookies"}]}));
    assert!(ok, "{t}");
    let (_, t) = a.call("look", json!({"session": "p", "as": "cookies"}));
    assert!(t.contains("no cookies"), "{t}");
}

fn secret(a: &Agent, args: &[&str], value: &str) -> String {
    let mut p = Command::new(env!("CARGO_BIN_EXE_vela")).arg("secret").args(args).env("VELA_HOME", &a.home).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    writeln!(p.stdin.take().unwrap(), "{value}").unwrap();
    let o = p.wait_with_output().unwrap();
    String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned()
}

#[test]
fn saved_secrets() {
    let mut a = Agent::new("secret");
    assert!(secret(&a, &["add", "mine", "localhost"], "s3cret-value-9").contains("Saved mine for localhost"));
    secret(&a, &["add", "other", "bank.com"], "zzz-other");
    assert!(secret(&a, &[], "").contains("mine for localhost"));
    let file = std::fs::read_to_string(a.home.join("secrets.json")).unwrap();
    assert!(!file.contains("s3cret"), "{file}");
    a.open_on("localhost", "doc.html");
    let (ok, t) = a.act(json!([{"do": "fill", "on": "Email", "secret": "mine"}]));
    assert!(!ok && t.contains("only goes into a password"), "{t}");
    let (ok, t) = a.act(json!([{"do": "fill", "on": "Pass", "secret": "other"}]));
    assert!(!ok && t.contains("no secret other for localhost; saved for it: mine"), "{t}");
    a.good(json!([{"do": "fill", "on": "Pass", "secret": "mine"}]), "typed the saved secret mine");
    for q in [json!({"js": "document.querySelector('[name=pw]').value"}), json!({"as": "html"}), json!({"extract": {"a": "h1"}}), json!({"as": "pdf"})] {
        let (ok, t) = a.call("look", q);
        assert!(!ok && t.contains("until it loads another page"), "{t}");
    }
    let (ok, _) = a.call("look", json!({"as": "screenshot"}));
    assert!(ok);
    a.good(json!([{"do": "click", "on": "Show password"}]), "");
    for q in [json!({}), json!({"on": "Pass"}), json!({"as": "forms"})] {
        let (_, t) = a.call("look", q);
        assert!(!t.contains("s3cret"), "{t}");
    }
    let (ok, t) = a.call("look", json!({"as": "screenshot"}));
    assert!(!ok && t.contains("plain text"), "{t}");
    a.good(json!([{"do": "click", "on": "Pass"}, {"do": "press", "text": "Control+A"}, {"do": "press", "text": "Control+C"}, {"do": "click", "on": "Email"}, {"do": "press", "text": "Control+V"}]), "");
    let (_, t) = a.call("look", json!({"find": "Email"}));
    assert!(!t.contains("s3cret"), "{t}");
    let log = std::fs::read_dir(a.home.join("logs")).unwrap().flatten().map(|f| std::fs::read_to_string(f.path()).unwrap()).collect::<String>();
    assert!(log.contains("\"secret\":\"mine\"") && !log.contains("s3cret"), "{log}");
    a.open_on("localhost", "list.html");
    assert!(a.call("look", json!({"js": "document.title"})).0);
    a.open_on("127.0.0.1", "doc.html");
    let (ok, t) = a.act(json!([{"do": "fill", "on": "Pass", "secret": "mine"}]));
    assert!(!ok && t.contains("no secret mine for 127.0.0.1"), "{t}");
}

struct Cdp {
    s: TcpStream,
    n: u64,
    seen: Vec<Value>,
}

impl Cdp {
    fn new(url: &str) -> Self {
        let (at, path) = url.trim_start_matches("ws://").split_once('/').unwrap();
        let mut s = TcpStream::connect(at).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        write!(s, "GET /{path} HTTP/1.1\r\nHost: {at}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            let mut b = [0];
            s.read_exact(&mut b).unwrap();
            head.push(b[0] as char);
        }
        assert!(head.contains("101") && head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        Self { s, n: 0, seen: vec![] }
    }

    fn read(&mut self) -> Value {
        let mut h = [0; 2];
        self.s.read_exact(&mut h).unwrap();
        let mut n = [0; 8];
        let k = match h[1] { 126 => 2, 127 => 8, _ => 0 };
        self.s.read_exact(&mut n[8 - k..]).unwrap();
        let mut b = vec![0; if k == 0 { h[1] as usize } else { u64::from_be_bytes(n) as usize }];
        self.s.read_exact(&mut b).unwrap();
        serde_json::from_slice(&b).unwrap()
    }

    fn call(&mut self, sid: &str, method: &str, params: Value) -> Value {
        self.n += 1;
        let mut m = json!({"id": self.n, "method": method, "params": params});
        if !sid.is_empty() {
            m["sessionId"] = sid.into();
        }
        let m = m.to_string();
        let mut b = vec![0x81, 0xfe];
        b.extend((m.len() as u16).to_be_bytes());
        b.extend([0; 4]);
        b.extend(m.as_bytes());
        self.s.write_all(&b).unwrap();
        loop {
            let v = self.read();
            if v["id"] == self.n {
                return v;
            }
            self.seen.push(v);
        }
    }
}

#[test]
fn programs_reach_only_their_tabs() {
    let mut a = Agent::new("script");
    let page = a.open("list.html");
    assert!(page.contains("Books"));
    let port = a.port;
    Command::new(env!("CARGO_BIN_EXE_vela")).args(["browse", &format!("http://shop.localhost:{port}/shop.html")]).env("VELA_HOME", &a.home).output().unwrap();
    let mut app = a.app();
    let start = |a: &Agent| {
        let mut p = Command::new(env!("CARGO_BIN_EXE_vela")).arg("connect").env("VELA_HOME", &a.home).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let o = BufReader::new(p.stdout.take().unwrap());
        (p, o)
    };
    let (mut p, mut o) = start(&a);
    assert_eq!(app.answer(false, false)["kind"], "connect");
    let mut url = String::new();
    o.read_line(&mut url).unwrap();
    assert!(url.is_empty() && !p.wait().unwrap().success(), "{url}");
    let (mut p, mut o) = start(&a);
    app.answer(true, false);
    o.read_line(&mut url).unwrap();
    let url = url.trim();

    let mut s = TcpStream::connect(url.trim_start_matches("ws://").split('/').next().unwrap()).unwrap();
    write!(s, "GET /wrong HTTP/1.1\r\nSec-WebSocket-Key: x\r\n\r\n").unwrap();
    let mut t = String::new();
    s.read_to_string(&mut t).unwrap();
    assert!(t.contains("403"), "{t}");

    let mut c = Cdp::new(url);
    c.call("", "Target.setDiscoverTargets", json!({"discover": true}));
    c.call("", "Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true}));
    assert_eq!(c.call("", "Target.getTargets", json!({}))["result"]["targetInfos"], json!([]));
    let id = c.call("", "Target.createTarget", json!({"url": "about:blank"}))["result"]["targetId"].clone();
    let at = c.seen.iter().find(|v| v["method"] == "Target.attachedToTarget" && v["params"]["targetInfo"]["targetId"] == id).expect("attached first")["params"]["sessionId"].as_str().unwrap().to_owned();
    c.call(&at, "Page.enable", json!({}));
    c.call(&at, "Page.navigate", json!({"url": format!("http://127.0.0.1:{port}/form.html")}));
    std::thread::sleep(Duration::from_millis(800));
    let r = c.call(&at, "Runtime.evaluate", json!({"expression": "window.open('/list.html','_blank','noopener');document.title + document.cookie", "returnByValue": true, "userGesture": true}));
    assert!(r["result"]["result"]["value"].is_string(), "{r}");
    std::thread::sleep(Duration::from_millis(1200));
    let own = c.call("", "Target.getTargets", json!({}))["result"]["targetInfos"].to_string();
    assert!(own.contains("form.html") && own.contains("list.html") && !own.contains("shop.html") && !own.contains("browser_ui") && !own.contains("chrome-extension"), "{own}");

    let b = a.home.join("chrome.json");
    let chrome: Value = serde_json::from_str(&std::fs::read_to_string(b).unwrap()).unwrap();
    let mut real = TcpStream::connect(("127.0.0.1", chrome["port"].as_u64().unwrap() as u16)).unwrap();
    write!(real, "GET /json HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
    real.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    let mut all = vec![];
    let _ = real.read_to_end(&mut all);
    let all = String::from_utf8_lossy(&all).into_owned();
    let l: Vec<Value> = serde_json::from_str(&all[all.find('[').unwrap()..]).unwrap();
    let yours = l.iter().find(|t| t["url"].as_str().unwrap().contains("shop.html")).expect(&all)["id"].clone();
    for (m, q) in [
        ("Target.attachToTarget", json!({"targetId": yours, "flatten": true})),
        ("Target.closeTarget", json!({"targetId": yours})),
        ("Target.getTargetInfo", json!({"targetId": yours})),
        ("Target.attachToBrowserTarget", json!({})),
        ("Target.exposeDevToolsProtocol", json!({"targetId": id})),
        ("Storage.getCookies", json!({"browserContextId": "nope"})),
        ("SystemInfo.getProcessInfo", json!({})),
    ] {
        let r = c.call("", m, q);
        assert!(r["error"].is_object(), "{m}: {r}");
    }
    for (m, q) in [
        ("Page.navigate", json!({"url": "file:///C:/Windows/win.ini"})),
        ("Target.attachToTarget", json!({"targetId": yours, "flatten": true})),
        ("DOM.setFileInputFiles", json!({"files": ["C:/Windows/win.ini"]})),
        ("Browser.getWindowForTarget", json!({"targetId": yours})),
        ("Target.createBrowserContext", json!({"browserContextId": "x"})),
    ] {
        let r = c.call(&at, m, q);
        assert!(r["error"].is_object(), "{m}: {r}");
    }
    app.send(json!({"cmd": "settings", "settings": {"version": 3, "block": ["blocked.localhost"]}}));
    app.until(|v| v["settings"]["block"][0] == "blocked.localhost");
    let r = c.call(&at, "Page.navigate", json!({"url": format!("http://blocked.localhost:{port}/form.html")}));
    assert!(r["error"]["message"].as_str().is_some_and(|m| m.contains("blocked list")), "{r}");
    c.call(&at, "Runtime.evaluate", json!({"expression": format!("location='http://blocked.localhost:{port}/form.html'")}));
    std::thread::sleep(Duration::from_millis(700));
    let own = c.call("", "Target.getTargets", json!({}))["result"]["targetInfos"].to_string();
    assert!(!own.contains("Sign up") || !own.contains("blocked.localhost"), "{own}");
    p.kill().unwrap();
    let _ = p.wait();
    app.until(|v| v["sessions"].as_array().is_some_and(|s| s.iter().all(|s| s["name"] != "script")));
    assert!(TcpStream::connect(url.trim_start_matches("ws://").split('/').next().unwrap()).is_ok_and(|mut s| {
        let _ = write!(s, "GET /{} HTTP/1.1\r\nSec-WebSocket-Key: x\r\n\r\n", url.rsplit('/').next().unwrap());
        let mut t = String::new();
        s.read_to_string(&mut t).is_ok() && t.contains("403")
    }));
}

#[test]
fn mcp_over_http() {
    let a = Agent::new("http");
    let mut p = Command::new(env!("CARGO_BIN_EXE_vela")).args(["mcp", "--http", "0", "--tools", "open,look"]).env("VELA_HOME", &a.home).env("VELA_NO_APP", "1").stdout(Stdio::piped()).spawn().unwrap();
    let mut o = BufReader::new(p.stdout.take().unwrap());
    let (mut at, mut key) = (String::new(), String::new());
    o.read_line(&mut at).unwrap();
    o.read_line(&mut key).unwrap();
    let port: u16 = at.split(':').nth(2).unwrap().split('/').next().unwrap().parse().unwrap();
    let key = key.trim().trim_start_matches("Header: ").to_owned();
    let post = |head: &str, body: Value| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let b = body.to_string();
        write!(s, "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{head}\r\nContent-Length: {}\r\n\r\n{b}", b.len()).unwrap();
        let mut t = String::new();
        s.read_to_string(&mut t).unwrap();
        t
    };
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "clientInfo": {"name": "web"}}});
    assert!(post("X: y", hello.clone()).contains("401"));
    assert!(post(&format!("{key}\r\nOrigin: https://evil.com"), hello.clone()).contains("403"));
    let t = post(&key, hello);
    let sid = t.lines().find(|l| l.starts_with("Mcp-Session-Id")).unwrap().to_owned();
    assert!(t.contains("\"name\":\"vela\""), "{t}");
    let with = format!("{key}\r\n{sid}");
    assert!(post(&with, json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).contains("202"));
    let t = post(&with, json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    assert!(t.contains("\"open\"") && t.contains("\"look\"") && !t.contains("\"name\":\"act\""), "{t}");
    let t = post(&with, json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "open", "arguments": {"url": format!("http://127.0.0.1:{}/list.html", a.port)}}}));
    assert!(t.contains("Books") && t.contains("\"isError\":false"), "{t}");
    assert!(post(&with, json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "act", "arguments": {}}})).contains("Unknown tool"));
    assert!(post(&format!("{key}\r\nMcp-Session-Id: old"), json!({"jsonrpc": "2.0", "id": 5, "method": "ping"})).contains("404"));
    let _ = p.kill();
    let _ = p.wait();
}

fn re(t: &str, before: &str) -> String {
    let l = t.lines().find(|l| l.contains(before)).unwrap_or_else(|| panic!("no {before:?} in:\n{t}"));
    let s = &l[l.find("[e").unwrap() + 1..];
    s[..s.find([' ', ']']).unwrap()].to_owned()
}

#[test]
fn rows_that_redraw() {
    let mut a = Agent::new("live");
    let page = a.open("live.html");
    let row = re(&page, "Dirac");
    for n in 1..4 {
        std::thread::sleep(Duration::from_millis(900));
        a.good(json!([{"do": "click", "on": row}]), &format!("Watching Dirac {n}"));
    }
    a.good(json!([{"do": "click", "on": "tr:has-text(\"Borel\") button"}]), "Watching Borel");
}

#[test]
fn frames_in_frames() {
    let mut a = Agent::new("deep");
    let page = a.open("deep.html");
    assert!(page.contains("Delivery step"), "{page}");
    a.good(json!([{"do": "fill", "on": "Name on card", "text": "Ada L"}, {"do": "click", "on": "Save card"}]), "Saved Ada L");
}

#[test]
fn editing_rich_text() {
    let mut a = Agent::new("editor");
    a.open("editor.html");
    a.good(json!([{"do": "select", "on": "Letter", "text": "Monday at noon"}, {"do": "click", "on": "Bold"}]), "(b)Monday at noon(/b)");
    a.good(json!([{"do": "select", "on": "Letter", "text": "Bye"}, {"do": "type", "text": "See you"}]), "See you(/p)");
    a.good(json!([{"do": "fill", "on": "#ed p:has-text(\"Dear\")", "text": "Dear Grace,"}]), "(p)Dear Grace,(/p)");
    let (ok, t) = a.act(json!([{"do": "select", "on": "Letter", "text": "Friday"}]));
    assert!(!ok && t.contains("not in this text"), "{t}");
}

#[test]
fn scroll_areas() {
    let mut a = Agent::new("stock");
    let page = a.open("stock.html");
    let list = re(&page, "screen 1 of 2");
    a.good(json!([{"do": "scroll", "on": list, "text": "50%"}]), "Part 995");
    a.good(json!([{"do": "scroll", "on": list, "text": "bottom"}, {"do": "click", "on": ".r:has-text(\"Part 1999\") button"}]), "Ordered 1999");
    a.good(json!([{"do": "scroll", "on": list, "text": "top"}]), "Part 0");
    a.good(json!([{"do": "scroll", "on": "200,250", "text": "down"}]), "Part 16");
    a.good(json!([{"do": "click", "on": "Edge"}]), "Far right");
}
