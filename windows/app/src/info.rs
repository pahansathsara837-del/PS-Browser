pub const APP_NAME: &str = "PS Browser";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const CREDIT: &str = "PS Browser";
pub const COPYRIGHT: &str = "\u{a9} 2026 PS Browser";
pub const PUBLISHER: &str = "PS Browser";
pub const REPO: &str = "https://github.com/pahansathsara837-del/PS-Browser";
#[cfg(windows)]
pub const USER_AGENT: &str = concat!("PSBrowser/", env!("CARGO_PKG_VERSION"));
