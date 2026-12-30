fn main() {
    println!("cargo:rerun-if-changed=assets/vela.ico");
    #[cfg(windows)]
    if std::path::Path::new("assets/vela.ico").exists() {
        winresource::WindowsResource::new().set_icon("assets/vela.ico").compile().unwrap();
    }
}
