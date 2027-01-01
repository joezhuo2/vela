use crate::{ipc, secrets};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};

const HELP: &str = "vela                          open the app
vela browse [url]             open your own browser window
vela open <url>               open a page for an agent and print it
vela look [words]             print the page, or only matching lines
vela look --text              print the reading text
vela look --js <script>       run read-only JavaScript
vela look --as <form>         markdown, html, links, forms, meta, cookies, pdf or har; --save <file>
vela look --extract <json>    fields as JSON, like {\"title\":\"h1\"}
vela look --shot <file.jpg>   save a picture of the page; --full for all of it
vela click <ref>              also: check, uncheck, hover, double_click, right_click, clear_cookies
vela fill <ref> <text>        add --enter to submit, or --secret <name> in place of text
vela select <ref> <option>
vela press <key>              also: scroll <down|up>, wait <text>, back, forward, reload, upload <ref> <file>
vela act <json steps>         run several steps
vela tabs [switch|close <n>]
vela user <request>           hand the browser to yourself and wait
vela flow [save|run <name>] [key=value ...]
vela status | stop
vela secret [add <name> <site> | remove <name>]
vela connect                  address for Playwright and Puppeteer, until you stop it
vela mcp                      run as an MCP server; --tools open,act,look  --http <port>

Options: -s <session>, --isolated, --new-tab, --json\nFor open: --size 390x844, --proxy http://host:8080, --rules <json>";

pub fn run(args: &[String]) -> i32 {
    let mut q = json!({});
    let mut pos: Vec<String> = vec![];
    let mut shot = None;
    let (mut enter, mut raw) = (false, false);
    let mut secret = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-s" | "--session" => q["session"] = it.next().cloned().unwrap_or_default().into(),
            "--isolated" => q["isolated"] = true.into(),
            "--new-tab" => q["new_tab"] = true.into(),
            "--text" => q["text"] = true.into(),
            "--js" => q["js"] = it.next().cloned().unwrap_or_default().into(),
            "--as" | "--size" | "--proxy" => q[&a[2..]] = it.next().cloned().unwrap_or_default().into(),
            "--full" => q["as"] = "full_screenshot".into(),
            "--secret" => secret = it.next().cloned(),
            "--save" => q["save_as"] = std::path::absolute(it.next().cloned().unwrap_or_default()).unwrap_or_default().display().to_string().into(),
            "--extract" | "--rules" => match serde_json::from_str::<Value>(it.next().map_or("", String::as_str)) {
                Ok(v) if v.is_object() || v.is_array() => q[&a[2..]] = v,
                _ => {
                    eprintln!("{a} needs JSON.");
                    return 2;
                }
            },
            "--enter" => enter = true,
            "--json" => raw = true,
            "--shot" => shot = Some(it.next().cloned().unwrap_or_else(|| "vela.jpg".into())),
            _ => pos.push(a.clone()),
        }
    }
    let p = |i: usize| pos.get(i).cloned().unwrap_or_default();
    let rest = |i: usize| pos.get(i..).unwrap_or_default().join(" ");
    let cmd = p(0);
    let step = |on: String, text: String| {
        let mut s = json!({"do": cmd, "on": on, "text": text});
        if enter {
            s["to"] = "enter".into();
        }
        if let Some(n) = &secret {
            s["secret"] = n.as_str().into();
        }
        json!([s])
    };
    match cmd.as_str() {
        "" | "help" | "--help" | "-h" => {
            println!("{HELP}");
            return 0;
        }
        "--version" | "-V" => {
            println!("vela {}", env!("CARGO_PKG_VERSION"));
            return 0;
        }
        "open" | "browse" => q["url"] = p(1).into(),
        "look" => {
            if shot.is_some() && q["as"].is_null() {
                q["screenshot"] = true.into();
            }
            match p(1) {
                r if crate::hub::parse_ref(&r).is_some() => q["on"] = r.into(),
                w if !w.is_empty() => q["find"] = rest(1).into(),
                _ => {}
            }
        }
        "click" | "check" | "uncheck" | "hover" | "double_click" | "right_click" | "clear_cookies" => q["steps"] = step(rest(1), String::new()),
        "fill" | "select" | "upload" => q["steps"] = step(p(1), rest(2)),
        "press" | "scroll" | "wait" | "back" | "forward" | "reload" | "click_at" | "dialog" => q["steps"] = step(String::new(), rest(1)),
        "act" => match serde_json::from_str::<Value>(&rest(1)) {
            Ok(v) if v.is_array() => q["steps"] = v,
            _ => {
                eprintln!("act needs a JSON list of steps.");
                return 2;
            }
        },
        "tabs" => {
            if let Ok(n) = p(2).parse::<u64>() {
                q[p(1)] = n.into();
            }
        }
        "user" => q["ask"] = rest(1).into(),
        "flow" => {
            if !p(1).is_empty() {
                q[p(1)] = p(2).into();
            }
            for a in pos.iter().skip(3) {
                if let Some((k, v)) = a.split_once('=') {
                    q["params"][k] = v.into();
                }
            }
        }
        "secret" => return secret_cmd(&pos),
        "connect" => return connect(&q),
        "status" | "stop" => {
            if !ipc::running() {
                println!("Vela is not running.");
                return 0;
            }
        }
        _ => {
            eprintln!("Unknown command {cmd}.\n\n{HELP}");
            return 2;
        }
    }
    q["cmd"] = if q["steps"].is_array() { "act".into() } else { cmd.into() };
    match ipc::ask(&q) {
        Ok(v) => {
            if let (Some(f), Some(b)) = (shot, v["image"].as_str())
                && let Err(e) = std::fs::write(&f, crate::codec::decode(b))
            {
                eprintln!("The picture could not be saved: {e}");
                return 1;
            }
            if raw {
                println!("{v}");
            } else {
                println!("{}", v["text"].as_str().unwrap_or(""));
            }
            i32::from(v["ok"] != true)
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn secret_cmd(pos: &[String]) -> i32 {
    let p = |i: usize| pos.get(i).map_or("", String::as_str);
    let done = match p(1) {
        "" => secrets::list().map(|l| if l.is_empty() { "No secrets are saved.".into() } else { l.iter().map(|(n, s)| format!("{n} for {s}")).collect::<Vec<_>>().join("\n") }),
        "add" if !p(2).is_empty() && !p(3).is_empty() => {
            eprint!("Value (not shown): ");
            secrets::put(p(2), p(3), &secrets::read_hidden()).map(|s| format!("Saved {} for {s}. Agents can use it by name, but not see it.", p(2)))
        }
        "remove" => secrets::remove(p(2)).map(|hit| if hit { format!("Removed {}.", p(2)) } else { format!("There is no secret called {}.", p(2)) }),
        _ => Err("Use: vela secret, vela secret add <name> <site>, or vela secret remove <name>.".into()),
    };
    match done {
        Ok(t) => {
            println!("{t}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn connect(q: &Value) -> i32 {
    eprintln!("Waiting for your yes in the Vela window.");
    let r = ipc::connect().and_then(|mut s| {
        writeln!(s, "{}", json!({"cmd": "connect", "session": q["session"]})).map_err(|e| e.to_string())?;
        let mut r = BufReader::new(s);
        let mut line = String::new();
        r.read_line(&mut line).map_err(|e| e.to_string())?;
        Ok((serde_json::from_str::<Value>(&line).unwrap_or_default(), r))
    });
    match r {
        Ok((v, mut r)) if v["ok"] == true => {
            println!("{}", v["text"].as_str().unwrap_or(""));
            eprintln!("Open until you press Ctrl+C. Use it with chromium.connectOverCDP(url) or puppeteer.connect({{ browserWSEndpoint: url }}).");
            let _ = r.read_line(&mut String::new());
            0
        }
        Ok((v, _)) => {
            eprintln!("{}", v["text"].as_str().unwrap_or("Vela stopped before it answered. Try again."));
            1
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
