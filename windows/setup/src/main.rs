#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, IPersistFile,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Controls::{
        DRAWITEMSTRUCT, ICC_PROGRESS_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, PBM_SETPOS,
        PBM_SETRANGE32, PROGRESS_CLASSW,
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

    const CLASS: PCWSTR = w!("PSBrowserWhiteSetup");
    // Pure White + Soft Pearl Fluent palette (COLORREF is 0x00BBGGRR)
    const BG_COLOR: COLORREF = COLORREF(0x00FFFFFF); // #FFFFFF
    const PEARL_COLOR: COLORREF = COLORREF(0x00FAF6F4); // #F4F6FA
    const TEXT_COLOR: COLORREF = COLORREF(0x001C1114); // #14111C
    const MUTED_COLOR: COLORREF = COLORREF(0x00725A61); // #615A72
    const ACCENT_COLOR: COLORREF = COLORREF(0x004E1EFA); // #FA1E4E

    const ID_PATH: isize = 101;
    const ID_BROWSE: isize = 102;
    const ID_CHK_DESKTOP: isize = 103;
    const ID_CHK_START: isize = 104;
    const ID_CHK_REG: isize = 105;
    const ID_CHK_LAUNCH: isize = 106;
    const ID_PROGRESS: isize = 107;
    const ID_STATUS: isize = 108;
    const ID_PRIMARY: isize = 109;
    const ID_SECONDARY: isize = 110;
    const ID_TERTIARY: isize = 111;
    const WM_RUN_INSTALL: u32 = WM_APP + 1;

    struct Ui {
        hwnd: HWND,
        icon: HICON,
        step: u8, // 1 = Welcome, 2 = Options, 3 = Installing/Done
        step_lbl: HWND,
        // Step 1
        s1_head: HWND,
        s1_desc: HWND,
        // Step 2
        s2_lbl: HWND,
        path_edit: HWND,
        browse_btn: HWND,
        chk_desktop: HWND,
        chk_start: HWND,
        chk_reg: HWND,
        chk_launch: HWND,
        // Step 3
        s3_head: HWND,
        s3_feat: HWND,
        status: HWND,
        progress: HWND,
        // Footer buttons
        primary_btn: HWND,
        secondary_btn: HWND,
        tertiary_btn: HWND,
        // Resources
        bg_brush: HBRUSH,
        pearl_brush: HBRUSH,
        accent_brush: HBRUSH,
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
            if !current.is_empty()
                && Path::new(current).exists()
                && let Ok(item) = windows::Win32::UI::Shell::SHCreateItemFromParsingName::<
                    _,
                    _,
                    windows::Win32::UI::Shell::IShellItem,
                >(&hs(current), None)
            {
                let _ = base.SetFolder(&item);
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

    fn show_ctrl(h: HWND, on: bool) {
        unsafe {
            let _ = ShowWindow(h, if on { SW_SHOW } else { SW_HIDE });
        }
    }

    fn set_step(step: u8) {
        UI.with(|u| {
            let mut g = u.borrow_mut();
            let Some(ui) = g.as_mut() else { return };
            ui.step = step;
            let s1 = step == 1;
            let s2 = step == 2;
            let s3 = step == 3;
            show_ctrl(ui.s1_head, s1);
            show_ctrl(ui.s1_desc, s1);

            show_ctrl(ui.s2_lbl, s2);
            show_ctrl(ui.path_edit, s2);
            show_ctrl(ui.browse_btn, s2);
            show_ctrl(ui.chk_desktop, s2);
            show_ctrl(ui.chk_start, s2);
            show_ctrl(ui.chk_reg, s2);
            show_ctrl(ui.chk_launch, s2);

            show_ctrl(ui.s3_head, s3);
            show_ctrl(ui.s3_feat, s3);
            show_ctrl(ui.status, s3);
            show_ctrl(ui.progress, s3);

            unsafe {
                match step {
                    1 => {
                        let _ = SetWindowTextW(ui.step_lbl, w!("Step 1 of 3  •  Welcome"));
                        let _ = SetWindowTextW(ui.primary_btn, w!("Accept & Install"));
                        let _ = SetWindowTextW(ui.secondary_btn, w!("Options"));
                        let _ = SetWindowTextW(ui.tertiary_btn, w!("Cancel"));
                        show_ctrl(ui.primary_btn, true);
                        show_ctrl(ui.secondary_btn, true);
                    }
                    2 => {
                        let _ = SetWindowTextW(ui.step_lbl, w!("Step 2 of 3  •  Install Options"));
                        let _ = SetWindowTextW(ui.primary_btn, w!("Install Now"));
                        let _ = SetWindowTextW(ui.secondary_btn, w!("Back"));
                        let _ = SetWindowTextW(ui.tertiary_btn, w!("Cancel"));
                        show_ctrl(ui.primary_btn, true);
                        show_ctrl(ui.secondary_btn, true);
                    }
                    _ => {
                        let _ = SetWindowTextW(
                            ui.step_lbl,
                            w!("Step 3 of 3  •  Installing PS Browser"),
                        );
                        show_ctrl(ui.primary_btn, false);
                        show_ctrl(ui.secondary_btn, false);
                        let _ = SetWindowTextW(ui.tertiary_btn, w!("Please wait..."));
                        let _ = EnableWindow(ui.tertiary_btn, false);
                    }
                }
                let _ = InvalidateRect(Some(ui.hwnd), None, true);
            }
        });
    }

    fn set_status(text: &str, pct: usize) {
        UI.with(|u| {
            if let Some(ui) = u.borrow().as_ref() {
                unsafe {
                    let _ = SetWindowTextW(ui.status, &hs(text));
                    SendMessageW(ui.progress, PBM_SETPOS, Some(WPARAM(pct)), Some(LPARAM(0)));
                }
            }
        });
    }

    fn perform_install(
        dir: PathBuf,
        desktop: bool,
        start_menu: bool,
        register: bool,
        launch: bool,
    ) -> Result<PathBuf, String> {
        set_status("Creating installation folder...", 15);
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create folder: {e}"))?;

        set_status("Extracting PS Browser (psb.exe)...", 45);
        let exe_path = dir.join("psb.exe");
        std::fs::write(&exe_path, PSB_EXE)
            .map_err(|e| format!("Cannot write psb.exe (close PS Browser if running): {e}"))?;

        if let Some(loader) = WEBVIEW_LOADER {
            set_status("Installing WebView2Loader.dll...", 65);
            let _ = std::fs::write(dir.join("WebView2Loader.dll"), loader);
        }

        if register {
            set_status("Registering Windows browser & file handlers...", 80);
            let _ = std::process::Command::new(&exe_path)
                .arg("--register")
                .status();
        }

        if start_menu && let Some(link) = start_menu_link() {
            set_status("Creating Start Menu shortcut...", 90);
            create_shortcut(&exe_path, &link);
        }

        if desktop && let Some(link) = desktop_link() {
            set_status("Creating Desktop shortcut...", 95);
            create_shortcut(&exe_path, &link);
        }

        set_status("PS Browser is ready!", 100);
        if launch {
            let _ = std::process::Command::new(&exe_path).spawn();
        }
        Ok(exe_path)
    }

    fn start_install() {
        set_step(3);
        let (hwnd, dir, desktop, start_menu, register, launch) = UI.with(|u| {
            let mut g = u.borrow_mut();
            let ui = g.as_mut().unwrap();
            if ui.installing {
                return (ui.hwnd, PathBuf::new(), false, false, false, false);
            }
            ui.installing = true;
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
            Ok(_) => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.installing = false;
                        unsafe {
                            let _ = SetWindowTextW(ui.tertiary_btn, w!("Finish"));
                            let _ = EnableWindow(ui.tertiary_btn, true);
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
                            let _ = SetWindowTextW(ui.tertiary_btn, w!("Close"));
                            let _ = EnableWindow(ui.tertiary_btn, true);
                            let _ = SetWindowTextW(ui.status, w!("Installation failed."));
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
                    let ctrl_hwnd = HWND(lparam.0 as _);
                    let is_muted = UI.with(|u| {
                        u.borrow().as_ref().is_some_and(|ui| {
                            ctrl_hwnd == ui.step_lbl
                                || ctrl_hwnd == ui.s1_desc
                                || ctrl_hwnd == ui.s3_feat
                        })
                    });
                    SetTextColor(hdc, if is_muted { MUTED_COLOR } else { TEXT_COLOR });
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
                    SetBkColor(hdc, PEARL_COLOR);
                    UI.with(|u| {
                        u.borrow()
                            .as_ref()
                            .map(|ui| LRESULT(ui.pearl_brush.0 as isize))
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

                            let split_x = (rc.right * 66) / 100;
                            let bands = 24;
                            let band_h = (rc.bottom - 4) / bands + 1;
                            for i in 0..bands {
                                let t = i as f32 / bands as f32;
                                let r = (246.0 - t * 10.0) as u32;
                                let g = (242.0 - t * 18.0) as u32;
                                let b = (252.0 - t * 4.0) as u32;
                                let br = CreateSolidBrush(COLORREF((b << 16) | (g << 8) | r));
                                let band = RECT {
                                    left: split_x,
                                    top: 4 + i * band_h,
                                    right: rc.right,
                                    bottom: (4 + (i + 1) * band_h).min(rc.bottom),
                                };
                                FillRect(hdc, &band, br);
                                let _ = DeleteObject(br.into());
                            }

                            let line_y = 84;
                            let line_rc = RECT {
                                left: 28,
                                top: line_y,
                                right: split_x - 28,
                                bottom: line_y + 2,
                            };
                            let line_br = CreateSolidBrush(COLORREF(0x00EAE2E6));
                            FillRect(hdc, &line_rc, line_br);
                            let _ = DeleteObject(line_br.into());

                            let active_w = match ui.step {
                                1 => 28,
                                2 => (split_x - 28) / 2,
                                _ => split_x - 28,
                            };
                            let act_rc = RECT {
                                left: 28,
                                top: line_y,
                                right: active_w.max(28),
                                bottom: line_y + 2,
                            };
                            FillRect(hdc, &act_rc, ui.accent_brush);

                            if !ui.icon.is_invalid() {
                                let _ =
                                    DrawIconEx(hdc, 28, 20, ui.icon, 38, 38, 0, None, DI_NORMAL);
                            }
                        }
                    });
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_DRAWITEM => {
                    let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
                    let id = dis.CtlID as isize;
                    if id == ID_PRIMARY || id == ID_SECONDARY {
                        let is_pri = id == ID_PRIMARY;
                        let bg = if is_pri { ACCENT_COLOR } else { PEARL_COLOR };
                        let fg = if is_pri {
                            COLORREF(0x00FFFFFF)
                        } else {
                            TEXT_COLOR
                        };
                        let br = CreateSolidBrush(bg);
                        let pen = CreatePen(
                            PS_SOLID,
                            1,
                            if is_pri {
                                ACCENT_COLOR
                            } else {
                                COLORREF(0x00E0D8DC)
                            },
                        );
                        let old_br = SelectObject(dis.hDC, br.into());
                        let old_pen = SelectObject(dis.hDC, pen.into());
                        let _ = RoundRect(
                            dis.hDC,
                            dis.rcItem.left,
                            dis.rcItem.top,
                            dis.rcItem.right,
                            dis.rcItem.bottom,
                            10,
                            10,
                        );
                        SelectObject(dis.hDC, old_br);
                        SelectObject(dis.hDC, old_pen);
                        let _ = DeleteObject(br.into());
                        let _ = DeleteObject(pen.into());

                        SetBkMode(dis.hDC, TRANSPARENT);
                        SetTextColor(dis.hDC, fg);
                        let txt = get_text(dis.hwndItem);
                        let mut wide: Vec<u16> = txt.encode_utf16().collect();
                        let mut r = dis.rcItem;
                        DrawTextW(
                            dis.hDC,
                            &mut wide,
                            &mut r,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );
                        return LRESULT(1);
                    }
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
                        ID_PRIMARY => {
                            let _ = PostMessageW(Some(hwnd), WM_RUN_INSTALL, WPARAM(0), LPARAM(0));
                        }
                        ID_SECONDARY => {
                            let step = UI.with(|u| u.borrow().as_ref().map_or(1, |ui| ui.step));
                            if step == 1 {
                                set_step(2);
                            } else if step == 2 {
                                set_step(1);
                            }
                        }
                        ID_TERTIARY => {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        _ => {}
                    }
                    LRESULT(0)
                }
                WM_RUN_INSTALL => {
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
            let pearl_brush = CreateSolidBrush(PEARL_COLOR);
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

            let w = 640;
            let h = 420;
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

            let brand = ctrl(
                w!("STATIC"),
                w!("PS Browser"),
                WINDOW_STYLE(0),
                80,
                22,
                260,
                26,
                0,
            );
            SendMessageW(
                brand,
                WM_SETFONT,
                Some(WPARAM(title_font.0 as usize)),
                Some(LPARAM(1)),
            );
            let step_lbl = ctrl(
                w!("STATIC"),
                w!("Step 1 of 3  •  Welcome"),
                WINDOW_STYLE(0),
                80,
                48,
                340,
                18,
                0,
            );

            // Step 1 controls
            let s1_head = ctrl(
                w!("STATIC"),
                w!("Fast. Private. Built for You."),
                WINDOW_STYLE(0),
                28,
                104,
                376,
                32,
                0,
            );
            SendMessageW(
                s1_head,
                WM_SETFONT,
                Some(WPARAM(title_font.0 as usize)),
                Some(LPARAM(1)),
            );
            let s1_desc = ctrl(
                w!("STATIC"),
                w!(
                    "PS Browser combines a Bento workspace UI, Privacy Shield (ad & cookie blocking), built-in Bitwarden + Windows Hello passwords, and Post-Quantum ML-KEM-768 vault encryption.\n\nNo telemetry, no accounts, and full control over where it installs."
                ),
                WINDOW_STYLE(0),
                28,
                148,
                376,
                140,
                0,
            );

            // Step 2 controls
            let s2_lbl = ctrl(
                w!("STATIC"),
                w!("Installation folder:"),
                WINDOW_STYLE(0),
                28,
                104,
                200,
                20,
                0,
            );
            let def_dir_h = hs(&default_install_dir().to_string_lossy());
            let path_edit = ctrl(
                w!("EDIT"),
                PCWSTR(def_dir_h.as_ptr()),
                WINDOW_STYLE(ES_AUTOHSCROLL as u32 | WS_BORDER.0 | WS_TABSTOP.0),
                28,
                128,
                284,
                28,
                ID_PATH,
            );
            let browse_btn = ctrl(
                w!("BUTTON"),
                w!("Browse..."),
                WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
                318,
                128,
                84,
                28,
                ID_BROWSE,
            );
            let chk = |text: PCWSTR, y: i32, id: isize| {
                let b = ctrl(
                    w!("BUTTON"),
                    text,
                    WINDOW_STYLE(BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0),
                    28,
                    y,
                    370,
                    22,
                    id,
                );
                SendMessageW(b, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
                b
            };
            let chk_desktop = chk(w!("Desktop shortcut"), 172, ID_CHK_DESKTOP);
            let chk_start = chk(w!("Start Menu shortcut"), 198, ID_CHK_START);
            let chk_reg = chk(w!("Default browser & file handler"), 224, ID_CHK_REG);
            let chk_launch = chk(w!("Launch after install"), 250, ID_CHK_LAUNCH);

            // Step 3 controls
            let s3_head = ctrl(
                w!("STATIC"),
                w!("Installing PS Browser..."),
                WINDOW_STYLE(0),
                28,
                104,
                376,
                30,
                0,
            );
            SendMessageW(
                s3_head,
                WM_SETFONT,
                Some(WPARAM(title_font.0 as usize)),
                Some(LPARAM(1)),
            );
            let status = ctrl(
                w!("STATIC"),
                w!("Preparing..."),
                WINDOW_STYLE(0),
                28,
                144,
                376,
                20,
                ID_STATUS,
            );
            let progress = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                PROGRESS_CLASSW,
                w!(""),
                WS_CHILD | WS_VISIBLE,
                28,
                172,
                374,
                12,
                Some(hwnd),
                Some(HMENU(ID_PROGRESS as _)),
                Some(instance),
                None,
            )
            .unwrap();
            SendMessageW(progress, PBM_SETRANGE32, Some(WPARAM(0)), Some(LPARAM(100)));
            let s3_feat = ctrl(
                w!("STATIC"),
                w!(
                    "•  Privacy Shield & Cookie Auto-Reject\n•  Post-Quantum ML-KEM-768 Vault\n•  Bento Start Page & Workspaces"
                ),
                WINDOW_STYLE(0),
                28,
                204,
                376,
                84,
                0,
            );

            // Footer buttons
            let primary_btn = ctrl(
                w!("BUTTON"),
                w!("Accept & Install"),
                WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
                28,
                326,
                148,
                36,
                ID_PRIMARY,
            );
            let secondary_btn = ctrl(
                w!("BUTTON"),
                w!("Options"),
                WINDOW_STYLE(BS_OWNERDRAW as u32 | WS_TABSTOP.0),
                186,
                326,
                96,
                36,
                ID_SECONDARY,
            );
            let tertiary_btn = ctrl(
                w!("BUTTON"),
                w!("Cancel"),
                WINDOW_STYLE(BS_PUSHBUTTON as u32 | WS_TABSTOP.0),
                314,
                326,
                88,
                36,
                ID_TERTIARY,
            );

            UI.with(|u| {
                *u.borrow_mut() = Some(Ui {
                    hwnd,
                    icon,
                    step: 1,
                    step_lbl,
                    s1_head,
                    s1_desc,
                    s2_lbl,
                    path_edit,
                    browse_btn,
                    chk_desktop,
                    chk_start,
                    chk_reg,
                    chk_launch,
                    s3_head,
                    s3_feat,
                    status,
                    progress,
                    primary_btn,
                    secondary_btn,
                    tertiary_btn,
                    bg_brush,
                    pearl_brush,
                    accent_brush,
                    installing: false,
                });
            });

            set_step(1);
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
