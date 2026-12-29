//! Files that are dragged into the window and out of it.

#[cfg(windows)]
use crate::jobs;
use std::sync::Mutex;
#[cfg(windows)]
use {
    crate::Core,
    havan_core::archive::{Access, Found},
    havan_core::names,
    std::path::PathBuf,
    tauri::{AppHandle, Emitter, Manager},
};

/// Where a drop would go: nowhere, or a folder on the same disk or on another.
#[derive(Default)]
pub struct Landing {
    pub near: Mutex<Option<bool>>,
}

/// What the files are called on the disk, and how they get there in time.
#[cfg(windows)]
pub struct Load {
    pub files: Vec<PathBuf>,
    /// They are in an archive and have to be taken out first.
    pub inside: Option<PathBuf>,
}

/// Real files go as they are. For those in archives empty ones are made, and
/// filled when they are let go.
#[cfg(windows)]
pub fn load(app: &AppHandle, paths: &[PathBuf]) -> Option<Load> {
    let core = app.state::<Core>();
    let mut files = Vec::new();
    let mut inside = None;
    for path in paths {
        match core.archives.find(path, false, &Access::default()).ok()? {
            Found::Disk(path) => files.push(path),
            Found::Inside { archive, node, .. } => {
                // nobody can type a password with a file in the hand
                if archive.secret().is_none() && archive.tree.under(node).iter().any(|n| archive.tree.get(*n).locked) {
                    let _ = app.emit("locked", ());
                    return None;
                }
                if inside.is_none() {
                    inside = Some(core.temp()?);
                }
                let node = archive.tree.get(node);
                let to = names::free(inside.as_ref()?, &names::safe(&node.name), node.dir, names::exists);
                if node.dir { std::fs::create_dir(&to).ok()? } else { drop(std::fs::File::create_new(&to).ok()?) }
                files.push(to);
            }
        }
    }
    Some(Load { files, inside })
}

/// Takes the files out for real, while the window goes on living.
#[cfg(windows)]
fn fill(app: &AppHandle, paths: Vec<PathBuf>, folder: PathBuf, files: Vec<PathBuf>) -> bool {
    use std::sync::mpsc::{channel, TryRecvError};
    let (to, from) = channel();
    for file in &files {
        let _ = if file.is_dir() { std::fs::remove_dir(file) } else { std::fs::remove_file(file) };
    }
    let job = jobs::start(app, "drag", move |worker| {
        let (mut report, result) = worker.bring(&paths, &folder, false);
        (report.undo, report.made) = (None, Vec::new());
        let _ = to.send(result.is_ok() && files.iter().all(|f| names::exists(f)));
        (report, result)
    });
    let mut told = std::time::Instant::now();
    loop {
        match from.try_recv() {
            Ok(good) => return good,
            Err(TryRecvError::Disconnected) => return false,
            Err(TryRecvError::Empty) => {
                havan_shell::drag::pump();
                std::thread::sleep(std::time::Duration::from_millis(8));
                // what other threads have to say reaches the page only when this is over
                if told.elapsed().as_millis() > 100 {
                    told = std::time::Instant::now();
                    // and so would a question, which nobody could answer
                    if jobs::tell(app).iter().any(|s| s.id == job && s.asking) {
                        app.state::<Core>().jobs.cancel(job);
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
pub use real::*;

#[cfg(windows)]
mod real {
    use super::*;
    use havan_shell::drag::{drag, Harbor, Outgoing};
    use havan_shell::{effect, Effect, Picture};
    use serde_json::json;
    use std::cell::Cell;

    /// Tells the page about everything that floats over the window.
    pub struct Dock {
        app: AppHandle,
        last: Cell<(i32, i32, Effect)>,
    }

    impl Dock {
        pub fn new(app: AppHandle) -> Self {
            Self { app, last: Cell::new((-1, -1, Effect::None)) }
        }
        fn tell(&self, what: &str, about: serde_json::Value) {
            let _ = self.app.emit("drag", json!({ "what": what, "about": about }));
        }
    }

    impl Harbor for Dock {
        fn enter(&self, files: &[PathBuf], x: i32, y: i32) {
            *self.app.state::<Core>().landing.near.lock().unwrap() = None;
            self.last.set((-1, -1, Effect::None));
            self.tell("enter", json!({ "files": files, "x": x, "y": y }));
        }
        fn over(&self, x: i32, y: i32, ctrl: bool, shift: bool, allowed: &[Effect]) -> Effect {
            let near = *self.app.state::<Core>().landing.near.lock().unwrap();
            let effect = near.map_or(Effect::None, |near| effect(ctrl, shift, allowed, near));
            if self.last.replace((x, y, effect)) != (x, y, effect) {
                self.tell("over", json!({ "x": x, "y": y, "effect": effect }));
            }
            effect
        }
        fn leave(&self) {
            self.tell("leave", json!(null));
        }
        fn dropped(&self, files: Vec<PathBuf>, effect: Effect, x: i32, y: i32) {
            self.tell("drop", json!({ "files": files, "effect": effect, "x": x, "y": y }));
        }
    }

    /// Goes on until the files are let go. Runs on the thread of the window.
    pub fn send_out(app: &AppHandle, window: isize, paths: Vec<PathBuf>, picture: Option<(Picture, i32, i32)>) -> Effect {
        let Some(Load { files, inside }) = load(app, &paths) else { return Effect::None };
        let prepare = inside.clone().map(|folder| {
            let (app, files) = (app.clone(), files.clone());
            Box::new(move || fill(&app, paths, folder, files)) as Box<dyn FnOnce() -> bool>
        });
        drag(window, Outgoing { files, picture, can_move: inside.is_none(), prepare }).unwrap_or(Effect::None)
    }
}
