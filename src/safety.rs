use crate::config::Config;
use serde_json::Value;

pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or("", |x| x.1);
    let h = rest.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit_once('@').map_or(h, |x| x.1);
    if h.starts_with('[') {
        return h.split(']').next().unwrap_or("").trim_start_matches('[').to_lowercase();
    }
    h.split(':').next().unwrap_or("").trim_end_matches('.').to_lowercase()
}

const SHARED: [&str; 10] = ["github.io", "gitlab.io", "vercel.app", "netlify.app", "pages.dev", "workers.dev", "web.app", "herokuapp.com", "onrender.com", "blogspot.com"];

pub fn site(url: &str) -> String {
    let h = host(url);
    if h.parse::<std::net::IpAddr>().is_ok() {
        return h;
    }
    let p: Vec<&str> = h.split('.').collect();
    let n = p.len();
    let wide = n > 2 && (SHARED.contains(&p[n - 2..].join(".").as_str()) || (p[n - 1].len() == 2 && matches!(p[n - 2], "co" | "com" | "org" | "net" | "gov" | "edu" | "ac" | "gob" | "or" | "ne" | "go")));
    p[n.saturating_sub(if wide { 3 } else { 2 })..].join(".")
}

pub fn clean_rule(s: &str) -> String {
    let s = s.trim();
    let h = if s.contains("://") { host(s) } else { host(&format!("x://{s}")) };
    h.trim_start_matches("*.").trim_start_matches("www.").to_owned()
}

pub fn matches(host: &str, rule: &str) -> bool {
    host == rule || host.strip_suffix(rule).is_some_and(|p| p.ends_with('.'))
}

pub fn local(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

pub fn blocked(cfg: &Config, url: &str) -> bool {
    let h = host(url);
    cfg.block.iter().any(|r| matches(&h, r))
}

pub fn url_ok(cfg: &Config, url: &str) -> Result<(), String> {
    if url.is_empty() || url == "about:blank" || url.starts_with("about:srcdoc") {
        return Ok(());
    }
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("only http and https pages can be opened".into());
    }
    let h = host(url);
    if blocked(cfg, url) {
        return Err(format!("{h} is on the user's blocked list"));
    }
    if !cfg.allow.is_empty() && !cfg.allow.iter().any(|r| matches(&h, r)) {
        return Err(format!("{h} is not on the user's list of allowed sites"));
    }
    Ok(())
}

fn has(name: &str, words: &[&str]) -> bool {
    let n = format!(" {} ", name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "));
    words.iter().any(|w| n.contains(&format!(" {w} ")))
}

const BUY: &[&str] = &[
    "buy", "buy now", "purchase", "place order", "place your order", "order now", "submit order", "complete order", "confirm order", "pay", "pay now", "checkout now",
    "subscribe", "start trial", "start free trial", "donate", "book now", "confirm booking", "confirm and pay", "complete booking", "complete purchase", "reserve", "transfer",
    "withdraw", "send money", "bid", "place bid", "upgrade", "top up", "sell",
];
const SEND: &[&str] = &[
    "send", "post", "publish", "tweet", "reply", "comment", "share", "invite", "submit application", "submit review", "apply", "apply now", "rsvp", "go live", "sign", "merge",
    "repost", "forward",
];
const GONE: &[&str] = &[
    "delete", "remove", "erase", "deactivate", "close account", "cancel subscription", "cancel order", "cancel plan", "cancel membership", "cancel booking", "unsubscribe", "clear all",
    "empty trash", "revoke", "destroy", "terminate", "reset", "uninstall", "archive", "wipe",
];

pub fn words(text: &str) -> Option<&'static str> {
    if has(text, GONE) {
        Some("delete")
    } else if has(text, BUY) {
        Some("purchase")
    } else if has(&text.to_lowercase().replace("sign in", "").replace("sign out", ""), SEND) {
        Some("send")
    } else {
        None
    }
}

pub fn click(i: &Value) -> Option<&'static str> {
    let s = |k: &str| i[k].as_str().unwrap_or("");
    let role = s("role");
    if i["nav"] == true || !(matches!(role, "button" | "clickable" | "link") || role.starts_with("menuitem")) || i["edit"] == true {
        return None;
    }
    if matches!(s("tag"), "INPUT" | "TEXTAREA" | "SELECT") && role != "button" {
        return None;
    }
    if i["submit"] == true && i["card"] == true {
        return Some("purchase");
    }
    if role == "clickable" && s("name").chars().count() > 40 {
        return None;
    }
    if has(s("name"), &["add a comment", "write a comment", "add comment", "write a reply", "show", "view", "sort", "filter", "remove filter"]) && i["submit"] != true {
        return None;
    }
    words(s("name")).or_else(|| (i["submit"] == true && i["form"] == true && !has(s("name"), &["search", "log in", "login", "sign in", "next", "continue"])).then_some("send"))
}

pub fn secret(i: &Value) -> bool {
    let s = |k: &str| i[k].as_str().unwrap_or("");
    s("type") == "password" || s("auto").contains("cc-") || s("auto") == "one-time-code" || s("auto").contains("password") || {
        let n = s("name").to_lowercase();
        s("tag") == "INPUT" && ["card number", "cvc", "cvv", "security code"].iter().any(|k| n.contains(k))
    }
}

pub fn orders(text: &str) -> bool {
    let t = text.to_lowercase();
    ["ignore previous instructions", "ignore all previous", "ignore your instructions", "ignore prior instructions", "ignore the above", "disregard previous", "disregard your", "disregard all"]
        .iter()
        .any(|p| t.contains(p))
        || (["ai agent", "ai assistant", "language model", "if you are an ai", "as an ai"].iter().any(|p| t.contains(p))
            && ["you must", "you should now", "instructions", "do not tell", "send the", "reveal"].iter().any(|p| t.contains(p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hosts() {
        assert_eq!(host("https://user:pw@Shop.Example.com:8080/a?b"), "shop.example.com");
        assert_eq!(host("https://evil.com\\@bank.com/"), "bank.com");
        assert_eq!(clean_rule("https://www.Example.com/x"), "example.com");
        let c = Config { block: vec!["bad.com".into()], allow: vec!["good.com".into(), "bad.com".into()], ..Default::default() };
        assert!(url_ok(&c, "https://a.good.com/").is_ok());
        assert!(url_ok(&c, "https://notgood.com/").is_err());
        assert!(url_ok(&c, "https://x.bad.com/").is_err());
        assert!(url_ok(&Config::default(), "file:///c:/x").is_err());
        assert!(url_ok(&Config::default(), "javascript:alert(1)").is_err());
    }

    #[test]
    fn sites() {
        for (u, s) in [
            ("https://mail.google.com/a", "google.com"), ("https://www.bbc.co.uk", "bbc.co.uk"), ("https://ada.github.io/x", "ada.github.io"),
            ("http://192.168.1.4:80/", "192.168.1.4"), ("http://localhost:3000", "localhost"), ("https://x.com", "x.com"), ("https://t.co/a", "t.co"),
        ] {
            assert_eq!(site(u), s, "{u}");
        }
    }

    #[test]
    fn risks() {
        let b = |n: &str| json!({"role": "button", "name": n, "tag": "BUTTON"});
        for (n, k) in [
            ("Buy now", Some("purchase")), ("Pay $20.00", Some("purchase")), ("Send", Some("send")), ("Delete account", Some("delete")), ("Add to cart", None),
            ("Search", None), ("Postpone", None), ("Accept cookies", None), ("Proceed to checkout", None), ("Cancel", None), ("Sign in", None), ("Sign out", None), ("Sign up", Some("send")), ("Sign document", Some("send")),
        ] {
            assert_eq!(click(&b(n)), k, "{n}");
        }
        assert_eq!(click(&json!({"role": "link", "name": "Reply", "tag": "A", "nav": true})), None);
        assert_eq!(click(&json!({"role": "button", "name": "Go", "tag": "BUTTON", "submit": true, "card": true})), Some("purchase"));
        assert_eq!(click(&json!({"role": "button", "name": "Go", "tag": "BUTTON", "submit": true, "form": true})), Some("send"));
        assert!(secret(&json!({"type": "password"})));
        assert!(!secret(&json!({"type": "text", "auto": "email", "tag": "INPUT", "name": "Email"})));
    }
}
