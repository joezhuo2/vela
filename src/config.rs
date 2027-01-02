use serde_json::{Value, json};
use std::path::PathBuf;

pub fn home() -> PathBuf {
    let p = std::env::var_os("VELA_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).unwrap_or_default()).join("vela")
    });
    let _ = std::fs::create_dir_all(&p);
    p.components().collect()
}

pub fn write(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub ask: Vec<String>,
    pub allow: Vec<String>,
    pub block: Vec<String>,
    pub always: Vec<(String, String)>,
    pub files: Vec<String>,
    pub block_ads: bool,
}

pub const KINDS: [(&str, &str); 8] = [
    ("login", "Opening sites you use yourself"),
    ("purchase", "Buying or paying"),
    ("send", "Sending, posting or submitting"),
    ("delete", "Deleting or cancelling"),
    ("password", "Passwords and card numbers"),
    ("upload", "Uploading files"),
    ("rewrite", "Changing what a site sends or gets"),
    ("connect", "Programs that control a session"),
];

impl Default for Config {
    fn default() -> Self {
        Self { ask: KINDS.iter().map(|k| k.0.into()).collect(), allow: vec![], block: vec![], always: vec![], files: vec![], block_ads: true }
    }
}

impl Config {
    pub fn from(v: &Value) -> Self {
        let d = Self::default();
        let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect::<Vec<_>>());
        let mut ask = list("ask").unwrap_or(d.ask);
        for (k, since) in [("login", 2), ("rewrite", 3), ("connect", 3)] {
            if v["version"].as_u64().unwrap_or(1) < since && !ask.iter().any(|a| a == k) {
                ask.push(k.into());
            }
        }
        Self {
            ask,
            allow: list("allow").unwrap_or_default(),
            block: list("block").unwrap_or_default(),
            always: v["always"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| Some((p[0].as_str()?.to_owned(), p[1].as_str()?.to_owned())))
                .collect(),
            files: list("files").unwrap_or_default(),
            block_ads: v["block_ads"].as_bool().unwrap_or(true),
        }
    }

    pub fn json(&self) -> Value {
        json!({"version": 3, "ask": self.ask, "allow": self.allow, "block": self.block, "always": self.always, "files": self.files, "block_ads": self.block_ads})
    }

    pub fn trusts(&self, file: &str) -> bool {
        let Ok(file) = std::fs::canonicalize(file) else { return false };
        self.files.iter().any(|d| std::fs::canonicalize(d).is_ok_and(|d| file.starts_with(d)))
    }

    pub fn load() -> Self {
        let p = home().join("settings.json");
        let Ok(s) = std::fs::read_to_string(&p) else { return Self::default() };
        serde_json::from_str(&s).map_or_else(
            |_| {
                let _ = std::fs::rename(&p, home().join("settings.broken.json"));
                Self::default()
            },
            |v| Self::from(&v),
        )
    }

    pub fn save(&self) -> Result<(), String> {
        write(&home().join("settings.json"), &serde_json::to_string_pretty(&self.json()).unwrap()).map_err(|e| format!("Settings could not be saved: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_ask_about_new_kinds() {
        let old = Config::from(&json!({"ask": ["send"]}));
        assert_eq!(old.ask, ["send", "login", "rewrite", "connect"]);
        assert_eq!(Config::from(&json!({"version": 2, "ask": []})).ask, ["rewrite", "connect"]);
        let off = Config { ask: vec!["send".into()], ..old };
        assert_eq!(Config::from(&off.json()), off);
    }

    #[test]
    fn only_files_in_a_listed_folder_are_trusted() {
        let root = env!("CARGO_MANIFEST_DIR");
        let c = Config { files: vec![format!("{root}/src")], ..Config::default() };
        assert_eq!(Config::from(&c.json()), c);
        assert!(c.trusts(&format!("{root}/src/hub/endpoint.rs")));
        assert!(c.trusts(&format!("{}\\SRC\\hub.rs", root.replace('/', "\\"))));
        assert!(!c.trusts(&format!("{root}/src/../Cargo.toml")));
        assert!(!c.trusts(&format!("{root}/src/missing.pdf")));
        assert!(!Config::default().trusts(&format!("{root}/src/hub.rs")));
    }
}
