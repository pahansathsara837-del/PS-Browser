#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, IPersistFile,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::{
        ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, PBM_SETPOS, PBM_SETRANGE32,
        PROGRESS_CLASSW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
    use windows::Win32::UI::Shell::{
        FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileDialog, IFileOpenDialog,
        IShellLinkW, SIGDN_FILESYSPATH, ShellLink,
    };
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{HSTRING, Interface, PCWSTR, w};

    const PSB_EXE: &[u8] = include_bytes!("../../target/release/psb.exe");
    #[cfg(target_env = "gnu")]
    const WEBVIEW_LOADER: Option<&[u8]> =
        Some(include_bytes!("../../target/release/WebView2Loader.dll"));
    #[cfg(not(target_env = "gnu"))]
    const WEBVIEW_LOADER: Option<&[u8]> = None;

    const CLASS: PCWSTR = w!("PSBrowserSetupWizard");
    const BG_COLOR: COLORREF = COLORREF(0x00100A0B); // #0B0A10
    const SURFACE_COLOR: COLORREF = COLORREF(0x001C1113); // #13111C
    const TEXT_COLOR: COLORREF = COLORREF(0x00F7EDF0); // #F0EDF7
    const MUTED_COLOR: COLORREF = COLORREF(0x00B0929A); // #9A92B0
    const ACCENT_COLOR: COLORREF = COLORREF(0x004E1EFA); // #FA1E4E

    const ID_PATH: isize = 101;
    const ID_BROWSE: isize = 102;
    const ID_CHK_DESKTOP: isize = 103;
    const ID_CHK_START: isize = 104;
    const ID_CHK_REG: isize = 105;
    const ID_CHK_LAUNCH: isize = 106;
    const ID_PROGRESS: isize = 107;
    const ID_STATUS: isize = 108;
    const ID_INSTALL: isize = 109;
    const ID_CANCEL: isize = 110;
    const WM_STEP: u32 = WM_APP + 1;

    struct Ui {
        hwnd: HWND,
        path_edit: HWND,
        browse_btn: HWND,
        chk_desktop: HWND,
        chk_start: HWND,
        chk_reg: HWND,
        chk_launch: HWND,
        progress: HWND,
        status: HWND,
        install_btn: HWND,
        cancel_btn: HWND,
        bg_brush: HBRUSH,
        surface_brush: HBRUSH,
        accent_brush: HBRUSH,
        font: HFONT,
        title_font: HFONT,
        installed_exe: Option<PathBuf>,
        installing: bool,
    }

    thread_local! {
        static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    }

    fn hs(s: &str) -> HSTRING {
        HSTRING::from(s)
    }

    fn default_install_dir() -> PathBuf {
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

    fn start_menu_link() -> Option<PathBuf> {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join(r"Microsoft\Windows\Start Menu\Programs\PS Browser.lnk"))
    }

    fn create_shortcut(target: &Path, link: &Path) {
        if let Some(parent) = link.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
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

    fn browse_folder(owner: HWND, current: &str) -> Option<PathBuf> {
        unsafe {
            let d: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let base: IFileDialog = d.cast().ok()?;
            base.SetTitle(&hs("Choose PS Browser install folder"))
                .ok()?;
            let opts = base.GetOptions().ok()?;
            base.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)
                .ok()?;
            if !current.is_empty() && Path::new(current).exists() {
                if let Ok(item) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<
                    _,
                    _,
                    windows::Win32::UI::Shell::IShellItem,
                >(&hs(current), None)
                {
                    let _ = base.SetFolder(&item);
                }
            }
            base.Show(Some(owner)).ok()?;
            let item = base.GetResult().ok()?;
            let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            if s.is_empty() {
                None
            } else {
                Some(PathBuf::from(s).join("PSBrowser"))
            }
        }
    }

    fn get_text(hwnd: HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            let mut buf = vec![0u16; (len + 1) as usize];
            let read = GetWindowTextW(hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..read as usize])
        }
    }

    fn is_checked(hwnd: HWND) -> bool {
        unsafe { SendMessageW(hwnd, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1 }
    }

    fn set_status(hwnd: HWND, text: &str, pct: usize) {
        UI.with(|u| {
            if let Some(ui) = u.borrow().as_ref() {
                unsafe {
                    let _ = SetWindowTextW(ui.status, &hs(text));
                    SendMessageW(ui.progress, PBM_SETPOS, Some(WPARAM(pct)), Some(LPARAM(0)));
                }
            }
        });
        let _ = hwnd;
    }

    fn perform_install(
        dir: PathBuf,
        desktop: bool,
        start_menu: bool,
        register: bool,
        launch: bool,
    ) -> Result<PathBuf, String> {
        let hwnd = UI
            .with(|u| u.borrow().as_ref().map(|x| x.hwnd))
            .unwrap_or_default();
        set_status(hwnd, "Creating installation folder...", 15);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create folder: {e}"))?;

        set_status(hwnd, "Installing PS Browser (psb.exe)...", 45);
        let exe_path = dir.join("psb.exe");
        std::fs::write(&exe_path, PSB_EXE)
            .map_err(|e| format!("Cannot write psb.exe (close PS Browser if running): {e}"))?;

        if let Some(loader) = WEBVIEW_LOADER {
            set_status(hwnd, "Installing WebView2Loader.dll...", 65);
            let _ = std::fs::write(dir.join("WebView2Loader.dll"), loader);
        }

        if register {
            set_status(
                hwnd,
                "Registering Windows browser & file associations...",
                80,
            );
            let _ = std::process::Command::new(&exe_path)
                .arg("--register")
                .status();
        }

        if start_menu && let Some(link) = start_menu_link() {
            set_status(hwnd, "Creating Start Menu shortcut...", 90);
            create_shortcut(&exe_path, &link);
        }

        if desktop && let Some(link) = desktop_link() {
            set_status(hwnd, "Creating Desktop shortcut...", 95);
            create_shortcut(&exe_path, &link);
        }

        set_status(hwnd, "Installation complete!", 100);
        if launch {
            let _ = std::process::Command::new(&exe_path).spawn();
        }
        Ok(exe_path)
    }

    fn start_install() {
        let (hwnd, dir, desktop, start_menu, register, launch) = UI.with(|u| {
            let mut g = u.borrow_mut();
            let ui = g.as_mut().unwrap();
            if ui.installing {
                return (ui.hwnd, PathBuf::new(), false, false, false, false);
            }
            ui.installing = true;
            unsafe {
                let _ = EnableWindow(ui.install_btn, false);
                let _ = EnableWindow(ui.browse_btn, false);
                let _ = EnableWindow(ui.path_edit, false);
                let _ = EnableWindow(ui.cancel_btn, false);
            }
            let dir = PathBuf::from(get_text(ui.path_edit).trim());
            (
                ui.hwnd,
                dir,
                is_checked(ui.chk_desktop),
                is_checked(ui.chk_start),
                is_checked(ui.chk_reg),
                is_checked(ui.chk_launch),
            )
        });
        if dir.as_os_str().is_empty() {
            return;
        }
        match perform_install(dir, desktop, start_menu, register, launch) {
            Ok(exe_path) => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.installed_exe = Some(exe_path);
                        ui.installing = false;
                        unsafe {
                            let _ = SetWindowTextW(ui.cancel_btn, w!("Finish"));
                            let _ = EnableWindow(ui.cancel_btn, true);
                        }
                    }
                });
                if launch {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            Err(err) => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.installing = false;
                        unsafe {
                            let _ = EnableWindow(ui.install_btn, true);
                            let _ = EnableWindow(ui.browse_btn, true);
                            let _ = EnableWindow(ui.path_edit, true);
                            let _ = EnableWindow(ui.cancel_btn, true);
                            let _ = SetWindowTextW(ui.status, &hs("Installation failed."));
                            MessageBoxW(
                                Some(ui.hwnd),
                                &hs(&err),
                                &hs("PS Browser Setup"),
                                MB_OK | MB_ICONERROR,
                            );
                        }
                    }
                });
            }
        }
    }

    extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
                    let hdc = HDC(wparam.0 as _);
                    SetTextColor(hdc, TEXT_COLOR);
                    SetBkColor(hdc, BG_COLOR);
                    UI.with(|u| {
                        u.borrow()
                            .as_ref()
                            .map(|ui| LRESULT(ui.bg_brush.0 as isize))
                            .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
                    })
                }
                WM_CTLCOLOREDIT => {
                    let hdc = HDC(wparam.0 as _);
                    SetTextColor(hdc, TEXT_COLOR);
                    SetBkColor(hdc, SURFACE_COLOR);
                    UI.with(|u| {
                        u.borrow()
                            .as_ref()
                            .map(|ui| LRESULT(ui.surface_brush.0 as isize))
                            .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
                    })
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    UI.with(|u| {
                        if let Some(ui) = u.borrow().as_ref() {
                            let top_bar = RECT {
                                left: 0,
                                top: 0,
                                right: rc.right,
                                bottom: 4,
                            };
                            FillRect(hdc, &top_bar, ui.accent_brush);
                        }
                    });
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_COMMAND => {
                    let id = (wparam.0 & 0xffff) as isize;
                    match id {
                        ID_BROWSE => {
                            let cur = UI.with(|u| {
                                u.borrow()
                                    .as_ref()
                                    .map(|ui| get_text(ui.path_edit))
                                    .unwrap_or_default()
                            });
                            if let Some(chosen) = browse_folder(hwnd, &cur) {
                                UI.with(|u| {
                                    if let Some(ui) = u.borrow().as_ref() {
                                        let _ = SetWindowTextW(
                                            ui.path_edit,
                                            &hs(&chosen.to_string_lossy()),
                                        );
                                    }
                                });
                            }
                        }
                        ID_INSTALL => {
                            let _ = PostMessageW(Some(hwnd), WM_STEP, WPARAM(0), LPARAM(0));
                        }
                        ID_CANCEL => {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        _ => {}
                    }
                    LRESULT(0)
                }
                WM_STEP => {
                    start_install();
                    LRESULT(0)
                }
                WM_DESTROY => {
                    PostQuitMessage(0);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
    }

    pub fn run() -> i32 {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
            let icc = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_PROGRESS_CLASS,
            };
            let _ = InitCommonControlsEx(&icc);
        }

        if std::env::args().any(|a| a.eq_ignore_ascii_case("/S") || a == "--silent") {
            let dir = default_install_dir();
            return match perform_install(dir, true, true, true, false) {
                Ok(_) => 0,
                Err(_) => 1,
            };
        }

        unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            let bg_brush = CreateSolidBrush(BG_COLOR);
            let surface_brush = CreateSolidBrush(SURFACE_COLOR);
            let accent_brush = CreateSolidBrush(ACCENT_COLOR);
            let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();

            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: bg_brush,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);

            let w = 520;
            let h = 410;
            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            let x = (sw - w) / 2;
            let y = (sh - h) / 2;

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                w!("PS Browser Setup"),
                WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(instance),
                None,
            )
            .expect("setup window");

            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&dark as *const i32).cast(),
                size_of::<i32>() as u32,
            );

            let font = CreateFontW(
                -14,
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            );
            let title_font = CreateFontW(
                -22,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            );

            let ctrl = |cls: PCWSTR, text: PCWSTR, style: WINDOW_STYLE, x, y, cw, ch, id: isize| {
                let c = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    cls,
                    text,
                    WS_CHILD | WS_VISIBLE | style,
                    x,
                    y,
                    cw,
                    ch,
                    Some(hwnd),
                    Some(HMENU(id as _)),
                    Some(instance),
                    None,
                )
                .unwrap();
                SendMessageW(
                    c,
                    WM_SETFONT,
                    Some(WPARAM(font.0 as usize)),
                    Some(LPARAM(1)),
                );
                c
            };

            let title = ctrl(
                w!("STATIC"),
                w!("Install PS Browser"),
                WINDOW_STYLE(0),
                24,
                22,
                450,
                30,
                0,
            );
            SendMessageW(
                title,
                WM_SETFONT,
                Some(WPARAM(title_font.0 as usize)),
                Some(LPARAM(1)),
            );

            let sub_h = hs(&format!(
                "Version {}  •  Fast, Private, Opera-Inspired Browser",
                env!("CARGO_PKG_VERSION")
            ));
            ctrl(
                w!("STATIC"),
                PCWSTR(sub_h.as_ptr()),
                WINDOW_STYLE(0),
                24,
                56,
                450,
                20,
                0,
            );

            ctrl(
                w!("STATIC"),
                w!("Install Location:"),
                WINDOW_STYLE(0),
                24,
                92,
                200,
                20,
                0,
            );

            let def_dir_h = hs(&default_install_dir().to_string_lossy());
            let path_edit = ctrl(
                w!("EDIT"),
                PCWSTR(def_dir_h.as_ptr()),
                WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_BORDER.0 | WS_TABSTOP.0),
                24,
                116,
                364,
                28,
                ID_PATH,
            );
            let browse_btn = ctrl(
                w!("BUTTON"),
                w!("Browse..."),
                WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
                396,
                116,
                84,
                28,
                ID_BROWSE,
            );

            let chk = |text: PCWSTR, y: i32, id: isize| {
                let b = ctrl(
                    w!("BUTTON"),
                    text,
                    WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
                    24,
                    y,
                    440,
                    22,
                    id,
                );
                SendMessageW(b, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
                b
            };

            let chk_desktop = chk(w!("Create Desktop shortcut"), 160, ID_CHK_DESKTOP);
            let chk_start = chk(w!("Create Start Menu shortcut"), 186, ID_CHK_START);
            let chk_reg = chk(
                w!("Register as Windows browser & file handler"),
                212,
                ID_CHK_REG,
            );
            let chk_launch = chk(
                w!("Launch PS Browser after installation"),
                238,
                ID_CHK_LAUNCH,
            );

            let status = ctrl(
                w!("STATIC"),
                w!("Ready to install."),
                WINDOW_STYLE(0),
                24,
                274,
                456,
                18,
                ID_STATUS,
            );

            let progress = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                PROGRESS_CLASSW,
                w!(""),
                WS_CHILD | WS_VISIBLE,
                24,
                296,
                456,
                12,
                Some(hwnd),
                Some(HMENU(ID_PROGRESS as _)),
                Some(instance),
                None,
            )
            .unwrap();
            SendMessageW(progress, PBM_SETRANGE32, Some(WPARAM(0)), Some(LPARAM(100)));

            let install_btn = ctrl(
                w!("BUTTON"),
                w!("Install"),
                WINDOW_STYLE(BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0),
                288,
                326,
                96,
                32,
                ID_INSTALL,
            );
            let cancel_btn = ctrl(
                w!("BUTTON"),
                w!("Cancel"),
                WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
                392,
                326,
                88,
                32,
                ID_CANCEL,
            );

            let _ = MUTED_COLOR;

            UI.with(|u| {
                *u.borrow_mut() = Some(Ui {
                    hwnd,
                    path_edit,
                    browse_btn,
                    chk_desktop,
                    chk_start,
                    chk_reg,
                    chk_launch,
                    progress,
                    status,
                    install_btn,
                    cancel_btn,
                    bg_brush,
                    surface_brush,
                    accent_brush,
                    font,
                    title_font,
                    installed_exe: None,
                    installing: false,
                });
            });

            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = UpdateWindow(hwnd);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if !IsDialogMessageW(hwnd, &msg).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            msg.wParam.0 as i32
        }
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
