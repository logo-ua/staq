//! Keeps Downloads from filling up: what has been lying there for a month goes to
//! the bin, whoever put it there. What the bin does not take is never deleted here.

use crate::{commands, jobs, note, Core};
use havan_core::sweep::{seconds, Ledger, Old, DAY};
use havan_core::work::Undo;
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter, Manager};

pub struct Sweeper {
    file: PathBuf,
    ledger: Mutex<Ledger>,
    /// Rung when it is not to be waited until the next time.
    bell: (Mutex<bool>, Condvar),
    /// What went the last time, to be brought back.
    gone: Mutex<Vec<PathBuf>>,
}

/// How long things may stay, and how often it is looked. Tests have no month to wait.
fn times() -> (u64, u64) {
    #[cfg(debug_assertions)]
    if let Some(month) = std::env::var("HAVAN_MONTH").ok().and_then(|m| m.parse().ok()) {
        return (month, 1);
    }
    (30 * DAY, DAY / 4)
}

fn now() -> u64 {
    seconds(SystemTime::now())
}

/// The folder itself, unless somebody has put it together with something dearer:
/// a whole disk, or a folder that has Documents or the desktop in it.
fn downloads() -> Option<PathBuf> {
    let known = havan_shell::known();
    let path = known.iter().find(|k| k.kind == "downloads")?.path.clone();
    let shared = path.parent().is_none() || known.iter().any(|k| k.kind != "downloads" && k.path.starts_with(&path));
    (!shared && havan_shell::has_bin(&path)).then_some(path)
}

impl Sweeper {
    pub fn load(file: PathBuf) -> Self {
        let ledger = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        Self { file, ledger: Mutex::new(ledger), bell: Default::default(), gone: Default::default() }
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, ledger: &Ledger) {
        let half = self.file.with_extension("new");
        let written = serde_json::to_vec(ledger).map_err(Into::into).and_then(|data| std::fs::write(&half, data));
        let _ = written.and_then(|()| std::fs::rename(half, &self.file));
    }

    /// Looks right now instead of waiting.
    pub fn wake(&self) {
        *self.bell.0.lock().unwrap() = true;
        self.bell.1.notify_all();
    }
}

pub fn begin(app: AppHandle) {
    std::thread::spawn(move || {
        let (month, pause) = times();
        // there is enough to do in the first minute
        std::thread::sleep(Duration::from_secs(if month < DAY { 2 } else { 60 }));
        let core = app.state::<Core>();
        let mut woken = false;
        loop {
            round(&app, month, if woken { 0 } else { pause });
            // the computer may sleep in between, so the clock is looked at more often
            let rung = core.sweeper.bell.0.lock().unwrap();
            let (mut rung, _) = core.sweeper.bell.1.wait_timeout_while(rung, Duration::from_secs(pause.min(600)), |r| !*r).unwrap();
            woken = std::mem::take(&mut *rung);
        }
    });
}

fn round(app: &AppHandle, month: u64, pause: u64) {
    let core = app.state::<Core>();
    if !core.settings().sweep {
        return;
    }
    let mut ledger = core.sweeper.ledger();
    let now = now();
    if now.checked_sub(ledger.last).is_some_and(|gone| gone < pause) {
        return;
    }
    let Some(folder) = downloads() else { return };
    if ledger.folder != folder {
        *ledger = Ledger::of(&folder);
    }
    let Ok(mut old) = ledger.look(now, month) else { return };
    // what somebody is looking into just now can wait
    let open = core.watched.lock().unwrap().clone();
    old.retain(|o| !open.iter().any(|p| p.starts_with(folder.join(&o.name))));
    core.sweeper.save(&ledger);
    let agreed = ledger.agreed;
    drop(ledger);
    if old.is_empty() {
        return;
    }
    if agreed {
        go(app, folder, old);
    } else {
        // the first time it may be a lot at once, and nobody has seen this work yet
        let _ = app.emit("old", old);
    }
}

fn go(app: &AppHandle, folder: PathBuf, old: Vec<Old>) {
    let paths: Vec<PathBuf> = old.iter().map(|o| folder.join(&o.name)).collect();
    commands::let_go(app, &paths);
    let app_ = app.clone();
    jobs::start(app, "sweep", move |worker| {
        let (mut report, result) = jobs::recycle(&worker, paths);
        // what is in use goes the next time; only what the bin does not take is told about
        report.failed.retain(|f| f.why.kind == "nobin");
        let core = app_.state::<Core>();
        let gone = if let Some(Undo::Binned(gone)) = report.undo.take() { gone } else { Vec::new() };
        note(&app_, &format!("sweep: {} of {} went to the bin", gone.len(), old.len()));
        let all: Vec<String> = old.into_iter().map(|o| o.name).collect();
        let big: Vec<String> = report.failed.iter().map(|f| f.name.clone()).collect();
        let mut ledger = core.sweeper.ledger();
        ledger.went(&all, &big);
        core.sweeper.save(&ledger);
        *core.sweeper.gone.lock().unwrap() = gone;
        (report, result)
    });
}

/// What is to become of everything that was there from before: it goes now, or
/// stays for another month.
#[tauri::command]
pub async fn sweep_agree(app: AppHandle, now: bool) {
    commands::away(move || {
        let core = app.state::<Core>();
        let mut ledger = core.sweeper.ledger();
        ledger.agreed = true;
        if !now {
            ledger.give_time(self::now());
        }
        core.sweeper.save(&ledger);
        drop(ledger);
        if now {
            core.sweeper.wake();
        }
    })
    .await
}

/// Brings back what went the last time; it may stay for a month again.
#[tauri::command]
pub async fn sweep_back(app: AppHandle) -> u32 {
    let gone = std::mem::take(&mut *app.state::<Core>().sweeper.gone.lock().unwrap());
    if gone.is_empty() {
        return 0;
    }
    jobs::start(&app, "undo", move |w| jobs::take_back(w, Undo::Binned(gone)))
}
