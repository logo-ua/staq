//! What the page can ask for.

use crate::family;
use crate::jobs::{self, Window};
use crate::look::{self, Text};
use crate::settings::Settings;
use crate::{Core, Opened, Order};
use havan_core::archive::{Access, Found};
use havan_core::list::{self, Item, Listing, Query};
use havan_core::names;
use havan_core::pack::Options;
use havan_core::seven::{library, Cancel, Error};
use havan_core::work::{Host, Undo, Why};
use havan_shell as shell;
use serde::Serialize;
use serde_json::{json, Value};
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

type Reply<T = ()> = Result<T, Why>;

fn why(e: io::Error) -> Why {
    (&e).into()
}

/// Work that may wait for a disk, away from everything that must not.
pub async fn away<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tauri::async_runtime::spawn_blocking(work).await.expect("the work did not fall over")
}

fn handle(window: &WebviewWindow) -> isize {
    #[cfg(windows)]
    return window.hwnd().map_or(0, |h| h.0 as isize);
    #[cfg(not(windows))]
    {
        let _ = window;
        0
    }
}

/// Access for something the window waits for; it can be stopped by its number.
struct Wait<'a> {
    core: &'a Core,
    id: u32,
    access: Access,
}

impl<'a> Wait<'a> {
    fn new(app: &AppHandle, core: &'a Core, id: u32, name: &str) -> Self {
        let cancel = Cancel::default();
        core.waits.lock().unwrap().insert(id, cancel.clone());
        let window = Window { app: app.clone(), job: 0, cancel: cancel.clone() };
        let (name, stop, app) = (name.to_string(), cancel.clone(), app.clone());
        let last = Mutex::new(Instant::now());
        let access = Access {
            ask: Arc::new(move |wrong| window.password(&name, wrong)),
            tick: Arc::new(move |done, total| {
                let mut last = last.lock().unwrap();
                if last.elapsed() > Duration::from_millis(120) {
                    *last = Instant::now();
                    let _ = app.emit("opening", json!({ "id": id, "done": done, "total": total }));
                }
                !stop.is()
            }),
            cancel,
        };
        Self { core, id, access }
    }
}

impl Drop for Wait<'_> {
    fn drop(&mut self) {
        self.core.waits.lock().unwrap().remove(&self.id);
    }
}

fn name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

// -------------------------------------------------------------------- the beginning

#[derive(Serialize)]
pub struct Boot {
    version: String,
    settings: Settings,
    known: Vec<shell::Known>,
    drives: Vec<shell::Drive>,
    /// What the program was started with.
    orders: Vec<Order>,
    /// Endings of everything that opens as an archive.
    archives: Vec<String>,
    engine: bool,
}

#[tauri::command]
pub async fn boot(app: AppHandle) -> Boot {
    away(move || {
        let core = app.state::<Core>();
        let engine = library();
        let mut archives: Vec<String> = engine.iter().flat_map(|l| &l.formats).flat_map(|f| f.extensions.clone()).collect();
        archives.extend(havan_core::retro::EXTENSIONS.map(Into::into));
        archives.extend(["lz4", "br", "lz", "tlz", "tbr", "bin", "mdf"].map(Into::into));
        archives.sort();
        archives.dedup();
        let orders = core.orders.lock().unwrap().take().unwrap_or_default();
        // a disk that sleeps needs seconds to wake up; the window comes without it, and `keep_watch` tells about it
        let (to, from) = std::sync::mpsc::channel();
        std::thread::spawn(move || to.send(shell::drives()));
        Boot {
            version: app.package_info().version.to_string(),
            settings: core.settings(),
            known: shell::known(),
            drives: from.recv_timeout(Duration::from_millis(1200)).unwrap_or_default(),
            orders,
            archives,
            engine: engine.is_ok(),
        }
    })
    .await
}

/// The first picture is ready, the window may appear.
#[tauri::command]
pub fn painted(app: AppHandle) {
    crate::show(&app);
    // a full bin takes a while to count, and nobody waits for that
    std::thread::spawn(move || crate::refresh_bin(&app));
}

#[tauri::command]
pub async fn save_settings(app: AppHandle, settings: Settings) -> Reply {
    away(move || crate::apply(&app, settings)).await.map_err(why)
}

// -------------------------------------------------------------------- looking around

/// `%appdata%\x`, as some people write.
fn expand(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix('%').and_then(|t| t.split_once('%')) {
        Some((name, rest)) => std::env::var(name).map_or(path.clone(), |value| (value + rest).into()),
        None => path,
    }
}

#[tauri::command]
pub async fn list(app: AppHandle, path: PathBuf, id: u32) -> Reply<Listing> {
    away(move || {
        let core = app.state::<Core>();
        let path = expand(path);
        let wait = Wait::new(&app, &core, id, &name(&path));
        list::list(&core.archives, &path, &wait.access).map_err(|e| Why::from(&e))
    })
    .await
}

#[tauri::command]
pub async fn item(app: AppHandle, path: PathBuf) -> Reply<Item> {
    away(move || list::item(&app.state::<Core>().archives, &path, &Access::default()).map_err(|e| Why::from(&e))).await
}

/// Bytes and files in several places together.
#[tauri::command]
pub async fn measure(app: AppHandle, paths: Vec<PathBuf>, id: u32) -> Option<(u64, u64)> {
    away(move || {
        let core = app.state::<Core>();
        let wait = Wait::new(&app, &core, id, "");
        paths.iter().try_fold((0, 0), |(bytes, files), p| {
            let (b, f) = list::measure(&core.archives, p, &wait.access.cancel)?;
            Some((bytes + b, files + f))
        })
    })
    .await
}

#[tauri::command]
pub async fn search(app: AppHandle, root: PathBuf, text: String, hidden: bool, id: u32) -> Reply {
    away(move || {
        let core = app.state::<Core>();
        let Some(query) = Query::new(&text) else { return Ok(()) };
        let wait = Wait::new(&app, &core, id, &name(&root));
        let mut count = 0;
        let done = list::search(&core.archives, &root, &query, hidden, &wait.access, |items| {
            count += items.len();
            let _ = app.emit("found", json!({ "id": id, "items": items }));
            count < 10_000
        });
        match done {
            Err(Error::Cancelled) => Ok(()),
            other => other.map_err(|e| Why::from(&e)),
        }
    })
    .await
}

/// Nobody waits for this any more.
#[tauri::command]
pub async fn stop(app: AppHandle, id: u32) {
    if let Some(cancel) = app.state::<Core>().waits.lock().unwrap().get(&id) {
        cancel.set();
    }
}

#[tauri::command]
pub async fn watch(app: AppHandle, paths: Vec<PathBuf>) {
    away(move || app.state::<Core>().watch(&app, paths)).await
}

#[tauri::command]
pub async fn look_text(app: AppHandle, path: PathBuf) -> Option<Text> {
    away(move || look::text(&app.state::<Core>(), &path, &Access::default()).ok().flatten()).await
}

#[tauri::command]
pub async fn kind(path: PathBuf) -> Option<String> {
    away(move || shell::kind(&path)).await
}

// -------------------------------------------------------------------- opening

/// Opens a file with its program. One in an archive is taken out first, and
/// watched: it may be changed.
#[tauri::command]
pub async fn open(app: AppHandle, path: PathBuf, with: bool) -> Reply {
    away(move || {
        let core = app.state::<Core>();
        let start = move |p: &std::path::Path| if with { shell::open_with(p) } else { shell::open(p) };
        match core.archives.find(&path, false, &Access::default()).map_err(|e| Why::from(&e))? {
            Found::Disk(path) => start(&path).map_err(why),
            Found::Inside { archive, .. } => {
                let can_change = archive.file_to_change().is_some();
                drop(archive);
                let folder = core.temp().ok_or_else(|| why(io::ErrorKind::PermissionDenied.into()))?;
                let app = app.clone();
                jobs::start(&app.clone(), "open", move |worker| {
                    let (mut report, result) = worker.bring(&[path.clone()], &folder, false);
                    report.undo = None;
                    if let (Ok(()), Some(file)) = (&result, std::mem::take(&mut report.made).pop()) {
                        if can_change && file.is_file() {
                            let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
                            app.state::<Core>().opened.lock().unwrap().push(Opened { file: file.clone(), path, age, told: false });
                        }
                        if let Err(e) = start(&file) {
                            return (report, Err(e.into()));
                        }
                    }
                    (report, result)
                });
                Ok(())
            }
        }
    })
    .await
}

#[tauri::command]
pub async fn follow(path: PathBuf) -> Option<PathBuf> {
    away(move || shell::follow(&path)).await
}

/// These two belong to the thread of the window.
#[tauri::command]
pub async fn properties(app: AppHandle, window: WebviewWindow, path: PathBuf) {
    let _ = app.run_on_main_thread(move || drop(shell::properties(handle(&window), &path)));
}

#[tauri::command]
pub async fn system_menu(app: AppHandle, window: WebviewWindow, paths: Vec<PathBuf>, x: f64, y: f64) {
    let _ = app.run_on_main_thread(move || {
        let scale = window.scale_factor().unwrap_or(1.0);
        let at = window.inner_position().unwrap_or_default();
        let (x, y) = (at.x + (x * scale) as i32, at.y + (y * scale) as i32);
        let _ = shell::system_menu(handle(&window), &paths, x, y);
    });
}

#[tauri::command]
pub async fn eject(app: AppHandle, path: PathBuf) -> Reply {
    away(move || {
        let core = app.state::<Core>();
        core.archives.forget(&path);
        core.unwatch(&path);
        let done = shell::eject(&path).map_err(why);
        crate::refresh_drives(&app);
        done
    })
    .await
}

// -------------------------------------------------------------------- work

/// A folder that is watched cannot get a new name or go away with what is in it.
pub fn let_go(app: &AppHandle, paths: &[PathBuf]) {
    let core = app.state::<Core>();
    for path in paths {
        core.archives.forget(path);
        core.unwatch(path);
    }
}

#[tauri::command]
pub async fn bring(app: AppHandle, paths: Vec<PathBuf>, to: PathBuf, moving: bool) -> u32 {
    if moving {
        let_go(&app, &paths);
    }
    jobs::start(&app, if moving { "move" } else { "copy" }, move |w| w.bring(&paths, &to, moving))
}

#[tauri::command]
pub async fn erase(app: AppHandle, paths: Vec<PathBuf>) -> u32 {
    let_go(&app, &paths);
    jobs::start(&app, "erase", move |w| w.erase(&paths))
}

#[tauri::command]
pub async fn recycle(app: AppHandle, paths: Vec<PathBuf>) -> u32 {
    let_go(&app, &paths);
    jobs::start(&app, "recycle", move |w| jobs::recycle(&w, paths))
}

/// Whether all of these can go to the bin.
#[tauri::command]
pub async fn has_bin(app: AppHandle, paths: Vec<PathBuf>) -> bool {
    away(move || {
        let core = app.state::<Core>();
        paths.iter().all(|p| matches!(core.archives.find(p, false, &Access::default()), Ok(Found::Disk(_))) && shell::has_bin(p))
    })
    .await
}

#[tauri::command]
pub async fn unpack(app: AppHandle, paths: Vec<PathBuf>, to: Option<PathBuf>) -> u32 {
    jobs::start(&app, "unpack", move |w| w.unpack(&paths, to.as_deref()))
}

#[tauri::command]
pub async fn pack(app: AppHandle, paths: Vec<PathBuf>, folder: PathBuf, name: String, options: Options) -> u32 {
    jobs::start(&app, "pack", move |w| w.pack(&paths, &folder, &name, &options))
}

#[tauri::command]
pub async fn test(app: AppHandle, paths: Vec<PathBuf>) -> u32 {
    jobs::start(&app, "test", move |w| w.test(&paths))
}

#[tauri::command]
pub async fn rename(app: AppHandle, path: PathBuf, name: String) -> Reply<u32> {
    let name = names::typed(&name).map_err(flaw)?;
    let_go(&app, std::slice::from_ref(&path));
    Ok(jobs::start(&app, "rename", move |w| {
        let (report, result) = w.rename(&path, &name);
        (report, result.map(drop))
    }))
}

#[tauri::command]
pub async fn folder(app: AppHandle, parent: PathBuf, name: String) -> Reply<u32> {
    let name = names::typed(&name).map_err(flaw)?;
    Ok(jobs::start(&app, "folder", move |w| {
        let (report, result) = w.folder(&parent, &name);
        (report, result.map(drop))
    }))
}

fn flaw(f: names::Flaw) -> Why {
    let kind = match f {
        names::Flaw::Empty => "name_empty",
        names::Flaw::Letter => "name_letter",
        names::Flaw::Taken => "name_taken",
        names::Flaw::Long => "name_long",
    };
    Why { kind, text: String::new() }
}

/// Puts a file that was opened from an archive and changed back into it.
#[tauri::command]
pub async fn put_back(app: AppHandle, file: PathBuf, path: PathBuf) -> u32 {
    jobs::start(&app, "update", move |mut w| {
        w.always(havan_core::work::Choice::Replace);
        let (mut report, result) = w.bring(&[file], path.parent().unwrap_or(&path), false);
        report.undo = None;
        (report, result)
    })
}

#[derive(Serialize, Default)]
pub struct Undone {
    /// 0 when there was nothing to take back.
    job: u32,
    /// These would be gone for good, so it is asked first.
    erase: Vec<PathBuf>,
}

/// Takes back the last thing that was done.
#[tauri::command]
pub async fn undo(app: AppHandle) -> Undone {
    let Some(undo) = app.state::<Core>().jobs.take_undo() else { return Undone::default() };
    match &undo {
        Undo::Moved(pairs) => let_go(&app, &pairs.iter().map(|(_, is)| is.clone()).collect::<Vec<_>>()),
        Undo::Made(made) => {
            let made: Vec<PathBuf> = made.iter().filter(|p| names::exists(p)).cloned().collect();
            // where there is no bin; since then somebody may have put things of their own there
            if !made.iter().all(|p| shell::has_bin(p)) {
                return Undone { job: 0, erase: made };
            }
            let_go(&app, &made);
        }
        Undo::Binned(_) => {}
    }
    Undone { job: jobs::start(&app, "undo", move |w| jobs::take_back(w, undo)), erase: Vec::new() }
}

#[tauri::command]
pub async fn cancel(app: AppHandle, job: u32) {
    app.state::<Core>().jobs.cancel(job);
}

#[tauri::command]
pub async fn answer(app: AppHandle, id: u32, answer: Value) {
    app.state::<Core>().jobs.answer(id, answer);
}

// -------------------------------------------------------------------- the clipboard

/// What was copied here. Things in archives are not files, and the clipboard of
/// the system knows only their names.
#[derive(Clone)]
pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    pub age: u32,
}

#[derive(Serialize)]
pub struct Clipped {
    paths: Vec<PathBuf>,
    cut: bool,
}

#[tauri::command]
pub async fn copy(app: AppHandle, paths: Vec<PathBuf>, cut: bool) -> Reply {
    away(move || {
        let core = app.state::<Core>();
        let window = app.get_webview_window("main").map_or(0, |w| handle(&w));
        let all_real = paths.iter().all(|p| names::exists(p));
        let text = paths.iter().map(|p| name(p)).collect::<Vec<_>>().join("\r\n");
        shell::put_files(window, if all_real { &paths } else { &[] }, cut, Some(&text)).map_err(why)?;
        *core.clip.lock().unwrap() = Some(Clip { paths, cut, age: shell::clipboard_age() });
        Ok(())
    })
    .await
}

fn clipped(app: &AppHandle) -> Option<Clipped> {
    let own = app.state::<Core>().clip.lock().unwrap().clone().filter(|c| c.age == shell::clipboard_age());
    match own {
        Some(c) => Some(Clipped { paths: c.paths, cut: c.cut }),
        None => shell::get_files(0).map(|(paths, cut)| Clipped { paths, cut }),
    }
}

#[tauri::command]
pub async fn can_paste(app: AppHandle) -> bool {
    let own = app.state::<Core>().clip.lock().unwrap().as_ref().is_some_and(|c| c.age == shell::clipboard_age());
    own || shell::has_files()
}

/// Brings what was copied or cut here; 0 when there was nothing.
#[tauri::command]
pub async fn paste(app: AppHandle, to: PathBuf) -> u32 {
    let from = app.clone();
    let Some(Clipped { paths, cut }) = away(move || clipped(&from)).await else { return 0 };
    if cut {
        // what was moved cannot be pasted once more
        app.state::<Core>().clip.lock().unwrap().take();
        away(|| shell::clear_clipboard(0)).await;
    }
    if cut {
        let_go(&app, &paths);
    }
    jobs::start(&app, if cut { "move" } else { "copy" }, move |w| w.bring(&paths, &to, cut))
}

/// The full names, for pasting into a text.
#[tauri::command]
pub async fn copy_path(app: AppHandle, paths: Vec<PathBuf>) -> Reply {
    away(move || {
        let window = app.get_webview_window("main").map_or(0, |w| handle(&w));
        let text = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join("\r\n");
        shell::put_files(window, &[], false, Some(&text)).map_err(why)
    })
    .await
}

// -------------------------------------------------------------------- dragging

/// Whether what is under the pointer takes files, and whether it is on the same disk.
#[tauri::command]
pub async fn landing(app: AppHandle, from: Option<PathBuf>, to: Option<PathBuf>) {
    let near = to.map(|to| from.is_some_and(|from| havan_core::sys::same_disk(&existing(from), &existing(to))));
    *app.state::<Core>().landing.near.lock().unwrap() = near;
}

/// In an archive only its file has a disk.
fn existing(path: PathBuf) -> PathBuf {
    path.ancestors().find(|p| p.exists()).map_or(path.clone(), Into::into)
}

/// Begins to drag files out; ends when they are let go. The picture is drawn by
/// the page: width, height, the point under the pointer, and the colours.
#[tauri::command]
pub async fn drag(app: AppHandle, window: WebviewWindow, paths: Vec<PathBuf>, picture: Option<(u32, u32, i32, i32, String)>) {
    #[cfg(windows)]
    {
        let picture = picture.and_then(|(width, height, x, y, data)| {
            let rgba = unbase64(&data)?;
            (rgba.len() == (width * height * 4) as usize).then_some((shell::Picture { width, height, rgba }, x, y))
        });
        let (to, from) = std::sync::mpsc::channel();
        let ours = app.clone();
        let _ = app.run_on_main_thread(move || {
            let done = crate::harbor::send_out(&ours, handle(&window), paths, picture);
            let _ = to.send(done);
        });
        let done = away(move || from.recv().unwrap_or(shell::Effect::None)).await;
        let _ = app.emit("dragged", done);
    }
    #[cfg(not(windows))]
    {
        let _ = (window, paths, picture);
        let _ = app.emit("dragged", "none");
    }
}

#[cfg(windows)]
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0);
    for c in text.bytes().filter(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, have) = (bits << 6 | v as u32, have + 6);
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

// -------------------------------------------------------------------- the bin

#[tauri::command]
pub async fn bin() -> Vec<shell::Binned> {
    away(shell::bin_list).await
}

fn told(failed: Vec<(String, io::Error)>) -> Reply {
    failed.into_iter().next().map_or(Ok(()), |(_, e)| Err(why(e)))
}

async fn with_bin(app: AppHandle, ids: Vec<String>, work: fn(&[shell::Binned]) -> Vec<(String, io::Error)>) -> Reply {
    away(move || {
        let what: Vec<_> = shell::bin_list().into_iter().filter(|b| ids.contains(&b.id)).collect();
        let failed = work(&what);
        crate::refresh_bin(&app);
        told(failed)
    })
    .await
}

#[tauri::command]
pub async fn bin_restore(app: AppHandle, ids: Vec<String>) -> Reply {
    with_bin(app, ids, shell::bin_restore).await
}

#[tauri::command]
pub async fn bin_purge(app: AppHandle, ids: Vec<String>) -> Reply {
    with_bin(app, ids, shell::bin_purge).await
}

#[tauri::command]
pub async fn bin_empty(app: AppHandle) -> Reply {
    away(move || {
        let done = shell::bin_empty().map_err(why);
        crate::refresh_bin(&app);
        done
    })
    .await
}

// -------------------------------------------------------------------- the rest

#[tauri::command]
pub async fn pick_folder(app: AppHandle, current: Option<PathBuf>) -> Option<PathBuf> {
    use tauri_plugin_dialog::DialogExt;
    away(move || {
        let mut dialog = app.dialog().file();
        if let Some(window) = app.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        if let Some(current) = current.filter(|c| c.is_dir()) {
            dialog = dialog.set_directory(current);
        }
        dialog.blocking_pick_folder()?.into_path().ok()
    })
    .await
}

/// The page of Windows where it is chosen what opens archives.
#[tauri::command]
pub async fn default_apps() -> Reply {
    away(|| shell::open("ms-settings:defaultapps?registeredAppUser=STAQ".as_ref()).map_err(why)).await
}

#[tauri::command]
pub async fn licenses(app: AppHandle) -> Reply {
    let file = app.path().resolve("licenses.txt", tauri::path::BaseDirectory::Resource).map_err(|_| why(io::ErrorKind::NotFound.into()))?;
    away(move || shell::open(&file).map_err(why)).await
}

/// The places of the maker, by name.
#[tauri::command]
pub async fn visit(what: String) -> Reply {
    let address = family::address(&what).ok_or_else(|| why(io::ErrorKind::NotFound.into()))?;
    away(move || shell::open(address.as_ref()).map_err(why)).await
}

/// Something went wrong in the page.
#[tauri::command]
pub async fn note(app: AppHandle, text: String) {
    crate::note(&app, &text);
}

/// The page is alive.
#[tauri::command]
pub fn pong(app: AppHandle, n: u32) {
    app.state::<Core>().pongs.fetch_max(n, std::sync::atomic::Ordering::Relaxed);
}

/// Stops everything and leaves. If there is work going on, it is asked about first.
#[tauri::command]
pub async fn quit(app: AppHandle, now: bool) {
    if !now && app.state::<Core>().jobs.is_busy() {
        let _ = app.emit("closing", ());
        return;
    }
    app.state::<Core>().jobs.cancel_all();
    let start = Instant::now();
    while app.state::<Core>().jobs.is_busy() && start.elapsed() < Duration::from_secs(5) {
        away(|| std::thread::sleep(Duration::from_millis(30))).await;
    }
    app.exit(0);
}
