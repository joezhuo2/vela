use crate::{codec, config, safety};
use serde_json::{Value, json};
use std::path::PathBuf;

fn file() -> PathBuf {
    config::home().join("secrets.json")
}

fn load() -> Result<Vec<Value>, String> {
    match std::fs::read_to_string(file()) {
        Ok(s) => serde_json::from_str(&s).map_err(|_| "secrets.json is damaged. Delete it and add your secrets again.".into()),
        Err(_) => Ok(vec![]),
    }
}

fn save(all: &[Value]) -> Result<(), String> {
    config::write(&file(), &json!(all).to_string()).map_err(|e| format!("The secret could not be saved: {e}"))
}

pub fn list() -> Result<Vec<(String, String)>, String> {
    let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
    Ok(load()?.iter().map(|v| (s(&v["name"]), s(&v["site"]))).collect())
}

pub fn get(name: &str) -> Result<Option<(String, String)>, String> {
    let all = load()?;
    let Some(v) = all.iter().find(|v| v["name"] == name) else { return Ok(None) };
    let raw = crypt(&codec::decode(v["data"].as_str().unwrap_or("")), false).ok_or("Windows could not unlock this secret. Add it again.")?;
    Ok(Some((v["site"].as_str().unwrap_or("").into(), String::from_utf8(raw).map_err(|_| "This secret is damaged. Add it again.")?)))
}

pub fn put(name: &str, site: &str, value: &str) -> Result<String, String> {
    let site = safety::clean_rule(site);
    if name.is_empty() || value.is_empty() || !(site.contains('.') || safety::local(&site)) {
        return Err("Use: vela secret add <name> <site>, then type the value.".into());
    }
    let data = codec::encode(&crypt(value.as_bytes(), true).ok_or("Windows could not lock this secret, so it was not saved.")?);
    let mut all = load()?;
    all.retain(|v| v["name"] != name);
    all.push(json!({"name": name, "site": site, "data": data}));
    save(&all)?;
    Ok(site)
}

pub fn remove(name: &str) -> Result<bool, String> {
    let mut all = load()?;
    let n = all.len();
    all.retain(|v| v["name"] != name);
    let hit = all.len() < n;
    if hit {
        save(&all)?;
    }
    Ok(hit)
}

#[cfg(windows)]
fn crypt(data: &[u8], lock: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
    let (nil, none) = (std::ptr::null(), std::ptr::null());
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
    unsafe {
        let ok = if lock {
            CryptProtectData(&from, nil, none, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        } else {
            CryptUnprotectData(&from, std::ptr::null_mut(), none, std::ptr::null(), std::ptr::null(), CRYPTPROTECT_UI_FORBIDDEN, &mut to)
        };
        (ok != 0).then(|| {
            let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
            LocalFree(to.pbData.cast());
            out
        })
    }
}

#[cfg(not(windows))]
fn crypt(_: &[u8], _: bool) -> Option<Vec<u8>> {
    None
}

pub fn read_hidden() -> String {
    let mut s = String::new();
    #[cfg(windows)]
    let old = unsafe {
        use windows_sys::Win32::System::Console::{ENABLE_ECHO_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleMode};
        let h = GetStdHandle(STD_INPUT_HANDLE);
        let mut m = 0;
        (GetConsoleMode(h, &mut m) != 0 && SetConsoleMode(h, m & !ENABLE_ECHO_INPUT) != 0).then_some((h, m))
    };
    let _ = std::io::stdin().read_line(&mut s);
    #[cfg(windows)]
    if let Some((h, m)) = old {
        unsafe { windows_sys::Win32::System::Console::SetConsoleMode(h, m) };
        eprintln!();
    }
    s.trim_end_matches(['\r', '\n']).to_owned()
}
