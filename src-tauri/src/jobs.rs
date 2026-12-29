//! Long work: runs beside the window, tells how far it is and asks questions.

use crate::Core;
use havan_core::seven::{Cancel, Error};
use havan_core::work::{Answer, Choice, Clash, Host, Progress, Reply, Report, Trouble, Undo, Why, Worker};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager, UserAttentionType};

#[derive(Default)]
pub struct Jobs {
    next: AtomicU32,
    running: Mutex<HashMap<u32, Running>>,
    /// Rung when work begins.
    bell: Condvar,
    questions: Mutex<HashMap<u32, Sender<Value>>>,
    undo: Mutex<Vec<Undo>>,
}

struct Running {
    kind: &'static str,
    progress: Arc<Progress>,
    cancel: Cancel,
    asking: bool,
}

#[derive(Serialize, Clone)]
pub struct State {
    pub id: u32,
    kind: &'static str,
    done: u64,
    total: u64,
    files: u64,
    of: u64,
    now: String,
    pub asking: bool,
}

/// How a job ended.
#[derive(Serialize, Clone)]
pub struct End {
    pub id: u32,
    pub kind: &'static str,
    pub report: Report,
    pub error: Option<Why>,
    /// It can be taken back.
    pub undo: bool,
}

/// Asks in the window on behalf of one job; `job` is 0 for opening an archive.
pub struct Window {
    pub app: AppHandle,
    pub job: u32,
    pub cancel: Cancel,
}

impl Window {
    fn ask(&self, kind: &str, about: Value) -> Option<Value> {
        let jobs = &self.app.state::<Core>().jobs;
        let id = jobs.id();
        let (to, from) = channel();
        jobs.questions.lock().unwrap().insert(id, to);
        jobs.set_asking(self.job, true);
        let _ = self.app.emit("ask", json!({ "id": id, "job": self.job, "kind": kind, "about": about }));
        call(&self.app, UserAttentionType::Critical);
        // somebody may stop the work instead of answering
        let answer = loop {
            match from.recv_timeout(Duration::from_millis(200)) {
                Ok(answer) => break Some(answer),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) if !self.cancel.is() => {}
                Err(_) => break None,
            }
        };
        if jobs.questions.lock().unwrap().remove(&id).is_some() && answer.is_none() {
            let _ = self.app.emit("unask", id);
        }
        jobs.set_asking(self.job, false);
        answer.filter(|a| !a.is_null())
    }
}

impl Host for Window {
    fn password(&self, archive: &str, wrong: bool) -> Option<String> {
        self.ask("password", json!({ "name": archive, "wrong": wrong }))?.as_str().map(Into::into)
    }
    fn clash(&self, clash: &Clash) -> Answer {
        let answer = self.ask("clash", json!(clash)).and_then(|a| serde_json::from_value(a).ok());
        answer.unwrap_or(Answer { choice: Choice::Stop, all: false })
    }
    fn trouble(&self, trouble: &Trouble) -> Reply {
        self.ask("trouble", json!(trouble)).and_then(|a| serde_json::from_value(a).ok()).unwrap_or(Reply::Stop)
    }
}

impl Jobs {
    pub fn id(&self) -> u32 {
        self.next.fetch_add(1, Relaxed) + 1
    }

    fn set_asking(&self, job: u32, asking: bool) {
        if let Some(job) = self.running.lock().unwrap().get_mut(&job) {
            job.asking = asking;
        }
    }

    pub fn answer(&self, id: u32, answer: Value) {
        if let Some(to) = self.questions.lock().unwrap().remove(&id) {
            let _ = to.send(answer);
        }
    }

    pub fn cancel(&self, id: u32) {
        if let Some(job) = self.running.lock().unwrap().get(&id) {
            job.cancel.set();
        }
    }

    pub fn cancel_all(&self) {
        self.running.lock().unwrap().values().for_each(|j| j.cancel.set());
    }

    pub fn is_busy(&self) -> bool {
        !self.running.lock().unwrap().is_empty()
    }

    pub fn remember(&self, undo: Undo) {
        let mut all = self.undo.lock().unwrap();
        all.push(undo);
        if all.len() > 30 {
            all.remove(0);
        }
    }

    pub fn take_undo(&self) -> Option<Undo> {
        self.undo.lock().unwrap().pop()
    }
}

/// Blinks on the taskbar when the window is not in front: for a moment when
/// something is ready, and until it is seen when there is a question.
fn call(app: &AppHandle, how: UserAttentionType) {
    if let Some(window) = app.get_webview_window("main").filter(|w| !w.is_focused().unwrap_or(true)) {
        let _ = window.request_user_attention(Some(how));
    }
}

/// Starts a piece of work and returns its number; the window hears about the rest.
pub fn start(app: &AppHandle, kind: &'static str, work: impl FnOnce(Worker) -> (Report, Result<(), Error>) + Send + 'static) -> u32 {
    let core = app.state::<Core>();
    let id = core.jobs.id();
    let cancel = Cancel::default();
    let host = Arc::new(Window { app: app.clone(), job: id, cancel: cancel.clone() });
    let mut worker = Worker::new(host, core.archives.clone());
    worker.cancel = cancel.clone();
    let progress = worker.progress.clone();
    core.jobs.running.lock().unwrap().insert(id, Running { kind, progress, cancel, asking: false });
    core.jobs.bell.notify_all();
    let app = app.clone();
    let began = Instant::now();
    std::thread::Builder::new()
        .name(kind.into())
        .stack_size(16 << 20) // folders can be very deep
        .spawn(move || {
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(worker)));
            let core = app.state::<Core>();
            core.jobs.running.lock().unwrap().remove(&id);
            let (mut report, error) = match done {
                Ok((report, result)) => (report, result.err().map(|e| Why::from(&e))),
                Err(_) => (Report::default(), Some(Why { kind: "internal", text: String::new() })),
            };
            if let Some(why) = error.as_ref().filter(|w| w.kind != "cancelled") {
                crate::note(&app, &format!("{kind}: {} {}", why.kind, why.text));
            }
            for f in report.failed.iter().take(20) {
                crate::note(&app, &format!("{kind}: {} {}", f.why.kind, f.why.text));
            }
            let undo = report.undo.take();
            let can = undo.is_some();
            if let Some(undo) = undo {
                core.jobs.remember(undo);
            }
            let _ = app.emit("finished", End { id, kind, report, error, undo: can });
            // nobody waits for what is done by itself
            if kind != "sweep" && began.elapsed() > Duration::from_secs(4) {
                call(&app, UserAttentionType::Informational);
            }
            crate::refresh_bin(&app);
        })
        .expect("a thread");
    id
}

/// Tells the window about all the work there is.
pub fn tell(app: &AppHandle) -> Vec<State> {
    let core = app.state::<Core>();
    let mut states: Vec<State> = core
        .jobs
        .running
        .lock()
        .unwrap()
        .iter()
        .map(|(id, j)| State {
            id: *id,
            kind: j.kind,
            done: j.progress.done.load(Relaxed),
            total: j.progress.total.load(Relaxed),
            files: j.progress.files.load(Relaxed),
            of: j.progress.of.load(Relaxed),
            now: j.progress.now.lock().unwrap().clone(),
            asking: j.asking,
        })
        .collect();
    states.sort_by_key(|s| s.id);
    if !states.is_empty() && !core.down.load(Relaxed) {
        let _ = app.emit("jobs", &states);
    }
    states
}

/// Does it ten times a second, and shows the sum on the taskbar. That is all there
/// is to see while the window is down.
pub fn pulse(app: AppHandle) {
    std::thread::spawn(move || {
        let mut shown = None;
        loop {
            // most of the time there is nothing to tell
            if shown.is_none() {
                let jobs = &app.state::<Core>().jobs;
                drop(jobs.bell.wait_while(jobs.running.lock().unwrap(), |r| r.is_empty()).unwrap());
            }
            let down = app.state::<Core>().down.load(Relaxed);
            std::thread::sleep(Duration::from_millis(if down { 500 } else { 100 }));
            let states = tell(&app);
            let (done, total) = states.iter().fold((0, 0), |(d, t), s| (d + s.done, t + s.total));
            let percent = (!states.is_empty() && total > 0).then(|| (done as f64 / total as f64 * 100.0).min(100.0) as u64);
            if shown != percent {
                shown = percent;
                if let Some(window) = app.get_webview_window("main") {
                    let status = Some(if percent.is_some() { ProgressBarStatus::Normal } else { ProgressBarStatus::None });
                    let _ = window.set_progress_bar(ProgressBarState { status, progress: percent });
                }
            }
        }
    });
}

/// Files on their way to the bin are done by the system.
pub fn recycle(worker: &Worker, files: Vec<PathBuf>) -> (Report, Result<(), Error>) {
    use havan_core::work::Failed;
    use havan_shell::Kept;
    let mut report = Report::default();
    let (progress, cancel) = (worker.progress.clone(), worker.cancel.clone());
    progress.of.fetch_add(files.len() as u64, Relaxed);
    let told = |ready: usize| {
        progress.files.store(ready as u64, Relaxed);
        *progress.now.lock().unwrap() = files[ready].file_name().unwrap_or_default().to_string_lossy().into_owned();
        !cancel.is()
    };
    for kept in havan_shell::recycle(&files, &told) {
        let (path, why) = match kept {
            Kept::NoBin(p) => (p, Why { kind: "nobin", text: String::new() }),
            Kept::Failed(p, e) => (p, Why::from(&e)),
        };
        report.failed.push(Failed { name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(), why });
    }
    let gone: Vec<PathBuf> = files.into_iter().filter(|f| !havan_core::names::exists(f)).collect();
    report.files = gone.len() as u64;
    report.undo = (!gone.is_empty()).then_some(Undo::Binned(gone));
    (report, if worker.cancel.is() { Err(Error::Cancelled) } else { Ok(()) })
}

/// Takes back the last thing that was done.
pub fn take_back(worker: Worker, undo: Undo) -> (Report, Result<(), Error>) {
    match undo {
        Undo::Moved(pairs) => {
            let (mut report, result) = worker.take_back(&pairs);
            report.undo = None;
            (report, result)
        }
        // whatever the bin does not take stays, and is told about
        Undo::Made(made) => {
            let (mut report, result) = recycle(&worker, made.into_iter().filter(|p| havan_core::names::exists(p)).collect());
            report.undo = None;
            (report, result)
        }
        Undo::Binned(paths) => {
            // of several with one name the last to come is meant
            let mut there = havan_shell::bin_list();
            there.sort_by_key(|b| b.gone);
            let key = |p: &std::path::Path| if cfg!(windows) { p.to_string_lossy().to_lowercase() } else { p.to_string_lossy().into_owned() };
            let there: HashMap<String, _> = there.into_iter().map(|b| (key(&PathBuf::from(&b.from).join(&b.name)), b)).collect();
            let what: Vec<_> = paths.iter().filter_map(|p| there.get(&key(p)).cloned()).collect();
            let failed = havan_shell::bin_restore(&what);
            let mut report = Report { made: paths.into_iter().filter(|p| havan_core::names::exists(p)).collect(), ..Default::default() };
            report.failed = failed.into_iter().map(|(name, e)| havan_core::work::Failed { name, why: (&e).into() }).collect();
            (report, Ok(()))
        }
    }
}
