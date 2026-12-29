//! The page in the window is by far the heaviest part of the program, so it is
//! looked after: whatever nobody has seen for a minute rests or goes.

use std::fmt::Display;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::Once;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Grows whenever the window comes or goes, so that a minute that was interrupted
/// does not count.
static TURN: AtomicU32 = AtomicU32::new(0);
static RESTS: AtomicBool = AtomicBool::new(false);

/// Whoever puts a window away often wants it back at once.
fn patience() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("PAGE_PATIENCE").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(60)
}

/// Nobody can see the page any more. If it stays like that, `then` is done.
pub fn unseen(app: &AppHandle, then: fn(&AppHandle)) {
    let turn = TURN.fetch_add(1, SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(patience());
        if TURN.load(SeqCst) == turn {
            then(&app);
        }
    });
}

/// Somebody sees it again.
pub fn seen(app: &AppHandle) {
    TURN.fetch_add(1, SeqCst);
    if RESTS.swap(false, SeqCst) {
        draw(app, true);
    }
}

/// It goes on working, but is not drawn, and gives back the memory it can do without.
pub fn rest(app: &AppHandle) {
    if !RESTS.swap(true, SeqCst) {
        draw(app, false);
    }
}

/// Counts the pages, for whoever has to know whether it is still the same one.
#[allow(dead_code)]
static PAGES: AtomicU32 = AtomicU32::new(0);

/// A new page starts awake. Returns its number.
#[allow(dead_code)]
pub fn begin() -> u32 {
    RESTS.store(false, SeqCst);
    PAGES.fetch_add(1, SeqCst) + 1
}

#[allow(dead_code)]
pub fn is_still(number: u32) -> bool {
    PAGES.load(SeqCst) == number
}

#[cfg(windows)]
fn draw(app: &AppHandle, on: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    let Some(window) = app.get_webview_window("main") else { return };
    let looked_at = window.is_focused().unwrap_or(false);
    let _ = window.with_webview(move |page| unsafe {
        let controller = page.controller();
        // the way Microsoft advises for windows that are down on the taskbar
        let _ = controller.SetIsVisible(on);
        if let Ok(view) = controller.CoreWebView2().and_then(|view| view.cast::<ICoreWebView2_19>()) {
            let level = if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW };
            let _ = view.SetMemoryUsageTargetLevel(level);
        }
        // a page that is not drawn cannot take the keyboard, so it is offered once more
        if on && looked_at {
            let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    });
}

#[cfg(not(windows))]
fn draw(app: &AppHandle, on: bool) {
    let _ = (app.get_webview_window("main"), on);
    #[cfg(debug_assertions)]
    eprintln!("the page {}", if on { "is drawn again" } else { "rests" });
}

// -------------------------------------------------------------------- when it does not come

/// Makes the window. Behind the page there is a browser, and it leaves a moment later than the
/// program did. Whoever comes in while it is on its way out, right after an update for example, is
/// turned away; so the first window waits until it is gone, and what fails is tried a few times more.
pub fn insist<T>(app: &AppHandle, make: impl Fn() -> tauri::Result<T>) -> tauri::Result<T> {
    // the later ones have the same browser, and it lets them in even when it is leaving
    static FORMER: Once = Once::new();
    FORMER.call_once(|| let_the_former_go(app));
    for pause in [300, 700, 1500, 2500] {
        match make() {
            Err(_) => std::thread::sleep(Duration::from_millis(pause)),
            made => return made,
        }
    }
    make()
}

/// The browser holds this file for as long as it is there.
#[cfg(windows)]
fn let_the_former_go(app: &AppHandle) {
    let Ok(folder) = app.path().app_local_data_dir() else { return };
    let file = folder.join("EBWebView").join("lockfile");
    for _ in 0..50 {
        // "used by another process", and "being deleted"
        match std::fs::File::options().write(true).open(&file) {
            Err(e) if matches!(e.raw_os_error(), Some(32 | 5)) => std::thread::sleep(Duration::from_millis(100)),
            _ => return,
        }
    }
}
#[cfg(not(windows))]
fn let_the_former_go(_: &AppHandle) {}

/// Says why there is no window: without this a program would seem to do nothing at all.
#[cfg(windows)]
pub fn cannot(name: &str, text: &str, why: &dyn Display, mirrored: bool) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(owner: isize, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (text, name) = (wide(&format!("{text}\n\n{why}")), wide(name));
    // a warning in front of everything else; in Hebrew it begins on the right
    let kind = 0x30 | 0x1_0000 | if mirrored { 0x10_0000 | 0x8_0000 } else { 0 };
    unsafe { MessageBoxW(0, text.as_ptr(), name.as_ptr(), kind) };
}
#[cfg(not(windows))]
pub fn cannot(name: &str, text: &str, why: &dyn Display, _: bool) {
    eprintln!("{name}: {text}\n{why}");
}
