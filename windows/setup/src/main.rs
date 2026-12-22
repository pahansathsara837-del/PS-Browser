#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{
        COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoTaskMemFree, IPersistFile,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::HiDpi::{
        AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE, GetDpiForSystem,
        SetProcessDpiAwarenessContext,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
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

    // Pre-rendered aurora art: 24-bit bottom-up BMP, 450x750 (54-byte header).
    const ART: &[u8] = include_bytes!("../art.bmp");
    const ART_W: i32 = 450;
    const ART_H: i32 = 750;

    const CLASS: PCWSTR = w!("PSBrowserSetup");

    // Logical (96 dpi) layout. Client area is 808x450; the art pane is the right 300px.
    const WIN_W: i32 = 808;
    const WIN_H: i32 = 450;
    const PANE_X: i32 = 508;
    const LEFT: i32 = 40;
    const CONTENT_W: i32 = PANE_X - 2 * LEFT; // 428

    fn rgb(r: u32, g: u32, b: u32) -> COLORREF {
        COLORREF(r | (g << 8) | (b << 16))
    }
    fn c_text() -> COLORREF {
        rgb(0x14, 0x11, 0x1C)
    }
    fn c_muted() -> COLORREF {
        rgb(0x61, 0x5A, 0x72)
    }
    fn c_faint() -> COLORREF {
        rgb(0x9A, 0x95, 0xA8)
    }
    fn c_line() -> COLORREF {
        rgb(0xE3, 0xE0, 0xEA)
    }
    fn c_field() -> COLORREF {
        rgb(0xF6, 0xF5, 0xFA)
    }
    fn c_accent() -> COLORREF {
        rgb(0xFA, 0x1E, 0x4E)
    }
    fn c_violet() -> COLORREF {
        rgb(0x8B, 0x5C, 0xF6)
    }

    const ID_PATH: isize = 101;
    const WM_RUN_INSTALL: u32 = WM_APP + 1;

    // Hit-test ids
    const H_PRIMARY: i32 = 1;
    const H_SECONDARY: i32 = 2;
    const H_CANCEL: i32 = 3;
    const H_BROWSE: i32 = 4;
    const H_CHECK0: i32 = 10; // 10..=13

    const CHECK_LABELS: [&str; 4] = [
        "Desktop shortcut",
        "Start Menu shortcut",
        "Default browser",
        "Launch after install",
    ];

    struct Fonts {
        body: HFONT,
        small: HFONT,
        bold: HFONT,
        head: HFONT,
        brand: HFONT,
    }

    struct Ui {
        hwnd: HWND,
        icon: HICON,
        scale: f32,
        step: u8, // 1 = Welcome, 2 = Options, 3 = Installing / done
        path_edit: HWND,
        checks: [bool; 4],
        hover: i32,
        status: String,
        pct: usize,
        installing: bool,
        done: bool,
        fonts: Fonts,
        field_brush: HBRUSH,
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

    // ---- geometry -------------------------------------------------------------------

    fn sc(v: i32, s: f32) -> i32 {
        (v as f32 * s).round() as i32
    }

    fn lr(l: i32, t: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: l,
            top: t,
            right: l + w,
            bottom: t + h,
        }
    }

    fn contains(r: &RECT, x: i32, y: i32) -> bool {
        x >= r.left && x < r.right && y >= r.top && y < r.bottom
    }

    /// Interactive regions for the current step, in logical pixels.
    fn hits(step: u8, done: bool) -> Vec<(i32, RECT)> {
        let mut v = Vec::new();
        let by = 392;
        match step {
            1 => {
                v.push((H_PRIMARY, lr(LEFT, by, 156, 40)));
                v.push((H_SECONDARY, lr(LEFT + 168, by, 100, 40)));
                v.push((H_CANCEL, lr(LEFT + 280, by, 84, 40)));
            }
            2 => {
                v.push((H_PRIMARY, lr(LEFT, by, 156, 40)));
                v.push((H_SECONDARY, lr(LEFT + 168, by, 100, 40)));
                v.push((H_CANCEL, lr(LEFT + 280, by, 84, 40)));
                v.push((H_BROWSE, lr(LEFT + CONTENT_W - 92, 212, 92, 38)));
                for i in 0..4 {
                    v.push((H_CHECK0 + i, lr(LEFT, 268 + i * 28, 280, 24)));
                }
            }
            _ => {
                if done {
                    v.push((H_PRIMARY, lr(LEFT, by, 156, 40)));
                }
            }
        }
        v
    }

    fn hit_at(ui: &Ui, x: i32, y: i32) -> i32 {
        for (id, r) in hits(ui.step, ui.done) {
            let px = RECT {
                left: sc(r.left, ui.scale),
                top: sc(r.top, ui.scale),
                right: sc(r.right, ui.scale),
                bottom: sc(r.bottom, ui.scale),
            };
            if contains(&px, x, y) {
                return id;
            }
        }
        0
    }

    // ---- painting -------------------------------------------------------------------

    unsafe fn fill(hdc: HDC, r: RECT, c: COLORREF) {
        unsafe {
            let b = CreateSolidBrush(c);
            FillRect(hdc, &r, b);
            let _ = DeleteObject(b.into());
        }
    }

    unsafe fn rrect(
        hdc: HDC,
        r: RECT,
        rad: i32,
        fill_c: Option<COLORREF>,
        line_c: Option<COLORREF>,
    ) {
        unsafe {
            let br = match fill_c {
                Some(c) => CreateSolidBrush(c),
                None => HBRUSH::default(),
            };
            let pen = match line_c {
                Some(c) => CreatePen(PS_SOLID, 1, c),
                None => CreatePen(PS_NULL, 0, COLORREF(0)),
            };
            let ob = SelectObject(
                hdc,
                if fill_c.is_some() {
                    br.into()
                } else {
                    GetStockObject(NULL_BRUSH)
                },
            );
            let op = SelectObject(hdc, pen.into());
            let _ = RoundRect(hdc, r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectObject(hdc, ob);
            SelectObject(hdc, op);
            let _ = DeleteObject(pen.into());
            if fill_c.is_some() {
                let _ = DeleteObject(br.into());
            }
        }
    }

    fn lerp(a: COLORREF, b: COLORREF, t: f32) -> COLORREF {
        let ch = |x: u32, y: u32| -> u32 { (x as f32 + (y as f32 - x as f32) * t).round() as u32 };
        rgb(
            ch(a.0 & 0xff, b.0 & 0xff),
            ch((a.0 >> 8) & 0xff, (b.0 >> 8) & 0xff),
            ch((a.0 >> 16) & 0xff, (b.0 >> 16) & 0xff),
        )
    }

    /// Horizontal gradient clipped to a rounded rectangle.
    unsafe fn grad_rrect(hdc: HDC, r: RECT, rad: i32, a: COLORREF, b: COLORREF) {
        unsafe {
            let rgn = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectClipRgn(hdc, Some(rgn));
            let wpx = (r.right - r.left).max(1);
            for x in 0..wpx {
                let c = lerp(a, b, x as f32 / wpx as f32);
                fill(
                    hdc,
                    RECT {
                        left: r.left + x,
                        top: r.top,
                        right: r.left + x + 1,
                        bottom: r.bottom,
                    },
                    c,
                );
            }
            SelectClipRgn(hdc, None);
            let _ = DeleteObject(rgn.into());
        }
    }

    unsafe fn text(
        hdc: HDC,
        s: &str,
        font: HFONT,
        color: COLORREF,
        mut r: RECT,
        flags: DRAW_TEXT_FORMAT,
    ) {
        unsafe {
            let old = SelectObject(hdc, font.into());
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, color);
            let mut wide: Vec<u16> = s.encode_utf16().collect();
            DrawTextW(hdc, &mut wide, &mut r, flags | DT_NOPREFIX);
            SelectObject(hdc, old);
        }
    }

    unsafe fn line_to(hdc: HDC, pen_c: COLORREF, width: i32, pts: &[(i32, i32)]) {
        unsafe {
            let pen = CreatePen(PS_SOLID, width, pen_c);
            let old = SelectObject(hdc, pen.into());
            let _ = MoveToEx(hdc, pts[0].0, pts[0].1, None);
            for p in &pts[1..] {
                let _ = LineTo(hdc, p.0, p.1);
            }
            SelectObject(hdc, old);
            let _ = DeleteObject(pen.into());
        }
    }

    unsafe fn check_mark(hdc: HDC, cx: i32, cy: i32, size: i32, s: f32, color: COLORREF) {
        unsafe {
            let u = size as f32 / 10.0;
            let p = |dx: f32, dy: f32| (cx + (dx * u).round() as i32, cy + (dy * u).round() as i32);
            let a = p(-3.0, 0.2);
            let b = p(-0.8, 2.6);
            let c = p(3.4, -2.4);
            line_to(hdc, color, (2.0 * s).round().max(2.0) as i32, &[a, b, c]);
        }
    }

    unsafe fn paint(hdc: HDC, ui: &Ui, w: i32, h: i32) {
        unsafe {
            let s = ui.scale;
            let f = &ui.fonts;
            let r = |l: i32, t: i32, ww: i32, hh: i32| lr(sc(l, s), sc(t, s), sc(ww, s), sc(hh, s));

            fill(
                hdc,
                RECT {
                    left: 0,
                    top: 0,
                    right: w,
                    bottom: h,
                },
                rgb(255, 255, 255),
            );

            // right art pane (crop the 450x750 art to the 2:3 pane)
            let px = sc(PANE_X, s);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = ART_W;
            bmi.bmiHeader.biHeight = ART_H;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 24;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            if ART.len() > 54 {
                SetStretchBltMode(hdc, HALFTONE);
                let _ = SetBrushOrgEx(hdc, 0, 0, None);
                let crop_h = 675; // 300:450 aspect over a 450px wide source
                StretchDIBits(
                    hdc,
                    px,
                    0,
                    w - px,
                    h,
                    0,
                    ART_H - crop_h,
                    ART_W,
                    crop_h,
                    Some(ART[54..].as_ptr() as *const _),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            }

            // brand row
            if !ui.icon.is_invalid() {
                let _ = DrawIconEx(
                    hdc,
                    sc(LEFT, s),
                    sc(30, s),
                    ui.icon,
                    sc(36, s),
                    sc(36, s),
                    0,
                    None,
                    DI_NORMAL,
                );
            }
            text(
                hdc,
                "PS Browser",
                f.brand,
                c_text(),
                r(LEFT + 48, 30, 240, 36),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            // tagline
            text(
                hdc,
                "Fast. Private. Built for You.",
                f.head,
                c_text(),
                r(LEFT, 84, CONTENT_W, 34),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            // stepper
            let labels = ["Welcome", "Options", "Installing"];
            let col_w = CONTENT_W / 3;
            for (i, lab) in labels.iter().enumerate() {
                let n = i as u8 + 1;
                let x0 = LEFT + i as i32 * col_w;
                let cy = 146;
                let d = 22;
                let circle = r(x0, cy - d / 2, d, d);
                let active = ui.step == n;
                let past = ui.step > n || (ui.step == 3 && ui.done);
                if active && !past {
                    grad_rrect(hdc, circle, sc(d, s), c_accent(), c_violet());
                    text(
                        hdc,
                        &n.to_string(),
                        f.bold,
                        rgb(255, 255, 255),
                        circle,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                } else if past {
                    grad_rrect(hdc, circle, sc(d, s), c_accent(), c_violet());
                    check_mark(
                        hdc,
                        (circle.left + circle.right) / 2,
                        (circle.top + circle.bottom) / 2,
                        sc(10, s),
                        s,
                        rgb(255, 255, 255),
                    );
                } else {
                    rrect(
                        hdc,
                        circle,
                        sc(d, s),
                        Some(rgb(255, 255, 255)),
                        Some(c_line()),
                    );
                    text(
                        hdc,
                        &n.to_string(),
                        f.small,
                        c_faint(),
                        circle,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
                let col = if active || past { c_text() } else { c_faint() };
                text(
                    hdc,
                    lab,
                    if active { f.bold } else { f.small },
                    col,
                    r(x0 + d + 8, cy - 11, col_w - d - 18, 22),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                if i < 2 {
                    let lx = sc(x0 + d + 8, s) + sc(60, s);
                    let lx2 = sc(x0 + col_w - 6, s);
                    if lx2 > lx {
                        fill(
                            hdc,
                            RECT {
                                left: lx,
                                top: sc(cy, s),
                                right: lx2,
                                bottom: sc(cy, s) + sc(1, s).max(1),
                            },
                            c_line(),
                        );
                    }
                }
            }

            // step content
            match ui.step {
                1 => {
                    text(
                        hdc,
                        "A fast browser that keeps your browsing to yourself. Block trackers and ads, keep passwords in an encrypted vault, and browse faster with Aurora.",
                        f.body,
                        c_muted(),
                        r(LEFT, 184, CONTENT_W, 64),
                        DT_LEFT | DT_WORDBREAK,
                    );
                    let items = [
                        "Privacy Shield blocks ads, trackers and cookie banners",
                        "Passwords with Bitwarden and Windows Hello",
                        "No telemetry, no account required",
                    ];
                    for (i, it) in items.iter().enumerate() {
                        let y = 262 + i as i32 * 32;
                        let dot = r(LEFT + 2, y + 7, 10, 10);
                        grad_rrect(hdc, dot, sc(10, s), c_accent(), c_violet());
                        text(
                            hdc,
                            it,
                            f.body,
                            c_text(),
                            r(LEFT + 24, y, CONTENT_W - 24, 24),
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        );
                    }
                }
                2 => {
                    text(
                        hdc,
                        "Installation folder",
                        f.bold,
                        c_text(),
                        r(LEFT, 184, 300, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    // field with native edit on top
                    rrect(
                        hdc,
                        r(LEFT, 212, CONTENT_W - 104, 38),
                        sc(10, s),
                        Some(c_field()),
                        Some(c_line()),
                    );
                    // browse button
                    let hb = ui.hover == H_BROWSE;
                    rrect(
                        hdc,
                        r(LEFT + CONTENT_W - 92, 212, 92, 38),
                        sc(10, s),
                        Some(if hb { c_field() } else { rgb(255, 255, 255) }),
                        Some(c_line()),
                    );
                    text(
                        hdc,
                        "Browse…",
                        f.bold,
                        c_text(),
                        r(LEFT + CONTENT_W - 92, 212, 92, 38),
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    for (i, lab) in CHECK_LABELS.iter().enumerate() {
                        let y = 268 + i as i32 * 28;
                        let bx = r(LEFT, y + 2, 20, 20);
                        if ui.checks[i] {
                            grad_rrect(hdc, bx, sc(6, s), c_accent(), c_violet());
                            check_mark(
                                hdc,
                                (bx.left + bx.right) / 2,
                                (bx.top + bx.bottom) / 2,
                                sc(10, s),
                                s,
                                rgb(255, 255, 255),
                            );
                        } else {
                            let hv = ui.hover == H_CHECK0 + i as i32;
                            rrect(
                                hdc,
                                bx,
                                sc(6, s),
                                Some(rgb(255, 255, 255)),
                                Some(if hv { c_muted() } else { c_faint() }),
                            );
                        }
                        text(
                            hdc,
                            lab,
                            f.body,
                            c_text(),
                            r(LEFT + 32, y, 260, 24),
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        );
                    }
                }
                _ => {
                    let head = if ui.done {
                        "PS Browser is ready"
                    } else {
                        "Installing PS Browser…"
                    };
                    text(
                        hdc,
                        head,
                        f.bold,
                        c_text(),
                        r(LEFT, 188, CONTENT_W, 24),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    text(
                        hdc,
                        &ui.status,
                        f.body,
                        c_muted(),
                        r(LEFT, 218, CONTENT_W, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let track = r(LEFT, 254, CONTENT_W, 8);
                    rrect(hdc, track, sc(8, s), Some(c_field()), None);
                    let fw = (track.right - track.left) * ui.pct.min(100) as i32 / 100;
                    if fw > sc(8, s) {
                        grad_rrect(
                            hdc,
                            RECT {
                                right: track.left + fw,
                                ..track
                            },
                            sc(8, s),
                            c_accent(),
                            c_violet(),
                        );
                    }
                    let items = [
                        "Privacy Shield and cookie auto-reject",
                        "Encrypted password vault",
                        "Aurora start page, Privacy Shield, and unpacked extensions",
                    ];
                    for (i, it) in items.iter().enumerate() {
                        text(
                            hdc,
                            it,
                            f.small,
                            c_muted(),
                            r(LEFT, 292 + i as i32 * 24, CONTENT_W, 22),
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        );
                    }
                }
            }

            // buttons
            for (id, rect) in hits(ui.step, ui.done) {
                if !(H_PRIMARY..=H_CANCEL).contains(&id) {
                    continue;
                }
                let rc = RECT {
                    left: sc(rect.left, s),
                    top: sc(rect.top, s),
                    right: sc(rect.right, s),
                    bottom: sc(rect.bottom, s),
                };
                let hv = ui.hover == id;
                if id == H_PRIMARY {
                    let (a, b) = if hv {
                        (
                            lerp(c_accent(), rgb(0, 0, 0), 0.12),
                            lerp(c_violet(), rgb(0, 0, 0), 0.12),
                        )
                    } else {
                        (c_accent(), lerp(c_accent(), c_violet(), 0.55))
                    };
                    grad_rrect(hdc, rc, sc(10, s), a, b);
                    let label = if ui.step == 3 {
                        "Finish"
                    } else {
                        "Accept & Install"
                    };
                    text(
                        hdc,
                        label,
                        f.bold,
                        rgb(255, 255, 255),
                        rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                } else if id == H_SECONDARY {
                    rrect(
                        hdc,
                        rc,
                        sc(10, s),
                        Some(if hv { c_field() } else { rgb(255, 255, 255) }),
                        Some(c_line()),
                    );
                    let label = if ui.step == 1 { "Options" } else { "Back" };
                    text(
                        hdc,
                        label,
                        f.bold,
                        c_text(),
                        rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                } else {
                    text(
                        hdc,
                        "Cancel",
                        f.bold,
                        if hv { c_text() } else { c_muted() },
                        rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
        }
    }

    // ---- state ----------------------------------------------------------------------

    fn redraw() {
        UI.with(|u| {
            if let Some(ui) = u.borrow().as_ref() {
                unsafe {
                    let _ = InvalidateRect(Some(ui.hwnd), None, false);
                }
            }
        });
    }

    fn set_step(step: u8) {
        UI.with(|u| {
            let mut g = u.borrow_mut();
            let Some(ui) = g.as_mut() else { return };
            ui.step = step;
            ui.hover = 0;
            unsafe {
                let _ = ShowWindow(ui.path_edit, if step == 2 { SW_SHOW } else { SW_HIDE });
                let _ = InvalidateRect(Some(ui.hwnd), None, false);
            }
        });
    }

    fn set_status(text: &str, pct: usize) {
        let hwnd = UI.with(|u| {
            let mut g = u.borrow_mut();
            g.as_mut().map(|ui| {
                ui.status = text.to_string();
                ui.pct = pct;
                ui.hwnd
            })
        });
        if let Some(h) = hwnd {
            unsafe {
                let _ = InvalidateRect(Some(h), None, false);
                let _ = UpdateWindow(h);
            }
        }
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
            set_status("Installing WebView2Loader.dll...", 60);
            let _ = std::fs::write(dir.join("WebView2Loader.dll"), loader);
        }

        set_status("Installing browser resources & extensions folder...", 72);
        let res_dir = dir.join("resources");
        let _ = std::fs::create_dir_all(&res_dir);
        let _ = std::fs::create_dir_all(dir.join("extensions"));
        let _ = std::fs::write(
            res_dir.join("shield-rules.json"),
            include_bytes!("../../../shared/shield/fallback-rules.json"),
        );
        let _ = std::fs::write(
            res_dir.join("tracking-params.json"),
            include_bytes!("../../../shared/privacy/tracking-params.json"),
        );
        let _ = std::fs::write(
            res_dir.join("debounce.json"),
            include_bytes!("../../../shared/privacy/debounce.json"),
        );
        let _ = std::fs::write(res_dir.join("VERSION.txt"), env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(
            res_dir.join("README.txt"),
            "PS Browser Premium\r\nFast. Private. Beautifully Yours.\r\nDrop unpacked WebView2 extensions into ..\\extensions\\\r\n",
        );

        if register {
            set_status("Registering Windows browser & file handlers...", 80);
            let _ = std::process::Command::new(&exe_path)
                .arg("--register")
                .status();
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PSBrowser",
                    "/v",
                    "DisplayName",
                    "/t",
                    "REG_SZ",
                    "/d",
                    "PS Browser",
                    "/f",
                ])
                .status();
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PSBrowser",
                    "/v",
                    "DisplayVersion",
                    "/t",
                    "REG_SZ",
                    "/d",
                    env!("CARGO_PKG_VERSION"),
                    "/f",
                ])
                .status();
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PSBrowser",
                    "/v",
                    "Publisher",
                    "/t",
                    "REG_SZ",
                    "/d",
                    "PS Browser",
                    "/f",
                ])
                .status();
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PSBrowser",
                    "/v",
                    "DisplayIcon",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &exe_path.to_string_lossy(),
                    "/f",
                ])
                .status();
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\PSBrowser",
                    "/v",
                    "InstallLocation",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &dir.to_string_lossy(),
                    "/f",
                ])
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
                ui.checks[0],
                ui.checks[1],
                ui.checks[2],
                ui.checks[3],
            )
        });
        if !dir.is_absolute() || dir.parent().is_none() || dir.file_name().is_none() {
            UI.with(|u| {
                if let Some(ui) = u.borrow_mut().as_mut() {
                    ui.installing = false;
                }
            });
            unsafe {
                MessageBoxW(
                    Some(hwnd),
                    &hs(
                        "Choose a full folder path, for example C:\\Users\\you\\AppData\\Local\\Programs\\PSBrowser",
                    ),
                    &hs("PS Browser Setup"),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            return;
        }
        set_step(3);
        set_status("Preparing…", 5);
        match perform_install(dir, desktop, start_menu, register, launch) {
            Ok(_) => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        ui.installing = false;
                        ui.done = true;
                    }
                });
                redraw();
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
                        ui.status = "Installation failed.".into();
                    }
                });
                unsafe {
                    MessageBoxW(
                        Some(hwnd),
                        &hs(&err),
                        &hs("PS Browser Setup"),
                        MB_OK | MB_ICONERROR,
                    );
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    fn click(hwnd: HWND, id: i32) {
        match id {
            H_BROWSE => {
                let cur = UI.with(|u| {
                    u.borrow()
                        .as_ref()
                        .map(|ui| get_text(ui.path_edit))
                        .unwrap_or_default()
                });
                if let Some(chosen) = browse_folder(hwnd, &cur) {
                    UI.with(|u| {
                        if let Some(ui) = u.borrow().as_ref() {
                            unsafe {
                                let _ =
                                    SetWindowTextW(ui.path_edit, &hs(&chosen.to_string_lossy()));
                            }
                        }
                    });
                }
            }
            H_PRIMARY => {
                let (step, done) = UI.with(|u| {
                    u.borrow()
                        .as_ref()
                        .map_or((1, false), |ui| (ui.step, ui.done))
                });
                if step == 3 && done {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                } else if step != 3 {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_RUN_INSTALL, WPARAM(0), LPARAM(0));
                    }
                }
            }
            H_SECONDARY => {
                let step = UI.with(|u| u.borrow().as_ref().map_or(1, |ui| ui.step));
                set_step(if step == 1 { 2 } else { 1 });
            }
            H_CANCEL => unsafe {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            c if (H_CHECK0..H_CHECK0 + 4).contains(&c) => {
                UI.with(|u| {
                    if let Some(ui) = u.borrow_mut().as_mut() {
                        let i = (c - H_CHECK0) as usize;
                        ui.checks[i] = !ui.checks[i];
                    }
                });
                redraw();
            }
            _ => {}
        }
    }

    fn mouse_xy(lparam: LPARAM) -> (i32, i32) {
        (
            (lparam.0 & 0xffff) as i16 as i32,
            ((lparam.0 >> 16) & 0xffff) as i16 as i32,
        )
    }

    extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_ERASEBKGND => LRESULT(1),
                WM_CTLCOLOREDIT => {
                    let hdc = HDC(wparam.0 as _);
                    SetTextColor(hdc, c_text());
                    SetBkColor(hdc, c_field());
                    UI.with(|u| {
                        u.borrow()
                            .as_ref()
                            .map(|ui| LRESULT(ui.field_brush.0 as isize))
                            .unwrap_or_else(|| DefWindowProcW(hwnd, msg, wparam, lparam))
                    })
                }
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
                    let mem = CreateCompatibleDC(Some(hdc));
                    let bmp = CreateCompatibleBitmap(hdc, w, h);
                    let old = SelectObject(mem, bmp.into());
                    UI.with(|u| {
                        if let Some(ui) = u.borrow().as_ref() {
                            paint(mem, ui, w, h);
                        }
                    });
                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
                    SelectObject(mem, old);
                    let _ = DeleteObject(bmp.into());
                    let _ = DeleteDC(mem);
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_MOUSEMOVE => {
                    let (x, y) = mouse_xy(lparam);
                    let changed = UI.with(|u| {
                        let mut g = u.borrow_mut();
                        match g.as_mut() {
                            Some(ui) => {
                                let id = hit_at(ui, x, y);
                                let c = id != ui.hover;
                                ui.hover = id;
                                c
                            }
                            None => false,
                        }
                    });
                    if changed {
                        redraw();
                    }
                    LRESULT(0)
                }
                WM_SETCURSOR => {
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = ScreenToClient(hwnd, &mut pt);
                    let over = UI.with(|u| {
                        u.borrow()
                            .as_ref()
                            .is_some_and(|ui| hit_at(ui, pt.x, pt.y) != 0)
                    });
                    if over && (lparam.0 & 0xffff) as u32 == HTCLIENT {
                        if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                            SetCursor(Some(c));
                            return LRESULT(1);
                        }
                    }
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
                WM_LBUTTONUP => {
                    let (x, y) = mouse_xy(lparam);
                    let id = UI.with(|u| u.borrow().as_ref().map_or(0, |ui| hit_at(ui, x, y)));
                    if id != 0 {
                        click(hwnd, id);
                    }
                    LRESULT(0)
                }
                WM_CLOSE => {
                    // Never abandon a half-written install.
                    let busy = UI.with(|u| u.borrow().as_ref().is_some_and(|ui| ui.installing));
                    if busy {
                        LRESULT(0)
                    } else {
                        DefWindowProcW(hwnd, msg, wparam, lparam)
                    }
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

    unsafe fn make_font(px: i32, weight: i32, scale: f32) -> HFONT {
        unsafe {
            CreateFontW(
                -((px as f32 * scale).round() as i32),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            )
        }
    }

    pub fn run() -> i32 {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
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
            let icon = LoadIconW(Some(instance), PCWSTR(1 as _)).unwrap_or_default();
            let dpi = GetDpiForSystem().max(96);
            let scale = dpi as f32 / 96.0;

            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH::default(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassExW(&class);

            let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: sc(WIN_W, scale),
                bottom: sc(WIN_H, scale),
            };
            let _ =
                AdjustWindowRectExForDpi(&mut frame, style, false, WINDOW_EX_STYLE::default(), dpi);
            let (ww, wh) = (frame.right - frame.left, frame.bottom - frame.top);
            let x = (GetSystemMetrics(SM_CXSCREEN) - ww) / 2;
            let y = (GetSystemMetrics(SM_CYSCREEN) - wh) / 2;

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                w!("PS Browser Setup"),
                style,
                x.max(0),
                y.max(0),
                ww,
                wh,
                None,
                None,
                Some(instance),
                None,
            )
            .expect("setup window");

            let fonts = Fonts {
                body: make_font(14, FW_NORMAL.0 as i32, scale),
                small: make_font(13, FW_NORMAL.0 as i32, scale),
                bold: make_font(14, FW_SEMIBOLD.0 as i32, scale),
                head: make_font(24, FW_SEMIBOLD.0 as i32, scale),
                brand: make_font(18, FW_SEMIBOLD.0 as i32, scale),
            };

            // The only native child: the install-path edit, placed inside the painted field.
            let def_dir_h = hs(&default_install_dir().to_string_lossy());
            let path_edit = CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("EDIT"),
                PCWSTR(def_dir_h.as_ptr()),
                WS_CHILD | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                sc(LEFT + 12, scale),
                sc(212 + 9, scale),
                sc(CONTENT_W - 104 - 24, scale),
                sc(20, scale),
                Some(hwnd),
                Some(HMENU(ID_PATH as _)),
                Some(instance),
                None,
            )
            .expect("path edit");
            SendMessageW(
                path_edit,
                WM_SETFONT,
                Some(WPARAM(fonts.body.0 as usize)),
                Some(LPARAM(1)),
            );

            UI.with(|u| {
                *u.borrow_mut() = Some(Ui {
                    hwnd,
                    icon,
                    scale,
                    step: 1,
                    path_edit,
                    checks: [true; 4],
                    hover: 0,
                    status: String::new(),
                    pct: 0,
                    installing: false,
                    done: false,
                    fonts,
                    field_brush: CreateSolidBrush(c_field()),
                });
            });

            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = UpdateWindow(hwnd);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message == WM_KEYDOWN {
                    let step = UI.with(|u| u.borrow().as_ref().map_or(0, |ui| ui.step));
                    let key = msg.wParam.0 as u16;
                    if key == VK_RETURN.0 && (step == 1 || step == 2) {
                        click(hwnd, H_PRIMARY);
                        continue;
                    }
                    if key == VK_ESCAPE.0 && step != 3 {
                        click(hwnd, H_CANCEL);
                        continue;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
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
