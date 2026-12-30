use crate::config;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

fn spawn(exe: &str, args: &[&str]) -> std::io::Result<()> {
    let mut c = std::process::Command::new(std::env::current_exe()?.with_file_name(format!("{exe}{}", std::env::consts::EXE_SUFFIX)));
    c.args(args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED: u32 = 0x0000_0008;
        const NEW_GROUP: u32 = 0x0000_0200;
        c.creation_flags(DETACHED | NEW_GROUP);
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
        for h in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            unsafe {
                SetHandleInformation(GetStdHandle(h), HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
    c.spawn().map(|_| ())
}

pub fn spawn_app() -> std::io::Result<()> {
    spawn("vela-app", &[])
}

#[cfg(windows)]
pub fn private(s: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    unsafe {
        SetHandleInformation(s.as_raw_socket() as _, HANDLE_FLAG_INHERIT, 0);
    }
}

#[cfg(not(windows))]
pub fn private(_: &TcpStream) {}

fn try_connect() -> Option<TcpStream> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(config::home().join("hub.json")).ok()?).ok()?;
    let addr = ([127, 0, 0, 1], v["port"].as_u64()? as u16).into();
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    private(&s);
    s.set_nodelay(true).ok()?;
    writeln!(s, "{}", v["token"].as_str()?).ok()?;
    Some(s)
}

pub fn running() -> bool {
    try_connect().is_some()
}

pub fn connect() -> Result<TcpStream, String> {
    if let Some(s) = try_connect() {
        return Ok(s);
    }
    spawn("vela", &["hub"]).map_err(|e| format!("Vela could not start: {e}"))?;
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(40));
        if let Some(s) = try_connect() {
            return Ok(s);
        }
    }
    Err("Vela's background process did not start. Try again.".into())
}

pub fn ask(q: &Value) -> Result<Value, String> {
    let mut s = connect()?;
    writeln!(s, "{q}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    serde_json::from_str(&line).map_err(|_| "Vela stopped before it answered. Try again.".into())
}
