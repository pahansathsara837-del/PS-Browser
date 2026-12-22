//! Browser extensions through the WebView2 profile (unpacked Chromium extensions).
//!
//! Extensions live in the WebView2 user data folder, so they persist between runs.
//! They apply to normal tabs; private tabs use a separate profile and never load them.

use serde_json::json;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{BOOL, Interface};

use crate::app::{self, App};
use crate::log::log;
use crate::{dialog, ui, web};

fn profile(app: &App) -> Option<ICoreWebView2Profile7> {
    let view = app.ui.as_ref()?;
    let wv: ICoreWebView2_13 = view.wv.cast().ok()?;
    let p = unsafe { wv.Profile() }.ok()?;
    p.cast().ok()
}

fn describe(
    list: &ICoreWebView2BrowserExtensionList,
) -> Vec<(ICoreWebView2BrowserExtension, String, String, bool)> {
    let mut out = Vec::new();
    unsafe {
        let mut n = 0u32;
        let _ = list.Count(&mut n);
        for i in 0..n {
            if let Ok(e) = list.GetValueAtIndex(i) {
                let id = web::take(|p| e.Id(p));
                let name = web::take(|p| e.Name(p));
                let mut on = BOOL::default();
                let _ = e.IsEnabled(&mut on);
                out.push((e, id, name, on.as_bool()));
            }
        }
    }
    out
}

/// Sends the current extension list to the UI.
pub fn refresh(app: &App) {
    let Some(p) = profile(app) else {
        ui::post(
            app,
            &json!({"t": "extensions", "items": [], "unavailable": true}).to_string(),
        );
        return;
    };
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(|hr, list| {
        let items: Vec<_> = match (hr, list) {
            (Ok(()), Some(l)) => describe(&l)
                .into_iter()
                .map(|(_, id, name, on)| json!({"id": id, "name": name, "enabled": on}))
                .collect(),
            _ => Vec::new(),
        };
        app::run(move |app| ui::post(app, &json!({"t": "extensions", "items": items}).to_string()));
        Ok(())
    }));
    if let Err(e) = unsafe { p.GetBrowserExtensions(&handler) } {
        log!("list extensions failed: {e}");
    }
}

/// Asks for a folder that holds an unpacked extension and installs it.
pub fn add(app: &mut App) {
    let Some(dir) = dialog::pick_folder(app.hwnd, "Choose the folder of an unpacked extension")
    else {
        return;
    };
    if !dir.join("manifest.json").is_file() {
        ui::toast(
            app,
            "That folder has no manifest.json. Choose the folder that contains it.",
        );
        return;
    }
    let Some(p) = profile(app) else {
        ui::toast(app, "Extensions are not available right now");
        return;
    };
    let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(|hr, _ext| {
        app::run(move |app| {
            match hr {
                Ok(()) => ui::toast(app, "Extension added. Reload open tabs to use it."),
                Err(e) => {
                    log!("add extension failed: {e}");
                    ui::toast(
                        app,
                        "Could not add that extension. Only Manifest V3 and V2 Chromium extensions work.",
                    );
                }
            }
            refresh(app);
        });
        Ok(())
    }));
    let path = web::hs(&dir.to_string_lossy());
    if let Err(e) = unsafe { p.AddBrowserExtension(&path, &handler) } {
        log!("AddBrowserExtension failed: {e}");
        ui::toast(app, "Could not add that extension");
    }
}

#[derive(Clone, Copy)]
pub enum Op {
    Enable(bool),
    Remove,
}

/// Enables, disables or removes the extension with the given id.
pub fn apply(app: &App, id: String, op: Op) {
    let Some(p) = profile(app) else { return };
    let handler = ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |hr, list| {
        if let (Ok(()), Some(l)) = (hr, list) {
            for (ext, eid, _, _) in describe(&l) {
                if eid != id {
                    continue;
                }
                unsafe {
                    match op {
                        Op::Enable(on) => {
                            let h =
                                BrowserExtensionEnableCompletedHandler::create(Box::new(|_hr| {
                                    app::run(|app| refresh(app));
                                    Ok(())
                                }));
                            let _ = ext.Enable(on, &h);
                        }
                        Op::Remove => {
                            let h =
                                BrowserExtensionRemoveCompletedHandler::create(Box::new(|_hr| {
                                    app::run(refresh_after_remove);
                                    Ok(())
                                }));
                            let _ = ext.Remove(&h);
                        }
                    }
                }
                break;
            }
        }
        Ok(())
    }));
    let _ = unsafe { p.GetBrowserExtensions(&handler) };
}

fn refresh_after_remove(app: &mut App) {
    ui::toast(app, "Extension removed");
    refresh(app);
}
