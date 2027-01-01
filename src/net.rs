use crate::codec;
use crate::safety;
use serde_json::{Value, json};
use std::collections::VecDeque;

const KEEP: usize = 1000;
const WORDS: [&str; 14] = ["token", "secret", "auth", "apikey", "session", "password", "passwd", "pwd", "signature", "credential", "cookie", "jwt", "csrf", "xsrf"];

pub struct Hit {
    id: String,
    begun: f64,
    wall: f64,
    wait: f64,
    done: f64,
    method: String,
    url: String,
    proto: String,
    sent: Value,
    got: Value,
    status: u64,
    phrase: String,
    mime: String,
    size: u64,
    error: String,
}

fn private(name: &str) -> bool {
    let n: String = name.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    WORDS.iter().any(|w| n.contains(w)) || matches!(n.as_str(), "code" | "key" | "sig" | "sid" | "pass" | "pin" | "otp" | "state")
}

pub fn clean_url(u: &str) -> String {
    let u = u.split('#').next().unwrap_or("");
    let u = match u.split_once("://") {
        Some((s, r)) => {
            let (h, tail) = r.split_at(r.find(['/', '?']).unwrap_or(r.len()));
            format!("{s}://{}{tail}", h.rsplit_once('@').map_or(h, |x| x.1))
        }
        None => u.to_owned(),
    };
    let Some((base, q)) = u.split_once('?') else { return u };
    let q: Vec<String> = q.split('&').map(|p| p.split_once('=').filter(|(k, _)| private(k)).map_or_else(|| p.to_owned(), |(k, _)| format!("{k}=removed"))).collect();
    format!("{base}?{}", q.join("&"))
}

fn headers(v: &Value) -> Value {
    let list = v.as_object().into_iter().flatten().filter(|(k, _)| !private(k)).map(|(k, v)| {
        let v = v.as_str().unwrap_or("");
        let link = matches!(k.to_lowercase().as_str(), "referer" | "location" | "link" | "content-location" | "refresh");
        json!({"name": k, "value": if link { clean_url(v) } else { v.to_owned() }})
    });
    list.collect()
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn answered(h: &mut Hit, r: &Value, at: f64) {
    h.status = r["status"].as_u64().unwrap_or(0);
    h.phrase = text(&r["statusText"]);
    h.mime = text(&r["mimeType"]);
    h.proto = text(&r["protocol"]);
    h.got = headers(&r["headers"]);
    h.wait = at;
}

pub fn note(all: &mut VecDeque<Hit>, method: &str, p: &Value) {
    let at = p["timestamp"].as_f64().unwrap_or(0.0);
    let id = p["requestId"].as_str().unwrap_or("");
    let old = all.iter_mut().rev().find(|h| h.id == id);
    match method {
        "Network.requestWillBeSent" => {
            let r = &p["request"];
            let url = r["url"].as_str().unwrap_or("");
            if !url.starts_with("http") {
                return;
            }
            if let Some(h) = old.filter(|_| p["redirectResponse"].is_object()) {
                answered(h, &p["redirectResponse"], at);
                h.done = at;
                h.id.clear();
            }
            if all.len() == KEEP {
                all.pop_front();
            }
            all.push_back(Hit {
                id: id.into(),
                begun: at,
                wall: p["wallTime"].as_f64().unwrap_or(0.0),
                wait: at,
                done: 0.0,
                method: text(&r["method"]),
                url: clean_url(url),
                proto: String::new(),
                sent: headers(&r["headers"]),
                got: json!([]),
                status: 0,
                phrase: String::new(),
                mime: String::new(),
                size: 0,
                error: String::new(),
            });
        }
        "Network.responseReceived" => {
            if let Some(h) = old {
                answered(h, &p["response"], at);
            }
        }
        "Network.loadingFinished" | "Network.loadingFailed" => {
            if let Some(h) = old {
                h.done = at;
                h.size = p["encodedDataLength"].as_f64().unwrap_or(0.0) as u64;
                h.error = text(&p["errorText"]);
            }
        }
        _ => {}
    }
}

pub fn har<'a>(all: impl Iterator<Item = &'a Hit>) -> Value {
    let mut all: Vec<&Hit> = all.collect();
    all.sort_by(|a, b| a.wall.total_cmp(&b.wall));
    let entries: Vec<Value> = all
        .into_iter()
        .map(|h| {
            let ms = |a: f64, b: f64| ((b - a).max(0.0) * 1000.0).round();
            let end = if h.done > 0.0 { h.done } else { h.wait };
            let query: Vec<Value> = h.url.split_once('?').into_iter().flat_map(|q| q.1.split('&')).map(|p| p.split_once('=').unwrap_or((p, ""))).map(|(k, v)| json!({"name": k, "value": v})).collect();
            let to = h.got.as_array().into_iter().flatten().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("location"))).map_or("", |x| x["value"].as_str().unwrap_or(""));
            let mut e = json!({
                "startedDateTime": codec::iso((h.wall * 1000.0) as u64),
                "time": ms(h.begun, end),
                "request": {"method": h.method, "url": h.url, "httpVersion": h.proto, "headers": h.sent, "queryString": query, "cookies": [], "headersSize": -1, "bodySize": -1},
                "response": {"status": h.status, "statusText": h.phrase, "httpVersion": h.proto, "headers": h.got, "cookies": [], "content": {"size": h.size, "mimeType": h.mime}, "redirectURL": to, "headersSize": -1, "bodySize": h.size},
                "cache": {},
                "timings": {"send": 0, "wait": ms(h.begun, h.wait), "receive": ms(h.wait, end)}
            });
            if !h.error.is_empty() {
                e["response"]["_error"] = h.error.clone().into();
            }
            e
        })
        .collect();
    json!({"log": {"version": "1.2", "creator": {"name": "Vela", "version": env!("CARGO_PKG_VERSION")}, "pages": [], "entries": entries}})
}

pub fn rule(v: &Value) -> Result<Option<String>, String> {
    let url = v["url"].as_str().filter(|u| !u.is_empty()).ok_or("each rule needs url, like https://site.com/api/*")?;
    let (answer, change) = (&v["answer"], &v["change"]);
    match (v["block"] == true, answer.is_object(), change.is_object()) {
        (true, false, false) => return Ok(None),
        (false, true, false) | (false, false, true) => {}
        _ => return Err(format!("the rule for {url} needs one of block:true, answer:{{}} or change:{{}}")),
    }
    let host = safety::host(url);
    if !(url.starts_with("http://") || url.starts_with("https://")) || host.is_empty() || url.split('/').nth(2).unwrap_or("").contains(['*', '?', '@']) {
        return Err(format!("{url} must name one site, like https://site.com/api/*, because it changes what that site sends or gets"));
    }
    if let Some(to) = change["url"].as_str()
        && safety::host(to) != host
    {
        return Err("change can only send a request to another address on the same site".into());
    }
    if answer["status"].as_u64().is_some_and(|s| !(200..600).contains(&s)) {
        return Err("status must be between 200 and 599".into());
    }
    Ok(Some(host))
}

fn pairs(v: &Value) -> Vec<(String, String)> {
    v.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_owned))).collect()
}

fn body(v: &Value) -> Option<String> {
    (!v.is_null()).then(|| codec::encode(v.as_str().map_or_else(|| v.to_string(), str::to_owned).as_bytes()))
}

pub fn apply(r: &Value, p: &Value) -> (&'static str, Value) {
    let id = &p["requestId"];
    if r["block"] == true {
        return ("Fetch.failRequest", json!({"requestId": id, "errorReason": "BlockedByClient"}));
    }
    let list = |l: Vec<(String, String)>| l.into_iter().map(|(name, value)| json!({"name": name, "value": value})).collect::<Vec<_>>();
    let a = &r["answer"];
    if a.is_object() {
        let mut h = pairs(&a["headers"]);
        if !h.iter().any(|x| x.0.eq_ignore_ascii_case("content-type")) {
            let kind = if a["body"].as_str().is_none_or(|b| b.trim_start().starts_with(['{', '['])) { "application/json" } else { "text/html; charset=utf-8" };
            h.push(("Content-Type".into(), kind.into()));
        }
        return ("Fetch.fulfillRequest", json!({"requestId": id, "responseCode": a["status"].as_u64().unwrap_or(200), "responseHeaders": list(h), "body": body(&a["body"]).unwrap_or_default()}));
    }
    let c = &r["change"];
    let mut q = json!({"requestId": id});
    for k in ["url", "method"] {
        if c[k].is_string() {
            q[k] = c[k].clone();
        }
    }
    if let Some(b) = body(&c["body"]) {
        q["postData"] = b.into();
    }
    if c["headers"].is_object() {
        let new = pairs(&c["headers"]);
        let mut h = pairs(&p["request"]["headers"]);
        h.retain(|x| !new.iter().any(|n| n.0.eq_ignore_ascii_case(&x.0)));
        h.extend(new);
        q["headers"] = list(h).into();
    }
    ("Fetch.continueRequest", q)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_private_is_kept() {
        assert_eq!(clean_url("https://me:pw@a.com/x?q=1&access_token=abc&code=9#id_token=z"), "https://a.com/x?q=1&access_token=removed&code=removed");
        let mut l = VecDeque::new();
        let sent = json!({"Cookie": "a=1", "Authorization": "Bearer x", "X-Api-Key": "k", "Accept": "*/*", "Referer": "https://b.com/?token=zz"});
        note(&mut l, "Network.requestWillBeSent", &json!({"requestId": "1", "timestamp": 1.0, "wallTime": 1700000000.0, "request": {"url": "https://a.com/x?token=abc", "method": "GET", "headers": sent}}));
        note(&mut l, "Network.responseReceived", &json!({"requestId": "1", "timestamp": 1.2, "response": {"status": 200, "mimeType": "text/html", "headers": {"Set-Cookie": "sid=1", "Server": "x"}}}));
        note(&mut l, "Network.loadingFinished", &json!({"requestId": "1", "timestamp": 1.5, "encodedDataLength": 90}));
        let h = har(l.iter());
        let e = &h["log"]["entries"][0];
        assert_eq!((e["time"].as_f64(), e["response"]["content"]["size"].as_u64(), e["timings"]["wait"].as_f64()), (Some(500.0), Some(90), Some(200.0)));
        let s = h.to_string();
        assert!(s.contains("Accept") && s.contains("Server") && !["a=1", "Bearer", "sid=1", "abc", "zz"].iter().any(|x| s.contains(x)), "{s}");
    }

    #[test]
    fn rules() {
        assert_eq!(rule(&json!({"url": "*ads*", "block": true})), Ok(None));
        assert_eq!(rule(&json!({"url": "https://a.com/*", "answer": {}})), Ok(Some("a.com".into())));
        for bad in [
            json!({"block": true}),
            json!({"url": "https://a.com/*"}),
            json!({"url": "https://*.com/*", "answer": {}}),
            json!({"url": "*a.com*", "change": {}}),
            json!({"url": "https://a.com*", "answer": {}}),
            json!({"url": "https://a.com/*", "change": {"url": "https://b.com/"}}),
            json!({"url": "https://a.com/*", "answer": {"status": 99}}),
        ] {
            assert!(rule(&bad).is_err(), "{bad}");
        }
        let p = json!({"requestId": "1", "request": {"headers": {"A": "1", "B": "2"}}});
        let (m, q) = apply(&json!({"change": {"headers": {"b": "3"}, "method": "POST", "body": {"x": 1}}}), &p);
        assert_eq!((m, &q["headers"][1]["value"], &q["postData"]), ("Fetch.continueRequest", &json!("3"), &json!("eyJ4IjoxfQ==")));
    }
}
