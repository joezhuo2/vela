use crate::browser::{self, Browser, Event, Notify, Setup, Tab};
use crate::cdp::DIALOG;
use crate::config::{self, Config};
use crate::{net, secrets};
use crate::safety;
use crate::view::Page;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod endpoint;

const FREEZE: Duration = Duration::from_secs(120);
const FORGET: Duration = Duration::from_secs(1800);
const LEFT: Duration = Duration::from_secs(120);
const CLEARS: Duration = Duration::from_secs(8);
const SPLASH: Duration = Duration::from_secs(4);
const ANSWER: Duration = Duration::from_secs(1800);
const PATIENCE: Duration = Duration::from_secs(45);

pub struct Reply {
    pub ok: bool,
    pub text: String,
    pub image: Option<String>,
}

type Res = Result<Reply, String>;

fn say(text: impl Into<String>) -> Res {
    Ok(Reply { ok: true, text: text.into(), image: None })
}

struct Data {
    tabs: Vec<Arc<Tab>>,
    active: usize,
    ctx: String,
    last_url: String,
    held: Option<String>,
    log: Vec<Value>,
    flow_from: usize,
    busy: bool,
    used: Instant,
    slot: Option<Receiver<Res>>,
    asked_url: String,
    wall: bool,
    owner: u64,
    left: Option<Instant>,
    closing: bool,
    sites: Vec<String>,
    proxy: String,
    extra: Vec<String>,
    net: VecDeque<net::Hit>,
}

impl Data {
    fn pick(&self) -> Option<Arc<Tab>> {
        self.tabs.get(self.active).cloned()
    }
}

struct Session {
    name: String,
    isolated: bool,
    setup: Arc<Mutex<Setup>>,
    line: Mutex<VecDeque<u64>>,
    turn: Condvar,
    d: Mutex<Data>,
    free: Condvar,
}

struct Ask {
    id: u64,
    session: String,
    kind: String,
    site: String,
    text: String,
    tx: Sender<(bool, bool)>,
}

struct App {
    id: u64,
    tx: Sender<String>,
    queued: Arc<AtomicUsize>,
    view: Option<String>,
}

struct Turn {
    s: Arc<Session>,
    n: u64,
}

impl Turn {
    fn wait(&self) {
        let l = self.s.line.lock().unwrap();
        drop(self.s.turn.wait_while(l, |l| l.front() != Some(&self.n)).unwrap());
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.s.line.lock().unwrap().retain(|n| *n != self.n);
        self.s.turn.notify_all();
    }
}

#[derive(Default)]
struct Mine {
    tabs: Vec<String>,
    place: Value,
    open: usize,
    due: Option<Instant>,
}

pub struct Hub {
    sites: Mutex<BTreeSet<String>>,
    mine: Mutex<Mine>,
    opening: Mutex<()>,
    me: Weak<Self>,
    cfg: Mutex<Config>,
    browser: Mutex<Option<Arc<Browser>>>,
    sessions: Mutex<BTreeMap<String, Arc<Session>>>,
    apps: Mutex<Vec<App>>,
    asks: Mutex<Vec<Ask>>,
    casting: Mutex<Option<Arc<Tab>>>,
    pace: Mutex<HashMap<String, (Instant, u64)>>,
    next: AtomicU64,
    conns: Mutex<usize>,
    tick: Condvar,
    tag: String,
    typed: Mutex<Vec<String>>,
    doors: Mutex<endpoint::Doors>,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

pub fn random() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}

pub fn parse_ref(s: &str) -> Option<(usize, u64)> {
    let s = s.trim().trim_start_matches('[').split_whitespace().next()?.trim_end_matches(']');
    let (f, e) = match s.strip_prefix('f') {
        Some(r) => {
            let (f, e) = r.split_once('e')?;
            (f.parse().ok()?, e)
        }
        None => (0, s.strip_prefix('e')?),
    };
    Some((f, e.parse().ok()?))
}

pub fn parse_name(s: &str) -> (String, String) {
    let s = s.trim();
    if let Some((r, n)) = s.split_once('"')
        && r.trim().chars().all(|c| c.is_alphabetic())
    {
        return (r.trim().to_lowercase(), n.strip_suffix('"').unwrap_or(n).to_owned());
    }
    (String::new(), s.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(s).to_owned())
}

fn spot(s: &str) -> Option<(f64, f64)> {
    let (x, y) = s.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

fn alnum(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn slug(s: &str) -> String {
    let s: String = s.trim().to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.trim_matches('-').chars().take(60).collect()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect()
}

fn web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

pub fn run() -> std::io::Result<()> {
    let home = config::home();
    let lock = std::fs::File::options().create(true).truncate(false).write(true).open(home.join("hub.lock"))?;
    if lock.try_lock().is_err() {
        return Ok(());
    }
    let l = TcpListener::bind("127.0.0.1:0")?;
    let token = random();
    config::write(&home.join("hub.json"), &json!({"port": l.local_addr()?.port(), "token": token, "version": env!("CARGO_PKG_VERSION")}).to_string())?;
    let old: Value = std::fs::read_to_string(home.join("browser.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let hub = Arc::new_cyclic(|me| Hub {
        sites: Mutex::new(strings(&old["sites"]).into_iter().collect()),
        mine: Mutex::new(Mine { tabs: strings(&old["tabs"]), place: old["place"].clone(), ..Default::default() }),
        opening: Mutex::default(),
        me: me.clone(),
        cfg: Mutex::new(Config::load()),
        browser: Mutex::default(),
        sessions: Mutex::default(),
        apps: Mutex::default(),
        asks: Mutex::default(),
        casting: Mutex::default(),
        pace: Mutex::default(),
        next: AtomicU64::new(1),
        conns: Mutex::new(0),
        tick: Condvar::new(),
        tag: format!("page-{}", &random()[..6]),
        typed: Mutex::default(),
        doors: Mutex::default(),
    });
    let h = hub.clone();
    std::thread::spawn(move || h.housekeeping());
    for s in l.incoming().flatten() {
        let (hub, token) = (hub.clone(), token.clone());
        std::thread::spawn(move || {
            *hub.conns.lock().unwrap() += 1;
            let id = hub.next.fetch_add(1, Ordering::Relaxed);
            let _ = hub.client(s, &token, id);
            hub.gone(id);
            *hub.conns.lock().unwrap() -= 1;
            hub.tick.notify_all();
        });
    }
    Ok(())
}

impl Hub {
    fn arc(&self) -> Arc<Self> {
        self.me.upgrade().unwrap()
    }

    fn client(self: &Arc<Self>, s: TcpStream, token: &str, conn: u64) -> std::io::Result<()> {
        crate::ipc::private(&s);
        s.set_nodelay(true)?;
        let out = Arc::new(Mutex::new(s.try_clone().inspect(crate::ipc::private)?));
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line)?;
        if line.trim() != token {
            return Ok(());
        }
        loop {
            line.clear();
            if r.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let Ok(q) = serde_json::from_str::<Value>(&line) else { continue };
            if q["cmd"] == "watch" {
                let (tx, rx) = channel::<String>();
                let queued = Arc::new(AtomicUsize::new(0));
                self.apps.lock().unwrap().push(App { id: conn, tx, queued: queued.clone(), view: None });
                let out = out.clone();
                std::thread::spawn(move || {
                    for m in rx {
                        queued.fetch_sub(1, Ordering::Relaxed);
                        if writeln!(out.lock().unwrap(), "{m}").is_err() {
                            break;
                        }
                    }
                });
                self.publish();
                continue;
            }
            let (hub, out) = (self.clone(), out.clone());
            let turn = self.queue(&q, conn);
            std::thread::spawn(move || {
                let r = turn.and_then(|t| hub.request(&q, conn, t)).unwrap_or_else(|e| Reply { ok: false, text: e, image: None });
                let mut m = json!({"id": q["id"], "ok": r.ok, "text": hub.scrub(r.text)});
                if let Some(i) = r.image {
                    m["image"] = i.into();
                }
                let _ = writeln!(out.lock().unwrap(), "{m}");
            });
        }
    }

    fn scrub(&self, text: String) -> String {
        self.typed.lock().unwrap().iter().fold(text, |t, v| {
            let t = t.replace(v.as_str(), "(secret)");
            let start: String = v.chars().take(25).collect();
            if start.len() < v.len() { t.replace(&start, "(secret)") } else { t }
        })
    }

    fn gone(&self, conn: u64) {
        self.apps.lock().unwrap().retain(|a| a.id != conn);
        self.recast();
        self.close_doors(conn);
        for s in self.sessions.lock().unwrap().values() {
            let mut d = s.d.lock().unwrap();
            if d.owner == conn {
                d.left = Some(Instant::now());
            }
        }
    }

    fn push(&self, m: &Value, droppable: bool) {
        let m = m.to_string();
        for a in self.apps.lock().unwrap().iter() {
            if droppable && a.queued.load(Ordering::Relaxed) > 1 {
                continue;
            }
            a.queued.fetch_add(1, Ordering::Relaxed);
            let _ = a.tx.send(m.clone());
        }
    }

    fn publish(&self) {
        if self.apps.lock().unwrap().is_empty() {
            return;
        }
        let sessions: Vec<Value> = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .map(|s| {
                let d = s.d.lock().unwrap();
                let (url, title, loading) = d.tabs.get(d.active).map_or((d.last_url.clone(), String::new(), false), |t| {
                    let st = t.lock();
                    (st.url.clone(), st.title.clone(), st.loading)
                });
                json!({"name": s.name, "isolated": s.isolated, "url": url, "title": title, "loading": loading, "busy": d.busy, "held": d.held,
                       "tabs": d.tabs.len(), "live": !d.tabs.is_empty(), "log": d.log.iter().rev().take(200).rev().collect::<Vec<_>>()})
            })
            .collect();
        let asks: Vec<Value> = self.asks.lock().unwrap().iter().map(|a| json!({"id": a.id, "session": a.session, "kind": a.kind, "site": a.site, "text": a.text})).collect();
        let chrome = self.browser.lock().unwrap().as_ref().is_some_and(|b| b.alive());
        self.push(&json!({"ev": "state", "sessions": sessions, "asks": asks, "chrome": chrome, "settings": self.cfg.lock().unwrap().json(), "flows": flows(), "yours": self.mine.lock().unwrap().open}), false);
    }

    fn need_app(&self) {
        if self.apps.lock().unwrap().is_empty() && std::env::var_os("VELA_NO_APP").is_none() {
            let _ = crate::ipc::spawn_app();
        }
    }

    fn notify(&self) -> Notify {
        let me = self.me.clone();
        Arc::new(move |e| {
            let Some(hub) = me.upgrade() else { return };
            if let Event::Frame(t, data) = e {
                let name = hub.owner(&t).map(|s| s.name.clone());
                return hub.push(&json!({"ev": "frame", "session": name, "data": data}), true);
            }
            std::thread::spawn(move || hub.on_event(e));
        })
    }

    fn owner(&self, t: &Arc<Tab>) -> Option<Arc<Session>> {
        self.sessions.lock().unwrap().values().find(|s| s.d.lock().unwrap().tabs.iter().any(|x| Arc::ptr_eq(x, t))).cloned()
    }

    fn note_yours(&self) {
        let Some(b) = self.browser.lock().unwrap().clone().filter(|b| b.alive()) else { return };
        let changed = {
            let mut m = self.mine.lock().unwrap();
            let all = b.yours();
            self.sites.lock().unwrap().extend(all.iter().filter(|t| !t.private && web(&t.url)).map(|t| safety::site(&t.url)));
            m.due.get_or_insert_with(|| Instant::now() + Duration::from_secs(1));
            let was = std::mem::replace(&mut m.open, all.len());
            if (was == 0) != all.is_empty() {
                b.downloads(!all.is_empty());
            }
            was != all.len()
        };
        if changed {
            self.publish();
        }
        self.tick.notify_all();
    }

    fn save_yours(&self) {
        let b = self.browser.lock().unwrap().clone().filter(|b| b.alive());
        let all: Vec<_> = b.iter().flat_map(|b| b.yours()).filter(|t| !t.private).collect();
        let place = b.zip(all.first()).map(|(b, t)| b.bounds(&t.id)).unwrap_or_default();
        let sites = self.sites.lock().unwrap().clone();
        let body = {
            let mut m = self.mine.lock().unwrap();
            m.due = None;
            if !all.is_empty() {
                m.tabs = all.into_iter().map(|t| t.url).filter(|u| web(u) || u.starts_with("file:")).collect();
            }
            if matches!(text(&place, "windowState"), "normal" | "maximized") {
                m.place = place;
            }
            json!({"tabs": m.tabs, "place": m.place, "sites": sites}).to_string()
        };
        let _ = config::write(&config::home().join("browser.json"), &body);
    }

    fn may(&self, s: Option<&Arc<Session>>, url: &str) -> Result<(), String> {
        let site = safety::site(url);
        if !web(url) || safety::local(&safety::host(url)) || !self.sites.lock().unwrap().contains(&site) || s.is_some_and(|s| s.isolated || s.d.lock().unwrap().sites.contains(&site)) {
            return Ok(());
        }
        let c = self.cfg.lock().unwrap();
        if !c.ask.iter().any(|k| k == "login") || c.always.iter().any(|(h, k)| *h == site && k == "login") {
            return Ok(());
        }
        Err(format!("{site} was stopped because the user uses it in their own browser. To ask them, call open with {url}"))
    }

    fn on_event(&self, e: Event) {
        match e {
            Event::Yours => return self.note_yours(),
            Event::TabOpened(t) => {
                let s = (!t.opener.is_empty())
                    .then(|| self.sessions.lock().unwrap().values().find(|s| s.d.lock().unwrap().tabs.iter().any(|x| x.target == t.opener)).cloned())
                    .flatten();
                let s = s.or_else(|| {
                    let b = self.browser.lock().unwrap().clone().filter(|b| b.stray(&t))?;
                    drop(b);
                    self.sessions.lock().unwrap().values().find(|s| {
                        let d = s.d.lock().unwrap();
                        d.ctx == t.ctx || d.extra.contains(&t.ctx)
                    }).cloned()
                });
                let Some(s) = s else { return };
                t.adopt_setup(&s.setup);
                let stopped = self.allowed(&s, &t.url()).err();
                let held = {
                    let mut d = s.d.lock().unwrap();
                    if let (Some(why), None) = (&stopped, &d.held) {
                        if let Some(was) = d.pick() {
                            was.lock().notes.push(why.clone());
                        }
                        drop(d);
                        return t.close();
                    }
                    if d.tabs.iter().any(|x| x.target == t.target) {
                        return;
                    }
                    d.tabs.push(t.clone());
                    d.active = d.tabs.len() - 1;
                    d.held.is_some()
                };
                if !held {
                    let _ = t.place(false);
                }
                let _ = t.awake();
                t.lock().notes.push("a new tab opened and is now the active one".into());
            }
            Event::TabClosed(t) => {
                if let Some(s) = self.owner(&t) {
                    let mut d = s.d.lock().unwrap();
                    drop_tab(&mut d, &t);
                }
            }
            Event::Navigated(t) => {
                let url = t.lock().url.clone();
                let Some(s) = self.owner(&t) else { return };
                let ok = safety::url_ok(&self.cfg.lock().unwrap(), &url);
                let held = s.d.lock().unwrap().held.is_some();
                let ok = ok.and_then(|()| if held { Ok(()) } else { self.may(Some(&s), &url) });
                if let Err(e) = ok
                    && !url.starts_with("chrome-error:")
                {
                    let _ = t.navigate("about:blank");
                    t.lock().notes.push(format!("a page was stopped: {e}"));
                }
            }
            Event::Closed => {
                {
                    let mut m = self.mine.lock().unwrap();
                    m.open = 0;
                }
                for s in self.sessions.lock().unwrap().values() {
                    let mut d = s.d.lock().unwrap();
                    if let Some(t) = d.tabs.get(d.active) {
                        let u = t.lock().url.clone();
                        d.last_url = u;
                    }
                    for t in std::mem::take(&mut d.tabs) {
                        keep(&mut d, &t);
                    }
                    d.active = 0;
                    d.ctx.clear();
                }
            }
            Event::Frame(..) => {}
        }
        self.recast();
        self.publish();
    }

    fn browser(&self) -> Result<Arc<Browser>, String> {
        let mut b = self.browser.lock().unwrap();
        if let Some(x) = b.as_ref().filter(|b| b.alive()) {
            return Ok(x.clone());
        }
        let cfg = self.cfg.lock().unwrap().clone();
        let tabs = self.mine.lock().unwrap().tabs.clone();
        let n = {
            let me = self.me.clone();
            browser::launch(&cfg, self.notify(), Arc::new(move |t, u, main| {
                let Some(h) = me.upgrade() else { return Ok(()) };
                {
                    let c = h.cfg.lock().unwrap();
                    if if main { safety::url_ok(&c, u).is_err() } else { safety::blocked(&c, u) } {
                        return Err(format!("{u} was stopped because the user does not allow that site"));
                    }
                }
                if !main {
                    return Ok(());
                }
                let s = h.owner(t).or_else(|| h.sessions.lock().unwrap().values().find(|s| s.d.lock().unwrap().tabs.iter().any(|x| x.target == t.opener)).cloned());
                if s.as_ref().is_some_and(|s| s.d.lock().unwrap().held.is_some()) {
                    return Ok(());
                }
                h.may(s.as_ref(), u)
            }))?
        };
        n.sort(&tabs);
        *b = Some(n.clone());
        Ok(n)
    }

    fn session(&self, name: &str, isolated: bool, conn: u64) -> Arc<Session> {
        let mut m = self.sessions.lock().unwrap();
        let s = m
            .entry(name.into())
            .or_insert_with(|| {
                Arc::new(Session {
                    name: name.into(),
                    isolated,
                    line: Mutex::default(),
                    setup: Arc::default(),
                    turn: Condvar::new(),
                    free: Condvar::new(),
                    d: Mutex::new(Data {
                        tabs: vec![],
                        active: 0,
                        ctx: String::new(),
                        last_url: String::new(),
                        held: None,
                        log: vec![],
                        flow_from: 0,
                        busy: false,
                        used: Instant::now(),
                        slot: None,
                        asked_url: String::new(),
                        wall: false,
                        owner: conn,
                        left: None,
                        closing: false,
                        sites: vec![],
                        proxy: String::new(),
                        extra: vec![],
                        net: VecDeque::new(),
                    }),
                })
            })
            .clone();
        drop(m);
        self.tick.notify_all();
        s
    }

    fn end(&self, s: &Arc<Session>) {
        self.sessions.lock().unwrap().remove(&s.name);
        self.asks.lock().unwrap().retain(|a| a.session != s.name);
        let (tabs, ctx) = {
            let mut d = s.d.lock().unwrap();
            d.closing = true;
            d.held = None;
            (std::mem::take(&mut d.tabs), std::mem::take(&mut d.ctx))
        };
        s.free.notify_all();
        for t in &tabs {
            t.close();
        }
        if !ctx.is_empty()
            && let Some(b) = self.browser.lock().unwrap().clone().filter(|b| b.alive())
        {
            b.drop_context(&ctx);
        }
        self.publish();
        self.tick.notify_all();
    }

    fn context(&self, s: &Arc<Session>) -> Result<String, String> {
        let b = self.browser()?;
        let (ctx, proxy) = {
            let d = s.d.lock().unwrap();
            (d.ctx.clone(), d.proxy.clone())
        };
        if !s.isolated || !ctx.is_empty() {
            return Ok(ctx);
        }
        let ctx = b.new_context(&proxy)?;
        s.d.lock().unwrap().ctx.clone_from(&ctx);
        Ok(ctx)
    }

    fn open_tab(&self, s: &Arc<Session>) -> Result<Arc<Tab>, String> {
        let b = self.browser()?;
        let ctx = self.context(s)?;
        let t = b.new_tab(&ctx, &s.setup)?;
        let mut d = s.d.lock().unwrap();
        d.tabs.push(t.clone());
        d.active = d.tabs.len() - 1;
        Ok(t)
    }

    fn load(&self, s: &Arc<Session>, url: &str, tab: Option<Arc<Tab>>) -> Result<Arc<Tab>, String> {
        let mut tab = tab;
        for n in 0.. {
            let t = match tab.take() {
                Some(t) => t,
                None => self.open_tab(s)?,
            };
            self.recast();
            t.lock().dialog = None;
            let r = t.navigate(url).and_then(|()| t.settle(Duration::from_secs(12)));
            if n < 2 && t.lock().crashed {
                drop_tab(&mut s.d.lock().unwrap(), &t);
                t.close();
                continue;
            }
            let end = Instant::now() + SPLASH;
            while r.is_ok() && Instant::now() < end && t.js("!!document.body && !__v.snap({p:'',all:true}).lines.some(l => !l[1].startsWith('(image'))").is_ok_and(|v| v == true) {
                std::thread::sleep(Duration::from_millis(250));
            }
            return r.map(|()| t);
        }
        unreachable!()
    }

    fn tab(&self, s: &Arc<Session>) -> Result<Arc<Tab>, String> {
        let (t, last) = {
            let mut d = s.d.lock().unwrap();
            let gone: Vec<_> = d.tabs.iter().filter(|t| t.lock().gone).cloned().collect();
            if let Some(t) = d.tabs.get(d.active).filter(|t| t.lock().crashed).cloned() {
                let at = d.active;
                d.last_url = t.lock().url.clone();
                keep(&mut d, &t);
                d.tabs.remove(at);
                d.active = d.tabs.len();
                std::thread::spawn(move || t.close());
            }
            for g in gone {
                drop_tab(&mut d, &g);
            }
            (d.tabs.get(d.active).cloned(), d.last_url.clone())
        };
        if let Some(t) = t {
            t.freeze(false);
            self.guard(s, &t, &t.url())?;
            return Ok(t);
        }
        if last.is_empty() || last == "about:blank" {
            return Err("No page is open. Use open with a url first.".into());
        }
        let t = self.load(s, &last, None)?;
        t.lock().notes.push("the page had been closed, so it was opened again; earlier refs no longer work".into());
        Ok(t)
    }

    fn allowed(&self, s: &Arc<Session>, url: &str) -> Result<(), String> {
        if web(url) {
            safety::url_ok(&self.cfg.lock().unwrap(), url)?;
        }
        self.may(Some(s), url)
    }

    fn guard(&self, s: &Arc<Session>, t: &Arc<Tab>, url: &str) -> Result<(), String> {
        self.allowed(s, url).inspect_err(|_| {
            let _ = t.navigate("about:blank");
        })
    }

    fn wait_free(&self, s: &Arc<Session>) -> Result<(), String> {
        let d = s.d.lock().unwrap();
        let (d, t) = s.free.wait_timeout_while(d, ANSWER, |d| d.held.is_some()).unwrap();
        if d.closing {
            return Err("The user closed this session.".into());
        }
        if t.timed_out() { Err("The user still has control of this session. Stop here and tell them.".into()) } else { Ok(()) }
    }

    fn queue(&self, q: &Value, conn: u64) -> Result<Option<Turn>, String> {
        if !matches!(text(q, "cmd"), "open" | "act" | "look" | "tabs" | "user" | "flow") {
            return Ok(None);
        }
        let name = match slug(text(q, "session")) {
            n if n.is_empty() => "main".to_owned(),
            n => n,
        };
        let s = self.session(&name, q["isolated"] == true, conn);
        if q["isolated"] == true && !s.isolated {
            return Err(format!("Session {name} already uses the saved logins. Pick another session name for an isolated one."));
        }
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        s.line.lock().unwrap().push_back(n);
        Ok(Some(Turn { s, n }))
    }

    fn request(self: &Arc<Self>, q: &Value, conn: u64, turn: Option<Turn>) -> Res {
        let cmd = text(q, "cmd").to_owned();
        match cmd.as_str() {
            "status" => {
                let b = self.browser.lock().unwrap().as_ref().filter(|b| b.alive()).map(|b| b.pid);
                let n: Vec<_> = self.sessions.lock().unwrap().keys().cloned().collect();
                return say(json!({"chrome_pid": b, "sessions": n, "hub_pid": std::process::id()}).to_string());
            }
            "focus" => {
                self.push(&json!({"ev": "focus"}), false);
                return say("");
            }
            "stop" => {
                if let Some(b) = self.browser.lock().unwrap().take().filter(|b| b.alive()) {
                    b.quit();
                }
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(150));
                    std::process::exit(0);
                });
                return say("Stopped.");
            }
            "answer" | "take" | "release" | "view" | "settings" | "end" | "forget_flow" | "browse" => return self.from_app(&cmd, q, conn),
            "connect" => return say(self.connect(q, conn)?),
            _ => {}
        }
        let Some(turn) = turn else { return Err(format!("Unknown command {cmd}.")) };
        let s = turn.s.clone();
        let old = {
            let mut d = s.d.lock().unwrap();
            d.left = None;
            d.owner = if q["stays"] == true { conn } else { 0 };
            d.slot.take()
        };
        if let Some(rx) = old {
            return match rx.recv_timeout(if cmd == "user" { PATIENCE } else { Duration::ZERO }) {
                Ok(r) if cmd == "user" => r,
                Ok(r) => r.map(|r| Reply { text: format!("The earlier step finished first; send this one again if you still need it.\n{}", r.text), ..r }),
                Err(_) => {
                    s.d.lock().unwrap().slot = Some(rx);
                    Err(waiting(&s))
                }
            };
        }
        if cmd == "user" && text(q, "ask").is_empty() {
            return say("Nothing is waiting for the user.");
        }
        let (tx, rx) = channel();
        let (hub, s2, q2) = (self.arc(), s.clone(), q.clone());
        std::thread::spawn(move || {
            turn.wait();
            {
                let mut d = s2.d.lock().unwrap();
                d.busy = true;
                d.used = Instant::now();
            }
            hub.publish();
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut r = hub.job(&s2, &q2);
                for wait in [700, 2500] {
                    if !r.as_ref().is_err_and(|e| e.contains(crate::cdp::CLOSED)) || !matches!(text(&q2, "cmd"), "look" | "open") {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(wait));
                    r = hub.job(&s2, &q2);
                }
                r
            })).unwrap_or_else(|_| Err("Vela hit an internal error on this step.".into()));
            {
                let mut d = s2.d.lock().unwrap();
                d.busy = false;
                d.used = Instant::now();
                if let Some(t) = d.tabs.get(d.active) {
                    let u = t.lock().url.clone();
                    if u.starts_with("http") {
                        d.last_url = u;
                    }
                }
            }
            hub.recast();
            hub.publish();
            hub.tick.notify_all();
            drop(turn);
            let _ = tx.send(r);
        });
        match rx.recv_timeout(PATIENCE) {
            Ok(r) => r,
            Err(RecvTimeoutError::Disconnected) => Err("Vela hit an internal error on this step.".into()),
            Err(RecvTimeoutError::Timeout) => {
                s.d.lock().unwrap().slot = Some(rx);
                Err(waiting(&s))
            }
        }
    }

    fn from_app(self: &Arc<Self>, cmd: &str, q: &Value, conn: u64) -> Res {
        let s = self.sessions.lock().unwrap().get(text(q, "session")).cloned();
        match cmd {
            "answer" => {
                let mut a = self.asks.lock().unwrap();
                if let Some(i) = a.iter().position(|a| a.id == q["ask"].as_u64().unwrap_or(0)) {
                    let _ = a.remove(i).tx.send((q["yes"] == true, q["always"] == true));
                }
            }
            "browse" => {
                let url = fix_url(text(q, "url"));
                if !(url.is_empty() || web(&url) || url.starts_with("file:") || url.starts_with("chrome:")) {
                    return Err("That address cannot be opened. Use one that starts with http or https.".into());
                }
                let _one = self.opening.lock().unwrap();
                let b = self.browser()?;
                let (tabs, place) = {
                    let m = self.mine.lock().unwrap();
                    (m.tabs.clone(), m.place.clone())
                };
                b.browse(&url, &tabs, &place)?;
                self.note_yours();
            }
            "take" => {
                let s = s.ok_or("That session has ended.")?;
                s.d.lock().unwrap().held.get_or_insert_with(|| "You took control.".into());
                self.tab(&s)?.place(true)?;
            }
            "release" => {
                let s = s.ok_or("That session has ended.")?;
                let t = {
                    let mut d = s.d.lock().unwrap();
                    d.held = None;
                    d.wall = false;
                    d.used = Instant::now();
                    d.tabs.get(d.active).cloned()
                };
                if let Some(t) = t {
                    self.put_away(&t);
                }
                s.free.notify_all();
                self.tick.notify_all();
            }
            "view" => {
                for a in self.apps.lock().unwrap().iter_mut().filter(|a| a.id == conn) {
                    a.view = q["session"].as_str().map(str::to_owned);
                }
                if let Some(t) = self.casting.lock().unwrap().take() {
                    t.cast(false);
                }
                self.recast();
                return say("");
            }
            "settings" => {
                let c = Config::from(&q["settings"]);
                c.save()?;
                *self.cfg.lock().unwrap() = c;
            }
            "end" => self.end(&s.ok_or("That session has ended.")?),
            "forget_flow" => {
                std::fs::remove_file(config::home().join("flows").join(slug(text(q, "name")) + ".json")).map_err(|e| format!("The flow could not be deleted: {e}"))?;
            }
            _ => {}
        }
        self.publish();
        say("")
    }

    fn recast(&self) {
        let want = {
            let apps = self.apps.lock().unwrap();
            apps.iter().find_map(|a| a.view.clone())
        }
        .and_then(|n| self.sessions.lock().unwrap().get(&n).cloned())
        .and_then(|s| {
            let d = s.d.lock().unwrap();
            d.tabs.get(d.active).cloned()
        });
        let mut c = self.casting.lock().unwrap();
        let same = match (&*c, &want) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            if let Some(t) = c.take() {
                t.cast(false);
            }
            if let Some(t) = &want {
                t.cast(true);
                let (t, hub, was) = (t.clone(), self.arc(), t.lock().pics);
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(500));
                    let still = t.lock().pics == was;
                    if still && let Ok(p) = t.shot(None) {
                        let name = hub.owner(&t).map(|s| s.name.clone());
                        hub.push(&json!({"ev": "frame", "session": name, "data": p.b64}), true);
                    }
                });
            }
            *c = want;
        }
    }

    fn job(&self, s: &Arc<Session>, q: &Value) -> Res {
        match text(q, "cmd") {
            "open" => {
                let url = fix_url(text(q, "url"));
                if url.is_empty() {
                    return Err("open needs a url.".into());
                }
                self.prepare(s, q)?;
                let step = json!({"do": if q["new_tab"] == true { "open_tab" } else { "open" }, "text": url});
                self.act(s, &[step], &Value::Null, true)
            }
            "act" => {
                let steps = q["steps"].as_array().cloned().unwrap_or_default();
                if steps.is_empty() {
                    return Err("act needs at least one step.".into());
                }
                self.act(s, &steps, &Value::Null, false)
            }
            "look" => {
                self.wait_free(s)?;
                self.look(s, q)
            }
            "tabs" => self.tabs(s, q),
            "user" => {
                self.hold(s, text(q, "ask"));
                self.wait_free(s)?;
                let r = self.look(s, &json!({}))?;
                Ok(Reply { text: format!("The user is done and gave control back.\n{}", r.text), ..r })
            }
            "flow" => self.flow(s, q),
            c => Err(format!("Unknown command {c}.")),
        }
    }

    fn prepare(&self, s: &Arc<Session>, q: &Value) -> Result<(), String> {
        if let Some(p) = q["proxy"].as_str().filter(|p| !p.is_empty()) {
            let ok = p.split_once("://").is_some_and(|(k, h)| matches!(k, "http" | "https" | "socks4" | "socks5") && h.rsplit_once(':').is_some_and(|(h, n)| !h.is_empty() && !h.contains(['@', '/', ';', ',', ' ']) && n.parse::<u16>().is_ok()));
            if !ok {
                return Err("proxy must look like http://host:8080 or socks5://host:1080, without a user name or password".into());
            }
            let mut d = s.d.lock().unwrap();
            if !s.isolated {
                return Err("A proxy needs isolated:true, because the other sessions share one connection.".into());
            }
            if !d.ctx.is_empty() && d.proxy != p {
                return Err("This session already started without that proxy. Use another session name.".into());
            }
            d.proxy = p.into();
        }
        let size = match q["size"].as_str().filter(|z| !z.is_empty()) {
            Some(z) => {
                let (w, h) = z.split_once('x').and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?))).filter(|(w, h)| (200..=4000).contains(w) && (200..=4000).contains(h)).ok_or("size must look like 390x844, from 200 to 4000")?;
                Some((w, h))
            }
            None => None,
        };
        let rules = q["rules"].as_array();
        for r in rules.into_iter().flatten() {
            if let Some(host) = net::rule(r)? {
                let url = text(r, "url");
                safety::url_ok(&self.cfg.lock().unwrap(), url)?;
                self.approve(s, "rewrite", url, &format!("{} wants to change what {host} sends or gets in its tabs", s.name))?;
            }
        }
        if size.is_none() && rules.is_none() {
            return Ok(());
        }
        {
            let mut set = s.setup.lock().unwrap();
            set.size = size.or(set.size);
            if let Some(r) = rules {
                set.rules.clone_from(r);
            }
        }
        let (tabs, held) = {
            let d = s.d.lock().unwrap();
            (d.tabs.clone(), d.held.is_some())
        };
        for t in tabs {
            t.apply();
            if size.is_some() && !held {
                t.place(false)?;
            }
        }
        Ok(())
    }

    fn hold(&self, s: &Arc<Session>, why: &str) {
        s.d.lock().unwrap().held = Some(why.chars().take(400).collect());
        self.publish();
        self.need_app();
    }

    fn put_away(&self, t: &Arc<Tab>) {
        let b = self.browser.lock().unwrap().clone();
        if let Some(b) = b {
            let _ = b.put_away(t);
        }
    }

    fn watch_wall(&self, s: &Arc<Session>, t: &Arc<Tab>) {
        let (hub, s, t) = (self.arc(), s.clone(), t.clone());
        std::thread::spawn(move || {
            let mut clear = 0;
            while clear < 2 {
                std::thread::sleep(Duration::from_millis(1500));
                if !s.d.lock().unwrap().wall || t.lock().gone {
                    return;
                }
                let ok = t.js("document.readyState === 'complete' && !__v.signals().challenge").is_ok_and(|v| v == true);
                clear = if ok { clear + 1 } else { 0 };
            }
            {
                let mut d = s.d.lock().unwrap();
                if !std::mem::take(&mut d.wall) {
                    return;
                }
                d.held = None;
                d.used = Instant::now();
            }
            hub.put_away(&t);
            s.free.notify_all();
            hub.publish();
            hub.tick.notify_all();
        });
    }

    fn snapshot(&self, s: &Arc<Session>, t: &Arc<Tab>, opts: Value) -> Result<Page, String> {
        let mut o = json!({"p": "", "refs": true});
        for (k, v) in opts.as_object().into_iter().flatten() {
            o[k] = v.clone();
        }
        let mut p = Page::from(t.snap(&o)?);
        self.guard(s, t, &p.url)?;
        let walled = |p: &Page| p.sig["challenge"] == true && !safety::local(&safety::host(&p.url));
        if !walled(&p) {
            s.d.lock().unwrap().asked_url.clear();
        } else if s.d.lock().unwrap().asked_url != p.url {
            let end = Instant::now() + CLEARS;
            while walled(&p) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(700));
                if let Ok(n) = t.snap(&o) {
                    p = Page::from(n);
                }
            }
            if !walled(&p) {
                let _ = t.settle(Duration::from_secs(5));
                p = Page::from(t.snap(&o)?);
                self.guard(s, t, &p.url)?;
                return Ok(p);
            }
            {
                let mut d = s.d.lock().unwrap();
                d.asked_url.clone_from(&p.url);
                d.wall = true;
                drop(d);
                self.watch_wall(s, t);
                self.hold(s, &format!("{} wants to check that a person is here. Open the window, finish the check, then hand back.", safety::host(&p.url)));
            }
        }
        Ok(p)
    }

    fn look(&self, s: &Arc<Session>, q: &Value) -> Res {
        let t = self.tab(s)?;
        if let Some((kind, msg)) = t.lock().dialog.clone() {
            return say(format!("The page shows a {kind} dialog: \"{msg}\". Answer it with do:dialog, text:\"accept\" or \"dismiss\"."));
        }
        let on = q["on"].as_str().filter(|o| !o.is_empty());
        let kind = match text(q, "as") {
            "" if q["screenshot"] == true => "screenshot",
            "" if q["text"] == true => "text",
            k => k,
        };
        let js = q["js"].as_str().filter(|j| !j.is_empty());
        if js.is_some() || q["extract"].is_object() || matches!(kind, "html" | "pdf" | "full_screenshot") {
            let tabs = s.d.lock().unwrap().tabs.clone();
            if tabs.iter().any(|t| t.lock().secret) {
                return Err("A saved secret was typed on this page, so js, extract, html, pdf and full_screenshot are off until it loads another page. The other ways to read it still work.".into());
            }
        }
        if kind == "screenshot" && t.lock().secret {
            let n = t.lock().frames.len();
            if (0..=n).any(|f| t.on(f, "__v.exposed()").is_ok_and(|v| v == true)) {
                return Err("The page shows a saved secret in plain text, so no picture was taken. Hide it again first.".into());
            }
        }
        if kind == "full_screenshot" {
            let p = t.full_shot()?;
            return Ok(Reply { ok: true, text: format!("The whole page, {}x{}.", p.w, p.h), image: Some(p.b64) });
        }
        if kind == "screenshot" {
            let clip = match on {
                Some(o) => {
                    let (f, id) = self.find(&t, o, "", Duration::from_secs(3))?;
                    let b = t.on(f, &format!("__v.box({id})"))?;
                    let (x, y) = t.offset(f)?;
                    let g = |i: usize| b[i].as_f64().unwrap_or(0.0);
                    Some([g(0) + x, g(1) + y, g(2), g(3)])
                }
                None => None,
            };
            let p = t.shot(clip)?;
            let hint = if clip.is_none() { " Click a position with do:click_at, text:\"x,y\"." } else { "" };
            return Ok(Reply { ok: true, text: format!("{}x{}.{hint}", p.w, p.h), image: Some(p.b64) });
        }
        if let Some(js) = js {
            let v = t.read_only(js)?;
            let out = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            let cut: String = out.chars().take(2 * crate::view::BUDGET).collect();
            let more = if cut.len() < out.len() { "\nCut here; return less." } else { "" };
            return say(crate::view::wrap(&self.tag, &cut) + more);
        }
        let from = q["from"].as_u64().map(|n| n as usize);
        if q["extract"].is_object() || !matches!(kind, "" | "text") {
            return self.read(s, &t, q, kind, on, from);
        }
        if let Some(o) = on {
            let (f, id) = self.find(&t, o, "", Duration::from_secs(3))?;
            let i = t.on(f, &format!("__v.info({id})"))?;
            let p = Page::from(t.on(f, &format!("__v.snap({{on:{id},full:true,links:true,p:''}})"))?);
            let mut out = format!("{} \"{}\"", text(&i, "role"), text(&i, "name"));
            for k in ["href", "value"] {
                if !text(&i, k).is_empty() {
                    out += &format!("\n{k}: {}", text(&i, k).chars().take(3000).collect::<String>());
                }
            }
            return say(format!("{out}\n{}", crate::view::wrap(&self.tag, &p.lines.join("\n").chars().take(crate::view::BUDGET).collect::<String>())));
        }
        if kind == "text" {
            let p = self.snapshot(s, &t, json!({"full": true, "main": true, "refs": false}))?;
            return say(match q["find"].as_str() {
                Some(f) => p.find(&self.tag, f),
                None => p.show(&self.tag, Some(from.unwrap_or(0)), &[]),
            });
        }
        let p = self.snapshot(s, &t, json!({"all": q["all"] == true}))?;
        let body = match q["find"].as_str().filter(|f| !f.is_empty()) {
            Some(f) => p.find(&self.tag, f),
            None => p.show(&self.tag, from, &[]),
        };
        let extra = self.notices(s, &t, &p);
        let mut st = t.lock();
        st.shown_url = p.url;
        st.shown = p.lines;
        drop(st);
        say(extra + &body)
    }

    fn read(&self, s: &Arc<Session>, t: &Arc<Tab>, q: &Value, kind: &str, on: Option<&str>, from: Option<usize>) -> Res {
        let (f, id) = match on {
            Some(o) => self.find(t, o, "", Duration::from_secs(3))?,
            None => (0, 0),
        };
        let wrap = |v: &Value| {
            let full = serde_json::to_string_pretty(v).unwrap_or_default();
            let cut: String = full.chars().take(4 * crate::view::BUDGET).collect();
            say(crate::view::wrap(&self.tag, &cut) + if cut.len() < full.len() { "\nCut here; ask for less." } else { "" })
        };
        if q["extract"].is_object() {
            let v = t.on(f, &format!("__v.extract({},{id})", q["extract"]))?;
            return match v["err"].as_str() {
                Some(e) => Err(format!("extract failed: {e}")),
                None => wrap(&v["got"]),
            };
        }
        let list = |v: Value| strings(&v);
        let lines: Vec<String> = match kind {
            "markdown" => {
                t.map_frames();
                t.markdown(f, id, 0)?.lines().map(str::to_owned).collect()
            }
            "html" => t.on(f, &format!("__v.html({id})"))?.as_str().unwrap_or("").lines().map(str::to_owned).collect(),
            "links" => list(t.on(f, &format!("__v.links({id})"))?),
            "forms" => {
                t.map_frames();
                let n = t.lock().frames.len();
                let mut all = list(t.js("__v.forms('')")?);
                all.extend((1..=n).flat_map(|f| list(t.on(f, &format!("__v.forms('f{f}')")).unwrap_or_default())));
                all
            }
            "cookies" => t.cookies()?,
            "meta" => return wrap(&t.js("__v.meta()")?),
            "pdf" => return self.save(q, &t.url(), "pdf", &t.pdf()?),
            "har" => {
                let d = s.d.lock().unwrap();
                let open: Vec<_> = d.tabs.iter().map(|t| t.lock()).collect();
                let h = net::har(d.net.iter().chain(open.iter().flat_map(|t| &t.net)));
                drop(open);
                drop(d);
                let n = h["log"]["entries"].as_array().map_or(0, Vec::len);
                return self.save(q, &t.url(), "har", h.to_string().as_bytes()).map(|r| Reply { text: format!("{n} requests, without cookies, sign-in headers and bodies. {}", r.text), ..r });
            }
            k => return Err(format!("look cannot read as {k}; use text, markdown, html, links, forms, meta, cookies, screenshot, full_screenshot, pdf or har")),
        };
        if lines.is_empty() {
            return say(format!("There is no {kind} here."));
        }
        let p = Page::text(t.url(), t.lock().title.clone(), lines);
        say(match q["find"].as_str().filter(|f| !f.is_empty()) {
            Some(w) => p.find(&self.tag, w),
            None => p.show(&self.tag, Some(from.unwrap_or(0)), &[]),
        })
    }

    fn save(&self, q: &Value, url: &str, ext: &str, data: &[u8]) -> Res {
        let path = match q["save_as"].as_str() {
            Some(p) => p.into(),
            None => {
                let dir = config::home().join("saved");
                std::fs::create_dir_all(&dir).map_err(|e| format!("The folder for saved files could not be made: {e}"))?;
                dir.join(format!("{}-{}.{ext}", slug(&safety::host(url)), now_ms()))
            }
        };
        std::fs::write(&path, data).map_err(|e| format!("The file could not be saved: {e}"))?;
        say(format!("Saved to {}", path.display()))
    }

    fn notices(&self, s: &Arc<Session>, t: &Arc<Tab>, p: &Page) -> String {
        let mut out = String::new();
        let (notes, status) = {
            let mut st = t.lock();
            (std::mem::take(&mut st.notes), st.status)
        };
        for n in notes {
            out += &format!("Note: {n}.\n");
        }
        if s.d.lock().unwrap().held.is_some() {
            out += "This site wants a human check. The user has been asked to do it; call user to wait for them. Do not try to get past it yourself.\n";
        } else if p.sig["challenge"] == true && !safety::local(&safety::host(&p.url)) {
            out += "The human check is still there. Call user with ask, or stop and tell the user. Do not try to get past it yourself.\n";
        } else if p.sig["denied"] == true {
            out += "This site refused the browser. Trying again will not help: use another source, or tell the user.\n";
        } else if status >= 400 {
            out += &format!("Note: the site answered with HTTP {status}.\n");
        }
        if p.sig["check"] == true && t.lock().shown_url != p.url {
            out += "Note: a form here has a human check. Fill in the rest, then call user with ask for the check.\n";
        }
        if (p.sig["otp"] == true || p.sig["password"] == true) && t.lock().shown_url != p.url {
            out += "Note: this page asks for a sign-in. Use user with ask so the user signs in; the login is then saved.\n";
        }
        out
    }

    fn tabs(&self, s: &Arc<Session>, q: &Value) -> Res {
        let get = |k: &str| q[k].as_u64().map(|n| (n as usize).saturating_sub(1));
        if let Some(i) = get("close") {
            let t = s.d.lock().unwrap().tabs.get(i).cloned().ok_or("There is no tab with that number.")?;
            t.close();
            drop_tab(&mut s.d.lock().unwrap(), &t);
        }
        if let Some(i) = get("switch") {
            let mut d = s.d.lock().unwrap();
            if i >= d.tabs.len() {
                return Err("There is no tab with that number.".into());
            }
            d.active = i;
            drop(d);
            return self.look(s, &json!({}));
        }
        let d = s.d.lock().unwrap();
        if d.tabs.is_empty() {
            return say("No tabs are open.");
        }
        let l: Vec<_> = d
            .tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let st = t.lock();
                format!("{}{} {} | {}", i + 1, if i == d.active { "*" } else { "" }, st.title, st.url)
            })
            .collect();
        say(l.join("\n"))
    }

    fn find(&self, t: &Arc<Tab>, on: &str, css: &str, wait: Duration) -> Result<(usize, u64), String> {
        if on.is_empty() {
            return Err("this step needs on: a ref like e12, or a name like button \"Save\"".into());
        }
        if let Some((f, id)) = parse_ref(on) {
            if t.on(f, &format!("!!__v.node({id})"))? == true {
                return Ok((f, id));
            }
            return Err(format!("{on} is no longer on the page; look again"));
        }
        let (role, name) = parse_name(on);
        let end = Instant::now() + wait;
        let mut first = true;
        loop {
            if !std::mem::take(&mut first) && t.js("frames.length").is_ok_and(|n| n != 0) {
                t.map_frames();
            }
            let n = t.lock().frames.len();
            let mut many = vec![];
            for f in 0..=n {
                let r = t.on(f, &format!("__v.locate({},{},{})", json!(role), json!(name), json!(css))).unwrap_or_default();
                for h in r.as_array().into_iter().flatten() {
                    let pre = if f == 0 { String::new() } else { format!("f{f}") };
                    many.push((f, h["id"].as_u64().unwrap_or(0), format!("{pre}e{} {}", h["id"], text(h, "d"))));
                }
            }
            if many.len() == 1 {
                return Ok((many[0].0, many[0].1));
            }
            if Instant::now() >= end {
                return Err(if many.is_empty() {
                    format!("nothing on the page is named {on}")
                } else {
                    format!("{} things match {on}; use one ref: {}", many.len(), many.iter().take(8).map(|m| m.2.clone()).collect::<Vec<_>>().join(", "))
                });
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    fn approve(&self, s: &Arc<Session>, kind: &str, url: &str, what: &str) -> Result<(), String> {
        let site = if kind == "login" { safety::site(url) } else { safety::host(url) };
        {
            let c = self.cfg.lock().unwrap();
            if safety::local(&site) || !c.ask.iter().any(|k| k == kind) || c.always.iter().any(|(h, k)| *h == site && k == kind) {
                return Ok(());
            }
        }
        let (tx, rx) = channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.asks.lock().unwrap().push(Ask { id, session: s.name.clone(), kind: kind.into(), site: site.clone(), text: what.into(), tx });
        self.publish();
        self.need_app();
        let r = rx.recv_timeout(ANSWER);
        self.asks.lock().unwrap().retain(|a| a.id != id);
        match r {
            Ok((true, always)) => {
                if always && kind != "purchase" {
                    let mut c = self.cfg.lock().unwrap();
                    c.always.push((site, kind.into()));
                    let _ = c.save();
                }
                Ok(())
            }
            Ok(_) => Err("the user said no to this step; do not try it another way".into()),
            Err(RecvTimeoutError::Disconnected) => Err("the user closed this session".into()),
            Err(_) => Err("the user did not answer, so this step was not done".into()),
        }
    }

    fn act(&self, s: &Arc<Session>, steps: &[Value], params: &Value, fresh: bool) -> Res {
        let mut done = vec![];
        let mut failed = None;
        for (i, step) in steps.iter().enumerate() {
            self.wait_free(s)?;
            let mut step = step.clone();
            for (k, v) in params.as_object().into_iter().flatten() {
                for f in ["text", "on", "to"] {
                    if let Some(x) = step[f].as_str() {
                        step[f] = x.replace(&format!("{{{{{k}}}}}"), v.as_str().unwrap_or(&v.to_string())).into();
                    }
                }
            }
            let start = Instant::now();
            let mut rec = step.clone();
            let r = self.step(s, &step, &mut rec);
            let url = s.d.lock().unwrap().tabs.iter().map(|t| t.lock().url.clone()).next_back().unwrap_or_default();
            let entry = json!({"t": now_ms(), "ms": start.elapsed().as_millis() as u64, "ok": r.is_ok(), "step": rec, "note": r.as_ref().map_or_else(Clone::clone, Clone::clone), "url": url});
            self.log(s, entry);
            match r {
                Ok(n) => done.push(if n.is_empty() { None } else { Some(format!("{}. {n}", i + 1)) }),
                Err(e) => {
                    failed = Some(format!("Step {} ({} {}) did not work: {e}.", i + 1, text(&step, "do"), if text(&step, "on").is_empty() { text(&step, "text") } else { text(&step, "on") }));
                    break;
                }
            }
        }
        let mut out = String::new();
        if let Some(f) = &failed {
            out += f;
            if !done.is_empty() {
                out += &format!(" The {} before it worked.", if done.len() == 1 { "step".into() } else { format!("{} steps", done.len()) });
            }
            out.push('\n');
        }
        for n in done.iter().flatten() {
            out += n;
            out.push('\n');
        }
        let t = match self.tab(s) {
            Ok(t) => t,
            Err(e) if failed.is_some() || !done.is_empty() => return Ok(Reply { ok: failed.is_none(), text: out + &e, image: None }),
            Err(e) => return Err(e),
        };
        if let Some((kind, msg)) = t.lock().dialog.clone() {
            out += &format!("The page shows a {kind} dialog: \"{msg}\". Answer it with do:dialog, text:\"accept\" or \"dismiss\".");
            return Ok(Reply { ok: failed.is_none(), text: out, image: None });
        }
        let same = |p: &Page| !fresh && failed.is_none() && {
            let st = t.lock();
            st.shown == p.lines && st.shown_url == p.url
        };
        let mut p = self.snapshot(s, &t, json!({}));
        if p.as_ref().is_ok_and(|p| p.lines.is_empty() && p.url.starts_with("http")) {
            let _ = t.js("__v.change(3000)");
            let _ = t.settle(Duration::from_secs(4));
            p = self.snapshot(s, &t, json!({}));
        }
        if fresh && p.as_ref().is_ok_and(|p| p.lines.is_empty() && p.url.starts_with("http")) {
            t.lock().loading = true;
            let _ = t.call("Page.reload", json!({}));
            let _ = t.settle(Duration::from_secs(10));
            p = self.snapshot(s, &t, json!({}));
        }
        let end = Instant::now() + Duration::from_millis(1300);
        while p.as_ref().is_ok_and(same) && Instant::now() < end {
            let _ = t.js(&format!("__v.change({})", end.saturating_duration_since(Instant::now()).as_millis()));
            let _ = t.settle(Duration::from_secs(5));
            p = self.snapshot(s, &t, json!({}));
        }
        let p = match p {
            Ok(p) => p,
            Err(e) => return Ok(Reply { ok: failed.is_none(), text: format!("{out}The page could not be read: {e}."), image: None }),
        };
        out += &self.notices(s, &t, &p);
        let (old, old_url) = {
            let st = t.lock();
            (st.shown.clone(), st.shown_url.clone())
        };
        if !fresh && p.lines.is_empty() && !old.is_empty() && p.url.starts_with("http") {
            out += "The page went blank, so its own script probably crashed on the last step. Reload it and do that part another way.\n";
        }
        out += &if fresh { p.show(&self.tag, None, if safety::host(&p.url) == safety::host(&old_url) { &old } else { &[] }) } else { p.diff(&self.tag, &old, &old_url) };
        let mut st = t.lock();
        st.shown_url = p.url;
        st.shown = p.lines;
        drop(st);
        Ok(Reply { ok: failed.is_none(), text: out, image: None })
    }

    fn log(&self, s: &Arc<Session>, e: Value) {
        let dir = config::home().join("logs");
        let _ = std::fs::create_dir_all(&dir);
        if let Ok(mut f) = std::fs::File::options().create(true).append(true).open(dir.join(format!("{}.jsonl", s.name))) {
            let _ = writeln!(f, "{e}");
        }
        s.d.lock().unwrap().log.push(e);
        self.publish();
    }

    fn step(&self, s: &Arc<Session>, step: &Value, rec: &mut Value) -> Result<String, String> {
        let act = text(step, "do");
        let val = step["text"].as_str().map_or_else(|| if step["text"].is_null() { String::new() } else { step["text"].to_string() }, str::to_owned);
        if act == "open" || act == "open_tab" {
            let url = fix_url(&val);
            safety::url_ok(&self.cfg.lock().unwrap(), &url)?;
            if self.may(Some(s), &url).is_err() {
                self.approve(s, "login", &url, &format!("{} wants to open {url}", s.name))?;
                s.d.lock().unwrap().sites.push(safety::site(&url));
            }
            let host = safety::host(&url);
            if !safety::local(&host) {
                let wait = {
                    let mut p = self.pace.lock().unwrap();
                    let (at, gap) = p.get(&host).copied().unwrap_or((Instant::now() - Duration::from_secs(60), 700));
                    let w = (at + Duration::from_millis(gap)).saturating_duration_since(Instant::now());
                    p.insert(host.clone(), (Instant::now() + w, 700));
                    w
                };
                std::thread::sleep(wait);
            }
            let have = act == "open" && !s.d.lock().unwrap().tabs.is_empty();
            let tab = if have { s.d.lock().unwrap().pick() } else { None };
            if let Some(t) = &tab {
                t.freeze(false);
            }
            let t = self.load(s, &url, tab)?;
            if matches!(t.lock().status, 429 | 503) {
                self.pace.lock().unwrap().insert(host, (Instant::now(), 15_000));
            }
            return Ok(String::new());
        }
        let t = self.tab(s)?;
        if t.lock().dialog.is_some() && act != "dialog" {
            return Err("a dialog is open; answer it first with do:dialog".into());
        }
        let on = text(step, "on");
        let target = |on: &str| self.find(&t, on, text(step, "css"), Duration::from_secs(5));
        let done = || t.settle(Duration::from_secs(8));
        let mut describe = |f: usize, i: &Value| {
            rec["on"] = format!("{} \"{}\"", text(i, "role"), text(i, "name")).into();
            if f == 0 {
                rec["css"] = i["css"].clone();
            }
        };
        let info = |f: usize, id: u64| -> Result<Value, String> {
            let i = t.on(f, &format!("__v.info({id})"))?;
            if i.is_null() { Err("that element is no longer on the page; look again".into()) } else { Ok(i) }
        };
        let gate = |i: &Value| -> Result<(), String> {
            safety::click(i).map_or(Ok(()), |k| self.approve(s, k, &t.url(), &format!("Click \"{}\"", text(i, "name"))))
        };
        let press = |x: f64, y: f64, b: &str, n: u32| match t.click(x, y, b, n) {
            Err(e) if e == DIALOG || e.contains("closed") => Ok(()),
            r => r,
        };
        match act {
            "click" if step["to"] == "gone" => {
                let (f, id) = target(on)?;
                let mut one = step.clone();
                one["to"] = Value::Null;
                let ready = || t.on(f, &format!("__v.ready({id})")).is_ok_and(|r| r == true);
                let size = || t.on(f, "__v.size()").unwrap_or_default();
                let mut n = 0;
                loop {
                    let was = size();
                    self.step(s, &one, rec)?;
                    n += 1;
                    let end = Instant::now() + Duration::from_millis(2500);
                    while (size() == was || !ready()) && Instant::now() < end {
                        std::thread::sleep(Duration::from_millis(60));
                    }
                    if !ready() {
                        return Ok(format!("clicked {n} times until it was gone"));
                    }
                    if size() == was {
                        return Ok(format!("clicked {n} times; the last click changed nothing"));
                    }
                    if n == 60 {
                        return Ok("clicked 60 times and it is still there; send it again to go on".into());
                    }
                }
            }
            "click" | "double_click" | "right_click" | "hover" if spot(on).is_some() => {
                let (x, y) = spot(on).unwrap_or_default();
                let i = t.js(&format!("__v.at({x},{y})"))?;
                if act == "hover" {
                    t.move_to(x, y, "none")?;
                    std::thread::sleep(Duration::from_millis(150));
                } else {
                    gate(&i)?;
                    press(x, y, if act == "right_click" { "right" } else { "left" }, if act == "double_click" { 2 } else { 1 })?;
                }
                done()?;
                Ok(format!("at that position: {} \"{}\"", text(&i, "role"), text(&i, "name").chars().take(60).collect::<String>()))
            }
            "click" | "double_click" | "right_click" | "check" | "uncheck" => {
                let (f, id) = target(on)?;
                let i = info(f, id)?;
                describe(f, &i);
                if i["disabled"] == true {
                    return Err("it is disabled".into());
                }
                let want = act == "check";
                let toggle = want || act == "uncheck";
                if toggle && i["checked"] == want {
                    return Ok(format!("\"{}\" was already {act}ed", text(&i, "name")));
                }
                if text(&i, "type") == "file" {
                    return Err("this opens a file picker; use do:upload with the file path instead".into());
                }
                t.point(f, id)?;
                gate(&i)?;
                let (x, y) = t.point(f, id)?;
                if act == "click" {
                    t.on(f, &format!("__v.arm({id})"))?;
                }
                press(x, y, if act == "right_click" { "right" } else { "left" }, if act == "double_click" { 2 } else { 1 })?;
                for n in 0..6 {
                    if act != "click" || t.lock().dialog.is_some() {
                        break;
                    }
                    let miss = t.on(f, "__v.missed()").unwrap_or_default();
                    let moved = miss == "moved";
                    match miss {
                        _ if moved && n == 5 => return Err("it keeps moving, so nothing was clicked; try again, or look for a way to pause or sort the list".into()),
                        _ if moved => {}
                        Value::String(other) => return Err(format!("the page moved during the click, and it landed on {other}; check what that did")),
                        Value::Bool(true) if n < 3 => {}
                        _ => break,
                    }
                    let (x, y) = match t.point(f, id) {
                        Ok(p) => p,
                        Err(e) if moved => return Err(e),
                        Err(_) => break,
                    };
                    t.on(f, &format!("__v.arm({id})"))?;
                    press(x, y, "left", 1)?;
                }
                done()?;
                if toggle && info(f, id).is_ok_and(|n| n["checked"] != want) {
                    return Err(format!("it was clicked but is still not {act}ed"));
                }
                Ok(String::new())
            }
            "click_at" => {
                let mut p = val.split([',', ' ']).filter_map(|n| n.trim().parse::<f64>().ok());
                let (Some(x), Some(y)) = (p.next(), p.next()) else { return Err("click_at needs text:\"x,y\"".into()) };
                let i = t.js(&format!("__v.at({x},{y})"))?;
                gate(&i)?;
                press(x, y, "left", 1)?;
                done()?;
                Ok(format!("clicked {} \"{}\"", text(&i, "role"), text(&i, "name").chars().take(60).collect::<String>()))
            }
            "hover" => {
                let (f, id) = target(on)?;
                describe(f, &info(f, id)?);
                let (x, y) = t.point(f, id)?;
                t.move_to(x, y, "none")?;
                std::thread::sleep(Duration::from_millis(150));
                done().map(|()| String::new())
            }
            "drag" => {
                let from = if spot(on).is_some() { None } else { Some(target(on)?) };
                let goal = text(step, "to");
                let to = if spot(goal).is_some() { None } else { Some(self.find(&t, goal, "", Duration::from_secs(3))?) };
                if let Some((f, id)) = from {
                    describe(f, &info(f, id)?);
                }
                if let Some((g, id)) = to {
                    let i = info(g, id)?;
                    rec["to"] = format!("{} \"{}\"", text(&i, "role"), text(&i, "name")).into();
                }
                let at = |r: Option<(usize, u64)>, p: &str| r.map_or_else(|| spot(p).ok_or_else(String::new), |(f, id)| t.point(f, id));
                let b = at(to, goal)?;
                let a = at(from, on)?;
                let b2 = at(to, goal).unwrap_or(b);
                let a = if b2 == b { a } else { at(from, on)? };
                t.drag(a, b2)?;
                done().map(|()| String::new())
            }
            "type" if on.is_empty() => {
                let mut f = 0;
                let i = loop {
                    let i = t.on(f, "__v.enter()")?;
                    let Some(o) = i["frame"].as_u64() else { break i };
                    t.map_frames();
                    f = t.lock().frames.iter().position(|x| x.1 == f && x.2 == o).ok_or("the focused frame cannot be reached; use fill with on")? + 1;
                };
                if i.is_null() {
                    return Err("nothing has the cursor; click into the text first, or use fill with on".into());
                }
                if safety::secret(&i) {
                    rec["text"] = "".into();
                    return Err("the cursor is in a password or card field; use fill with on".into());
                }
                for (n, line) in val.split('\n').enumerate() {
                    if n > 0 {
                        self.enter(s, &t)?;
                    }
                    t.type_text(line, line.chars().count() <= 60)?;
                }
                done().map(|()| String::new())
            }
            "fill" | "type" => {
                let (f, id) = target(on)?;
                let i = info(f, id)?;
                describe(f, &i);
                if i["disabled"] == true {
                    return Err("it is disabled".into());
                }
                let kind = text(&i, "type").to_owned();
                if i["edit"] != true && !matches!(text(&i, "tag"), "INPUT" | "TEXTAREA") {
                    return Err(format!("{} \"{}\" is not a text field", text(&i, "role"), text(&i, "name")));
                }
                let named = text(step, "secret");
                let saved = if named.is_empty() { None } else { Some(self.secret(s, &t, f, &i, named)?) };
                let val = saved.unwrap_or(val);
                if safety::secret(&i) {
                    rec["text"] = "".into();
                    rec["secret"] = if named.is_empty() { true.into() } else { named.into() };
                    if val.is_empty() {
                        self.hold(s, &format!("Type {} yourself, then hand back.", text(&i, "name")));
                        self.wait_free(s)?;
                        return Ok("the user filled it".into());
                    }
                    let what = if named.is_empty() { String::new() } else { format!("the saved secret {named} ") };
                    let at = t.on(f, "location.href")?;
                    self.approve(s, "password", &t.url(), &format!("Type {what}into \"{}\"", text(&i, "name")))?;
                    if !named.is_empty() {
                        if t.on(f, "location.href")? != at {
                            return Err("the page changed while waiting, so the secret was not typed".into());
                        }
                        t.on(f, &format!("__v.hush({id})"))?;
                        {
                            let mut st = t.lock();
                            st.secret = true;
                            st.had_secret = true;
                        }
                        let mut all = self.typed.lock().unwrap();
                        if val.chars().count() >= 4 && !all.contains(&val) {
                            all.push(val.clone());
                        }
                    }
                }
                if matches!(kind.as_str(), "date" | "time" | "datetime-local" | "month" | "week" | "color" | "range") {
                    let got = t.on(f, &format!("__v.set({id},{})", json!(val)))?;
                    done()?;
                    return if got == val.as_str() { Ok(String::new()) } else { Err(format!("a {kind} field did not take \"{val}\" (it now has {got}); use the format 2026-01-31 or 14:30")) };
                }
                let (x, y) = t.point(f, id)?;
                press(x, y, "left", 1)?;
                let check = || -> Result<String, String> { Ok(text(&info(f, id)?, "value").to_owned()) };
                let mut got = String::new();
                for slow in [val.chars().count() <= 60, true] {
                    if t.on(f, &format!("__v.focus({id})"))? != true {
                        return Err("the field did not take focus".into());
                    }
                    if val.is_empty() || (!got.is_empty() && !text(&info(f, id)?, "value").is_empty()) {
                        t.press("Backspace")?;
                    }
                    t.type_text(&val, slow)?;
                    done()?;
                    if safety::secret(&i) {
                        got.clone_from(&val);
                        break;
                    }
                    let Ok(g) = check() else { return Ok(String::new()) };
                    got = g;
                    if alnum(&got) == alnum(&val) {
                        break;
                    }
                }
                if alnum(&got) != alnum(&val) {
                    return Err(format!("the field now has \"{}\" instead", got.chars().take(200).collect::<String>()));
                }
                if text(step, "to") == "enter" {
                    self.enter(s, &t)?;
                    done()?;
                }
                if !named.is_empty() {
                    return Ok(format!("typed the saved secret {named}"));
                }
                Ok(String::new())
            }
            "select" => {
                let (f, id) = target(on)?;
                let i = info(f, id)?;
                describe(f, &i);
                if i["disabled"] == true {
                    return Err("it is disabled".into());
                }
                if i["edit"] == true {
                    let (x, y) = t.point(f, id)?;
                    press(x, y, "left", 1)?;
                    let ok = t.on(f, &format!("__v.choose({id},{})", json!(val)))? == true;
                    return if ok { Ok(format!("selected \"{val}\"")) } else { Err(format!("\"{val}\" is not in this text exactly like that")) };
                }
                let r = t.on(f, &format!("__v.pick({id},{})", json!(val)))?;
                if let Some(e) = r["err"].as_str() {
                    return Err(e.trim_end_matches('.').to_owned());
                }
                if r["custom"] == true {
                    let (x, y) = t.point(f, id)?;
                    press(x, y, "left", 1)?;
                    done()?;
                    let (g, o) = self.find(&t, &format!("option \"{val}\""), "", Duration::from_secs(2)).or_else(|_| self.find(&t, &val, "", Duration::from_secs(1)))?;
                    let (x, y) = t.point(g, o)?;
                    press(x, y, "left", 1)?;
                }
                done()?;
                Ok(String::new())
            }
            "press" => {
                if !on.is_empty() {
                    let (f, id) = target(on)?;
                    describe(f, &info(f, id)?);
                    t.on(f, &format!("__v.focus({id})"))?;
                }
                if val.eq_ignore_ascii_case("enter") || val.to_lowercase().ends_with("+enter") && !val.to_lowercase().starts_with("shift") || val.eq_ignore_ascii_case("space") {
                    self.guard_enter(s, &t)?;
                }
                match t.press(&val) {
                    Err(e) if e == DIALOG => {}
                    r => r?,
                }
                done().map(|()| String::new())
            }
            "scroll" if spot(on).is_some() => {
                let (x, y) = spot(on).unwrap_or_default();
                let (dx, dy) = match val.as_str() {
                    "" | "down" => (0.0, 500.0),
                    "up" => (0.0, -500.0),
                    "left" => (-500.0, 0.0),
                    "right" => (500.0, 0.0),
                    _ => return Err("at a position, scroll takes down, up, left or right".into()),
                };
                t.wheel(x, y, dx, dy)?;
                std::thread::sleep(Duration::from_millis(300));
                done().map(|()| String::new())
            }
            "scroll" => {
                let (f, id) = if on.is_empty() { (0, 0) } else { target(on)? };
                if val == "end" {
                    for n in 1..=40 {
                        let was = t.on(f, "__v.size()")?;
                        t.on(f, &format!("__v.scroll({id},9999)"))?;
                        done()?;
                        let end = Instant::now() + Duration::from_millis(2000);
                        while t.on(f, "__v.size()").is_ok_and(|s| s == was) && Instant::now() < end {
                            std::thread::sleep(Duration::from_millis(80));
                        }
                        if t.on(f, "__v.size()")? == was {
                            return Ok(format!("nothing more loads after {n} scrolls"));
                        }
                    }
                    return Ok("still loading more after 40 scrolls; send it again to go on".into());
                }
                let dy: f64 = match val.as_str() {
                    "" | "down" => 0.85,
                    "up" => -0.85,
                    "top" => -9999.0,
                    "bottom" => 9999.0,
                    "right" => 0.85,
                    "left" => -0.85,
                    v => v.strip_suffix('%').map_or_else(|| v.parse::<f64>(), |p| p.trim().parse::<f64>().map(|p| p / 100.0)).map_err(|_| "scroll takes down, up, left, right, top, bottom, end, a number of screens like 5, or a place like 80%")?,
                };
                let r = t.on(f, &format!("__v.scroll({id},{dy},{},{})", matches!(val.as_str(), "left" | "right"), val.ends_with('%')))?;
                done()?;
                let area = if r["root"] == true { "" } else { " of this area" };
                Ok(if r["moved"] == 0 { format!("already at the end{area}, nothing scrolled") } else { format!("now at screen {} of {}{area}", r["at"], r["of"]) })
            }
            "upload" => {
                let (f, id) = target(on)?;
                let i = info(f, id)?;
                describe(f, &i);
                if text(&i, "type") != "file" {
                    return Err("this is not a file field; find the one with role file".into());
                }
                let files: Vec<String> = val.split('|').map(|p| p.trim().to_owned()).collect();
                if let Some(m) = files.iter().find(|p| !std::path::Path::new(p).is_file()) {
                    return Err(format!("there is no file at {m}"));
                }
                let c = self.cfg.lock().unwrap().clone();
                if !files.iter().all(|p| c.trusts(p)) {
                    self.approve(s, "upload", &t.url(), &format!("Upload {}", files.join(", ")))?;
                }
                t.files(f, id, &files)?;
                done().map(|()| String::new())
            }
            "wait" => {
                if let Ok(n) = val.parse::<f64>() {
                    std::thread::sleep(Duration::from_secs_f64(n.clamp(0.0, 30.0)));
                    return Ok(String::new());
                }
                let gone = text(step, "to") == "gone";
                let end = Instant::now() + Duration::from_secs(20);
                loop {
                    let mut hit = false;
                    if t.js("frames.length").is_ok_and(|n| n != 0) {
                        t.map_frames();
                    }
                    let n = t.lock().frames.len();
                    for f in 0..=n {
                        hit |= t.on(f, &format!("__v.has({})", json!(val))).is_ok_and(|v| v == true);
                    }
                    if hit != gone {
                        return Ok(String::new());
                    }
                    if Instant::now() > end {
                        return Err(format!("\"{val}\" did not {} within 20 s", if gone { "go away" } else { "appear" }));
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            "back" | "forward" => {
                t.history(if act == "back" { -1 } else { 1 })?;
                std::thread::sleep(Duration::from_millis(100));
                done().map(|()| String::new())
            }
            "reload" => {
                t.lock().loading = true;
                t.call("Page.reload", json!({}))?;
                done().map(|()| String::new())
            }
            "clear_cookies" => {
                let ctx = s.d.lock().unwrap().ctx.clone();
                if !s.isolated || ctx.is_empty() {
                    return Err("only an isolated session can clear its cookies; this one shares the user's logins".into());
                }
                self.browser()?.clear_cookies(&ctx)?;
                Ok("cookies cleared; reload to see the page without them".into())
            }
            "dialog" => {
                let msg = t.lock().dialog.clone().ok_or("no dialog is open")?.1;
                let accept = val != "dismiss";
                if accept && let Some(k) = safety::words(&msg) {
                    self.approve(s, k, &t.url(), &format!("Accept \"{msg}\""))?;
                }
                t.answer(accept, text(step, "to"))?;
                done().map(|()| String::new())
            }
            "" => Err("each step needs do".into()),
            a => Err(format!("unknown step {a}; use click, fill, type, select, check, uncheck, press, hover, scroll, drag, upload, wait, back, forward, reload, dialog, clear_cookies, click_at, double_click, right_click or open")),
        }
    }

    fn secret(&self, s: &Arc<Session>, t: &Arc<Tab>, f: usize, i: &Value, name: &str) -> Result<String, String> {
        if !safety::secret(i) {
            return Err("a saved secret only goes into a password, code or card field".into());
        }
        let at = t.on(f, "location.href")?;
        let at = at.as_str().unwrap_or("");
        let host = safety::host(at);
        let here = |site: &str| safety::matches(&host, site);
        let Some((_, value)) = secrets::get(name)?.filter(|(site, _)| here(site)) else {
            let own: Vec<String> = secrets::list()?.into_iter().filter(|x| here(&x.1)).map(|x| x.0).collect();
            return Err(format!("there is no secret {name} for {host}; saved for it: {}. The user adds one with: vela secret add {name} {host}", if own.is_empty() { "none".into() } else { own.join(", ") }));
        };
        if !at.starts_with("https://") && !safety::local(&host) {
            return Err("this page is not encrypted (http), so the secret was not typed".into());
        }
        let set = s.setup.lock().unwrap();
        if set.scripted || set.rules.iter().any(|r| r["block"] != true && here(&safety::host(text(r, "url")))) {
            return Err("this session changes what the site sends, so saved secrets are off in it".into());
        }
        Ok(value)
    }

    fn guard_enter(&self, s: &Arc<Session>, t: &Arc<Tab>) -> Result<(), String> {
        let mut f = 0;
        for _ in 0..4 {
            let i = t.on(f, "__v.enter()")?;
            if let Some(o) = i["frame"].as_u64() {
                t.snap(&json!({"p": "", "refs": true}))?;
                let k = t.lock().frames.iter().position(|x| x.1 == f && x.2 == o);
                match k {
                    Some(k) => f = k + 1,
                    None => return Ok(()),
                }
                continue;
            }
            if let Some(k) = safety::click(&i) {
                self.approve(s, k, &t.url(), &format!("Press Enter to \"{}\"", text(&i, "name")))?;
            }
            break;
        }
        Ok(())
    }

    fn enter(&self, s: &Arc<Session>, t: &Arc<Tab>) -> Result<(), String> {
        self.guard_enter(s, t)?;
        match t.press("Enter") {
            Err(e) if e == DIALOG => Ok(()),
            r => r,
        }
    }

    fn flow(&self, s: &Arc<Session>, q: &Value) -> Res {
        let dir = config::home().join("flows");
        let name = |k: &str| slug(text(q, k));
        if q["save"].is_string() {
            let n = name("save");
            if n.is_empty() {
                return Err("Give the flow a name.".into());
            }
            let mut d = s.d.lock().unwrap();
            let mut steps: Vec<Value> = d.log[d.flow_from..].iter().filter(|e| e["ok"] == true).map(|e| e["step"].clone()).collect();
            if steps.is_empty() {
                return Err("There are no steps to save yet.".into());
            }
            for (k, v) in q["params"].as_object().into_iter().flatten() {
                let v = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
                for st in steps.iter_mut().filter(|_| !v.is_empty()) {
                    for f in ["text", "on"] {
                        if let Some(x) = st[f].as_str().filter(|x| x.contains(&v)) {
                            st[f] = x.replace(&v, &format!("{{{{{k}}}}}")).into();
                        }
                    }
                }
            }
            let _ = std::fs::create_dir_all(&dir);
            let keys: Vec<_> = q["params"].as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
            let body = json!({"name": n, "params": keys, "steps": steps});
            config::write(&dir.join(format!("{n}.json")), &serde_json::to_string_pretty(&body).unwrap()).map_err(|e| format!("The flow could not be saved: {e}"))?;
            d.flow_from = d.log.len();
            return say(format!("Saved {n} with {} steps.", steps.len()));
        }
        if q["run"].is_string() {
            let n = name("run");
            let raw = std::fs::read_to_string(dir.join(format!("{n}.json"))).map_err(|_| format!("There is no flow called {n}. Saved: {}", flows().join(", ")))?;
            let v: Value = serde_json::from_str(&raw).map_err(|_| format!("The file for {n} is damaged. Delete it and save the flow again."))?;
            let miss: Vec<_> = v["params"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|k| q["params"][*k].is_null()).collect();
            if !miss.is_empty() {
                return Err(format!("{n} needs params: {}", miss.join(", ")));
            }
            let steps = v["steps"].as_array().cloned().unwrap_or_default();
            let r = self.act(s, &steps, &q["params"], true)?;
            let head = if r.ok { format!("Ran {n}: all {} steps worked.\n", steps.len()) } else { "The flow stopped; carry on from here by hand.\n".into() };
            return Ok(Reply { text: head + &r.text, ..r });
        }
        let f = flows();
        say(if f.is_empty() { "No flows are saved.".into() } else { f.join("\n") })
    }

    fn housekeeping(&self) {
        let mut idle: Option<Instant> = None;
        let mut g = self.conns.lock().unwrap();
        loop {
            let conns = *g;
            drop(g);
            let now = Instant::now();
            let mut next: Option<Instant> = None;
            let mut soon = |t: Instant| next = Some(next.map_or(t, |n| n.min(t)));
            let all: Vec<_> = self.sessions.lock().unwrap().values().cloned().collect();
            for s in &all {
                let (used, end, skip, tab) = {
                    let d = s.d.lock().unwrap();
                    let end = d.left.map_or(d.used + FORGET, |l| l + LEFT);
                    (d.used, end, d.busy || d.held.is_some() || s.setup.lock().unwrap().scripted, d.tabs.get(d.active).cloned())
                };
                if skip {
                    continue;
                }
                if now >= end {
                    self.end(s);
                    continue;
                }
                soon(end);
                if let Some(t) = tab.filter(|t| !t.lock().frozen) {
                    if now >= used + FREEZE {
                        t.freeze(true);
                    } else {
                        soon(used + FREEZE);
                    }
                }
            }
            let due = self.mine.lock().unwrap().due;
            if let Some(at) = due {
                if now >= at {
                    self.save_yours();
                } else {
                    soon(at);
                }
            }
            let free = self.mine.lock().unwrap().open == 0;
            let none = free && self.sessions.lock().unwrap().is_empty();
            let unused = all.iter().all(|s| {
                let d = s.d.lock().unwrap();
                d.tabs.is_empty() && !d.busy && d.held.is_none() && !s.setup.lock().unwrap().scripted
            });
            if (conns == 0 && none) || (unused && free && self.browser.lock().unwrap().is_some()) {
                let at = *idle.get_or_insert(now) + Duration::from_secs(20);
                if now >= at {
                    let old = self.browser.lock().unwrap().take();
                    if let Some(b) = old.filter(|b| b.alive()) {
                        b.quit();
                    }
                    if conns == 0 && none {
                        std::process::exit(0);
                    }
                    self.publish();
                } else {
                    soon(at);
                }
            } else {
                idle = None;
            }
            g = self.conns.lock().unwrap();
            g = match next {
                Some(n) => self.tick.wait_timeout(g, n.saturating_duration_since(Instant::now()) + Duration::from_millis(5)).unwrap().0,
                None => self.tick.wait(g).unwrap(),
            };
        }
    }
}

fn keep(d: &mut Data, t: &Arc<Tab>) {
    d.net.append(&mut t.lock().net);
    let n = d.net.len().saturating_sub(1000);
    d.net.drain(..n);
}

fn drop_tab(d: &mut Data, t: &Arc<Tab>) {
    if let Some(i) = d.tabs.iter().position(|x| Arc::ptr_eq(x, t)) {
        keep(d, t);
        if d.tabs.len() == 1 {
            d.last_url = t.lock().url.clone();
        }
        d.tabs.remove(i);
        if d.active > i || d.active >= d.tabs.len() {
            d.active = d.active.saturating_sub(1);
        }
    }
}

fn waiting(s: &Arc<Session>) -> String {
    match &s.d.lock().unwrap().held {
        Some(w) => format!("Still waiting for the user ({w}). Call user with no ask to keep waiting."),
        None => "This is waiting for the user to approve it in Vela, or is still loading. Call user with no ask to keep waiting.".into(),
    }
}

fn fix_url(u: &str) -> String {
    let u = u.trim();
    if u.is_empty() || u.contains("://") || u.starts_with("about:") || u.starts_with("javascript:") || u.starts_with("data:") {
        return u.into();
    }
    let h = safety::host(&format!("x://{u}"));
    format!("{}://{u}", if safety::local(&h) || h.ends_with(".localhost") { "http" } else { "https" })
}

pub fn flows() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(config::home().join("flows"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(str::to_owned))
        .collect();
    v.sort();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(parse_ref("e12"), Some((0, 12)));
        assert_eq!(parse_ref("[f2e7 button Save]"), Some((2, 7)));
        assert_eq!(parse_ref("email"), None);
        assert_eq!(parse_name("button \"Save \"all\"\""), ("button".into(), "Save \"all\"".into()));
        assert_eq!(parse_name("\"Save\""), (String::new(), "Save".into()));
        for css in ["[aria-label=\"Select A\"]", "tr:has-text(\"ACME\") button"] {
            assert_eq!(parse_name(css), (String::new(), css.into()));
        }
        assert_eq!(parse_name("Sign in"), (String::new(), "Sign in".into()));
    }

    #[test]
    fn urls() {
        assert_eq!(fix_url("example.com/a"), "https://example.com/a");
        assert_eq!(fix_url("localhost:3000"), "http://localhost:3000");
    }
}
