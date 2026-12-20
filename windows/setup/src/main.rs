#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO, MessageBoxW,
    };
    use windows::core::{HSTRING, Interface};

    const PSB_EXE: &[u8] = include_bytes!("../../target/release/psb.exe");
    #[cfg(target_env = "gnu")]
    const WEBVIEW_LOADER: Option<&[u8]> =
        Some(include_bytes!("../../target/release/WebView2Loader.dll"));
    #[cfg(not(target_env = "gnu"))]
    const WEBVIEW_LOADER: Option<&[u8]> = None;

    fn hs(s: &str) -> HSTRING {
        HSTRING::from(s)
    }

    fn msg(text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> i32 {
        unsafe { MessageBoxW(None, &hs(text), &hs("PS Browser Setup"), flags).0 }
    }

    fn install_dir() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("Programs")
            .join("PSBrowser")
    }

    fn desktop_link() -> Option<PathBuf> {
        std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .map(|p| p.join("Desktop").join("PS Browser.lnk"))
    }

    fn create_shortcut(target: &Path, link: &Path) {
        unsafe {
            if let Ok(sl) =
                CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            {
                let _ = sl.SetPath(&hs(&target.to_string_lossy()));
                let _ = sl.SetDescription(&hs("PS Browser — Fast, Private Web Browser"));
                let _ = sl.SetIconLocation(&hs(&target.to_string_lossy()), 0);
                if let Ok(pf) = sl.cast::<IPersistFile>() {
                    let _ = pf.Save(&hs(&link.to_string_lossy()), true);
                }
            }
        }
    }

    pub fn run() -> i32 {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
        }
        let silent = std::env::args().any(|a| a.eq_ignore_ascii_case("/S") || a == "--silent");
        let dir = install_dir();

        if !silent {
            let prompt = format!(
                "Install PS Browser v{} on this PC?\n\nInstall folder:\n{}",
                env!("CARGO_PKG_VERSION"),
                dir.display()
            );
            if msg(&prompt, MB_YESNO | MB_ICONQUESTION) != IDYES.0 {
                return 0;
            }
        }

        if let Err(e) = std::fs::create_dir_all(&dir) {
            if !silent {
                msg(
                    &format!("Could not create install folder:\n{e}"),
                    MB_OK | MB_ICONERROR,
                );
            }
            return 1;
        }

        let exe_path = dir.join("psb.exe");
        if let Err(e) = std::fs::write(&exe_path, PSB_EXE) {
            if !silent {
                msg(
                    &format!("Could not write psb.exe (close PS Browser if it is running):\n{e}"),
                    MB_OK | MB_ICONERROR,
                );
            }
            return 1;
        }

        if let Some(loader) = WEBVIEW_LOADER {
            let _ = std::fs::write(dir.join("WebView2Loader.dll"), loader);
        }

        let _ = std::process::Command::new(&exe_path)
            .args(["--install", "--no-launch"])
            .status();

        if let Some(link) = desktop_link() {
            create_shortcut(&exe_path, &link);
        }

        if !silent {
            let launch = msg(
                "PS Browser has been installed!\n\nA shortcut was added to your Start Menu and Desktop.\nLaunch PS Browser now?",
                MB_YESNO | MB_ICONINFORMATION,
            );
            if launch == IDYES.0 {
                let _ = std::process::Command::new(&exe_path).spawn();
            }
        }
        0
    }
}

#[cfg(windows)]
fn main() {
    std::process::exit(win::run());
}

#[cfg(not(windows))]
fn main() {
    eprintln!("PS Browser Setup runs on Windows only.");
    std::process::exit(1);
}
