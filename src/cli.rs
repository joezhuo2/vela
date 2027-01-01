use crate::ipc;
use serde_json::{Value, json};

const HELP: &str = "vela                          open the app
vela browse [url]             open your own browser window
vela open <url>               open a page for an agent and print it
vela look [words]             print the page, or only matching lines
vela look --text              print the reading text
vela look --js <script>       run read-only JavaScript
vela look --shot <file.jpg>   save a picture of the page
vela click <ref>              also: check, uncheck, hover, double_click, right_click
vela fill <ref> <text>        add --enter to submit
vela select <ref> <option>
vela press <key>              also: scroll <down|up>, wait <text>, back, forward, reload, upload <ref> <file>
vela act <json steps>         run several steps
vela tabs [switch|close <n>]
vela user <request>           hand the browser to yourself and wait
vela flow [save|run <name>] [key=value ...]
vela status | stop
vela mcp                      run as an MCP server

Options: -s <session>, --isolated, --new-tab, --json";

pub fn run(args: &[String]) -> i32 {
    let mut q = json!({});
    let mut pos: Vec<String> = vec![];
    let mut shot = None;
    let (mut enter, mut raw) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-s" | "--session" => q["session"] = it.next().cloned().unwrap_or_default().into(),
            "--isolated" => q["isolated"] = true.into(),
            "--new-tab" => q["new_tab"] = true.into(),
            "--text" => q["text"] = true.into(),
            "--js" => q["js"] = it.next().cloned().unwrap_or_default().into(),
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
            if shot.is_some() {
                q["screenshot"] = true.into();
            }
            match p(1) {
                r if crate::hub::parse_ref(&r).is_some() => q["on"] = r.into(),
                w if !w.is_empty() => q["find"] = rest(1).into(),
                _ => {}
            }
        }
        "click" | "check" | "uncheck" | "hover" | "double_click" | "right_click" => q["steps"] = step(rest(1), String::new()),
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
                && let Err(e) = std::fs::write(&f, base64(b))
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

pub fn base64(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64() {
        assert_eq!(super::base64("aGVsbG8="), b"hello");
        assert_eq!(super::base64("/+8="), [0xff, 0xef]);
    }
}
