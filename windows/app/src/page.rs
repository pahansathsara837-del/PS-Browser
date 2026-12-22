use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Memory::{
    CreateMemoryResourceNotification, LowMemoryResourceNotification,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    INFINITE, RegisterWaitForSingleObject, WT_EXECUTEONLYONCE,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SetTimer};
use windows::core::{BOOL, Interface, Result, w};

use psb_core::shield::{self, Level};
use psb_core::{address, domain};

use crate::app::{self, App, Download, PRIVACY, PermRequest};
use crate::log::log;
use crate::store::SavedTab;
use crate::{dialog, passwords, paths, scheme, ui, web, window};

pub const TIMER_REARM: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Life {
    Cold,
    Live,
    Suspended,
    Slept,
}

impl Life {
    pub fn id(self) -> &'static str {
        match self {
            Life::Cold => "cold",
            Life::Live => "live",
            Life::Suspended => "suspended",
            Life::Slept => "slept",
        }
    }
}

/// Per-tab state read by the request handler without the app borrow.
#[derive(Default)]
pub struct Net {
    pub top: String,
    pub blocked: u32,
    /// (https target, original http URL) while an HTTPS-first upgrade loads.
    pub upgraded: Option<(String, String)>,
}

pub struct Tab {
    pub id: u32,
    pub url: String,
    pub title: String,
    pub fav: Option<String>,
    pub pinned: bool,
    pub private: bool,
    pub workspace: String,
    pub zoom: f64,
    pub life: Life,
    pub last_active: Instant,
    pub ctl: Option<ICoreWebView2Controller>,
    pub wv: Option<ICoreWebView2>,
    pub creating: bool,
    pub loading: bool,
    pub progress: f32,
    pub audio: bool,
    pub muted: bool,
    pub can_back: bool,
    pub can_fwd: bool,
    pub scroll: f32,
    pub net: Rc<RefCell<Net>>,
    pub popup: Option<(
        ICoreWebView2NewWindowRequestedEventArgs,
        ICoreWebView2Deferral,
    )>,
}

impl Tab {
    pub fn new(id: u32, url: String, private: bool) -> Tab {
        Tab {
            id,
            url,
            title: String::new(),
            fav: None,
            pinned: false,
            private,
            workspace: "Personal".into(),
            zoom: 1.0,
            life: Life::Cold,
            last_active: Instant::now(),
            ctl: None,
            wv: None,
            creating: false,
            loading: false,
            progress: 0.0,
            audio: false,
            muted: false,
            can_back: false,
            can_fwd: false,
            scroll: 0.0,
            net: Rc::default(),
            popup: None,
        }
    }

    pub fn saved(&self) -> SavedTab {
        SavedTab {
            url: self.url.clone(),
            title: self.title.clone(),
            fav: self.fav.clone(),
            pinned: self.pinned,
            workspace: self.workspace.clone(),
        }
    }

    pub fn host(&self) -> String {
        url::Url::parse(&self.url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default()
    }
}

pub const PIP_EVAL: &str = r#"{"userGesture":true,"awaitPromise":true,"expression":"(async()=>{if(document.pictureInPictureElement){await document.exitPictureInPicture();return 'exit'}const v=[...document.querySelectorAll('video')].filter(v=>v.readyState>0).sort((a,b)=>b.clientWidth*b.clientHeight-a.clientWidth*a.clientHeight);const t=v.find(x=>!x.paused)||v[0];if(!t)return 'none';t.disablePictureInPicture=false;await t.requestPictureInPicture();return 'ok'})()"}"#;

fn page_script(gpc: bool) -> String {
    let gpc = if gpc {
        "try{Object.defineProperty(Navigator.prototype,'globalPrivacyControl',{get(){return true},configurable:true,enumerable:true})}catch(e){}"
    } else {
        ""
    };
    format!(
        "(()=>{{{gpc}if(window.top!==window||!window.chrome||!chrome.webview)return;let q=false,last=-1;const send=()=>{{q=false;const el=document.scrollingElement||document.documentElement;if(!el)return;const max=el.scrollHeight-innerHeight;const r=max>0?Math.min(1,Math.max(0,scrollY/max)):0;if(Math.abs(r-last)<0.002)return;last=r;chrome.webview.postMessage({{t:'scroll',r}})}};addEventListener('scroll',()=>{{if(!q){{q=true;requestAnimationFrame(send)}}}},{{passive:true}});addEventListener('load',send)}})()"
    )
}

fn shield_dom_script(cosmetic: bool, reject_cookies: bool) -> String {
    let css = if cosmetic {
        "if(!document.getElementById('__psb_cosmetic')){const s=document.createElement('style');s.id='__psb_cosmetic';s.textContent='ins.adsbygoogle,[id^=\"google_ads_\"],[id^=\"div-gpt-ad\"],[data-ad-slot],.adsbygoogle,.ad-banner,.ad-container,.sponsored-ad{display:none!important}';(document.head||document.documentElement).appendChild(s);}"
    } else {
        ""
    };
    let cookies = if reject_cookies {
        "if(!window.__psbCookieDone){const sels=['#onetrust-reject-all-handler','.fc-cta-do-not-consent','#CybotCookiebotDialogBodyButtonDecline','[data-testid=\"reject-all\"]','[data-cookiefirst-action=\"reject\"]','.cc-deny','.cky-btn-reject','button[id*=\"reject\" i]','button[class*=\"reject\" i]'];const rx=/^(reject all|reject cookies|decline all|decline|only necessary|necessary only|use necessary cookies only|refuse all|deny all)$/i;const tryReject=()=>{for(const sel of sels){const b=document.querySelector(sel);if(b&&b.offsetParent!==null){b.click();window.__psbCookieDone=true;return true}}for(const b of document.querySelectorAll('button,[role=button]')){if(b.offsetParent!==null&&rx.test((b.textContent||'').trim())){b.click();window.__psbCookieDone=true;return true}}return false};if(!tryReject()){const ob=new MutationObserver(()=>{if(tryReject())ob.disconnect()});ob.observe(document.documentElement,{childList:true,subtree:true});setTimeout(()=>ob.disconnect(),6000)}}"
    } else {
        ""
    };
    format!("(()=>{{{css}{cookies}}})()")
}

pub fn with_wv(app: &App, f: impl FnOnce(&ICoreWebView2) -> Result<()>) {
    if let Some(wv) = app.active_wv()
        && let Err(e) = f(&wv)
    {
        log!("page call failed: {e}");
    }
}

/// Makes sure the tab has a WebView2. Cold and slept tabs get one here.
pub fn wake(app: &mut App, id: u32) {
    let Some(env) = app.env.clone() else { return };
    let parent = app.pages;
    let Some(tab) = app.tab_mut(id) else { return };
    if tab.ctl.is_some() || tab.creating {
        return;
    }
    tab.creating = true;
    let private = tab.private;
    let r = web::create_controller(&env, parent, private, move |res| {
        app::run(move |app| attach(app, id, res));
    });
    if let Err(e) = r {
        log!("create controller failed: {e}");
        if let Some(tab) = app.tab_mut(id) {
            tab.creating = false;
        }
    }
}

fn attach(app: &mut App, id: u32, res: Result<ICoreWebView2Controller>) {
    let ctl = match res {
        Ok(c) => c,
        Err(e) => {
            log!("controller for tab {id} failed: {e}");
            if let Some(t) = app.tab_mut(id) {
                t.creating = false;
            }
            return;
        }
    };
    let Some(env) = app.env.clone() else { return };
    let Some(tab) = app.tab_mut(id) else {
        unsafe {
            let _ = ctl.Close();
        }
        return;
    };
    tab.creating = false;
    let wv = match unsafe { ctl.CoreWebView2() } {
        Ok(w) => w,
        Err(e) => {
            log!("CoreWebView2 failed: {e}");
            return;
        }
    };
    let net = tab.net.clone();
    if let Err(e) = configure(&env, &ctl, &wv, id, net) {
        log!("configure tab {id} failed: {e}");
    }
    let gpc = app.settings.gpc;
    web::add_script(&wv, &page_script(gpc));
    web::add_script(&wv, &app.pw.script());
    web::color_scheme(&wv, &app.settings.theme);

    let tab = app.tab_mut(id).expect("tab exists");
    tab.ctl = Some(ctl.clone());
    tab.wv = Some(wv.clone());
    tab.life = Life::Live;
    tab.last_active = Instant::now();

    if let Some((args, deferral)) = tab.popup.take() {
        unsafe {
            let _ = args.SetNewWindow(&wv);
            let _ = deferral.Complete();
        }
    } else if !tab.url.is_empty() {
        let url = tab.url.clone();
        unsafe {
            let _ = wv.Navigate(&web::hs(&url));
        }
    }

    if app.active == Some(id) {
        show(app, id);
    } else {
        unsafe {
            let _ = ctl.SetIsVisible(false);
        }
    }
    app.sync_pages_visible();
    app::touch();
}

/// Puts the tab's view in front, sized to the page host.
pub fn show(app: &mut App, id: u32) {
    let size = app.page_size();
    let focus = !app.frozen;
    let Some(tab) = app.tab_mut(id) else { return };
    let Some(ctl) = tab.ctl.clone() else { return };
    tab.life = Life::Live;
    unsafe {
        let _ = ctl.SetBounds(size);
        let _ = ctl.SetIsVisible(true);
        if focus {
            let _ = ctl.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    }
}

pub fn navigate(app: &mut App, id: u32, url: &str) {
    if app.internal(url) {
        return;
    }
    load(app, id, url);
    app.select(id);
}

/// Navigates without changing the selected tab, for rewrites of a
/// navigation that is already under way in a background tab.
fn load(app: &mut App, id: u32, url: &str) {
    let Some(tab) = app.tab_mut(id) else { return };
    tab.url = url.to_string();
    match tab.wv.clone() {
        Some(wv) => unsafe {
            let _ = wv.Navigate(&web::hs(url));
        },
        None => wake(app, id),
    }
    app::touch();
}

pub fn dispose(tab: Tab) {
    if let Some((_, deferral)) = tab.popup {
        unsafe {
            let _ = deferral.Complete();
        }
    }
    if let Some(ctl) = tab.ctl {
        unsafe {
            let _ = ctl.Close();
        }
    }
}

/// InPrivate data lives only as long as an InPrivate view exists, so once the
/// last private tab is gone there is nothing left to clear.
pub fn forget_private(_app: &mut App) {}

fn sleep(tab: &mut Tab) {
    if let Some(ctl) = tab.ctl.take() {
        unsafe {
            let _ = ctl.Close();
        }
    }
    tab.wv = None;
    tab.life = Life::Slept;
    tab.loading = false;
    tab.audio = false;
}

fn live_cap() -> usize {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let gb = unsafe { GlobalMemoryStatusEx(&mut m) }
        .map(|_| m.ullTotalPhys / (1 << 30))
        .unwrap_or(8);
    match gb {
        0..=8 => 6,
        9..=16 => 10,
        _ => 16,
    }
}

/// Live -> Suspended -> Slept for hidden tabs. Tabs playing audio or holding a
/// pending popup are left alone.
pub fn lifecycle(app: &mut App, pressure: bool) {
    let now = Instant::now();
    let suspend = Duration::from_secs(app.settings.suspend_minutes.max(1) * 60);
    let sleep_after = Duration::from_secs(app.settings.sleep_minutes.max(1) * 60);
    let active = app.active;
    let mut changed = false;
    for tab in app.tabs.iter_mut() {
        if Some(tab.id) == active || tab.ctl.is_none() || tab.audio || tab.popup.is_some() {
            continue;
        }
        let idle = now.duration_since(tab.last_active);
        if pressure || idle >= sleep_after {
            sleep(tab);
            changed = true;
        } else if idle >= suspend
            && tab.life == Life::Live
            && let Ok(w3) = tab
                .wv
                .as_ref()
                .map_or(Err(windows::core::Error::empty()), |w| {
                    w.cast::<ICoreWebView2_3>()
                })
        {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(())));
            unsafe {
                let _ = w3.TrySuspend(&handler);
            }
            tab.life = Life::Suspended;
            changed = true;
        }
    }
    let cap = live_cap();
    loop {
        let live: Vec<usize> = app
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.ctl.is_some() && Some(t.id) != active && !t.audio && t.popup.is_none()
            })
            .map(|(i, _)| i)
            .collect();
        if live.len() < cap {
            break;
        }
        let oldest = live
            .into_iter()
            .min_by_key(|&i| app.tabs[i].last_active)
            .expect("non-empty");
        sleep(&mut app.tabs[oldest]);
        changed = true;
    }
    if changed {
        log!("lifecycle pass (pressure: {pressure})");
        app::touch();
    }
}

unsafe extern "system" fn on_low_memory(ctx: *mut core::ffi::c_void, _timed_out: bool) {
    let hwnd = HWND(ctx);
    unsafe {
        let _ = PostMessageW(Some(hwnd), app::WM_PRESSURE, WPARAM(0), LPARAM(0));
    }
}

/// Event-driven: the OS signals low memory, we sleep hidden tabs. No polling.
pub fn watch_memory(hwnd: HWND) {
    thread_local! {
        static NOTE: std::cell::Cell<Option<HANDLE>> = const { std::cell::Cell::new(None) };
    }
    let handle = NOTE.with(|n| {
        if n.get().is_none() {
            n.set(unsafe { CreateMemoryResourceNotification(LowMemoryResourceNotification) }.ok());
        }
        n.get()
    });
    let Some(handle) = handle else { return };
    let mut wait = HANDLE::default();
    unsafe {
        let _ = RegisterWaitForSingleObject(
            &mut wait,
            handle,
            Some(on_low_memory),
            Some(hwnd.0),
            INFINITE,
            WT_EXECUTEONLYONCE,
        );
    }
}

pub fn on_pressure(app: &mut App) {
    lifecycle(app, true);
    unsafe {
        SetTimer(Some(app.hwnd), TIMER_REARM, 60_000, None);
    }
}

/// Errors that mean "no usable https here", as opposed to the site being down.
fn tls_failure(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> bool {
    [
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID,
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET,
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED,
        COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE,
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT,
    ]
    .contains(&status)
}

fn host_of(uri: &str) -> Option<String> {
    url::Url::parse(uri).ok()?.host_str().map(str::to_string)
}

fn configure(
    env: &ICoreWebView2Environment,
    ctl: &ICoreWebView2Controller,
    wv: &ICoreWebView2,
    id: u32,
    net: Rc<RefCell<Net>>,
) -> Result<()> {
    unsafe {
        let s = wv.Settings()?;
        s.SetAreDevToolsEnabled(true)?;
        s.SetIsStatusBarEnabled(true)?;
        s.SetIsZoomControlEnabled(true)?;
        let _ = s.SetIsBuiltInErrorPageEnabled(false);
        // Void keeps passwords itself; the engine's own store stays off.
        if let Ok(s4) = s.cast::<ICoreWebView2Settings4>() {
            s4.SetIsPasswordAutosaveEnabled(false)?;
            s4.SetIsGeneralAutofillEnabled(false)?;
        }

        let mut token = 0i64;

        ctl.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(|_, args| {
                let Some(args) = args else { return Ok(()) };
                on_accelerator(&args)
            })),
            &mut token,
        )?;

        let n = net.clone();
        wv.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = web::take(|p| args.Uri(p));
                if uri.starts_with("psb://") {
                    args.SetCancel(true)?;
                    app::run(move |app| {
                        app.internal(&uri);
                    });
                    return Ok(());
                }
                let mut back_forward = false;
                if let Ok(a3) = args.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
                    let mut kind = COREWEBVIEW2_NAVIGATION_KIND::default();
                    if a3.NavigationKind(&mut kind).is_ok() {
                        back_forward = kind != COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
                    }
                }
                let host = host_of(&uri).unwrap_or_default();
                let mut redirected = BOOL::default();
                let _ = args.IsRedirected(&mut redirected);
                // The upgraded https page sent us back to http on the same
                // host: the site will not serve https, so stop upgrading it
                // or the two redirects would loop forever.
                let downgraded = redirected.as_bool()
                    && uri.starts_with("http://")
                    && n.borrow().upgraded.as_ref().is_some_and(|(_, http)| {
                        host_of(http).is_some_and(|h| h.eq_ignore_ascii_case(&host))
                    });
                let (cleaned, upgrade, gpc) = PRIVACY.with(|p| {
                    let mut p = p.borrow_mut();
                    if downgraded {
                        log!("https redirected back to http, loading over http");
                        p.http_ok.insert(host.clone());
                    }
                    let cleaned = (p.clean && !back_forward)
                        .then(|| p.cleaner.clean(&uri))
                        .flatten();
                    let upgrade = (p.https_first && !back_forward && !p.http_ok.contains(&host))
                        .then(|| address::https_upgrade(&uri))
                        .flatten();
                    (cleaned, upgrade, p.gpc)
                });
                if let Some(clean) = cleaned {
                    log!("cleaned tracking parameters");
                    args.SetCancel(true)?;
                    app::run(move |app| {
                        app.settings.total_cleaned = app.settings.total_cleaned.saturating_add(1);
                        load(app, id, &clean);
                        if app.active == Some(id) {
                            ui::toast(app, "Removed tracking parameters");
                        }
                    });
                    return Ok(());
                }
                if let Some(https) = upgrade {
                    args.SetCancel(true)?;
                    n.borrow_mut().upgraded = Some((https.clone(), uri));
                    app::run(move |app| {
                        app.settings.total_https = app.settings.total_https.saturating_add(1);
                        load(app, id, &https);
                    });
                    return Ok(());
                }
                {
                    let mut n = n.borrow_mut();
                    if n.upgraded.as_ref().is_some_and(|(https, _)| *https != uri) {
                        n.upgraded = None;
                    }
                    n.top = host;
                    n.blocked = 0;
                }
                if gpc && let Ok(h) = args.RequestHeaders() {
                    let _ = h.SetHeader(w!("Sec-GPC"), w!("1"));
                }
                app::run(move |app| {
                    if let Some(t) = app.tab_mut(id) {
                        t.loading = true;
                        t.progress = 0.3;
                        t.scroll = 0.0;
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_ContentLoading(
            &ContentLoadingEventHandler::create(Box::new(move |_, _| {
                app::run(move |app| {
                    if let Some(t) = app.tab_mut(id) {
                        t.progress = t.progress.max(0.6);
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        let n_dom = net.clone();
        wv.cast::<ICoreWebView2_2>()?.add_DOMContentLoaded(
            &DOMContentLoadedEventHandler::create(Box::new(move |wv, _| {
                let top = n_dom.borrow().top.clone();
                let script = PRIVACY.with(|p| {
                    let p = p.borrow();
                    let active = p.level == Level::Lite && !shield::paused(&top, &p.paused);
                    if active && (p.cosmetic || p.reject_cookies) {
                        Some(shield_dom_script(p.cosmetic, p.reject_cookies))
                    } else {
                        None
                    }
                });
                if let (Some(wv), Some(js)) = (wv, script) {
                    let h = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
                    let _ = wv.ExecuteScript(&web::hs(&js), &h);
                }
                app::run(move |app| {
                    if let Some(t) = app.tab_mut(id) {
                        t.progress = t.progress.max(0.85);
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        let n = net.clone();
        wv.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |wv, args| {
                let (mut ok, mut status) =
                    (BOOL::default(), COREWEBVIEW2_WEB_ERROR_STATUS::default());
                if let Some(a) = &args {
                    let _ = a.IsSuccess(&mut ok);
                    let _ = a.WebErrorStatus(&mut status);
                }
                let ok = ok.as_bool();
                let upgraded = n.borrow_mut().upgraded.take();
                if let Some((_, http)) = upgraded.filter(|_| !ok && tls_failure(status)) {
                    log!("https failed with {}, falling back to http", status.0);
                    if let Some(host) = host_of(&http) {
                        PRIVACY.with(|p| p.borrow_mut().http_ok.insert(host));
                    }
                    app::run(move |app| {
                        load(app, id, &http);
                        if app.active == Some(id) {
                            ui::toast(app, "This site does not offer HTTPS");
                        }
                    });
                    return Ok(());
                }
                let url = wv.as_ref().map(web::source).unwrap_or_default();
                let title = wv
                    .as_ref()
                    .map(|w| web::take(|p| w.DocumentTitle(p)))
                    .unwrap_or_default();
                if !ok
                    && status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
                    && !url.is_empty()
                    && !url.starts_with("about:")
                    && !url.starts_with("data:")
                    && let Some(w) = &wv
                {
                    let err_html = psb_error_page(&url, status.0);
                    let h = windows::core::HSTRING::from(err_html);
                    unsafe {
                        let _ = w.NavigateToString(&h);
                    }
                }
                app::run(move |app| {
                    let private = match app.tab_mut(id) {
                        Some(t) => {
                            t.loading = false;
                            t.progress = 1.0;
                            t.private
                        }
                        None => return,
                    };
                    if ok && !private {
                        app.history().visit(&url, &title, app::now());
                        app.history_dirty = true;
                    }
                    if ok {
                        passwords::navigated(app, id);
                        if let Some(host) = host_of(&url) {
                            let target_zoom = app.settings.zoom.get(&host).copied().unwrap_or(1.0);
                            if let Some(t) = app.tab_mut(id)
                                && (t.zoom - target_zoom).abs() > 0.001
                            {
                                t.zoom = target_zoom;
                                if let Some(ctl) = &t.ctl {
                                    let _ = ctl.SetZoomFactor(target_zoom);
                                }
                            }
                        }
                    }
                    if app.smoke.is_some() && app.active == Some(id) {
                        ui::smoke_loaded(app);
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_SourceChanged(
            &SourceChangedEventHandler::create(Box::new(move |wv, _| {
                let url = wv.as_ref().map(web::source).unwrap_or_default();
                app::run(move |app| {
                    if let Some(t) = app.tab_mut(id) {
                        t.url = url;
                    }
                    app.session_changed();
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_HistoryChanged(
            &HistoryChangedEventHandler::create(Box::new(move |wv, _| {
                let Some(wv) = wv else { return Ok(()) };
                let (mut back, mut fwd) = (BOOL::default(), BOOL::default());
                let _ = wv.CanGoBack(&mut back);
                let _ = wv.CanGoForward(&mut fwd);
                app::run(move |app| {
                    if let Some(t) = app.tab_mut(id) {
                        t.can_back = back.as_bool();
                        t.can_fwd = fwd.as_bool();
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_DocumentTitleChanged(
            &DocumentTitleChangedEventHandler::create(Box::new(move |wv, _| {
                let Some(wv) = wv else { return Ok(()) };
                let title = web::take(|p| wv.DocumentTitle(p));
                app::run(move |app| {
                    let Some(t) = app.tab_mut(id) else { return };
                    t.title = title.clone();
                    let (url, private) = (t.url.clone(), t.private);
                    if !private && !title.is_empty() {
                        app.history().set_title(&url, &title);
                        app.history_dirty = true;
                    }
                    app.session_changed();
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = web::take(|p| args.Uri(p));
                let mut user = BOOL::default();
                let _ = args.IsUserInitiated(&mut user);
                let deferral = args.GetDeferral()?;
                app::run(move |app| {
                    let (private, workspace) = app
                        .tab(id)
                        .map(|t| (t.private, t.workspace.clone()))
                        .unwrap_or_else(|| (false, app.settings.active_workspace.clone()));
                    let new_id = app.next_id;
                    app.next_id += 1;
                    let mut tab = Tab::new(new_id, uri.clone(), private);
                    tab.title = uri;
                    tab.workspace = workspace;
                    tab.popup = Some((args, deferral));
                    let at = app
                        .tabs
                        .iter()
                        .position(|t| t.id == id)
                        .map_or(app.tabs.len(), |i| i + 1);
                    app.tabs.insert(at, tab);
                    if user.as_bool() {
                        app.select(new_id);
                    } else {
                        wake(app, new_id);
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_WindowCloseRequested(
            &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                app::run(move |app| app.close(id));
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_ContainsFullScreenElementChanged(
            &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |wv, _| {
                let Some(wv) = wv else { return Ok(()) };
                let mut full = BOOL::default();
                let _ = wv.ContainsFullScreenElement(&mut full);
                app::run(move |app| window::fullscreen(app, full.as_bool()));
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |wv, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                log!("tab {id} process failed: {}", kind.0);
                if (kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE)
                    && let Some(wv) = wv
                {
                    let _ = wv.Reload();
                }
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_WebMessageReceived(
            &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let json = web::take(|p| args.WebMessageAsJson(p));
                let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else {
                    return Ok(());
                };
                if v["t"] == "vault" {
                    let source = web::take(|p| args.Source(p));
                    app::run(move |app| passwords::on_page(app, id, &source, v));
                    return Ok(());
                }
                if v["t"] == "scroll" {
                    let r = v["r"]
                        .as_f64()
                        .filter(|x| x.is_finite())
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0) as f32;
                    app::run(move |app| {
                        if let Some(t) = app.tab_mut(id) {
                            t.scroll = r;
                        }
                        if app.settings.progress_fill {
                            ui::post(app, &format!(r#"{{"t":"scroll","id":{id},"r":{r}}}"#));
                        }
                    });
                }
                Ok(())
            })),
            &mut token,
        )?;

        if let Ok(w8) = wv.cast::<ICoreWebView2_8>() {
            w8.add_IsDocumentPlayingAudioChanged(
                &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |wv, _| {
                    let Some(w8) = wv.and_then(|w| w.cast::<ICoreWebView2_8>().ok()) else {
                        return Ok(());
                    };
                    let mut playing = BOOL::default();
                    let _ = w8.IsDocumentPlayingAudio(&mut playing);
                    app::run(move |app| {
                        if let Some(t) = app.tab_mut(id) {
                            t.audio = playing.as_bool();
                        }
                        app::touch();
                    });
                    Ok(())
                })),
                &mut token,
            )?;
        }

        if let Ok(w15) = wv.cast::<ICoreWebView2_15>() {
            w15.add_FaviconChanged(
                &FaviconChangedEventHandler::create(Box::new(move |wv, _| {
                    let Some(w15) = wv.and_then(|w| w.cast::<ICoreWebView2_15>().ok()) else {
                        return Ok(());
                    };
                    let handler =
                        GetFaviconCompletedHandler::create(Box::new(move |hr, stream| {
                            let Some(stream) = stream.filter(|_| hr.is_ok()) else {
                                return Ok(());
                            };
                            let bytes = web::read_stream(&stream)?;
                            if bytes.is_empty() {
                                return Ok(());
                            }
                            let hash = favicon_store(bytes);
                            app::run(move |app| {
                                if let Some(t) = app.tab_mut(id) {
                                    t.fav = Some(hash);
                                }
                                app.session_changed();
                                app::touch();
                            });
                            Ok(())
                        }));
                    let _ = w15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler);
                    Ok(())
                })),
                &mut token,
            )?;
        }

        let env = env.clone();
        wv.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                filter(&env, &args, &net)
            })),
            &mut token,
        )?;
        match wv.cast::<ICoreWebView2_22>() {
            Ok(w22) => w22.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?,
            Err(_) => {
                wv.AddWebResourceRequestedFilter(w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?
            }
        }

        ctl.add_ZoomFactorChanged(
            &ZoomFactorChangedEventHandler::create(Box::new(move |ctl, _| {
                let Some(ctl) = ctl else { return Ok(()) };
                let mut z = 1.0f64;
                let _ = ctl.ZoomFactor(&mut z);
                app::run(move |app| {
                    let Some(t) = app.tab_mut(id) else { return };
                    if (t.zoom - z).abs() < 0.001 {
                        return;
                    }
                    t.zoom = z;
                    let host = t.host();
                    if !host.is_empty() {
                        if (z - 1.0).abs() < 0.001 {
                            app.settings.zoom.remove(&host);
                        } else {
                            app.settings.zoom.insert(host, z);
                        }
                        app.save_settings();
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        )?;

        wv.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let uri = web::take(|p| args.Uri(p));
                let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                let _ = args.PermissionKind(&mut kind);
                let (k_id, k_label) = permission_meta(kind);
                let origin = host_of(&uri).unwrap_or_else(|| uri.clone());
                let deferral = args.GetDeferral()?;
                app::run(move |app| {
                    let saved = app
                        .settings
                        .permissions
                        .get(&origin)
                        .and_then(|m| m.get(k_id))
                        .map(String::as_str);
                    match saved {
                        Some("allow") => {
                            let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                            let _ = deferral.Complete();
                        }
                        Some("deny") => {
                            let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                            let _ = deferral.Complete();
                        }
                        _ => {
                            if let Some(prev) = app.perm_request.take() {
                                let _ = prev.args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                                let _ = prev.deferral.Complete();
                            }
                            app.perm_request = Some(PermRequest {
                                origin,
                                kind: k_id.into(),
                                label: k_label.into(),
                                args,
                                deferral,
                            });
                            app::touch();
                        }
                    }
                });
                Ok(())
            })),
            &mut token,
        )?;

        if let Ok(w4) = wv.cast::<ICoreWebView2_4>() {
            w4.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let op = args.DownloadOperation()?;
                    args.SetHandled(true)?;
                    let url = web::take(|p| op.Uri(p));
                    let path = web::take(|p| args.ResultFilePath(p));
                    let filename = std::path::Path::new(&path)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("download")
                        .to_string();
                    let mut total = 0i64;
                    let _ = op.TotalBytesToReceive(&mut total);
                    let total = total.max(0) as u64;
                    app::run(move |app| {
                        let dl_id = app.next_dl_id;
                        app.next_dl_id += 1;
                        app.downloads.insert(
                            0,
                            Download {
                                id: dl_id,
                                url,
                                filename: filename.clone(),
                                path,
                                total,
                                received: 0,
                                state: "in_progress".into(),
                            },
                        );
                        app.download_ops.insert(dl_id, op.clone());
                        hook_download(dl_id, &op);
                        ui::toast(app, &format!("Downloading {filename}"));
                        app::touch();
                    });
                    Ok(())
                })),
                &mut token,
            )?;
        }
    }
    Ok(())
}

/// Shield and GPC for every subresource. Must answer synchronously.
fn filter(
    env: &ICoreWebView2Environment,
    args: &ICoreWebView2WebResourceRequestedEventArgs,
    net: &Rc<RefCell<Net>>,
) -> Result<()> {
    let req = unsafe { args.Request()? };
    let uri = web::take(|p| unsafe { req.Uri(p) });
    if !(uri.starts_with("http://") || uri.starts_with("https://")) {
        return Ok(());
    }
    let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT::default();
    unsafe {
        let _ = args.ResourceContext(&mut ctx);
    }
    let host = host_of(&uri).unwrap_or_default();
    let top = net.borrow().top.clone();
    let (block, gpc) = PRIVACY.with(|p| {
        let p = p.borrow();
        let on = p.level == Level::Lite && !shield::paused(&top, &p.paused);
        // The top-level document is never blocked; its host is `top` already.
        let main_doc =
            ctx == COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT && domain::same_site(&host, &top);
        (on && !main_doc && p.lite.blocks(&host, &top), p.gpc)
    });
    if block {
        web::block(env, args);
        net.borrow_mut().blocked += 1;
        app::run(|app| {
            app.settings.total_blocked = app.settings.total_blocked.saturating_add(1);
        });
        app::touch();
        return Ok(());
    }
    if gpc {
        unsafe {
            if let Ok(h) = req.Headers() {
                let _ = h.SetHeader(w!("Sec-GPC"), w!("1"));
            }
        }
    }
    Ok(())
}

/// Favicons are stored once per content hash and served to the UI as
/// `void://ui/fav/<hash>`.
fn favicon_store(bytes: Vec<u8>) -> String {
    let digest = Sha256::digest(&bytes);
    let hash: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    let dir = paths::favicons();
    let file = dir.join(format!("{hash}.png"));
    if !file.exists() {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&file, &bytes);
    }
    scheme::ASSETS.with(|a| a.borrow_mut().favs.insert(hash.clone(), bytes));
    hash
}

pub fn on_accelerator(args: &ICoreWebView2AcceleratorKeyPressedEventArgs) -> Result<()> {
    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
    let mut vk = 0u32;
    unsafe {
        args.KeyEventKind(&mut kind)?;
        args.VirtualKey(&mut vk)?;
    }
    let down = kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
        || kind == COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN;
    if let Some(cmd) = app::keymap(vk, down) {
        unsafe {
            args.SetHandled(true)?;
        }
        app::run(move |app| app.command(cmd));
    }
    Ok(())
}

fn permission_meta(kind: COREWEBVIEW2_PERMISSION_KIND) -> (&'static str, &'static str) {
    match kind {
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => ("microphone", "microphone"),
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => ("camera", "camera"),
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => ("geolocation", "location"),
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => ("notifications", "notifications"),
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => ("clipboard", "clipboard"),
        _ => ("other", "site permission"),
    }
}

pub fn answer_permission(app: &mut App, decision: &str) {
    let Some(req) = app.perm_request.take() else {
        return;
    };
    let allow = matches!(decision, "allow" | "always");
    let remember = matches!(decision, "always" | "never");
    if remember && !req.origin.is_empty() {
        app.settings
            .permissions
            .entry(req.origin)
            .or_default()
            .insert(req.kind, if allow { "allow" } else { "deny" }.into());
        app.save_settings();
    }
    unsafe {
        let state = if allow {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        } else {
            COREWEBVIEW2_PERMISSION_STATE_DENY
        };
        let _ = req.args.SetState(state);
        let _ = req.deferral.Complete();
    }
    app::touch();
}

fn hook_download(dl_id: u32, op: &ICoreWebView2DownloadOperation) {
    unsafe {
        let mut token = 0i64;
        let _ = op.add_BytesReceivedChanged(
            &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                let Some(op) = op else { return Ok(()) };
                let mut recv = 0i64;
                let mut total = 0i64;
                let _ = op.BytesReceived(&mut recv);
                let _ = op.TotalBytesToReceive(&mut total);
                app::run(move |app| {
                    if let Some(d) = app.downloads.iter_mut().find(|d| d.id == dl_id) {
                        d.received = recv.max(0) as u64;
                        if total > 0 {
                            d.total = total as u64;
                        }
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        );
        let _ = op.add_StateChanged(
            &StateChangedEventHandler::create(Box::new(move |op, _| {
                let Some(op) = op else { return Ok(()) };
                let mut st = COREWEBVIEW2_DOWNLOAD_STATE::default();
                let _ = op.State(&mut st);
                let state_str = match st {
                    COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => "completed",
                    COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => "interrupted",
                    _ => "in_progress",
                };
                let mut recv = 0i64;
                let _ = op.BytesReceived(&mut recv);
                app::run(move |app| {
                    let mut done_name = None;
                    if let Some(d) = app.downloads.iter_mut().find(|d| d.id == dl_id) {
                        d.received = recv.max(0) as u64;
                        d.state = state_str.into();
                        if state_str == "completed" {
                            done_name = Some(d.filename.clone());
                        }
                    }
                    if state_str != "in_progress" {
                        app.download_ops.remove(&dl_id);
                    }
                    if let Some(name) = done_name {
                        ui::toast(app, &format!("Downloaded {name}"));
                    }
                    app::touch();
                });
                Ok(())
            })),
            &mut token,
        );
    }
}

pub fn download_action(app: &mut App, id: u32, op_name: &str) {
    match op_name {
        "clear" => {
            app.downloads.retain(|d| d.state == "in_progress");
            app::touch();
            return;
        }
        "cancel" => {
            if let Some(op) = app.download_ops.remove(&id) {
                unsafe {
                    let _ = op.Cancel();
                }
            }
            if let Some(d) = app.downloads.iter_mut().find(|d| d.id == id) {
                d.state = "canceled".into();
            }
            app::touch();
            return;
        }
        "pause" => {
            if let Some(op) = app.download_ops.get(&id) {
                unsafe {
                    let _ = op.Pause();
                }
                if let Some(d) = app.downloads.iter_mut().find(|d| d.id == id) {
                    d.state = "paused".into();
                }
                app::touch();
            }
            return;
        }
        "resume" => {
            if let Some(op) = app.download_ops.get(&id) {
                unsafe {
                    let _ = op.Resume();
                }
                if let Some(d) = app.downloads.iter_mut().find(|d| d.id == id) {
                    d.state = "in_progress".into();
                }
                app::touch();
            }
            return;
        }
        _ => {}
    }
    let Some(d) = app.downloads.iter().find(|d| d.id == id) else {
        return;
    };
    let path = d.path.clone();
    if op_name == "open" {
        window::open_external(&path);
    } else if op_name == "folder" {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{path}"))
            .spawn();
    }
}

pub fn zoom_step(app: &mut App, delta: f64) {
    let Some(id) = app.active else { return };
    let Some(t) = app.tab_mut(id) else { return };
    let next = (t.zoom + delta).clamp(0.5, 3.0);
    let next = (next * 100.0).round() / 100.0;
    t.zoom = next;
    let host = t.host();
    if let Some(ctl) = t.ctl.clone() {
        unsafe {
            let _ = ctl.SetZoomFactor(next);
        }
    }
    if !host.is_empty() {
        if (next - 1.0).abs() < 0.001 {
            app.settings.zoom.remove(&host);
        } else {
            app.settings.zoom.insert(host, next);
        }
        app.save_settings();
    }
    ui::toast(app, &format!("Zoom {}%", (next * 100.0).round() as i32));
}

pub fn zoom_reset(app: &mut App) {
    let Some(id) = app.active else { return };
    let Some(t) = app.tab_mut(id) else { return };
    t.zoom = 1.0;
    let host = t.host();
    if let Some(ctl) = t.ctl.clone() {
        unsafe {
            let _ = ctl.SetZoomFactor(1.0);
        }
    }
    if !host.is_empty() {
        app.settings.zoom.remove(&host);
        app.save_settings();
    }
    ui::toast(app, "Zoom 100%");
}

pub fn screenshot_active(app: &mut App) {
    let Some(tab) = app.active_tab() else { return };
    let Some(wv) = tab.wv.clone() else { return };
    let host = tab.host();
    let name = if host.is_empty() {
        "psb-screenshot.png".to_string()
    } else {
        format!("psb-{host}.png")
    };
    let Ok(stream) = (unsafe { CreateStreamOnHGlobal(Default::default(), true) }) else {
        return;
    };
    let s2 = stream.clone();
    let hwnd = app.hwnd;
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        if hr.is_err() {
            return Ok(());
        }
        let Ok(bytes) = web::read_stream(&s2) else {
            return Ok(());
        };
        if bytes.is_empty() {
            return Ok(());
        }
        app::later(move || {
            let filters = [("PNG image", "*.png")];
            if let Some(path) = dialog::save(hwnd, "Save screenshot", &name, "png", &filters) {
                let ok = std::fs::write(&path, &bytes).is_ok();
                app::run(move |app| {
                    ui::toast(
                        app,
                        if ok {
                            "Screenshot saved"
                        } else {
                            "Could not save screenshot"
                        },
                    );
                });
            }
        });
        Ok(())
    }));
    unsafe {
        let _ = wv.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        );
    }
}

pub fn toggle_reader(app: &mut App) {
    let Some(wv) = app.active_wv() else { return };
    let script = r#"(()=>{
      const id='__psb_reader';
      const old=document.getElementById(id);
      if(old){old.remove();document.body.style.overflow='';return;}
      const src=document.querySelector('article,main,[role=main]')||document.body;
      const title=document.title||'Reader';
      const paras=[...src.querySelectorAll('h1,h2,h3,p,blockquote,pre,li')].filter(el=>el.innerText.trim().length>20).map(el=>{const tag=el.tagName.toLowerCase();return `<${tag}>${el.innerText.replace(/</g,'&lt;')}</${tag}>`}).join('');
      if(!paras){return;}
      const d=document.createElement('div');
      d.id=id;
      d.style.cssText='position:fixed;inset:0;z-index:2147483646;overflow:auto;background:#0b0a10;color:#f0edf7;padding:48px 24px;font:18px/1.75 "Segoe UI",system-ui,sans-serif';
      d.innerHTML=`<div style="max-width:680px;margin:0 auto"><div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:24px;padding-bottom:14px;border-bottom:1px solid #2a253d"><span style="font:600 12px monospace;letter-spacing:1.5px;color:#fa1e4e">PS BROWSER READER</span><button onclick="document.getElementById('${id}').remove();document.body.style.overflow=''" style="background:#1b1828;color:#f0edf7;border:1px solid #2a253d;border-radius:8px;padding:6px 14px;cursor:pointer">Exit (F9)</button></div><h1 style="font-size:30px;line-height:1.25;margin:0 0 20px">${title.replace(/</g,'&lt;')}</h1>${paras}</div>`;
      document.body.style.overflow='hidden';
      document.body.appendChild(d);
    })()"#;
    let h = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
    unsafe {
        let _ = wv.ExecuteScript(&web::hs(script), &h);
    }
}

fn psb_error_page(url: &str, code: i32) -> String {
    let esc_url = url
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Can't reach page - PS Browser</title>
<style>
  :root {{ --bg:#09090f; --panel:rgba(23,23,34,.85); --border:rgba(255,255,255,.1); --text:#f6f5fa; --muted:#a5a3b2; --accent:#f52d63; --accent2:#9556ff; }}
  * {{ box-sizing:border-box; margin:0; padding:0; }}
  body {{ min-height:100vh; display:grid; place-items:center; background:radial-gradient(circle at 25% 30%, rgba(245,45,99,.22), transparent 50%), radial-gradient(circle at 78% 70%, rgba(149,86,255,.22), transparent 50%), var(--bg); color:var(--text); font-family:"Segoe UI",system-ui,sans-serif; padding:24px; }}
  .card {{ max-width:480px; width:100%; background:var(--panel); border:1px solid var(--border); border-radius:20px; padding:32px; backdrop-filter:blur(20px); box-shadow:0 24px 64px rgba(0,0,0,.55); }}
  .logo {{ display:inline-flex; align-items:center; gap:10px; font-weight:800; font-size:15px; margin-bottom:20px; }}
  .mark {{ width:32px; height:32px; border-radius:10px; display:grid; place-items:center; background:linear-gradient(135deg,var(--accent),var(--accent2)); color:#fff; }}
  h1 {{ font-size:22px; font-weight:700; margin-bottom:10px; }}
  p {{ color:var(--muted); font-size:14px; line-height:1.55; margin-bottom:18px; word-break:break-word; }}
  .code {{ font:12px Consolas,monospace; color:#c4b5fd; background:rgba(149,86,255,.15); padding:4px 10px; border-radius:999px; display:inline-block; margin-bottom:22px; }}
  .acts {{ display:flex; gap:10px; }}
  button {{ border:0; border-radius:11px; padding:10px 18px; font:600 13.5px "Segoe UI",sans-serif; cursor:pointer; }}
  .retry {{ background:linear-gradient(90deg,var(--accent),var(--accent2)); color:#fff; }}
  .back {{ background:rgba(255,255,255,.08); color:var(--text); border:1px solid var(--border); }}
</style>
</head>
<body>
  <div class="card">
    <div class="logo"><span class="mark">PS</span><span>PS Browser</span></div>
    <h1>This site can't be reached</h1>
    <p>PS Browser couldn't connect to <strong>{esc_url}</strong>. Check your internet connection, DNS, or firewall settings and try again.</p>
    <div class="code">PSB_NET_ERROR ({code})</div>
    <div class="acts">
      <button class="retry" onclick="location.replace('{esc_url}')">Try again</button>
      <button class="back" onclick="history.back()">Go back</button>
    </div>
  </div>
</body>
</html>"#
    )
}
