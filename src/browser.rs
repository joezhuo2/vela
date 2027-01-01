use crate::cdp::{CLOSED, Cdp, DIALOG, http_get};
use crate::config::{self, Config};
use crate::{codec, net, win};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const PAGE_JS: &str = include_str!("page.js");
const HOSTS: &str = include_str!("../assets/blocked-hosts.txt");
pub const CRASHED: &str = "the page crashed";
const AWAY: i64 = -20000;
pub const VIEW: (i64, i64) = (1280, 900);

pub type Notify = Arc<dyn Fn(Event) + Send + Sync>;
pub type Gate = Arc<dyn Fn(&Arc<Tab>, &str, bool) -> Result<(), String> + Send + Sync>;

pub enum Event {
    TabOpened(Arc<Tab>),
    TabClosed(Arc<Tab>),
    Navigated(Arc<Tab>),
    Frame(Arc<Tab>, String),
    Yours,
    Closed,
}

#[derive(Clone)]
struct World {
    sid: String,
    ctx: i64,
}

#[derive(Default)]
pub struct Setup {
    pub rules: Vec<Value>,
    pub size: Option<(i64, i64)>,
    pub scripted: bool,
}

#[derive(Default)]
pub struct TabState {
    inflight: HashMap<String, (Instant, String)>,
    net_at: Option<Instant>,
    doc: String,
    pub loading: bool,
    pub status: u16,
    pub failed: String,
    pub dialog: Option<(String, String)>,
    kids: HashMap<String, String>,
    homes: HashMap<String, String>,
    worlds: HashMap<String, World>,
    pub frames: Vec<(String, usize, u64)>,
    pub gone: bool,
    pub crashed: bool,
    pub pics: u64,
    pub frozen: bool,
    pub notes: Vec<String>,
    pub url: String,
    pub title: String,
    pub navs: u64,
    mouse: (f64, f64),
    pub shown: Vec<String>,
    pub shown_url: String,
    pub net: VecDeque<net::Hit>,
    pub secret: bool,
    pub had_secret: bool,
}

pub struct Tab {
    pub target: String,
    pub sid: String,
    pub opener: String,
    pub ctx: String,
    pub st: Mutex<TabState>,
    cv: Condvar,
    making: Mutex<()>,
    setup: OnceLock<Arc<Mutex<Setup>>>,
    cdp: Arc<Cdp>,
    pid: u32,
}

#[derive(Clone)]
pub struct Own {
    pub id: String,
    pub url: String,
    pub private: bool,
}

#[derive(Default)]
struct Pages {
    all: Vec<Own>,
    agents: HashSet<String>,
    ctxs: HashSet<String>,
    made: HashSet<String>,
}

pub struct Browser {
    pub cdp: Arc<Cdp>,
    pages: Mutex<Pages>,
    creating: Mutex<()>,
    me: std::sync::Weak<Self>,
    main: String,
    tabs: Mutex<HashMap<String, Arc<Tab>>>,
    opened: Condvar,
    gate: Gate,
    pub pid: u32,
    at: (u16, String),
}

fn chrome_path() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    if let Some(p) = env("VELA_CHROME") {
        return Some(p);
    }
    let roots = [env("ProgramFiles"), env("ProgramFiles(x86)"), env("LOCALAPPDATA")];
    ["Google/Chrome/Application/chrome.exe", "Microsoft/Edge/Application/msedge.exe"]
        .iter()
        .flat_map(|e| roots.iter().flatten().map(move |r| r.join(e)))
        .find(|p| p.exists())
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

fn endpoint(port: u16) -> Option<String> {
    let v: Value = serde_json::from_str(&http_get(port, "/json/version").ok()?).ok()?;
    let ws = v["webSocketDebuggerUrl"].as_str()?;
    ws.find("/devtools/").map(|i| ws[i..].to_owned())
}

pub fn launch(cfg: &Config, notify: Notify, gate: Gate) -> Result<Arc<Browser>, String> {
    let home = config::home();
    let saved = home.join("chrome.json");
    if let Some(v) = std::fs::read_to_string(&saved).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok())
        && let Some(port) = v["port"].as_u64()
        && let Some(path) = endpoint(port as u16)
        && Some(path.as_str()) == v["path"].as_str()
    {
        return Browser::start(port as u16, &path, v["pid"].as_u64().unwrap_or(0) as u32, notify, gate);
    }
    let exe = chrome_path().ok_or("Chrome was not found. Install Google Chrome, or set VELA_CHROME to its path.")?;
    let port = TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let mut cmd = std::process::Command::new(exe);
    cmd.arg(format!("--remote-debugging-port={port}"))
        .arg(format!("--user-data-dir={}", home.join("profile").display()))
        .args(["--no-first-run", "--no-default-browser-check"])
        .args(["--disable-backgrounding-occluded-windows", "--hide-crash-restore-bubble", "--restore-last-session"])
        .arg("--disable-features=CalculateNativeWinOcclusion,OptimizationHints,MediaRouter,OptimizationGuideModelDownloading,SpareRendererForSitePerProcess")
        .arg(format!("--window-size={},{}", VIEW.0, VIEW.1))
        .arg("--no-startup-window");
    if cfg.block_ads {
        let rules: Vec<_> = HOSTS.lines().filter(|l| !l.is_empty()).flat_map(|h| [format!("MAP {h} ~NOTFOUND"), format!("MAP *.{h} ~NOTFOUND")]).collect();
        cmd.arg(format!("--host-resolver-rules={}", rules.join(",")));
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("Chrome could not start: {e}"))?;
    let end = Instant::now() + Duration::from_secs(20);
    let path = loop {
        if let Some(p) = endpoint(port) {
            break p;
        }
        if child.try_wait().is_ok_and(|s| s.is_some()) {
            std::thread::sleep(Duration::from_millis(400));
            child = cmd.spawn().map_err(|e| format!("Chrome could not start: {e}"))?;
        }
        if Instant::now() > end {
            return Err("Chrome started but did not answer. Close any Chrome window that Vela opened and try again.".into());
        }
        std::thread::sleep(Duration::from_millis(60));
    };
    let _ = std::fs::write(&saved, json!({"port": port, "path": path, "pid": child.id()}).to_string());
    Browser::start(port, &path, child.id(), notify, gate)
}

impl Browser {
    fn start(port: u16, path: &str, pid: u32, notify: Notify, gate: Gate) -> Result<Arc<Self>, String> {
        let (cdp, reader) = Cdp::connect(port, path).map_err(|e| e.to_string())?;
        let slot = Arc::new(std::sync::OnceLock::<std::sync::Weak<Self>>::new());
        let from = slot.clone();
        cdp.pump(
            reader,
            Box::new(move |sid, method, p| {
                if let Some(b) = from.get().and_then(std::sync::Weak::upgrade) {
                    b.event(sid, method, p, &notify);
                }
            }),
        );
        let main = cdp.call("", "Target.getBrowserContexts", json!({}))?["defaultBrowserContextId"].as_str().unwrap_or("").to_owned();
        let b = Arc::new_cyclic(|me| Self { me: me.clone(), cdp: cdp.clone(), pages: Mutex::default(), creating: Mutex::default(), main, tabs: Mutex::default(), opened: Condvar::new(), gate, pid, at: (port, path.to_owned()) });
        let _ = slot.set(Arc::downgrade(&b));
        for t in cdp.call("", "Target.getTargets", json!({}))?["targetInfos"].as_array().into_iter().flatten() {
            if t["type"] == "page" && b.away(t["targetId"].as_str().unwrap_or("")) {
                cdp.call("", "Target.closeTarget", json!({"targetId": t["targetId"]}))?;
            }
        }
        b.downloads(false);
        cdp.call("", "Target.setDiscoverTargets", json!({"discover": true}))?;
        cdp.call(
            "",
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true, "filter": [{"type": "page"}, {"exclude": true}]}),
        )?;
        Ok(b)
    }

    fn window(&self, target: &str) -> Value {
        self.cdp.call("", "Browser.getWindowForTarget", json!({"targetId": target})).unwrap_or_default()
    }

    fn away(&self, target: &str) -> bool {
        let b = &self.window(target)["bounds"];
        b["windowState"] == "normal" && b["left"].as_i64().is_some_and(|l| l < -10000)
    }

    pub fn downloads(&self, yours: bool) {
        let dir = config::home().join("downloads");
        let _ = std::fs::create_dir_all(&dir);
        let p = if yours { json!({"behavior": "default", "eventsEnabled": true}) } else { json!({"behavior": "allow", "downloadPath": dir, "eventsEnabled": true}) };
        self.cdp.send("", "Browser.setDownloadBehavior", p);
    }

    pub fn yours(&self) -> Vec<Own> {
        let _wait = self.creating.lock().unwrap();
        let p = self.pages.lock().unwrap();
        p.all.iter().filter(|t| self.alive() && !p.agents.contains(&t.id)).cloned().collect()
    }

    pub fn sort(&self, urls: &[String]) {
        self.pages.lock().unwrap().all.sort_by_key(|t| urls.iter().position(|u| *u == t.url).unwrap_or(usize::MAX));
    }

    pub fn bounds(&self, target: &str) -> Value {
        self.window(target)["bounds"].clone()
    }

    fn page(&self, url: &str, more: Value) -> Result<String, String> {
        let mut p = more;
        p["url"] = url.into();
        Ok(self.cdp.call("", "Target.createTarget", p)?["targetId"].as_str().unwrap_or("").to_owned())
    }

    pub fn browse(&self, url: &str, saved: &[String], place: &Value) -> Result<(), String> {
        if let Some(t) = self.yours().iter().rfind(|t| !t.private) {
            win::raise(self.pid);
            if !url.is_empty() {
                self.cdp.call("", "Target.activateTarget", json!({"targetId": t.id}))?;
                let id = self.page(url, json!({}))?;
                if self.away(&id) {
                    self.cdp.call("", "Target.closeTarget", json!({"targetId": id}))?;
                    self.page(url, json!({"newWindow": true}))?;
                }
                win::raise(self.pid);
            }
            return Ok(());
        }
        let mut all: Vec<&str> = saved.iter().map(String::as_str).collect();
        if !url.is_empty() {
            all.retain(|u| *u != url);
            all.push(url);
        }
        let test = std::env::var_os("VELA_TEST_WINDOW").map(|_| json!({"left": -3000, "top": 100, "width": 1200, "height": 800}));
        let g = |k: &str| place[k].as_i64().unwrap_or(0) as i32;
        let mut how = json!({"newWindow": true});
        if g("width") >= 300 && g("height") >= 300 && win::on_screen(g("left"), g("top"), g("width"), g("height")) {
            for k in ["left", "top", "width", "height"] {
                how[k] = place[k].clone();
            }
        }
        let how = test.map_or(how, |mut t| {
            t["newWindow"] = true.into();
            t
        });
        let first = self.page(all.first().unwrap_or(&"chrome://newtab/"), how)?;
        if place["windowState"] == "maximized" {
            let id = self.window(&first)["windowId"].clone();
            let _ = self.cdp.call("", "Browser.setWindowBounds", json!({"windowId": id, "bounds": {"windowState": "maximized"}}));
        }
        self.cdp.call("", "Target.activateTarget", json!({"targetId": first}))?;
        for u in all.iter().skip(1) {
            self.page(u, json!({"background": *u != url}))?;
        }
        win::raise(self.pid);
        Ok(())
    }

    pub fn put_away(&self, t: &Tab) -> Result<(), String> {
        let id = self.window(&t.target)["windowId"].clone();
        for y in self.yours() {
            if !id.is_null() && self.window(&y.id)["windowId"] == id {
                self.page(&y.url, json!({"newWindow": true, "background": true}))?;
                self.cdp.call("", "Target.closeTarget", json!({"targetId": y.id}))?;
            }
        }
        t.place(false)
    }

    pub fn alive(&self) -> bool {
        self.cdp.alive.load(Ordering::SeqCst)
    }

    fn tab(&self, sid: &str) -> Option<Arc<Tab>> {
        self.tabs.lock().unwrap().get(sid).cloned()
    }

    fn enable(&self, t: &Tab, sid: &str) {
        self.cdp.send(sid, "Page.enable", json!({}));
        self.cdp.send(sid, "Network.enable", json!({"maxTotalBufferSize": 0, "maxResourceBufferSize": 0}));
        t.intercept(sid);
        self.cdp.send(sid, "Runtime.runIfWaitingForDebugger", json!({}));
    }

    fn adopt(&self, info: &Value, sid: String, notify: &Notify) {
        let s = |k: &str| text(&info[k]).to_owned();
        let t = Arc::new(Tab {
            target: s("targetId"),
            sid: sid.clone(),
            opener: s("openerId"),
            ctx: s("browserContextId"),
            st: Mutex::new(TabState { url: s("url"), title: s("title"), mouse: (640.0, 400.0), ..Default::default() }),
            cv: Condvar::new(),
            making: Mutex::new(()),
            setup: OnceLock::new(),
            cdp: self.cdp.clone(),
            pid: self.pid,
        });
        {
            let mut all = self.tabs.lock().unwrap();
            if let Some(s) = all.values().find(|x| !t.opener.is_empty() && x.target == t.opener).and_then(|o| o.setup.get()) {
                let _ = t.setup.set(s.clone());
            }
            all.insert(sid.clone(), t.clone());
        }
        self.enable(&t, &sid);
        notify(Event::TabOpened(t));
        self.opened.notify_all();
    }

    fn event(&self, sid: &str, method: &str, p: &Value, notify: &Notify) {
        let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
        match method {
            "closed" => {
                for t in self.tabs.lock().unwrap().values() {
                    t.st.lock().unwrap().gone = true;
                    t.cv.notify_all();
                }
                self.opened.notify_all();
                return notify(Event::Closed);
            }
            "Target.targetCreated" => {
                let i = &p["targetInfo"];
                if i["type"] != "page" || !text(&i["subtype"]).is_empty() {
                    return;
                }
                let id = s(&i["targetId"]);
                let agent = {
                    let mut g = self.pages.lock().unwrap();
                    g.all.push(Own { id: id.clone(), url: s(&i["url"]), private: i["browserContextId"] != self.main.as_str() });
                    if g.agents.contains(text(&i["openerId"])) || g.ctxs.contains(text(&i["browserContextId"])) {
                        g.agents.insert(id.clone());
                    }
                    g.agents.contains(&id)
                };
                if !agent {
                    notify(Event::Yours);
                }
                return;
            }
            "Target.targetDestroyed" => {
                let agent = {
                    let mut g = self.pages.lock().unwrap();
                    g.all.retain(|t| p["targetId"] != t.id.as_str());
                    g.made.remove(text(&p["targetId"]));
                    g.agents.remove(text(&p["targetId"]))
                };
                if !agent {
                    notify(Event::Yours);
                }
                return;
            }
            "Target.attachedToTarget" => {
                let (info, new) = (&p["targetInfo"], s(&p["sessionId"]));
                if info["type"] == "page" && sid.is_empty() {
                    let sure = {
                        let mut g = self.pages.lock().unwrap();
                        if g.agents.contains(text(&info["openerId"])) || g.ctxs.contains(text(&info["browserContextId"])) {
                            g.agents.insert(s(&info["targetId"]));
                        }
                        g.agents.contains(text(&info["targetId"]))
                    };
                    if sure {
                        return self.adopt(info, new, notify);
                    }
                    let Some(b) = self.me.upgrade() else { return };
                    let (info, notify) = (info.clone(), notify.clone());
                    std::thread::spawn(move || {
                        let wait = b.creating.lock().unwrap();
                        let agent = b.pages.lock().unwrap().agents.contains(text(&info["targetId"]));
                        drop(wait);
                        if agent {
                            b.adopt(&info, new, &notify);
                        } else {
                            b.cdp.send(&new, "Runtime.runIfWaitingForDebugger", json!({}));
                            b.cdp.send("", "Target.detachFromTarget", json!({"sessionId": new}));
                        }
                    });
                    return;
                }
                if info["type"] == "iframe"
                    && let Some(t) = self.tab(sid)
                {
                    let mut st = t.st.lock().unwrap();
                    let f = s(&info["targetId"]);
                    st.worlds.remove(&f);
                    st.kids.insert(f, new.clone());
                    drop(st);
                    self.tabs.lock().unwrap().insert(new.clone(), t.clone());
                    self.enable(&t, &new);
                }
                return;
            }
            "Target.targetInfoChanged" => {
                let i = &p["targetInfo"];
                let moved = {
                    let mut g = self.pages.lock().unwrap();
                    let agent = g.agents.contains(text(&i["targetId"]));
                    g.all.iter_mut().find(|t| i["targetId"] == t.id.as_str()).is_some_and(|t| std::mem::replace(&mut t.url, s(&i["url"])) != t.url) && !agent
                };
                if moved {
                    notify(Event::Yours);
                }
                let t = self.tabs.lock().unwrap().values().find(|t| i["targetId"] == t.target.as_str()).cloned();
                if let Some(t) = t {
                    let title = s(&i["title"]);
                    if std::mem::replace(&mut t.lock().title, title.clone()) != title {
                        notify(Event::Navigated(t));
                    }
                }
                return;
            }
            "Target.detachedFromTarget" => {
                let old = s(&p["sessionId"]);
                let Some(t) = self.tabs.lock().unwrap().remove(&old) else { return };
                self.cdp.abort(&old, "the page was closed");
                if t.sid == old {
                    t.st.lock().unwrap().gone = true;
                    t.cv.notify_all();
                    notify(Event::TabClosed(t));
                } else {
                    let mut st = t.st.lock().unwrap();
                    st.kids.retain(|_, v| *v != old);
                    st.worlds.retain(|_, w| w.sid != old);
                }
                return;
            }
            "Browser.downloadProgress" | "Browser.downloadWillBegin" => {
                let tabs: Vec<_> = self.tabs.lock().unwrap().values().cloned().collect();
                for t in tabs {
                    if method == "Browser.downloadWillBegin" {
                        let f = s(&p["frameId"]);
                        if f == t.target {
                            t.st.lock().unwrap().inflight.insert(s(&p["guid"]), (Instant::now(), format!("download {}", s(&p["suggestedFilename"]))));
                        }
                    } else if p["state"] != "inProgress" {
                        let mut st = t.st.lock().unwrap();
                        if let Some((_, name)) = st.inflight.remove(&s(&p["guid"])) {
                            let how = if p["state"] == "completed" { "finished" } else { "was cancelled" };
                            let path = s(&p["filePath"]);
                            st.notes.push(format!("{name} {how}{}", if path.is_empty() { String::new() } else { format!(": {path}") }));
                        }
                    }
                    t.cv.notify_all();
                }
                return;
            }
            _ => {}
        }
        let Some(t) = self.tab(sid) else { return };
        if method == "Fetch.requestPaused" {
            let url = s(&p["request"]["url"]);
            let ok = if p["resourceType"] == "Document" { (self.gate)(&t, &url, p["frameId"] == t.target.as_str()) } else { Ok(()) };
            let (how, q) = match ok {
                Err(why) => {
                    t.lock().notes.push(why);
                    ("Fetch.failRequest", json!({"requestId": p["requestId"], "errorReason": "Aborted"}))
                }
                Ok(()) => t.setup(|s| s.rules.iter().find(|r| codec::glob(text(&r["url"]), &url)).map(|r| net::apply(r, p))).unwrap_or(("Fetch.continueRequest", json!({"requestId": p["requestId"]}))),
            };
            self.cdp.send(sid, how, q);
            return;
        }
        let mut st = t.st.lock().unwrap();
        let main = sid == t.sid;
        if method.starts_with("Network.") {
            net::note(&mut st.net, method, p);
        }
        match method {
            "Page.frameNavigated" => {
                let f = &p["frame"];
                let id = s(&f["id"]);
                st.worlds.remove(&id);
                if main && f["parentId"].is_null() {
                    st.url = s(&f["url"]);
                    st.navs += 1;
                    st.failed = s(&f["unreachableUrl"]);
                    st.frames.clear();
                    st.homes.clear();
                    st.secret = st.had_secret && p["type"] == "BackForwardCacheRestore";
                    let doc = s(&f["loaderId"]);
                    st.inflight.retain(|k, (_, kind)| *k == doc || kind.starts_with("download"));
                    drop(st);
                    notify(Event::Navigated(t.clone()));
                }
            }
            "Page.navigatedWithinDocument" if p["frameId"] == t.target.as_str() => {
                st.url = s(&p["url"]);
                drop(st);
                notify(Event::Navigated(t.clone()));
            }
            "Page.frameDetached" if p["reason"] != "swap" => {
                st.worlds.remove(&s(&p["frameId"]));
            }
            "Page.frameStartedLoading" if p["frameId"] == t.target.as_str() => st.loading = true,
            "Page.frameStoppedLoading" if p["frameId"] == t.target.as_str() => {
                st.loading = false;
                drop(st);
                notify(Event::Navigated(t.clone()));
            }
            "Page.javascriptDialogOpening" if t.setup(|s| s.scripted) => {}
            "Page.javascriptDialogOpening" => {
                let (kind, msg) = (s(&p["type"]), s(&p["message"]));
                if kind == "alert" || kind == "beforeunload" {
                    self.cdp.send(sid, "Page.handleJavaScriptDialog", json!({"accept": true}));
                    if kind == "alert" {
                        st.notes.push(format!("the page showed an alert, now closed: \"{msg}\""));
                    }
                } else {
                    st.dialog = Some((kind, msg));
                }
            }
            "Page.javascriptDialogClosed" => st.dialog = None,
            "Page.screencastFrame" => {
                st.pics += 1;
                drop(st);
                let (cdp, sid, n) = (self.cdp.clone(), sid.to_owned(), p["sessionId"].clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(150));
                    cdp.send(&sid, "Page.screencastFrameAck", json!({"sessionId": n}));
                });
                notify(Event::Frame(t.clone(), s(&p["data"])));
            }
            "Network.requestWillBeSent" => {
                let kind = s(&p["type"]);
                if matches!(kind.as_str(), "Document" | "XHR" | "Fetch" | "Script" | "Stylesheet") {
                    let id = s(&p["requestId"]);
                    if main && kind == "Document" && p["frameId"] == t.target.as_str() {
                        st.doc = id.clone();
                        st.status = 0;
                    }
                    st.inflight.insert(id, (Instant::now(), kind));
                    st.net_at = Some(Instant::now());
                }
            }
            "Network.responseReceived" if main && p["requestId"] == st.doc.as_str() => {
                st.status = p["response"]["status"].as_u64().unwrap_or(0) as u16;
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                if st.inflight.remove(&s(&p["requestId"])).is_some() {
                    st.net_at = Some(Instant::now());
                }
            }
            "Inspector.targetCrashed" if main => {
                st.crashed = true;
                drop(st);
                self.cdp.abort(sid, CRASHED);
            }
            _ => return,
        }
        t.cv.notify_all();
    }

    pub fn new_tab(&self, ctx: &str, setup: &Arc<Mutex<Setup>>) -> Result<Arc<Tab>, String> {
        let mut p = json!({"url": "about:blank", "newWindow": true, "background": true, "left": AWAY, "top": AWAY, "width": VIEW.0, "height": VIEW.1});
        if !ctx.is_empty() {
            p["browserContextId"] = ctx.into();
        }
        let id = {
            let _own = self.creating.lock().unwrap();
            let id = self.cdp.call("", "Target.createTarget", p)?["targetId"].as_str().unwrap_or("").to_owned();
            let mut g = self.pages.lock().unwrap();
            g.agents.insert(id.clone());
            g.made.insert(id.clone());
            id
        };
        let find = |m: &HashMap<String, Arc<Tab>>| m.values().find(|t| t.target == id).cloned();
        let (map, _) = self.opened.wait_timeout_while(self.tabs.lock().unwrap(), Duration::from_secs(10), |m| self.alive() && find(m).is_none()).unwrap();
        let t = find(&map).ok_or("Chrome did not open a tab")?;
        drop(map);
        t.adopt_setup(setup);
        t.place(false)?;
        t.awake()?;
        Ok(t)
    }

    pub fn new_context(&self, proxy: &str) -> Result<String, String> {
        let mut p = json!({"disposeOnDetach": true});
        if !proxy.is_empty() {
            p["proxyServer"] = proxy.into();
        }
        let id = self.cdp.call("", "Target.createBrowserContext", p)?["browserContextId"].as_str().unwrap_or("").to_owned();
        self.pages.lock().unwrap().ctxs.insert(id.clone());
        Ok(id)
    }

    pub fn stray(&self, t: &Tab) -> bool {
        let _wait = self.creating.lock().unwrap();
        let g = self.pages.lock().unwrap();
        g.ctxs.contains(&t.ctx) && !g.made.contains(&t.target)
    }

    pub fn link(&self) -> Result<(Arc<Cdp>, std::io::BufReader<std::net::TcpStream>), String> {
        Cdp::connect(self.at.0, &self.at.1).map_err(|e| e.to_string())
    }

    pub fn clear_cookies(&self, ctx: &str) -> Result<(), String> {
        self.cdp.call("", "Storage.clearCookies", json!({"browserContextId": ctx})).map(|_| ())
    }

    pub fn drop_context(&self, ctx: &str) {
        let _ = self.cdp.call("", "Target.disposeBrowserContext", json!({"browserContextId": ctx}));
    }

    pub fn quit(&self) {
        let _ = self.cdp.call_for("", "Browser.close", json!({}), 5);
        let _ = std::fs::remove_file(config::home().join("chrome.json"));
        self.cdp.close();
    }
}

pub struct Shot {
    pub b64: String,
    pub w: i64,
    pub h: i64,
}

impl Tab {
    pub fn lock(&self) -> MutexGuard<'_, TabState> {
        self.st.lock().unwrap()
    }

    pub fn url(&self) -> String {
        self.lock().url.clone()
    }

    pub fn call(&self, method: &str, p: Value) -> Result<Value, String> {
        self.cdp.call(&self.sid, method, p)
    }

    pub fn setup<T>(&self, f: impl FnOnce(&Setup) -> T) -> T {
        match self.setup.get() {
            Some(s) => f(&s.lock().unwrap()),
            None => f(&Setup::default()),
        }
    }

    fn intercept(&self, sid: &str) {
        let (list, wait) = self.setup(|s| {
            let doc = std::iter::once(json!({"resourceType": "Document"}));
            (doc.chain(s.rules.iter().map(|r| json!({"urlPattern": r["url"]}))).collect::<Vec<_>>(), !s.rules.is_empty())
        });
        self.cdp.send(sid, "Fetch.enable", json!({"patterns": list}));
        self.cdp.send(sid, "Network.setBypassServiceWorker", json!({"bypass": wait}));
        self.cdp.send(sid, "Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": wait, "flatten": true, "filter": [{"type": "iframe"}, {"exclude": true}]}));
    }

    pub fn adopt_setup(&self, s: &Arc<Mutex<Setup>>) {
        if self.setup.set(s.clone()).is_ok() {
            self.apply();
        }
    }

    pub fn apply(&self) {
        let kids: Vec<String> = self.lock().kids.values().cloned().collect();
        for sid in kids.iter().chain([&self.sid]) {
            self.intercept(sid);
        }
    }

    pub fn close(&self) {
        let _ = self.cdp.call_for("", "Target.closeTarget", json!({"targetId": self.target}), 5);
    }

    pub fn place(&self, on_screen: bool) -> Result<(), String> {
        let id = self.cdp.call("", "Browser.getWindowForTarget", json!({"targetId": self.target}))?["windowId"].clone();
        self.cdp.call("", "Browser.setWindowBounds", json!({"windowId": id, "bounds": {"windowState": "normal"}}))?;
        let (l, t) = if on_screen { (60, 40) } else { (AWAY, AWAY) };
        let size = self.setup(|s| s.size);
        let (w, h) = size.map_or(VIEW, |(w, h)| (w.max(500), h + 100));
        self.cdp.call("", "Browser.setWindowBounds", json!({"windowId": id, "bounds": {"left": l, "top": t, "width": w, "height": h}}))?;
        if let Some((w, h)) = size {
            self.call("Emulation.setDeviceMetricsOverride", json!({"width": w, "height": h, "deviceScaleFactor": 0, "mobile": false}))?;
        }
        win::tidy(self.pid);
        if on_screen {
            self.call("Page.bringToFront", json!({}))?;
        }
        Ok(())
    }

    pub fn awake(&self) -> Result<(), String> {
        self.call("Emulation.setFocusEmulationEnabled", json!({"enabled": true})).map(|_| ())
    }

    pub fn freeze(&self, on: bool) {
        if std::mem::replace(&mut self.lock().frozen, on) != on {
            let _ = self.call("Page.setWebLifecycleState", json!({"state": if on { "frozen" } else { "active" }}));
        }
    }

    fn world(&self, frame: &str) -> Result<World, String> {
        let _one = self.making.lock().unwrap();
        let sid = {
            let st = self.lock();
            if st.crashed {
                return Err(CRASHED.into());
            }
            if let Some(w) = st.worlds.get(frame) {
                return Ok(w.clone());
            }
            st.kids.get(frame).or_else(|| st.homes.get(frame)).cloned().unwrap_or_else(|| self.sid.clone())
        };
        let r = self.cdp.call(&sid, "Page.createIsolatedWorld", json!({"frameId": frame, "worldName": "v"}))?;
        let w = World { sid, ctx: r["executionContextId"].as_i64().unwrap_or(0) };
        self.cdp.call(&w.sid, "Runtime.evaluate", json!({"contextId": w.ctx, "expression": PAGE_JS}))?;
        self.lock().worlds.insert(frame.into(), w.clone());
        Ok(w)
    }

    pub fn js_in(&self, frame: &str, expr: &str) -> Result<Value, String> {
        for n in 0..3 {
            let r = self.world(frame).and_then(|w| {
                let r = self.cdp.call(&w.sid, "Runtime.evaluate", json!({"contextId": w.ctx, "expression": expr, "awaitPromise": true, "returnByValue": true}))?;
                match r.get("exceptionDetails") {
                    Some(e) => Err(format!("page script failed: {}", e["exception"]["description"].as_str().unwrap_or("unknown").lines().next().unwrap_or(""))),
                    None => Ok(r["result"]["value"].clone()),
                }
            });
            match r {
                Err(e) if n < 2 && ["context", "Context", "navigated", "No frame", "Inspected target"].iter().any(|k| e.contains(k)) => {
                    self.lock().worlds.remove(frame);
                    std::thread::sleep(Duration::from_millis(80));
                }
                r => return r,
            }
        }
        unreachable!()
    }

    pub fn read_only(&self, expr: &str) -> Result<Value, String> {
        let w = self.world(&self.target)?;
        let run = |e: String| {
            self.cdp.call_for(&w.sid, "Runtime.evaluate", json!({"contextId": w.ctx, "expression": e, "returnByValue": true, "throwOnSideEffect": true, "timeout": 5000}), 10)
        };
        let mut r = run(expr.to_owned())?;
        if r["exceptionDetails"]["exception"]["className"] == "SyntaxError" {
            r = run(format!("(()=>{{{expr}}})()"))?;
        }
        match r["exceptionDetails"]["exception"]["description"].as_str() {
            Some(e) if e.contains("side-effect") => Err("look can only read: js must not change the page, call fetch, or write to anything outside itself. Use act to change things".into()),
            Some(e) => Err(format!("the js failed: {}", e.lines().next().unwrap_or(""))),
            None => Ok(r["result"]["value"].clone()),
        }
    }

    pub fn js(&self, expr: &str) -> Result<Value, String> {
        self.js_in(&self.target, expr)
    }

    fn known_frames(&self) -> Vec<(String, String)> {
        let kids: Vec<_> = self.lock().kids.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
        let mut out = vec![];
        fn rec(t: &Value, parent: &str, out: &mut Vec<(String, String)>) {
            let id = t["frame"]["id"].as_str().unwrap_or("");
            if !parent.is_empty() {
                out.push((id.into(), parent.into()));
            }
            for k in t["childFrames"].as_array().into_iter().flatten() {
                rec(k, id, out);
            }
        }
        for sid in std::iter::once(&self.sid).chain(kids.iter().map(|k| &k.1)) {
            if let Ok(r) = self.cdp.call(sid, "Page.getFrameTree", json!({})) {
                let n = out.len();
                rec(&r["frameTree"], "", &mut out);
                let mut st = self.lock();
                st.homes.extend(out[n..].iter().map(|(f, _)| (f.clone(), sid.clone())));
            }
        }
        for (f, _) in &kids {
            if !out.iter().any(|(x, _)| x == f) {
                out.push((f.clone(), String::new()));
            }
        }
        out
    }

    pub fn map_frames(&self) {
        let all = self.known_frames();
        for (f, parent) in all.iter().chain(&all).chain(&all) {
            let st = self.lock();
            let known = |id: &String| st.frames.iter().any(|x| x.0 == *id);
            if known(f) || !(parent.is_empty() || *parent == self.target || known(parent)) {
                continue;
            }
            drop(st);
            let parents: Vec<String> = if parent.is_empty() {
                std::iter::once(self.target.clone()).chain(self.lock().frames.iter().map(|x| x.0.clone())).collect()
            } else {
                vec![parent.clone()]
            };
            for p in parents {
                let Ok(w) = self.world(&p) else { continue };
                let own = || -> Result<u64, String> {
                    let n = self.cdp.call(&w.sid, "DOM.getFrameOwner", json!({"frameId": f}))?;
                    let o = self.cdp.call(&w.sid, "DOM.resolveNode", json!({"backendNodeId": n["backendNodeId"], "executionContextId": w.ctx}))?;
                    let r = self.cdp.call(
                        &w.sid,
                        "Runtime.callFunctionOn",
                        json!({"objectId": o["object"]["objectId"], "functionDeclaration": "function(){return this.ownerDocument===document?__v.id(this):0}", "returnByValue": true}),
                    )?;
                    r["result"]["value"].as_u64().filter(|n| *n > 0).ok_or_else(|| "no owner".into())
                };
                if let Ok(owner) = own() {
                    let mut st = self.lock();
                    let pi = if p == self.target { 0 } else { st.frames.iter().position(|x| x.0 == p).map_or(0, |i| i + 1) };
                    match st.frames.iter_mut().find(|x| x.1 == pi && x.2 == owner) {
                        Some(old) => old.0.clone_from(f),
                        None => st.frames.push((f.clone(), pi, owner)),
                    }
                    break;
                }
            }
        }
    }

    pub fn snap(&self, opts: &Value) -> Result<Value, String> {
        let mut top = self.js(&format!("__v.snap({opts})"))?;
        if let Some(t) = top["title"].as_str() {
            let mut st = self.lock();
            st.title = t.into();
            st.url = top["url"].as_str().unwrap_or("").into();
        }
        let has = |v: &Value| v["lines"].as_array().is_some_and(|l| l.iter().any(|x| x[3].as_u64().unwrap_or(0) > 0));
        if has(&top) {
            self.map_frames();
            self.fill_frames(&mut top, 0, opts, 0);
        }
        Ok(top)
    }

    fn fill_frames(&self, v: &mut Value, at: usize, opts: &Value, depth: usize) {
        let Some(lines) = v["lines"].as_array_mut() else { return };
        let mut out = Vec::with_capacity(lines.len());
        for l in lines.drain(..) {
            let owner = l[3].as_u64().unwrap_or(0);
            let kid = (owner > 0).then(|| self.lock().frames.iter().position(|f| f.1 == at && f.2 == owner)).flatten();
            let d = l[0].as_i64().unwrap_or(0);
            let shown = l[2].clone();
            if owner == 0 {
                out.push(l);
                continue;
            }
            let Some(i) = kid.filter(|_| depth < 4) else { continue };
            let mut o = opts.clone();
            o["p"] = format!("f{}", i + 1).into();
            o["on"] = Value::Null;
            let id = self.lock().frames[i].0.clone();
            let mut sub = match self.js_in(&id, &format!("__v.snap({o})")) {
                Ok(s) => s,
                Err(_) => continue,
            };
            self.fill_frames(&mut sub, i + 1, opts, depth + 1);
            let kids = sub["lines"].as_array_mut().map(std::mem::take).unwrap_or_default();
            if kids.is_empty() {
                continue;
            }
            out.push(l);
            for mut k in kids {
                k[0] = (k[0].as_i64().unwrap_or(0) + d + 1).into();
                if shown == 0 {
                    k[2] = 0.into();
                }
                out.push(k);
            }
        }
        *lines = out;
    }

    pub fn frame_id(&self, f: usize) -> Option<String> {
        if f == 0 { Some(self.target.clone()) } else { self.lock().frames.get(f - 1).map(|x| x.0.clone()) }
    }

    pub fn on(&self, f: usize, expr: &str) -> Result<Value, String> {
        let id = self.frame_id(f).ok_or("that frame is gone; look again")?;
        self.js_in(&id, expr)
    }

    pub fn offset(&self, mut f: usize) -> Result<(f64, f64), String> {
        let (mut x, mut y) = (0.0, 0.0);
        while f > 0 {
            let Some((_, parent, owner)) = self.lock().frames.get(f - 1).cloned() else { return Err("that frame is gone; look again".into()) };
            let o = self.on(parent, &format!("__v.off({owner})"))?;
            x += o[0].as_f64().unwrap_or(0.0);
            y += o[1].as_f64().unwrap_or(0.0);
            f = parent;
        }
        Ok((x, y))
    }

    pub fn point(&self, f: usize, id: u64) -> Result<(f64, f64), String> {
        let mut chain = vec![];
        let mut c = f;
        while c > 0 {
            let Some((_, p, o)) = self.lock().frames.get(c - 1).cloned() else { break };
            chain.push((p, o));
            c = p;
        }
        for (p, o) in chain.iter().rev() {
            self.on(*p, &format!("__v.see({o})"))?;
        }
        let r = self.on(f, &format!("__v.point({id})"))?;
        if r["gone"] == true {
            return Err("that element is no longer on the page; look again for the new one".into());
        }
        if r["hidden"] == true {
            return Err("that element is hidden or has no size, so it cannot be used yet".into());
        }
        if let Some(c) = r["covered"].as_str() {
            return Err(format!("it is covered by {c}; close or use that first"));
        }
        let (dx, dy) = self.offset(f)?;
        let (x, y) = (r["x"].as_f64().unwrap_or(0.0) + dx, r["y"].as_f64().unwrap_or(0.0) + dy);
        for (p, o) in &chain {
            let (px, py) = self.offset(*p)?;
            if let Some(c) = self.on(*p, &format!("__v.over({o},{},{})", x - px, y - py))?.as_str() {
                return Err(format!("it is covered by {c}; close or use that first"));
            }
        }
        Ok((x, y))
    }

    fn mouse(&self, kind: &str, x: f64, y: f64, button: &str, count: u32) -> Result<(), String> {
        let held = kind == "mousePressed" || (kind == "mouseMoved" && button != "none");
        let p = json!({"type": kind, "x": x, "y": y, "button": button, "buttons": u8::from(held), "clickCount": count, "pointerType": "mouse"});
        self.call("Input.dispatchMouseEvent", p).map(|_| ())
    }

    pub fn move_to(&self, x: f64, y: f64, button: &str) -> Result<(), String> {
        let (x0, y0) = self.lock().mouse;
        let n = (((x - x0).hypot(y - y0)) / 90.0).ceil().clamp(2.0, 10.0) as u32;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let e = t * t * (3.0 - 2.0 * t);
            self.mouse("mouseMoved", (x - x0).mul_add(e, x0), (y - y0).mul_add(e, y0), button, 0)?;
            std::thread::sleep(Duration::from_millis(8));
        }
        self.lock().mouse = (x, y);
        Ok(())
    }

    pub fn click(&self, x: f64, y: f64, button: &str, count: u32) -> Result<(), String> {
        self.move_to(x, y, "none")?;
        for c in 1..=count {
            self.mouse("mousePressed", x, y, button, c)?;
            std::thread::sleep(Duration::from_millis(40));
            self.mouse("mouseReleased", x, y, button, c)?;
        }
        Ok(())
    }

    pub fn wheel(&self, x: f64, y: f64, dx: f64, dy: f64) -> Result<(), String> {
        self.move_to(x, y, "none")?;
        self.call("Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy, "pointerType": "mouse"})).map(|_| ())
    }

    pub fn drag(&self, a: (f64, f64), b: (f64, f64)) -> Result<(), String> {
        self.move_to(a.0, a.1, "none")?;
        self.mouse("mousePressed", a.0, a.1, "left", 1)?;
        std::thread::sleep(Duration::from_millis(80));
        self.move_to(b.0, b.1, "left")?;
        std::thread::sleep(Duration::from_millis(80));
        self.mouse("mouseReleased", b.0, b.1, "left", 1)
    }

    pub fn press(&self, combo: &str) -> Result<(), String> {
        let mut mods = 0;
        let mut key = combo;
        while let Some((m, rest)) = key.split_once('+').filter(|(_, r)| !r.is_empty()) {
            mods |= match m.to_ascii_lowercase().as_str() {
                "alt" => 1,
                "ctrl" | "control" => 2,
                "meta" | "cmd" => 4,
                "shift" => 8,
                _ => return Err(format!("unknown key {combo}")),
            };
            key = rest;
        }
        let named = [
            ("Enter", 13, "\r"), ("Tab", 9, ""), ("Escape", 27, ""), ("Backspace", 8, ""), ("Delete", 46, ""), ("Space", 32, " "),
            ("ArrowUp", 38, ""), ("ArrowDown", 40, ""), ("ArrowLeft", 37, ""), ("ArrowRight", 39, ""),
            ("Home", 36, ""), ("End", 35, ""), ("PageUp", 33, ""), ("PageDown", 34, ""),
        ];
        let alias = match key.to_ascii_lowercase().as_str() {
            "esc" => "escape".into(),
            "return" => "enter".into(),
            "up" | "down" | "left" | "right" => format!("arrow{}", key.to_ascii_lowercase()),
            k => k.to_owned(),
        };
        let (k, code, vk, text) = if let Some((n, vk, t)) = named.iter().find(|n| n.0.eq_ignore_ascii_case(&alias)) {
            (if *n == "Space" { " " } else { n }.to_owned(), (*n).to_owned(), *vk, (*t).to_owned())
        } else if key.chars().count() == 1 {
            let c = key.chars().next().unwrap();
            let up = c.to_ascii_uppercase();
            let code = if up.is_ascii_alphabetic() { format!("Key{up}") } else if up.is_ascii_digit() { format!("Digit{up}") } else { String::new() };
            (key.to_owned(), code, if up.is_ascii_alphanumeric() { up as u32 } else { 0 }, key.to_owned())
        } else if let Some(n) = key.strip_prefix(['F', 'f']).and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n)) {
            (format!("F{n}"), format!("F{n}"), 111 + n, String::new())
        } else {
            return Err(format!("unknown key {combo}; use names like Enter, Escape, ArrowDown or Control+A"));
        };
        let text = if mods & 7 != 0 { String::new() } else { text };
        let mut p = json!({"type": if text.is_empty() { "rawKeyDown" } else { "keyDown" }, "modifiers": mods, "key": k, "code": code, "windowsVirtualKeyCode": vk, "text": text});
        if mods == 2 && vk == 65 {
            p["commands"] = json!(["selectAll"]);
        }
        self.call("Input.dispatchKeyEvent", p.clone())?;
        p["type"] = "keyUp".into();
        p["text"] = "".into();
        self.call("Input.dispatchKeyEvent", p).map(|_| ())
    }

    pub fn type_text(&self, text: &str, keys: bool) -> Result<(), String> {
        if !keys {
            return self.call("Input.insertText", json!({"text": text})).map(|_| ());
        }
        for c in text.chars() {
            if c == '\n' {
                self.press("Shift+Enter")?;
            } else if c.is_ascii() {
                self.press(&c.to_string())?;
            } else {
                self.call("Input.insertText", json!({"text": c.to_string()}))?;
            }
            std::thread::sleep(Duration::from_millis(6));
        }
        Ok(())
    }

    pub fn navigate(&self, url: &str) -> Result<(), String> {
        self.lock().loading = true;
        let r = self.cdp.call_for(&self.sid, "Page.navigate", json!({"url": url}), 45);
        match r {
            Ok(r) => match r["errorText"].as_str() {
                Some(e) if e != "net::ERR_ABORTED" => {
                    self.lock().loading = false;
                    Err(format!("the page did not load ({e})"))
                }
                _ => Ok(()),
            },
            Err(e) if e == DIALOG => Ok(()),
            Err(e) => Err(e),
        }
    }

    pub fn settle(&self, max: Duration) -> Result<(), String> {
        let end = Instant::now() + max;
        let mut st = self.lock();
        loop {
            if st.crashed {
                return Err(CRASHED.into());
            }
            if st.gone {
                return Err(if self.cdp.alive.load(Ordering::SeqCst) { "the tab was closed" } else { CLOSED }.into());
            }
            if st.dialog.is_some() {
                return Ok(());
            }
            let now = Instant::now();
            if now >= end {
                break;
            }
            let slow = Duration::from_secs(4);
            let busy = st.inflight.values().filter(|(_, k)| !k.starts_with("download")).map(|(t, _)| (*t + slow).saturating_duration_since(now)).max().unwrap_or_default();
            let gap = st.net_at.map_or(Duration::ZERO, |t| (t + Duration::from_millis(150)).saturating_duration_since(now));
            let load = if st.loading { Duration::from_millis(500) } else { Duration::ZERO };
            let wait = if busy.is_zero() { gap.max(load) } else { busy };
            if wait.is_zero() {
                break;
            }
            st = self.cv.wait_timeout(st, wait.min(end - now)).unwrap().0;
        }
        drop(st);
        let left = end.saturating_duration_since(Instant::now()).as_millis().clamp(200, 1500);
        match self.js(&format!("__v.quiet(120,{left})")) {
            Err(e) if e == DIALOG || !(e.contains("closed") || e == CRASHED) => Ok(()),
            r => r.map(|_| ()),
        }?;
        let left = end.saturating_duration_since(Instant::now()).as_millis().min(2500);
        let _ = self.js(&format!("__v.idle({left})"));
        Ok(())
    }

    pub fn shot(&self, clip: Option<[f64; 4]>) -> Result<Shot, String> {
        let m = self.js("[innerWidth,innerHeight,devicePixelRatio]")?;
        let g = |i: usize| m[i].as_f64().unwrap_or(1.0);
        let [x, y, w, h] = clip.unwrap_or([0.0, 0.0, g(0), g(1)]);
        let v = self.call("Page.getLayoutMetrics", json!({}))?;
        let (px, py) = (v["cssVisualViewport"]["pageX"].as_f64().unwrap_or(0.0), v["cssVisualViewport"]["pageY"].as_f64().unwrap_or(0.0));
        let r = self.call(
            "Page.captureScreenshot",
            json!({"format": "jpeg", "quality": 60, "clip": {"x": x + px, "y": y + py, "width": w.max(1.0), "height": h.max(1.0), "scale": 1.0 / g(2)}}),
        )?;
        Ok(Shot { b64: r["data"].as_str().unwrap_or("").into(), w: w as i64, h: h as i64 })
    }

    pub fn full_shot(&self) -> Result<Shot, String> {
        let v = self.call("Page.getLayoutMetrics", json!({}))?;
        let g = |k: &str| v["cssContentSize"][k].as_f64().unwrap_or(1.0).max(1.0);
        let (w, h) = (g("width"), g("height").min(16000.0));
        let dpr = self.js("devicePixelRatio")?.as_f64().unwrap_or(1.0);
        let scale = (7900.0 / w.max(h)).min(1.0);
        let r = self.call(
            "Page.captureScreenshot",
            json!({"format": "jpeg", "quality": 60, "captureBeyondViewport": true, "clip": {"x": 0, "y": 0, "width": w, "height": h, "scale": scale / dpr}}),
        )?;
        Ok(Shot { b64: r["data"].as_str().unwrap_or("").into(), w: w as i64, h: h as i64 })
    }

    pub fn pdf(&self) -> Result<Vec<u8>, String> {
        let r = self.cdp.call_for(&self.sid, "Page.printToPDF", json!({"printBackground": true, "preferCSSPageSize": true}), 40)?;
        Ok(codec::decode(r["data"].as_str().unwrap_or("")))
    }

    pub fn cookies(&self) -> Result<Vec<String>, String> {
        let r = self.call("Network.getCookies", json!({}))?;
        let line = |c: &Value| {
            let end = if c["session"] == true { "until the browser closes".into() } else { format!("until {}", codec::iso((c["expires"].as_f64().unwrap_or(0.0) * 1000.0) as u64)[..10].to_owned()) };
            let flags: Vec<String> = ["httpOnly", "secure"].iter().filter(|k| c[**k] == true).map(|k| (*k).to_owned()).chain(c["sameSite"].as_str().map(|s| format!("sameSite={s}"))).collect();
            format!("{} | {}{} | {end} | {}", text(&c["name"]), text(&c["domain"]), text(&c["path"]), flags.join(" "))
        };
        Ok(r["cookies"].as_array().into_iter().flatten().map(line).collect())
    }

    pub fn markdown(&self, f: usize, id: u64, depth: usize) -> Result<String, String> {
        let s = self.on(f, &format!("__v.markdown({id})"))?;
        let mut out = String::new();
        for (i, part) in s.as_str().unwrap_or("").split('\u{1}').enumerate() {
            if i % 2 == 0 {
                out += part;
            } else if let Some(k) = part.parse().ok().and_then(|o: u64| self.lock().frames.iter().position(|x| x.1 == f && x.2 == o)).filter(|_| depth < 4) {
                out += &self.markdown(k + 1, 0, depth + 1).unwrap_or_default();
            }
        }
        Ok(out)
    }

    pub fn cast(&self, on: bool) {
        if on {
            self.cdp.send(&self.sid, "Page.startScreencast", json!({"format": "jpeg", "quality": 60, "maxWidth": 1280, "maxHeight": 900, "everyNthFrame": 1}));
        } else {
            self.cdp.send(&self.sid, "Page.stopScreencast", json!({}));
        }
    }

    pub fn files(&self, f: usize, id: u64, files: &[String]) -> Result<(), String> {
        let frame = self.frame_id(f).ok_or("that frame is gone")?;
        let w = self.world(&frame)?;
        let o = self.cdp.call(&w.sid, "Runtime.evaluate", json!({"contextId": w.ctx, "expression": format!("(e=>e.control||e)(__v.node({id}))")}))?;
        self.cdp.call(&w.sid, "DOM.setFileInputFiles", json!({"objectId": o["result"]["objectId"], "files": files})).map(|_| ())
    }

    pub fn answer(&self, accept: bool, text: &str) -> Result<(), String> {
        self.call("Page.handleJavaScriptDialog", json!({"accept": accept, "promptText": text}))?;
        self.lock().dialog = None;
        Ok(())
    }

    pub fn history(&self, by: i64) -> Result<(), String> {
        let h = self.call("Page.getNavigationHistory", json!({}))?;
        let i = h["currentIndex"].as_i64().unwrap_or(0) + by;
        let e = usize::try_from(i).ok().and_then(|i| h["entries"].get(i)).ok_or("there is no page in that direction")?;
        self.call("Page.navigateToHistoryEntry", json!({"entryId": e["id"]})).map(|_| ())
    }
}
