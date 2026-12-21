use std::collections::HashMap;
use std::path::{Path, PathBuf};

use psb_core::history::Entry;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::log::log;
use crate::paths;

fn default_workspace() -> String {
    "Personal".into()
}

fn default_workspaces() -> Vec<String> {
    vec!["Personal".into(), "Work".into(), "Dev".into()]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shortcut {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
}

fn default_shortcuts() -> Vec<Shortcut> {
    vec![
        Shortcut {
            name: "Google".into(),
            url: "https://www.google.com".into(),
        },
        Shortcut {
            name: "YouTube".into(),
            url: "https://www.youtube.com".into(),
        },
        Shortcut {
            name: "GitHub".into(),
            url: "https://github.com".into(),
        },
        Shortcut {
            name: "ChatGPT".into(),
            url: "https://chatgpt.com".into(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub engine: String,
    /// "vertical" | "horizontal"
    pub layout: String,
    pub folded: bool,
    /// "system" | "dark" | "light"
    pub theme: String,
    pub shield: String,
    pub paused: Vec<String>,
    pub gpc: bool,
    pub clean_urls: bool,
    pub https_first: bool,
    pub cosmetic_filter: bool,
    pub reject_cookies: bool,
    pub suspend_minutes: u64,
    pub sleep_minutes: u64,
    pub progress_fill: bool,
    pub updates: bool,
    pub update_seq: u64,
    pub last_update_check: u64,
    pub install_asked: bool,
    pub window: Option<WindowPlace>,
    pub offer_passwords: bool,
    /// "pc" | "bitwarden"
    pub save_to: String,
    /// Origins where Void never offers to save.
    pub never_save: Vec<String>,
    pub bitwarden_hello: bool,
    /// Random id Bitwarden knows this install by. Not a secret.
    pub device_id: String,
    pub workspaces: Vec<String>,
    pub active_workspace: String,
    pub zoom: HashMap<String, f64>,
    pub permissions: HashMap<String, HashMap<String, String>>,
    pub shortcuts: Vec<Shortcut>,
    pub bookmarks: Vec<Bookmark>,
    pub notes: String,
    pub total_blocked: u64,
    pub total_cleaned: u64,
    pub total_https: u64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub max: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            schema: 1,
            engine: "google".into(),
            layout: "horizontal".into(),
            folded: false,
            theme: "dark".into(),
            shield: "lite".into(),
            paused: Vec::new(),
            gpc: true,
            clean_urls: true,
            https_first: true,
            cosmetic_filter: true,
            reject_cookies: true,
            suspend_minutes: 5,
            sleep_minutes: 30,
            progress_fill: true,
            updates: true,
            update_seq: 0,
            last_update_check: 0,
            install_asked: false,
            window: None,
            offer_passwords: true,
            save_to: "pc".into(),
            never_save: Vec::new(),
            bitwarden_hello: true,
            device_id: String::new(),
            workspaces: default_workspaces(),
            active_workspace: default_workspace(),
            zoom: HashMap::new(),
            permissions: HashMap::new(),
            shortcuts: default_shortcuts(),
            bookmarks: Vec::new(),
            notes: String::new(),
            total_blocked: 0,
            total_cleaned: 0,
            total_https: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Session {
    pub schema: u32,
    pub active: usize,
    pub tabs: Vec<SavedTab>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
    pub fav: Option<String>,
    pub pinned: bool,
    #[serde(default = "default_workspace")]
    pub workspace: String,
}

fn path(name: &str) -> PathBuf {
    paths::roaming().join(name)
}

pub fn read<T: DeserializeOwned + Default>(name: &str) -> T {
    let p = path(name);
    match std::fs::read(&p) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            log!("{} is unreadable ({e}), starting fresh", p.display());
            let _ = std::fs::rename(&p, p.with_extension("json.bad"));
            T::default()
        }),
        Err(_) => T::default(),
    }
}

/// Writes to a temp file and renames over the target so a crash mid-write
/// never leaves a half file.
pub fn write<T: Serialize>(name: &str, value: &T) {
    let p = path(name);
    if let Err(e) = write_atomic(&p, value) {
        log!("could not save {}: {e}", p.display());
    }
}

fn write_atomic<T: Serialize>(p: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(value)?)?;
    std::fs::rename(&tmp, p)
}

pub fn load_history() -> Vec<Entry> {
    read::<Vec<Entry>>("history.json")
}

pub fn save_history(entries: &[Entry]) {
    write("history.json", &entries);
}
