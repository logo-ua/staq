#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod family;
mod harbor;
mod jobs;
mod look;
mod page;
mod settings;
mod sweep;
mod words;

use havan_core::archive::Archives;
use havan_core::seven::Cancel;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use settings::Settings;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};
use tauri::window::Color;
use tauri::{AppHandle, Emitter, Manager, RunEvent, Theme, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_window_state::{AppHandleExt, StateFlags};

/// Something the program was asked for from outside.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Order {
    pub path: PathBuf,
    /// Unpack it instead of showing it.
    pub unpack: bool,
}

/// A file taken out of an archive to be opened; it may be changed there.
pub struct Opened {
    file: PathBuf,
    /// Where it is in the archive.
    path: PathBuf,
    age: Option<SystemTime>,
    told: bool,
}

pub struct Core {
    archives: Arc<Archives>,
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    jobs: jobs::Jobs,
    waits: Mutex<HashMap<u32, Cancel>>,
    clip: Mutex<Option<commands::Clip>>,
    opened: Mutex<Vec<Opened>>,
    landing: harbor::Landing,
    shelf: look::Shelf,
    artists: look::Artists,
    sweeper: sweep::Sweeper,
    /// Until the page is ready to take them.
    orders: Mutex<Option<Vec<Order>>>,
    visible: AtomicBool,
    /// The window is down on the taskbar.
    down: AtomicBool,
    /// Rings when it comes up again.
    up: (Mutex<()>, Condvar),
    /// It was maximized when it was last seen: once it is down it does not tell.
    wide: AtomicBool,
    /// Questions to the page whether it is alive, and the last one it answered.
    pings: AtomicU32,
    pongs: AtomicU32,
    watcher: Mutex<Option<RecommendedWatcher>>,
    watched: Mutex<HashSet<PathBuf>>,
    changed: Arc<Changes>,
    temp: PathBuf,
    next_temp: AtomicU32,
}

/// Folders in which something has changed.
#[derive(Default)]
struct Changes {
    folders: Mutex<HashSet<PathBuf>>,
    bell: Condvar,
}

impl Core {
    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// A new empty folder for files that will not be needed for long.
    pub fn temp(&self) -> Option<PathBuf> {
        let folder = self.temp.join(self.next_temp.fetch_add(1, Relaxed).to_string());
        std::fs::create_dir_all(&folder).ok()?;
        Some(folder)
    }

    /// From now on tells about changes in these folders and no others.
    pub fn watch(&self, app: &AppHandle, wanted: Vec<PathBuf>) {
        let mut watcher = self.watcher.lock().unwrap();
        if watcher.is_none() {
            let changed = self.changed.clone();
            *watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(event) = event else { return };
                if event.kind.is_access() {
                    return;
                }
                changed.folders.lock().unwrap().extend(event.paths.iter().filter_map(|p| p.parent().map(Into::into)));
                changed.bell.notify_one();
            })
            .ok();
            if watcher.is_some() {
                tell_changes(app.clone());
            }
        }
        let Some(watcher) = watcher.as_mut() else { return };
        let mut now = self.watched.lock().unwrap();
        let wanted: HashSet<PathBuf> = wanted.into_iter().filter(|p| p.is_dir()).collect();
        for old in now.difference(&wanted) {
            let _ = watcher.unwatch(old);
        }
        let new: Vec<PathBuf> = wanted.difference(&now).cloned().collect();
        for path in new {
            let _ = watcher.watch(&path, RecursiveMode::NonRecursive);
        }
        *now = wanted;
    }

    /// The window goes down on the taskbar or comes up from it.
    fn lower(&self, app: &AppHandle, down: bool) {
        if self.down.swap(down, Relaxed) == down {
            return;
        }
        if down {
            page::unseen(app, page::rest);
        } else {
            page::seen(app);
            // everything that waited for it goes on at once
            drop(self.up.0.lock().unwrap());
            self.up.1.notify_all();
            drop(self.changed.folders.lock().unwrap());
            self.changed.bell.notify_one();
        }
    }

    /// Sleeps, but no longer than until the window comes up.
    fn nap(&self, time: Duration) {
        let down = self.down.load(Relaxed);
        let up = self.up.0.lock().unwrap();
        let _ = self.up.1.wait_timeout_while(up, time, |_| !down || self.down.load(Relaxed)).unwrap();
    }

    /// Lets go of a disk that is to be taken out.
    pub fn unwatch(&self, root: &Path) {
        if let Some(watcher) = self.watcher.lock().unwrap().as_mut() {
            self.watched.lock().unwrap().retain(|p| {
                let gone = p.starts_with(root);
                if gone {
                    let _ = watcher.unwatch(p);
                }
                !gone
            });
        }
    }
}

/// Changes come in swarms, so they are told four times a second at most, and not
/// before somebody can see them.
fn tell_changes(app: AppHandle) {
    std::thread::spawn(move || {
        let core = app.state::<Core>();
        loop {
            let folders = core.changed.folders.lock().unwrap();
            drop(core.changed.bell.wait_while(folders, |f| f.is_empty() || core.down.load(Relaxed)).unwrap());
            std::thread::sleep(Duration::from_millis(250));
            let _ = app.emit("changed", std::mem::take(&mut *core.changed.folders.lock().unwrap()));
        }
    });
}

/// A diary for the day something goes wrong; it never grows big.
pub fn note(app: &AppHandle, text: &str) {
    use std::io::Write;
    let Ok(folder) = app.path().app_local_data_dir() else { return };
    let file = folder.join("log.txt");
    let big = std::fs::metadata(&file).is_ok_and(|m| m.len() > 200_000);
    let open = std::fs::File::options().create(true).write(true).append(!big).truncate(big).open(file);
    if let Ok(mut file) = open {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = writeln!(file, "{now} {}", text.chars().take(4000).collect::<String>());
    }
}

// -------------------------------------------------------------------- window

pub fn show(app: &AppHandle) {
    app.state::<Core>().visible.store(true, Relaxed);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// What is remembered about the window.
fn place() -> StateFlags {
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED
}

/// The cross, like every other way to close the window, puts it down on the
/// taskbar: one is always open. The way out is in the menu.
fn collapse(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    if !window.is_minimized().unwrap_or_default() {
        // the computer may be switched off before it comes up again
        let _ = app.save_window_state(place());
        let _ = window.minimize();
    }
    let _ = app.emit("collapsed", ());
}

/// Whoever remembers the window takes one that is down for one that is not maximized.
fn keep_wide(app: &AppHandle) -> Option<()> {
    let window = app.get_webview_window("main")?;
    if !app.state::<Core>().wide.load(Relaxed) || !window.is_minimized().ok()? {
        return None;
    }
    let file = app.path().app_config_dir().ok()?.join(AppHandleExt::filename(app));
    let mut all: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).ok()?).ok()?;
    *all.get_mut("main")?.get_mut("maximized")? = true.into();
    std::fs::write(file, serde_json::to_vec_pretty(&all).ok()?).ok()
}

/// The page draws everything, the cross and the way out too. If it fell over in the
/// weeks the window stays open, nobody could do anything about it, so it is asked
/// whenever the window is looked at, and loaded anew when it does not answer.
fn check_page(app: &AppHandle) {
    let core = app.state::<Core>();
    if !core.visible.load(Relaxed) {
        return;
    }
    let first = core.pings.fetch_add(1, Relaxed) + 1;
    let _ = app.emit("ping", first);
    let app = app.clone();
    std::thread::spawn(move || {
        let core = app.state::<Core>();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_secs(10));
            // it answered, or a later question has a watch of its own
            if core.pongs.load(Relaxed) >= first || core.pings.load(Relaxed) != first {
                return;
            }
            let _ = app.emit("ping", first);
        }
        note(&app, "the page does not answer and is loaded anew");
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.reload();
        }
    });
}

/// Makes the window. It is always dark; the colour behind the page is seen for an
/// instant when the window opens or grows.
fn build(app: &AppHandle) -> tauri::Result<()> {
    let about = app.config().app.windows[0].clone();
    let window = WebviewWindowBuilder::from_config(app, &about)?.build()?;
    let _ = window.set_theme(Some(Theme::Dark));
    let _ = window.set_background_color(Some(Color(0x04, 0x05, 0x0b, 0xff)));
    Ok(())
}

pub fn apply(app: &AppHandle, new: Settings) -> std::io::Result<()> {
    let core = app.state::<Core>();
    let old = std::mem::replace(&mut *core.settings.lock().unwrap(), new.clone());
    if new.sweep && !old.sweep {
        core.sweeper.wake();
    }
    if new.language != old.language {
        family::remember("STAQ", &new.language);
        speak(&new.language);
    }
    if new != old { new.save(&core.settings_file) } else { Ok(()) }
}

/// Nearly everything is said by the page; this is what is not.
fn speak(language: &str) {
    *havan_core::work::DAMAGED.write().unwrap() = words::DAMAGED_NAME.text(words::Language::of(language));
}

pub fn refresh_bin(app: &AppHandle) {
    let _ = app.emit("bin", havan_shell::bin_state());
}

pub fn refresh_drives(app: &AppHandle) {
    let _ = app.emit("drives", havan_shell::drives());
}

// -------------------------------------------------------------------- orders from outside

/// `staq.exe C:\x\letters.zip`, or with `--unpack` in front.
fn orders(args: impl IntoIterator<Item = String>, folder: &Path) -> Vec<Order> {
    let mut unpack = false;
    let mut out = Vec::new();
    for arg in args {
        if arg == "--unpack" {
            unpack = true;
        } else if !arg.starts_with("--") {
            // Explorer writes "D:\" so that the quote is swallowed
            let arg = arg.trim_matches('"');
            let path = folder.join(if arg.ends_with(':') { format!("{arg}\\") } else { arg.into() });
            if path.exists() {
                out.push(Order { path, unpack });
            }
        }
    }
    out
}

fn receive(app: &AppHandle, new: Vec<Order>) {
    show(app);
    let core = app.state::<Core>();
    let mut waiting = core.orders.lock().unwrap();
    match waiting.as_mut() {
        Some(all) => all.extend(new),
        None => {
            let _ = app.emit("orders", new);
        }
    }
}

// -------------------------------------------------------------------- the pulse

/// The program may run for weeks, so what was taken out of archives for a while is
/// thrown away as it goes: a day after it was dragged somewhere, a week after it
/// was opened. What some program still holds cannot be deleted, and stays.
fn clear_temp(core: &Core) {
    let old = |t: Option<SystemTime>, days: u64| t.and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(days * 86_400));
    let mut opened = core.opened.lock().unwrap();
    for entry in std::fs::read_dir(&core.temp).into_iter().flatten().flatten() {
        let path = entry.path();
        let made = entry.metadata().and_then(|m| m.modified()).ok();
        let done = match opened.iter().find(|o| o.file.starts_with(&path)) {
            Some(file) => old(made, 7) && old(file.age, 7),
            None => old(made, 1),
        };
        if done {
            let _ = std::fs::remove_dir_all(path);
        }
    }
    opened.retain(|o| o.file.exists());
}

/// Says whether so much time has passed, and if so, starts counting anew.
fn is_time(last: &mut Option<Instant>, seconds: f32) -> bool {
    let now = Instant::now();
    let due = last.is_none_or(|t| (now - t).as_secs_f32() >= seconds);
    if due {
        *last = Some(now);
    }
    due
}

/// Notices disks that come and go, and files from archives that were changed. While
/// the window is down nobody looks at them, and an outer disk may fall asleep.
fn keep_watch(app: AppHandle) {
    std::thread::spawn(move || {
        let core = app.state::<Core>();
        let mut drives: Vec<havan_shell::Drive> = Vec::new();
        let mut letters = 0;
        let mut eager = 0u32;
        let (mut looked, mut told) = (None, None);
        let (mut relaxed, mut cleared) = (Some(Instant::now()), Some(Instant::now()));
        loop {
            let down = core.down.load(Relaxed);
            core.nap(if down { Duration::from_secs(60) } else { Duration::from_millis(1500) });
            if is_time(&mut relaxed, 30.0) {
                core.archives.relax();
            }
            if is_time(&mut cleared, 1800.0) {
                clear_temp(&core);
            }
            if core.down.load(Relaxed) {
                looked = None;
                continue;
            }
            // a stick brings a letter with it, and is ready a little later
            if letters != havan_shell::letters() {
                letters = havan_shell::letters();
                eager = 4;
            }
            eager = eager.saturating_sub(1);
            // cards and discs come without telling, but need not be asked about so often
            if eager > 0 || is_time(&mut looked, 4.4) {
                let now = havan_shell::drives();
                let same = drives.len() == now.len() && now.iter().zip(&drives).all(|(a, b)| a.path == b.path && a.label == b.label);
                // how full they are changes all the time, and is told less often
                if !same || (drives != now && is_time(&mut told, 13.0)) {
                    drives = now;
                    let _ = app.emit("drives", &drives);
                }
            }
            for opened in core.opened.lock().unwrap().iter_mut() {
                let age = std::fs::metadata(&opened.file).and_then(|m| m.modified()).ok();
                if age.is_some() && age != opened.age {
                    // it may still be being written
                    if std::fs::File::options().write(true).open(&opened.file).is_ok() || opened.told {
                        opened.age = age;
                        opened.told = true;
                        let _ = app.emit("edited", serde_json::json!({ "file": opened.file, "path": opened.path }));
                    }
                }
            }
        }
    });
}

// -------------------------------------------------------------------- start

/// The installer asks a running program to leave before it changes its files.
const LEAVE: &str = "--quit";

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == LEAVE) {
        std::process::exit(0); // there was nobody to ask
    }
    let data = app.path().app_local_data_dir()?;
    std::fs::create_dir_all(&data)?;
    let settings_file = data.join("settings.json");
    let settings = Settings::load(&settings_file);
    speak(&settings.language);

    // whatever was left by the last time and is not open any more
    let temps = std::env::temp_dir();
    let own = temps.join("STAQ").join(std::process::id().to_string());
    std::thread::spawn(move || {
        // the second name is the one the program had before
        for old in [temps.join("STAQ"), temps.join("Havan")] {
            for entry in std::fs::read_dir(&old).into_iter().flatten().flatten() {
                let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                if age.is_some_and(|a| a > Duration::from_secs(86_400)) {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
            // goes only when nothing is in it
            let _ = std::fs::remove_dir(old);
        }
    });

    app.manage(Core {
        archives: Default::default(),
        settings: Mutex::new(settings),
        settings_file,
        jobs: Default::default(),
        waits: Default::default(),
        clip: Default::default(),
        opened: Default::default(),
        landing: Default::default(),
        shelf: Default::default(),
        artists: Default::default(),
        sweeper: sweep::Sweeper::load(data.join("downloads.json")),
        orders: Mutex::new(Some(orders(std::env::args().skip(1), &std::env::current_dir().unwrap_or_default()))),
        visible: AtomicBool::new(false),
        down: AtomicBool::new(false),
        up: Default::default(),
        wide: AtomicBool::new(false),
        pings: AtomicU32::new(0),
        pongs: AtomicU32::new(0),
        watcher: Default::default(),
        watched: Default::default(),
        changed: Default::default(),
        temp: own,
        next_temp: AtomicU32::new(1),
    });
    let handle = app.handle().clone();
    let diary = handle.clone();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |about| {
        note(&diary, &format!("{about}"));
        before(about);
    }));
    note(&handle, &format!("start {}", app.package_info().version));
    if let Err(e) = havan_core::seven::library() {
        note(&handle, &format!("no engine: {e}"));
    }
    if let Err(e) = page::insist(&handle, || build(&handle)) {
        note(&handle, &format!("no window: {e}"));
        let language = words::Language::of(&handle.state::<Core>().settings().language);
        page::cannot("STAQ", words::NO_WINDOW.text(language), &e, language.is_rtl());
        std::process::exit(1);
    }
    jobs::pulse(handle.clone());
    keep_watch(handle.clone());
    sweep::begin(handle.clone());

    // If the page never reports back, a blank window is still better than none.
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        if !handle.state::<Core>().visible.load(Relaxed) {
            show(&handle);
        }
    });
    Ok(())
}

fn main() {
    havan_shell::quiet();
    let app = tauri::Builder::default()
        // first, so a second start only passes its orders on
        .plugin(tauri_plugin_single_instance::init(|app, args, folder| {
            if args.iter().any(|a| a == LEAVE) {
                if app.state::<Core>().jobs.is_busy() {
                    show(app); // it has a question
                }
                tauri::async_runtime::spawn(commands::quit(app.clone(), false));
                return;
            }
            receive(app, orders(args.into_iter().skip(1), Path::new(&folder)));
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(place())
                .build(),
        )
        .register_asynchronous_uri_scheme_protocol("look", look::file)
        .register_asynchronous_uri_scheme_protocol("thumb", look::thumb)
        .invoke_handler(tauri::generate_handler![
            commands::boot,
            commands::painted,
            commands::save_settings,
            commands::list,
            commands::item,
            commands::measure,
            commands::search,
            commands::stop,
            commands::watch,
            commands::look_text,
            commands::kind,
            commands::open,
            commands::follow,
            commands::properties,
            commands::system_menu,
            commands::eject,
            commands::bring,
            commands::erase,
            commands::recycle,
            commands::has_bin,
            commands::unpack,
            commands::pack,
            commands::test,
            commands::rename,
            commands::folder,
            commands::put_back,
            commands::undo,
            commands::cancel,
            commands::answer,
            commands::copy,
            commands::can_paste,
            commands::paste,
            commands::copy_path,
            commands::landing,
            commands::drag,
            commands::bin,
            commands::bin_restore,
            commands::bin_purge,
            commands::bin_empty,
            commands::pick_folder,
            commands::default_apps,
            commands::licenses,
            commands::visit,
            commands::quit,
            commands::pong,
            sweep::sweep_agree,
            sweep::sweep_back,
            commands::note,
        ])
        .on_page_load(|webview, load| {
            #[cfg(windows)]
            if load.event() == tauri::webview::PageLoadEvent::Finished {
                let app = webview.app_handle().clone();
                let Ok(window) = webview.window().hwnd().map(|h| h.0 as isize) else { return };
                let _ = webview.run_on_main_thread(move || {
                    let dock = std::rc::Rc::new(harbor::Dock::new(app));
                    // the window lives as long as the program
                    std::mem::forget(havan_shell::drag::accept(window, dock));
                });
            }
            let _ = (webview, load);
        })
        .setup(setup)
        .on_window_event(|window, event| {
            let app = window.app_handle();
            let Some(core) = app.try_state::<Core>() else { return };
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    collapse(app);
                }
                WindowEvent::Resized(_) => {
                    let down = window.is_minimized().unwrap_or_default();
                    core.lower(app, down);
                    if !down {
                        core.wide.store(window.is_maximized().unwrap_or_default(), Relaxed);
                    }
                }
                WindowEvent::Focused(true) => {
                    core.lower(app, false);
                    check_page(app);
                }
                _ => {}
            }
        })
        .build(tauri::generate_context!())
        .expect("the window system did not start");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            let core = app.state::<Core>();
            core.shelf.forget();
            // files that are still open in some program stay until the next time
            let _ = std::fs::remove_dir_all(&core.temp);
            keep_wide(app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn understands_orders() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.zip"), "").unwrap();
        let all = |args: &[&str]| orders(args.iter().map(|a| a.to_string()), dir.path());
        assert_eq!(all(&["a.zip"]), [Order { path: dir.path().join("a.zip"), unpack: false }]);
        assert_eq!(all(&["--unpack", "a.zip"]), [Order { path: dir.path().join("a.zip"), unpack: true }]);
        assert!(all(&["немає.zip", "--щось"]).is_empty());
    }
}
