mod browser;
mod cdp;
mod cli;
mod config;
mod hub;
mod ipc;
mod mcp;
mod safety;
mod view;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        None | Some("app") => 0,
        Some("hub") => i32::from(hub::run().is_err()),
        Some("mcp") => {
            mcp::run();
            0
        }
        Some(_) => cli::run(&args),
    };
    std::process::exit(code);
}

