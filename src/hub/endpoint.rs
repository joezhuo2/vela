use super::{Hub, Session, random, text, web};
use crate::browser::Browser;
use crate::cdp::Cdp;
use crate::{safety, wire};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
use std::io::{BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

const OURS: u64 = 1 << 30;

#[derive(Default)]
pub(super) struct Doors {
    port: u16,
    open: Vec<(String, u64, Arc<Session>)>,
}

#[derive(Default)]
struct Seen {
    all: BTreeMap<String, Value>,
    sids: HashSet<String>,
    attached: HashSet<String>,
    attach: Option<Value>,
    discover: Option<Value>,
}

struct Client {
    hub: Arc<Hub>,
    s: Arc<Session>,
    b: Arc<Browser>,
    up: Arc<Cdp>,
    out: Mutex<TcpStream>,
    ctxs: Mutex<Vec<String>>,
    seen: Mutex<Seen>,
    cv: Condvar,
}

fn wanted(filter: &Value, kind: &str) -> bool {
    match filter.as_array() {
        Some(f) => f.iter().find(|x| x["type"].as_str().is_none_or(|t| t == kind)).is_some_and(|x| x["exclude"] != true),
        None => !matches!(kind, "browser" | "tab"),
    }
}

impl Hub {
    pub(super) fn connect(self: &Arc<Self>, q: &Value, conn: u64) -> Result<String, String> {
        let name = match super::slug(text(q, "session")) {
            n if n.is_empty() => "script".to_owned(),
            n => n,
        };
        if self.sessions.lock().unwrap().contains_key(&name) {
            return Err(format!("Session {name} is already in use. Pick another name with -s."));
        }
        let s = self.session(&name, true, conn);
        s.setup.lock().unwrap().scripted = true;
        self.publish();
        let made = self
            .approve(&s, "connect", "x://this computer", "A program wants to control a browser session with Playwright or Puppeteer. It has none of your logins, and its clicks are not checked one by one")
            .and_then(|()| self.context(&s))
            .and_then(|_| self.listen());
        let port = made.inspect_err(|_| self.end(&s))?;
        let token = random();
        self.doors.lock().unwrap().open.push((token.clone(), conn, s));
        Ok(format!("ws://127.0.0.1:{port}/{token}"))
    }

    pub(super) fn close_doors(&self, conn: u64) {
        let mut shut = vec![];
        self.doors.lock().unwrap().open.retain(|d| {
            if d.1 == conn {
                shut.push(d.2.clone());
            }
            d.1 != conn
        });
        for s in shut {
            self.end(&s);
        }
    }

    fn listen(self: &Arc<Self>) -> Result<u16, String> {
        let mut d = self.doors.lock().unwrap();
        if d.port == 0 {
            let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
            d.port = l.local_addr().map_err(|e| e.to_string())?.port();
            let hub = self.clone();
            std::thread::spawn(move || {
                for s in l.incoming().flatten() {
                    let hub = hub.clone();
                    std::thread::spawn(move || hub.greet(s));
                }
            });
        }
        Ok(d.port)
    }

    fn greet(self: Arc<Self>, mut s: TcpStream) -> std::io::Result<()> {
        crate::ipc::private(&s);
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut r = BufReader::new(s.try_clone().inspect(crate::ipc::private)?);
        let q = wire::Request::read(&mut r)?;
        let door = self.doors.lock().unwrap().open.iter().find(|d| q.path.trim_matches('/') == d.0).map(|d| d.2.clone());
        let Some(session) = door.filter(|_| q.head("origin").is_empty() && !q.head("sec-websocket-key").is_empty()) else {
            return wire::respond(&mut s, "403 Forbidden", "", "Use the ws:// address that vela connect printed.");
        };
        let link = self.browser().and_then(|b| b.link().map(|l| (b, l))).and_then(|x| self.context(&session).map(|c| (x, c)));
        let ((b, (up, from)), ctx) = match link {
            Ok(x) => x,
            Err(e) => return wire::respond(&mut s, "503 Service Unavailable", "", &e),
        };
        write!(s, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", wire::accept(q.head("sec-websocket-key")))?;
        s.set_read_timeout(None)?;
        let c = Arc::new(Client { hub: self, s: session, b, up, out: Mutex::new(s), ctxs: Mutex::new(vec![ctx]), seen: Mutex::default(), cv: Condvar::new() });
        c.up.post(OURS, "", "Target.setDiscoverTargets", json!({"discover": true, "filter": [{}]}));
        let back = c.clone();
        std::thread::spawn(move || {
            let mut from = from;
            while let Ok(m) = back.up.frame(&mut from) {
                if let Ok(v) = serde_json::from_slice(&m) {
                    back.down(v, &m);
                }
            }
            let _ = back.out.lock().unwrap().shutdown(Shutdown::Both);
        });
        while let Ok(m) = wire::message(&mut r, |p| c.write(10, p)) {
            if let Ok(v) = serde_json::from_slice::<Value>(&m) {
                c.ask(&v);
            }
        }
        c.up.close();
        for x in c.ctxs.lock().unwrap().iter().skip(1) {
            c.drop_extra(x);
        }
        Ok(())
    }
}

impl Client {
    fn write(&self, op: u8, data: &[u8]) {
        let _ = self.out.lock().unwrap().write_all(&wire::pack(op, data, false));
    }

    fn say(&self, v: &Value) {
        self.write(1, v.to_string().as_bytes());
    }

    fn drop_extra(&self, ctx: &str) {
        self.b.drop_context(ctx);
        self.s.d.lock().unwrap().extra.retain(|x| x != ctx);
    }

    fn attach(&self, seen: &Seen, id: &str) {
        let kind = text(&seen.all[id], "type");
        if !seen.attached.contains(id) && seen.attach.as_ref().is_some_and(|f| wanted(f, kind)) {
            self.up.post(OURS, "", "Target.attachToTarget", json!({"targetId": id, "flatten": true}));
        }
    }

    fn down(&self, v: Value, raw: &[u8]) {
        if v["id"].as_u64() == Some(OURS) {
            return;
        }
        let (method, sid, p) = (text(&v, "method"), text(&v, "sessionId"), &v["params"]);
        let pass = {
            let mut g = self.seen.lock().unwrap();
            let id = text(p, "targetId").to_owned();
            match method {
                "" => true,
                "Target.attachedToTarget" => {
                    let info = &p["targetInfo"];
                    let ok = if sid.is_empty() { g.all.contains_key(text(info, "targetId")) } else { g.sids.contains(sid) };
                    if ok {
                        g.sids.insert(text(p, "sessionId").into());
                        g.attached.insert(text(info, "targetId").into());
                    }
                    ok
                }
                "Target.detachedFromTarget" => {
                    g.attached.remove(&id);
                    g.sids.remove(text(p, "sessionId"))
                }
                _ if !sid.is_empty() => g.sids.contains(sid),
                "Target.targetCreated" => {
                    let info = &p["targetInfo"];
                    let id = text(info, "targetId");
                    let web = text(info, "type") != "browser_ui" && !text(info, "url").starts_with("chrome-extension:");
                    let mine = web && self.ctxs.lock().unwrap().iter().any(|c| info["browserContextId"] == c.as_str());
                    if mine {
                        g.all.insert(id.into(), info.clone());
                        self.attach(&g, id);
                    }
                    mine && g.discover.as_ref().is_some_and(|f| wanted(f, text(info, "type")))
                }
                "Target.targetInfoChanged" => {
                    let info = &p["targetInfo"];
                    g.all.get_mut(text(info, "targetId")).map(|x| x.clone_from(info)).is_some() && g.discover.as_ref().is_some_and(|f| wanted(f, text(info, "type")))
                }
                "Target.targetDestroyed" | "Target.targetCrashed" => {
                    let known = if method.ends_with("Destroyed") { g.all.remove(&id) } else { g.all.get(&id).cloned() };
                    known.is_some_and(|i| g.discover.as_ref().is_some_and(|f| wanted(f, text(&i, "type"))))
                }
                _ => false,
            }
        };
        if pass {
            self.write(1, raw);
        }
        self.cv.notify_all();
    }

    fn ask(self: &Arc<Self>, v: &Value) {
        let id = v["id"].clone();
        let (sid, method) = (text(v, "sessionId").to_owned(), text(v, "method").to_owned());
        let reply = move |me: &Self, r: Result<Value, String>| {
            let mut m = match r {
                Ok(r) => json!({"id": id, "result": r}),
                Err(e) => json!({"id": id, "error": {"code": -32000, "message": e}}),
            };
            if !sid.is_empty() {
                m["sessionId"] = sid.clone().into();
            }
            me.say(&m);
        };
        let sid = text(v, "sessionId");
        let mut p = if v["params"].is_object() { v["params"].clone() } else { json!({}) };
        match method.as_str() {
            "Target.createTarget" => {
                let (me, url, ctx) = (self.clone(), text(&p, "url").to_owned(), text(&p, "browserContextId").to_owned());
                std::thread::spawn(move || {
                    let r = me.new_page(&url, &ctx);
                    reply(&me, r);
                });
                return;
            }
            _ => match self.check(&method, sid, &mut p) {
                Ok(None) => {}
                Ok(Some(r)) => return reply(self, Ok(r)),
                Err(e) => return reply(self, Err(e)),
            },
        }
        let mut m = v.clone();
        m["params"] = p;
        self.up.raw(m.to_string().as_bytes());
    }

    fn new_page(&self, url: &str, ctx: &str) -> Result<Value, String> {
        let ctx = self.own(ctx)?;
        let blank = url.is_empty() || url == "about:blank";
        if !blank {
            self.hub.allowed(&self.s, url)?;
        }
        let t = self.b.new_tab(&ctx, &self.s.setup)?;
        {
            let mut d = self.s.d.lock().unwrap();
            d.tabs.push(t.clone());
            d.active = d.tabs.len() - 1;
        }
        self.hub.recast();
        self.hub.publish();
        let g = self.seen.lock().unwrap();
        let _ = self.cv.wait_timeout_while(g, Duration::from_secs(5), |g| g.attach.as_ref().is_some_and(|f| wanted(f, "page")) && !g.attached.contains(&t.target)).unwrap();
        if !blank {
            t.navigate(url)?;
        }
        Ok(json!({"targetId": t.target}))
    }

    fn own(&self, ctx: &str) -> Result<String, String> {
        let all = self.ctxs.lock().unwrap();
        if ctx.is_empty() { all.first() } else { all.iter().find(|c| *c == ctx) }.cloned().ok_or_else(|| format!("Failed to find browser context with id {ctx}"))
    }

    fn check(&self, method: &str, sid: &str, p: &mut Value) -> Result<Option<Value>, String> {
        let done = Ok(Some(json!({})));
        let no = || Err(format!("{method} is not available through Vela"));
        {
            let g = self.seen.lock().unwrap();
            if !sid.is_empty() && !g.sids.contains(sid) {
                return Err("Session with given id not found.".into());
            }
            if p["targetId"].as_str().is_some_and(|t| !g.all.contains_key(t) && !g.attached.contains(t)) {
                return Err("No target with given id found".into());
            }
        }
        if let Some(c) = p["browserContextId"].as_str() {
            self.own(c)?;
        }
        match method {
            "Browser.getVersion" | "Browser.getWindowForTarget" | "Target.closeTarget" | "Target.getTargetInfo" => Ok(None),
            "Browser.setDownloadBehavior" | "Browser.setWindowBounds" | "Page.setDownloadBehavior" | "Page.bringToFront" | "Target.activateTarget" => done,
            "Browser.close" => {
                let _ = self.out.lock().unwrap().shutdown(Shutdown::Read);
                done
            }
            "Target.setDiscoverTargets" => {
                let mut g = self.seen.lock().unwrap();
                g.discover = (p["discover"] == true).then(|| p["filter"].clone());
                if let Some(f) = &g.discover {
                    for i in g.all.values().filter(|i| wanted(f, text(i, "type"))) {
                        self.say(&json!({"method": "Target.targetCreated", "params": {"targetInfo": i}}));
                    }
                }
                done
            }
            "Target.setAutoAttach" if sid.is_empty() => {
                let mut g = self.seen.lock().unwrap();
                g.attach = (p["autoAttach"] == true).then(|| p["filter"].clone());
                for id in g.all.keys() {
                    self.attach(&g, id);
                }
                done
            }
            "Target.setAutoAttach" => Ok(None),
            "Target.getTargets" => {
                let g = self.seen.lock().unwrap();
                let l: Vec<&Value> = g.all.values().filter(|i| wanted(&p["filter"], text(i, "type"))).collect();
                Ok(Some(json!({"targetInfos": l})))
            }
            "Target.getBrowserContexts" => Ok(Some(json!({"browserContextIds": self.ctxs.lock().unwrap()[1..]}))),
            "Target.createBrowserContext" => {
                let c = self.b.new_context(text(p, "proxyServer"))?;
                self.ctxs.lock().unwrap().push(c.clone());
                self.s.d.lock().unwrap().extra.push(c.clone());
                Ok(Some(json!({"browserContextId": c})))
            }
            "Target.disposeBrowserContext" => {
                let c = text(p, "browserContextId");
                let mut all = self.ctxs.lock().unwrap();
                if all.first().is_some_and(|x| x == c) {
                    return no();
                }
                all.retain(|x| x != c);
                drop(all);
                self.drop_extra(c);
                done
            }
            "Target.attachToTarget" if p["flatten"] == true => Ok(None),
            "Target.detachFromTarget" => if self.seen.lock().unwrap().sids.contains(text(p, "sessionId")) { Ok(None) } else { Err("No session with given id".into()) },
            "Browser.grantPermissions" | "Browser.resetPermissions" | "Browser.setPermission" | "Storage.getCookies" | "Storage.setCookies" | "Storage.clearCookies" => {
                p["browserContextId"] = self.own(text(p, "browserContextId"))?.into();
                Ok(None)
            }
            "DOM.setFileInputFiles" | "Page.handleFileChooser" => Err("Vela does not let programs upload files. Use act with do:upload, which asks the user.".into()),
            "Input.dispatchDragEvent" if p["data"]["files"].as_array().is_some_and(|f| !f.is_empty()) => no(),
            "Page.navigate" | "Network.loadNetworkResource" => {
                let url = text(p, "url");
                if web(url) { self.hub.allowed(&self.s, url)? } else { safety::url_ok(&self.hub.cfg.lock().unwrap(), url)? }
                Ok(None)
            }
            _ if sid.is_empty() => no(),
            m if ["Target.", "Browser.", "SystemInfo.", "Tethering.", "Extensions.", "FileSystem."].iter().any(|d| m.starts_with(d)) => no(),
            _ => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_filters() {
        assert!(wanted(&Value::Null, "page") && !wanted(&Value::Null, "tab"));
        let f = json!([{"type": "page", "exclude": true}, {}]);
        assert!(!wanted(&f, "page") && wanted(&f, "tab"));
        assert!(!wanted(&json!([{"type": "page"}]), "worker"));
    }
}
