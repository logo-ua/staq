//! Work with files that takes time: copying, moving, unpacking, packing,
//! deleting. Asks when it has to, tells how far it is, and leaves no halves.

use crate::archive::{Access, Archive, Archives, Found, Sink};
use crate::names;
use crate::pack::{self, unfinished, Change, Options};
use crate::seven::{system_time, Cancel, Error, Outcome, Step};
use crate::sys;
use crate::tree::ROOT;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// Added to the name of a file that came out of its archive damaged, in the
/// language of whoever will read it.
pub static DAMAGED: RwLock<&str> = RwLock::new("damaged");

// -------------------------------------------------------------------- questions

/// Whoever answers questions, usually the window.
pub trait Host: Send + Sync {
    fn password(&self, archive: &str, wrong: bool) -> Option<String>;
    fn clash(&self, clash: &Clash) -> Answer;
    fn trouble(&self, trouble: &Trouble) -> Reply;
}

#[derive(Debug, Clone, Serialize)]
pub struct Side {
    pub dir: bool,
    pub size: Option<u64>,
    pub time: Option<i64>,
}

/// Something with this name is there already.
#[derive(Debug, Clone, Serialize)]
pub struct Clash {
    pub name: String,
    pub folder: String,
    pub new: Side,
    pub old: Side,
    /// There may be more of them.
    pub many: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Choice {
    /// For two folders: put them together.
    Replace,
    Both,
    Skip,
    Stop,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Answer {
    pub choice: Choice,
    pub all: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Trouble {
    pub name: String,
    pub why: Why,
    pub many: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reply {
    Retry,
    Skip,
    SkipAll,
    Stop,
}

/// What went wrong, in one word for the window and in the words of the system.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Why {
    pub kind: &'static str,
    pub text: String,
}

impl From<&io::Error> for Why {
    fn from(e: &io::Error) -> Self {
        let kind = match e.raw_os_error().filter(|_| cfg!(windows)) {
            Some(2 | 3) => "missing",
            Some(5 | 1314) => "denied",
            Some(32 | 33 | 1224) => "busy",
            Some(39 | 112) => "full",
            Some(19) => "readonly",
            Some(15 | 21 | 55 | 433 | 1006 | 1112 | 1167) => "gone",
            Some(123 | 161 | 206) => "name",
            Some(223) => "big",
            Some(23 | 1117 | 1392 | 1393) => "broken",
            Some(225 | 226) => "virus",
            Some(51 | 53 | 54 | 59 | 64 | 65 | 67 | 121 | 1203 | 1222 | 1231) => "network",
            Some(145) => "notempty",
            Some(362..=404) => "cloud",
            _ => match e.kind() {
                io::ErrorKind::NotFound => "missing",
                io::ErrorKind::PermissionDenied => "denied",
                io::ErrorKind::StorageFull => "full",
                io::ErrorKind::ReadOnlyFilesystem => "readonly",
                io::ErrorKind::AlreadyExists => "exists",
                io::ErrorKind::DirectoryNotEmpty => "notempty",
                io::ErrorKind::InvalidFilename => "name",
                _ => "other",
            },
        };
        let text = e.to_string();
        Self { kind, text: text.split(" (os error").next().unwrap_or("").trim().into() }
    }
}

impl From<&Error> for Why {
    fn from(e: &Error) -> Self {
        let kind = match e {
            Error::Disk(e) => return e.into(),
            Error::Cancelled => "cancelled",
            Error::NotArchive => "notarchive",
            Error::Password { .. } => "password",
            Error::Memory => "memory",
            Error::Engine(_) => "archive",
            Error::Missing(_) => "engine",
            Error::Unsound => "unsound",
        };
        Self { kind, text: if let Error::Engine(c) = e { format!("{c:#x}") } else { String::new() } }
    }
}

// -------------------------------------------------------------------- how far it is

#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub files: AtomicU64,
    pub of: AtomicU64,
    pub now: Mutex<String>,
}

impl Progress {
    fn expect(&self, bytes: u64, files: u64) {
        self.total.fetch_add(bytes, Relaxed);
        self.of.fetch_add(files, Relaxed);
    }
    /// What will not be done after all.
    fn drop_weight(&self, bytes: u64, files: u64) {
        for (of, n) in [(&self.total, bytes), (&self.of, files)] {
            let _ = of.try_update(Relaxed, Relaxed, |t| Some(t.saturating_sub(n)));
        }
    }
    fn name(&self, name: &str) {
        name.clone_into(&mut self.now.lock().unwrap());
    }
}

/// How to take it back.
#[derive(Debug, Clone, PartialEq)]
pub enum Undo {
    /// Where it was and where it is.
    Moved(Vec<(PathBuf, PathBuf)>),
    /// Things that were not there before.
    Made(Vec<PathBuf>),
    /// Where the things in the bin were.
    Binned(Vec<PathBuf>),
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Report {
    /// What there is now that was not there before, to be shown.
    pub made: Vec<PathBuf>,
    pub failed: Vec<Failed>,
    /// Came out of an archive damaged.
    pub hurt: Vec<String>,
    pub skipped: u64,
    pub files: u64,
    #[serde(skip)]
    pub undo: Option<Undo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Failed {
    pub name: String,
    pub why: Why,
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy()).into_owned()
}

pub fn millis(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
}

fn side(about: &Metadata) -> Side {
    Side { dir: about.is_dir(), size: about.is_file().then_some(about.len()), time: about.modified().ok().map(millis) }
}

fn is_link(about: &Metadata) -> bool {
    about.file_type().is_symlink()
}

// -------------------------------------------------------------------- the worker

#[derive(Clone, Copy)]
struct Way {
    moving: bool,
    /// On the same disk, where moving takes no time.
    near: bool,
    note: bool,
    top: bool,
}

pub struct Worker {
    pub host: Arc<dyn Host>,
    pub archives: Arc<Archives>,
    pub progress: Arc<Progress>,
    pub cancel: Cancel,
    pub report: Report,
    files: Option<Choice>,
    folders: Option<Choice>,
    skip_all: bool,
    many: bool,
    moved: Vec<(PathBuf, PathBuf)>,
    /// Something was overwritten, which nothing brings back.
    lost: bool,
}

impl Worker {
    pub fn new(host: Arc<dyn Host>, archives: Arc<Archives>) -> Self {
        Self {
            host,
            archives,
            progress: Default::default(),
            cancel: Default::default(),
            report: Default::default(),
            files: None,
            folders: None,
            skip_all: false,
            many: false,
            moved: Vec::new(),
            lost: false,
        }
    }

    /// Answers every question about names that are taken in advance.
    pub fn always(&mut self, choice: Choice) {
        (self.files, self.folders) = (Some(choice), Some(choice));
    }

    /// For work with one archive; its ticks move the progress along by `share` bytes.
    fn access(&self, name: &str, share: u64) -> Access {
        let (host, name) = (self.host.clone(), name.to_string());
        let (progress, cancel) = (self.progress.clone(), self.cancel.clone());
        let before = progress.done.load(Relaxed);
        Access {
            ask: Arc::new(move |wrong| host.password(&name, wrong)),
            tick: Arc::new(move |done, total| {
                if share > 0 && total > 0 {
                    progress.done.store(before + (share as u128 * done.min(total) as u128 / total as u128) as u64, Relaxed);
                }
                !cancel.is()
            }),
            cancel: self.cancel.clone(),
        }
    }

    fn check(&self) -> Result<(), Error> {
        if self.cancel.is() { Err(Error::Cancelled) } else { Ok(()) }
    }

    /// True means try again, false means leave it.
    fn trouble(&mut self, path: &Path, e: &io::Error) -> Result<bool, Error> {
        if sys::is_cancelled(e) {
            return Err(Error::Cancelled);
        }
        self.check()?;
        let (name, why) = (name_of(path), Why::from(e));
        if !self.skip_all {
            match self.host.trouble(&Trouble { name: name.clone(), why: why.clone(), many: self.many }) {
                Reply::Retry => return Ok(true),
                Reply::Skip => {}
                Reply::SkipAll => self.skip_all = true,
                Reply::Stop => return Err(Error::Cancelled),
            }
        }
        self.report.failed.push(Failed { name, why });
        Ok(false)
    }

    /// Does something until it works or is given up; `None` when given up.
    fn insist<T>(&mut self, path: &Path, mut what: impl FnMut() -> io::Result<T>) -> Result<Option<T>, Error> {
        loop {
            match what() {
                Ok(done) => return Ok(Some(done)),
                Err(e) if self.trouble(path, &e)? => {}
                Err(_) => return Ok(None),
            }
        }
    }

    fn clash(&mut self, to: &Path, new: Side, old: Side) -> Result<Choice, Error> {
        self.check()?;
        let folders = new.dir && old.dir;
        if let Some(known) = if folders { self.folders } else { self.files } {
            // a file never takes the place of a folder
            if known != Choice::Replace || new.dir == old.dir {
                return Ok(known);
            }
        }
        let folder = to.parent().map(name_of).unwrap_or_default();
        let same = new.dir == old.dir;
        let answer = self.host.clash(&Clash { name: name_of(to), folder, new, old, many: self.many });
        if answer.choice == Choice::Stop {
            return Err(Error::Cancelled);
        }
        if answer.all {
            *(if folders { &mut self.folders } else { &mut self.files }) = Some(answer.choice);
        }
        Ok(if answer.choice == Choice::Replace && !same { Choice::Both } else { answer.choice })
    }

    fn done(mut self, undo: impl FnOnce(&Self) -> Option<Undo>) -> Report {
        let undo = undo(&self);
        self.report.undo = undo.filter(|_| !self.lost).filter(|u| match u {
            Undo::Moved(m) => !m.is_empty(),
            Undo::Made(m) | Undo::Binned(m) => !m.is_empty(),
        });
        self.report.files = self.progress.files.load(Relaxed);
        self.report
    }

    // ---------------------------------------------------------------- copying and moving

    /// Brings files into a folder; both may be in archives.
    pub fn bring(mut self, what: &[PathBuf], to: &Path, moving: bool) -> (Report, Result<(), Error>) {
        let result = self.bring_all(what, to, moving);
        let report = self.done(|w| {
            Some(if moving {
                Undo::Moved(w.moved.clone())
            } else {
                Undo::Made(w.moved.iter().map(|(_, is)| is.clone()).collect())
            })
        });
        (report, result)
    }

    fn bring_all(&mut self, what: &[PathBuf], to: &Path, moving: bool) -> Result<(), Error> {
        self.many = what.len() > 1;
        let mut disk = Vec::new();
        let mut inside: Vec<(PathBuf, Arc<Archive>, Vec<u32>)> = Vec::new();
        for path in what {
            match self.archives.clone().find(path, false, &self.access(&name_of(path), 0))? {
                Found::Disk(path) => disk.push(path),
                Found::Inside { file, archive, node } => match inside.iter_mut().find(|i| Arc::ptr_eq(&i.1, &archive)) {
                    Some(known) => known.2.push(node),
                    None => inside.push((file, archive, vec![node])),
                },
            }
        }
        match self.archives.clone().find(to, true, &self.access(&name_of(to), 0))? {
            Found::Disk(folder) => {
                self.bring_from_disk(&disk, &folder, moving)?;
                for (file, archive, nodes) in inside {
                    self.many |= nodes.iter().any(|n| archive.tree.get(*n).dir);
                    let roots = nodes.iter().map(|n| (*n, folder.join(names::safe(&archive.tree.get(*n).name)))).collect();
                    let before = self.report.failed.len() + self.report.hurt.len() + self.report.skipped as usize;
                    self.extract(&file, &archive, roots, true)?;
                    let whole = before == self.report.failed.len() + self.report.hurt.len() + self.report.skipped as usize;
                    if moving && whole {
                        self.change(&file, &archive, Change::Remove(&nodes))?;
                        self.lost = true;
                    }
                }
            }
            Found::Inside { file, archive, node } => {
                // what comes from one archive to another takes a way over the disk
                let between = tempfile::tempdir()?;
                for (from, other, nodes) in &inside {
                    let roots = nodes.iter().map(|n| (*n, between.path().join(names::safe(&other.tree.get(*n).name)))).collect();
                    self.extract(from, other, roots, false)?;
                }
                let more = fs::read_dir(between.path())?.flatten().map(|e| e.path());
                let all: Vec<PathBuf> = disk.iter().cloned().chain(more).collect();
                self.put_in(&file, &archive, node, &all)?;
                if moving && self.report.failed.is_empty() && self.report.skipped == 0 {
                    for path in &disk {
                        self.erase_one(path)?;
                    }
                    for (from, other, nodes) in &inside {
                        self.change(from, other, Change::Remove(nodes))?;
                    }
                }
                self.moved.clear();
                self.report.made = Vec::new();
            }
        }
        Ok(())
    }

    fn bring_from_disk(&mut self, what: &[PathBuf], folder: &Path, moving: bool) -> Result<(), Error> {
        let mut far = Vec::new();
        for path in what {
            // a folder cannot be put into itself; a link to it can
            if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) && sys::is_in(folder, path) {
                self.report.failed.push(Failed { name: name_of(path), why: Why { kind: "itself", text: String::new() } });
                continue;
            }
            far.push((path.clone(), moving && sys::same_disk(path.parent().unwrap_or(path), folder)));
        }
        let (mut bytes, mut files) = (0, 0);
        for (path, near) in &far {
            if *near {
                files += 1;
            } else {
                let (b, f) = self.weigh(path)?;
                (bytes, files) = (bytes + b, files + f);
            }
        }
        self.many |= files > 1;
        self.progress.expect(bytes, files);
        while let Some((free, _)) = sys::space(folder).filter(|(free, _)| *free < bytes) {
            let e = Trouble { name: String::new(), why: Why { kind: "space", text: format!("{bytes} {free}") }, many: false };
            match self.host.trouble(&e) {
                Reply::Retry => {}
                Reply::Skip | Reply::SkipAll => break,
                Reply::Stop => return Err(Error::Cancelled),
            }
        }
        for (path, near) in far {
            let to = folder.join(names::fit(path.file_name().unwrap_or_default()));
            if near {
                self.progress.files.fetch_add(1, Relaxed);
            }
            if let (_, Some(is)) = self.place(&path, to, Way { moving, near, note: true, top: true })? {
                self.report.made.push(is);
            }
        }
        Ok(())
    }

    /// Bytes and files in a folder, or in a file.
    fn weigh(&self, path: &Path) -> Result<(u64, u64), Error> {
        weigh(path, &self.cancel).ok_or(Error::Cancelled)
    }

    /// Puts one thing in its place. Returns whether the old one is gone, and
    /// where the new one is.
    /// `note` when it has to be remembered for taking it back, `top` when it was
    /// chosen by hand: only then it is asked whether to put folders together.
    fn place(&mut self, from: &Path, to: PathBuf, how: Way) -> Result<(bool, Option<PathBuf>), Error> {
        let Way { moving, near, note, top } = how;
        self.check()?;
        if moving {
            self.archives.forget(from);
        }
        let Some(about) = self.insist(from, || fs::symlink_metadata(from))? else { return Ok((false, None)) };
        self.progress.name(&name_of(from));
        let mut to = to;
        let mut replace = false;
        let old = fs::symlink_metadata(&to).ok();
        // under another name for the disk it would seem to be another file, and
        // would be deleted as the old one after taking its own place
        if from == to || old.is_some() && !(moving && near) && sys::same_file(from, &to) {
            if moving {
                return Ok((false, Some(to)));
            }
            to = free_near(&to, about.is_dir());
        } else if let Some(old) = old {
            // only the letters change their size: it is the same thing
            let same = moving && to.parent() == from.parent() && name_of(&to).to_lowercase() == name_of(from).to_lowercase();
            if !same {
                let merge = about.is_dir() && old.is_dir() && !is_link(&about);
                let choice = if merge && !top { Choice::Replace } else { self.clash(&to, side(&about), side(&old))? };
                match choice {
                    Choice::Skip | Choice::Stop => {
                        self.report.skipped += 1;
                        if !near {
                            let (bytes, files) = self.weigh(from)?;
                            self.progress.drop_weight(bytes, files);
                        }
                        return Ok((false, None));
                    }
                    Choice::Both => to = free_near(&to, about.is_dir()),
                    Choice::Replace if merge => return Ok((self.fill(from, &to, Way { note: true, top: false, ..how })?, Some(to))),
                    Choice::Replace => replace = true,
                }
            }
        }
        if moving && near {
            let done = if replace {
                clear_readonly(&to);
                self.insist(from, || fs::rename(from, &to))?
            } else {
                self.insist(from, || sys::move_new(from, &to))?
            };
            if done.is_none() {
                return Ok((false, None));
            }
        } else if about.is_dir() || is_link(&about) && from.is_dir() {
            if is_link(&about) {
                let Some(()) = self.insist(from, || copy_link(from, &to))? else { return Ok((false, None)) };
            } else {
                let Some(()) = self.insist(&to, || fs::create_dir(&to))? else { return Ok((false, None)) };
            }
            if note {
                self.moved.push((from.into(), to.clone()));
            }
            let empty = is_link(&about) || self.fill(from, &to, Way { note: false, top: false, ..how })?;
            let bits = sys::attributes(&about) & 7;
            if bits != 0 {
                let _ = sys::set_attributes(&to, bits | 0x10);
            }
            if let Ok(time) = about.modified() {
                let _ = sys::set_time(&to, true, time);
            }
            if is_link(&about) && moving {
                self.insist(from, || fs::remove_dir(from).or_else(|_| fs::remove_file(from)))?;
            }
            return Ok((empty, Some(to)));
        } else {
            if !self.copy(from, &to, replace)? {
                return Ok((false, None));
            }
            if moving && self.insist(from, || remove_file(from))?.is_none() {
                return Ok((false, Some(to)));
            }
        }
        if replace {
            self.lost = true;
        } else if note {
            self.moved.push((from.into(), to.clone()));
        }
        Ok((moving, Some(to)))
    }

    /// Brings everything in one folder into another that is there.
    fn fill(&mut self, from: &Path, to: &Path, how: Way) -> Result<bool, Error> {
        let Some(entries) = self.insist(from, || fs::read_dir(from)?.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>())? else {
            return Ok(false);
        };
        let mut empty = true;
        for name in entries {
            empty &= self.place(&names::below(from, &name), to.join(names::fit(&name)), how)?.0;
        }
        if how.moving && empty {
            let _ = sys::set_attributes(from, 0x10);
            empty = self.insist(from, || fs::remove_dir(from))?.is_some();
        }
        Ok(empty && how.moving)
    }

    fn copy(&mut self, from: &Path, to: &Path, replace: bool) -> Result<bool, Error> {
        let target = if replace { half(to) } else { to.to_path_buf() };
        loop {
            let before = self.progress.done.load(Relaxed);
            let (progress, cancel) = (self.progress.clone(), self.cancel.clone());
            let mut last = 0;
            let result = sys::copy_file(from, &target, &mut |done| {
                last = done;
                progress.done.store(before + done, Relaxed);
                !cancel.is()
            });
            let result = result.and_then(|_| {
                if replace {
                    clear_readonly(to);
                    fs::rename(&target, to).inspect_err(|_| drop(fs::remove_file(&target)))?;
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    let size = fs::metadata(to).map_or(last, |m| m.len());
                    self.progress.done.store(before + size, Relaxed);
                    self.progress.files.fetch_add(1, Relaxed);
                    return Ok(true);
                }
                Err(e) => {
                    self.progress.done.store(before, Relaxed);
                    if !self.trouble(from, &e)? {
                        // what will not come is not waited for
                        let size = fs::metadata(from).map_or(0, |m| m.len());
                        self.progress.drop_weight(size, 1);
                        return Ok(false);
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- deleting

    /// Deletes for good. In archives there is no other way.
    pub fn erase(mut self, what: &[PathBuf]) -> (Report, Result<(), Error>) {
        let result = self.erase_all(what);
        (self.done(|_| None), result)
    }

    fn erase_all(&mut self, what: &[PathBuf]) -> Result<(), Error> {
        self.many = what.len() > 1;
        let mut inside: Vec<(PathBuf, Arc<Archive>, Vec<u32>)> = Vec::new();
        let mut disk = Vec::new();
        for path in what {
            match self.archives.clone().find(path, false, &self.access(&name_of(path), 0))? {
                Found::Disk(path) => {
                    let (_, files) = self.weigh(&path)?;
                    self.progress.expect(0, files);
                    self.many |= files > 1;
                    disk.push(path);
                }
                Found::Inside { file, archive, node } => match inside.iter_mut().find(|i| Arc::ptr_eq(&i.1, &archive)) {
                    Some(known) => known.2.push(node),
                    None => inside.push((file, archive, vec![node])),
                },
            }
        }
        for path in disk {
            self.erase_one(&path)?;
        }
        for (file, archive, nodes) in inside {
            self.change(&file, &archive, Change::Remove(&nodes))?;
        }
        Ok(())
    }

    fn erase_one(&mut self, path: &Path) -> Result<bool, Error> {
        self.check()?;
        self.archives.forget(path);
        let Some(about) = self.insist(path, || fs::symlink_metadata(path))? else { return Ok(false) };
        self.progress.name(&name_of(path));
        if !about.is_dir() || is_link(&about) {
            // a link to a folder is not the folder
            let done = self.insist(path, || remove_file(path).or_else(|e| if is_link(&about) { fs::remove_dir(path) } else { Err(e) }))?;
            self.progress.files.fetch_add(1, Relaxed);
            return Ok(done.is_some());
        }
        let entries = self.insist(path, || fs::read_dir(path)?.map(|e| Ok(names::below(path, &e?.file_name()))).collect::<io::Result<Vec<_>>>())?;
        let Some(entries) = entries else {
            return Ok(false);
        };
        let mut empty = true;
        for entry in entries {
            empty &= self.erase_one(&entry)?;
        }
        if empty {
            let _ = sys::set_attributes(path, 0x10);
            empty = self.insist(path, || fs::remove_dir(path))?.is_some();
        }
        Ok(empty)
    }

    // ---------------------------------------------------------------- unpacking

    /// Unpacks archives beside themselves or into a folder. Several things get a
    /// folder of their own, one thing does not need it.
    pub fn unpack(mut self, what: &[PathBuf], to: Option<&Path>) -> (Report, Result<(), Error>) {
        let result = what.iter().try_for_each(|path| self.unpack_one(path, to));
        (self.done(|w| Some(Undo::Made(w.moved.iter().map(|(_, is)| is.clone()).collect()))), result)
    }

    fn unpack_one(&mut self, path: &Path, to: Option<&Path>) -> Result<(), Error> {
        let name = name_of(path);
        self.progress.name(&name);
        let found = self.archives.clone().find(path, true, &self.access(&name, 0));
        let (file, archive, node) = match found {
            Ok(Found::Inside { file, archive, node }) => (file, archive, node),
            Ok(Found::Disk(_)) => return Err(Error::NotArchive),
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(e) => {
                self.report.failed.push(Failed { name, why: (&e).into() });
                return Ok(());
            }
        };
        let folder = to.or(path.parent()).ok_or(Error::NotArchive)?;
        // an archive in an archive goes beside the outer one
        let folder = if to.is_none() && file != path { file.parent().unwrap_or(folder) } else { folder };
        if !folder.exists() {
            fs::create_dir_all(folder)?;
        }
        let top = &archive.tree.get(node).kids;
        let (made, roots) = match top[..] {
            // a folder of an archive comes out as it is
            _ if node != ROOT => {
                let to = names::free(folder, &names::safe(&name), true, names::exists);
                (to.clone(), vec![(node, to)])
            }
            [] => {
                self.report.failed.push(Failed { name, why: Why { kind: "empty", text: String::new() } });
                return Ok(());
            }
            [one] => {
                let node = archive.tree.get(one);
                let to = names::free(folder, &names::safe(&node.name), node.dir, names::exists);
                (to.clone(), vec![(one, to)])
            }
            _ => {
                let to = names::free(folder, &names::of_archive(&name), true, names::exists);
                fs::create_dir(&to)?;
                let roots = top.iter().map(|n| (*n, to.join(names::safe(&archive.tree.get(*n).name)))).collect();
                (to, roots)
            }
        };
        match self.extract(&file, &archive, roots, false) {
            Ok(()) => {
                // nothing at all came out
                if fs::remove_dir(&made).is_err() && names::exists(&made) {
                    self.moved.push((path.into(), made.clone()));
                    self.report.made.push(made);
                }
                Ok(())
            }
            Err(e) => {
                // half of an archive is of no use to anybody
                let _ = if made.is_dir() { fs::remove_dir_all(&made) } else { fs::remove_file(&made) };
                match e {
                    Error::Cancelled | Error::Disk(_) => Err(e),
                    e => {
                        self.report.failed.push(Failed { name, why: (&e).into() });
                        Ok(())
                    }
                }
            }
        }
    }

    /// Takes things out of an archive to the places they are given.
    fn extract(&mut self, file: &Path, archive: &Arc<Archive>, roots: Vec<(u32, PathBuf)>, note: bool) -> Result<(), Error> {
        let tree = &archive.tree;
        let mut plan: HashMap<u32, Goal> = HashMap::new();
        let mut folders: Vec<(PathBuf, u32)> = Vec::new();
        let mut taken: HashSet<String> = HashSet::new();
        // a stack, so that the depth of an archive does not matter
        let mut left: Vec<(u32, PathBuf, bool, bool)> = roots.into_iter().rev().map(|(n, p)| (n, p, true, note)).collect();
        while let Some((id, mut to, may_exist, note)) = left.pop() {
            self.check()?;
            let node = tree.get(id);
            let mut replace = false;
            let mut there = false;
            let new = Side { dir: node.dir, size: node.size.filter(|_| !node.dir), time: node.time };
            if !taken.insert(key(&to)) {
                // two names became one when they were made safe
                to = names::free(to.parent().unwrap(), &name_of(&to), node.dir, |p| taken.contains(&key(p)) || names::exists(p));
                taken.insert(key(&to));
            } else if let Some(old) = Some(&to).filter(|_| may_exist).and_then(|t| fs::symlink_metadata(t).ok()) {
                let merge = node.dir && old.is_dir();
                let choice = if merge && !note { Choice::Replace } else { self.clash(&to, new, side(&old))? };
                match choice {
                    Choice::Skip | Choice::Stop => {
                        self.report.skipped += 1;
                        continue;
                    }
                    Choice::Both => {
                        to = free_near(&to, node.dir);
                        taken.insert(key(&to));
                    }
                    Choice::Replace => (replace, there) = (!merge, merge),
                }
            }
            if note {
                self.report.made.push(to.clone());
                if replace {
                    self.lost = true;
                } else if !there {
                    self.moved.push((file.into(), to.clone()));
                }
            }
            if node.dir {
                if !there && self.insist(&to, || fs::create_dir(&to))?.is_none() {
                    continue;
                }
                left.extend(node.kids.iter().rev().map(|k| (*k, to.join(names::safe(&tree.get(*k).name)), there, false)));
                folders.push((to, id));
            } else {
                plan.insert(id, Goal { path: to, replace });
            }
        }
        let links: Vec<u32> = plan.keys().copied().filter(|n| tree.get(*n).link.is_some()).collect();
        let nodes: Vec<u32> = plan.keys().copied().filter(|n| tree.get(*n).link.is_none()).collect();
        let bytes = nodes.iter().filter_map(|n| tree.get(*n).size).sum::<u64>();
        self.progress.expect(bytes, nodes.len() as u64);
        self.many |= nodes.len() > 1;
        let before = self.progress.done.load(Relaxed);
        let access = self.access(&name_of(file), bytes);
        let unpacker = Arc::new(Mutex::new(Unpacker {
            archive: archive.clone(),
            plan,
            zone: sys::zone(file),
            progress: self.progress.clone(),
            now: None,
            hurt: Vec::new(),
            worker: std::mem::replace(self, Worker::new(self.host.clone(), self.archives.clone())),
            fatal: None,
        }));
        let result = archive.take_out(&nodes, unpacker.clone(), &access);
        // the worker was only lent
        let mut unpacker = unpacker.lock().unwrap();
        std::mem::swap(self, &mut unpacker.worker);
        unpacker.clean();
        self.report.hurt.append(&mut unpacker.hurt);
        if let Some(e) = unpacker.fatal.take() {
            return Err(e);
        }
        result?;
        self.progress.done.store(before + bytes, Relaxed);
        self.link(archive, &links, &unpacker.plan);
        for (folder, id) in folders.into_iter().rev() {
            if let Some(time) = tree.get(id).time {
                let _ = sys::set_time(&folder, true, system_time(time));
            }
        }
        Ok(())
    }

    /// Links are made last, and only to what came out of the same archive:
    /// otherwise a file could be led out of the folder through one.
    fn link(&mut self, archive: &Archive, links: &[u32], plan: &HashMap<u32, Goal>) {
        let tree = &archive.tree;
        for id in links {
            let (node, goal) = (tree.get(*id), &plan[id]);
            let link = node.link.as_ref().unwrap();
            let start = if link.hard { ROOT } else { node.parent };
            let target = link.to.split(['/', '\\']).try_fold(start, |at, part| match part {
                "" | "." => Some(at),
                ".." => Some(tree.get(at).parent),
                name => tree.find(at, name),
            });
            let source = target.filter(|t| t != id && !link.to.starts_with(['/', '\\'])).and_then(|t| plan.get(&t)).map(|g| &g.path);
            let made = source.is_some_and(|s| {
                if goal.replace {
                    let _ = fs::remove_file(&goal.path);
                }
                s.is_file() && (link.hard && fs::hard_link(s, &goal.path).is_ok() || fs::copy(s, &goal.path).is_ok())
            });
            if !made {
                self.report.failed.push(Failed { name: node.name.to_string(), why: Why { kind: "link", text: link.to.to_string() } });
            }
        }
    }

    // ---------------------------------------------------------------- archives

    /// Packs things into a new archive. Returns its first file.
    pub fn pack(mut self, what: &[PathBuf], folder: &Path, name: &str, options: &Options) -> (Report, Result<(), Error>) {
        let result = self.pack_all(what, folder, name, options);
        (self.done(|w| Some(Undo::Made(w.report.made.clone()))), result)
    }

    fn pack_all(&mut self, what: &[PathBuf], folder: &Path, name: &str, options: &Options) -> Result<(), Error> {
        let what: Vec<PathBuf> = what.iter().map(|p| names::real(p)).collect();
        let (mut bytes, mut files) = (0, 0);
        for path in &what {
            let (b, f) = self.weigh(path)?;
            (bytes, files) = (bytes + b, files + f);
        }
        self.progress.expect(bytes.max(1), files);
        let to = names::free(folder, &format!("{name}.{}", options.kind.extension()), false, |p| pack::is_taken(p, options.kind));
        self.progress.name(&name_of(&to));
        let (made, missed) = pack::create(&what, &to, options, &self.access(name, bytes.max(1)))?;
        self.missed(missed);
        self.report.made.extend(made);
        self.progress.files.store(files, Relaxed);
        Ok(())
    }

    fn missed(&mut self, missed: pack::Missed) {
        self.report.failed.extend(missed.into_iter().map(|(name, e)| Failed { name: name.rsplit('/').next().unwrap_or("").into(), why: (&e).into() }));
    }

    /// Puts files of the disk into a folder of an archive.
    fn put_in(&mut self, file: &Path, archive: &Arc<Archive>, to: u32, what: &[PathBuf]) -> Result<(), Error> {
        let mut files = Vec::new();
        for path in what {
            let name = name_of(path);
            let folder = fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
            if folder && sys::is_in(file, path) || sys::same_file(file, path) {
                self.report.failed.push(Failed { name, why: Why { kind: "itself", text: String::new() } });
                continue;
            }
            let about = fs::metadata(path)?;
            let mut inside = name.clone();
            if let Some(old) = archive.tree.find(to, &name).map(|n| archive.tree.get(n)) {
                let old = Side { dir: old.dir, size: old.size, time: old.time };
                match self.clash(&file.join(&name), side(&about), old)? {
                    Choice::Skip | Choice::Stop => {
                        self.report.skipped += 1;
                        continue;
                    }
                    Choice::Both => {
                        let free = names::free(Path::new(""), &name, about.is_dir(), |p| archive.tree.find(to, &p.to_string_lossy()).is_some());
                        inside = free.to_string_lossy().into_owned();
                    }
                    Choice::Replace => {}
                }
            }
            files.push((path.clone(), inside));
        }
        if files.is_empty() {
            return Ok(());
        }
        self.change(file, archive, Change::Add { files: &files, to })
    }

    /// Changes go one after another, and each begins with what the archive is by
    /// then: the numbers of files are not the same any more, but their paths are.
    fn change(&mut self, file: &Path, archive: &Arc<Archive>, what: Change) -> Result<(), Error> {
        static TURN: Mutex<()> = Mutex::new(());
        let share = fs::metadata(file).map_or(1, |m| m.len().max(1));
        self.progress.expect(share, 1);
        self.progress.name(&name_of(file));
        let access = self.access(&name_of(file), share);
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        self.check()?;
        let Found::Inside { archive: now, .. } = self.archives.find(file, true, &access)? else { return Err(Error::NotArchive) };
        let same = |id: u32| pack::locate(&now.tree, &archive.tree.path(id));
        let gone = || Error::Disk(io::ErrorKind::NotFound.into());
        let nodes: Vec<u32>;
        let what = match what {
            Change::Add { files, to } => Change::Add { files, to: same(to).ok_or_else(gone)? },
            Change::Remove(old) => {
                nodes = old.iter().filter_map(|n| same(*n)).collect();
                if nodes.is_empty() {
                    return Ok(());
                }
                Change::Remove(&nodes)
            }
            Change::Rename { node, name } => Change::Rename { node: same(node).ok_or_else(gone)?, name },
            Change::Folder { to, name } => Change::Folder { to: same(to).ok_or_else(gone)?, name },
        };
        let archives = self.archives.clone();
        let missed = pack::change(&now, what, &access, || archives.forget(file))?;
        self.missed(missed);
        Ok(())
    }

    /// Gives a new name, on the disk or in an archive. Returns the new path.
    pub fn rename(mut self, path: &Path, name: &str) -> (Report, Result<PathBuf, Error>) {
        let to = path.with_file_name(name);
        let result = (|| {
            if to == path {
                return Ok(());
            }
            match self.archives.clone().find(path, false, &self.access(&name_of(path), 0))? {
                Found::Disk(real) => {
                    self.archives.forget(path);
                    let same = name_of(path).to_lowercase() == name.to_lowercase();
                    if !same && names::exists(&to) {
                        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
                    }
                    sys::move_new(&real, &to)?;
                    self.moved.push((path.into(), to.clone()));
                    Ok(())
                }
                Found::Inside { file, archive, node } => {
                    let parent = archive.tree.get(node).parent;
                    if archive.tree.find(parent, name).is_some_and(|n| n != node) {
                        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
                    }
                    self.change(&file, &archive, Change::Rename { node, name })
                }
            }
        })();
        self.report.made = vec![to.clone()];
        (self.done(|w| Some(Undo::Moved(w.moved.clone()))), result.map(|_| to))
    }

    /// Makes an empty folder; the name is changed when it is taken.
    pub fn folder(mut self, parent: &Path, name: &str) -> (Report, Result<PathBuf, Error>) {
        let result = (|| match self.archives.clone().find(parent, true, &self.access(&name_of(parent), 0))? {
            Found::Disk(folder) => {
                let to = names::free(&folder, name, true, names::exists);
                fs::create_dir(&to)?;
                self.report.made.push(to.clone());
                Ok(to)
            }
            Found::Inside { file, archive, node } => {
                let free = names::free(Path::new(""), name, true, |p| archive.tree.find(node, &p.to_string_lossy()).is_some());
                self.change(&file, &archive, Change::Folder { to: node, name: &free.to_string_lossy() })?;
                let to = parent.join(free);
                self.report.made.push(to.clone());
                self.lost = true;
                Ok(to)
            }
        })();
        (self.done(|w| Some(Undo::Made(w.report.made.clone()))), result)
    }

    /// Checks whether archives are whole; damaged files are in the report.
    pub fn test(mut self, what: &[PathBuf]) -> (Report, Result<(), Error>) {
        let result = what.iter().try_for_each(|path| {
            let name = name_of(path);
            self.progress.name(&name);
            let Found::Inside { archive, .. } = self.archives.clone().find(path, true, &self.access(&name, 0))? else { return Err(Error::NotArchive) };
            let bytes = archive.tree.get(ROOT).size.unwrap_or(0).max(1);
            self.progress.expect(bytes, archive.tree.nodes.iter().filter(|n| !n.dir).count() as u64);
            let bad = archive.test(&self.access(&name, bytes))?;
            self.report.hurt.extend(bad.iter().map(|(n, _)| archive.tree.path(*n)));
            if archive.hurt && bad.is_empty() {
                self.report.hurt.push(name);
            }
            Ok(())
        });
        self.progress.files.store(self.progress.of.load(Relaxed), Relaxed);
        (self.done(|_| None), result)
    }

    // ---------------------------------------------------------------- taking back

    /// Moves things back where they were.
    pub fn take_back(mut self, pairs: &[(PathBuf, PathBuf)]) -> (Report, Result<(), Error>) {
        let result = pairs.iter().rev().try_for_each(|(was, is)| {
            let near = sys::same_disk(is, was.parent().unwrap_or(was));
            if let Some(folder) = was.parent() {
                fs::create_dir_all(folder)?;
            }
            let (bytes, files) = if near { (0, 1) } else { self.weigh(is)? };
            self.progress.expect(bytes, files);
            if let (_, Some(is)) = self.place(is, was.clone(), Way { moving: true, near, note: true, top: true })? {
                self.report.made.push(is);
            }
            Ok(())
        });
        (self.done(|_| None), result)
    }
}

/// Bytes and files; `None` when stopped. What cannot be read weighs nothing.
pub fn weigh(path: &Path, cancel: &Cancel) -> Option<(u64, u64)> {
    let Ok(about) = fs::symlink_metadata(path) else { return Some((0, 1)) };
    if !about.is_dir() || is_link(&about) {
        return Some((about.len(), 1));
    }
    let (mut bytes, mut files) = (0, 0);
    let mut left = vec![path.to_path_buf()];
    while let Some(folder) = left.pop() {
        if cancel.is() {
            return None;
        }
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            // the folder tells about its files, there is no need to open them
            match entry.metadata() {
                Ok(m) if m.is_dir() => left.push(names::below(&folder, &entry.file_name())),
                Ok(m) => (bytes, files) = (bytes + m.len(), files + 1),
                Err(_) => files += 1,
            }
        }
    }
    Some((bytes, files))
}

fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn free_near(to: &Path, dir: bool) -> PathBuf {
    names::free(to.parent().unwrap_or(Path::new("")), &name_of(to), dir, names::exists)
}

/// What a file is called until it is ready.
fn half(to: &Path) -> PathBuf {
    to.with_file_name(format!("{}{}", name_of(to).chars().take(200).collect::<String>(), unfinished()))
}

fn clear_readonly(path: &Path) {
    if let Ok(about) = fs::symlink_metadata(path) {
        let bits = sys::attributes(&about);
        if bits & 1 != 0 {
            let _ = sys::set_attributes(path, bits & !1 & 0x27);
        }
    }
}

fn remove_file(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|_| {
        clear_readonly(path);
        fs::remove_file(path)
    })
}

fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    let target = fs::read_link(from)?;
    #[cfg(windows)]
    return std::os::windows::fs::symlink_dir(target, to);
    #[cfg(not(windows))]
    std::os::unix::fs::symlink(target, to)
}

// -------------------------------------------------------------------- out of an archive

struct Goal {
    path: PathBuf,
    replace: bool,
}

struct Unpacker {
    archive: Arc<Archive>,
    plan: HashMap<u32, Goal>,
    /// Goes on every file that could do harm.
    zone: Option<Vec<u8>>,
    progress: Arc<Progress>,
    /// The file that is being written.
    now: Option<PathBuf>,
    hurt: Vec<String>,
    worker: Worker,
    fatal: Option<Error>,
}

struct Writer {
    file: File,
    time: Option<SystemTime>,
}

impl Write for Writer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.file.write(data)
    }
    /// Called once, when everything is written.
    fn flush(&mut self) -> io::Result<()> {
        if let Some(time) = self.time {
            let _ = self.file.set_modified(time);
        }
        Ok(())
    }
}

impl Unpacker {
    fn clean(&mut self) {
        if let Some(path) = self.now.take() {
            let _ = fs::remove_file(path);
        }
    }
}

impl Sink for Unpacker {
    fn file(&mut self, id: u32) -> Step {
        let node = self.archive.tree.get(id);
        self.progress.name(&node.name);
        let Some(goal) = self.plan.get(&id) else { return Step::Skip };
        let path = if goal.replace { half(&goal.path) } else { goal.path.clone() };
        match self.worker.insist(&goal.path, || File::create_new(&path)) {
            Ok(Some(file)) => {
                self.now = Some(path);
                Step::Write(Box::new(Writer { file, time: node.time.map(system_time) }))
            }
            Ok(None) => Step::Skip,
            Err(e) => {
                self.fatal = Some(e);
                Step::Stop
            }
        }
    }

    fn done(&mut self, id: u32, outcome: Outcome, written: bool) -> bool {
        self.progress.files.fetch_add(1, Relaxed);
        let node = self.archive.tree.get(id);
        let Some(path) = self.now.take().filter(|_| written) else {
            if outcome != Outcome::Good && self.plan.contains_key(&id) {
                self.hurt.push(node.name.to_string());
            }
            return true;
        };
        let goal = &self.plan[&id];
        if outcome != Outcome::Good {
            self.hurt.push(node.name.to_string());
            let empty = fs::metadata(&path).is_ok_and(|m| m.len() == 0);
            if empty || matches!(outcome, Outcome::Unsupported | Outcome::WrongPassword) {
                let _ = fs::remove_file(&path);
            } else {
                // part of a picture is better than none, but it must not pass for whole
                let name = name_of(&goal.path);
                let (stem, ext) = names::split(&name, false);
                let _ = sys::move_new(&path, &free_near(&goal.path.with_file_name(format!("{stem} ({}){ext}", DAMAGED.read().unwrap())), false));
            }
            return true;
        }
        if goal.replace {
            clear_readonly(&goal.path);
            if let Err(e) = fs::rename(&path, &goal.path) {
                let _ = fs::remove_file(&path);
                self.worker.report.failed.push(Failed { name: node.name.to_string(), why: (&e).into() });
                return true;
            }
        }
        if let Some(zone) = self.zone.as_ref().filter(|_| is_risky(&node.name)) {
            let _ = sys::set_zone(&goal.path, zone);
            // the mark is newer than the file, and must not make it look new
            if let Some(time) = node.time {
                let _ = sys::set_time(&goal.path, false, system_time(time));
            }
        }
        // the upper half belongs to Unix
        if let Some(bits) = node.attrib.filter(|a| a & 0x8000 == 0 && a & 7 != 0) {
            let _ = sys::set_attributes(&goal.path, bits & 0x27);
        }
        true
    }

    fn again(&mut self, _: u32) {
        self.clean();
    }
}

/// Files that can run something when they are opened.
fn is_risky(name: &str) -> bool {
    let ext = crate::archive::extension(name);
    [
        "exe", "msi", "msp", "msix", "appx", "com", "scr", "pif", "cpl", "dll", "ocx", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf",
        "wsh", "hta", "jar", "reg", "lnk", "url", "inf", "chm", "hlp", "gadget", "application", "settingcontent-ms", "library-ms", "iso", "img",
        "vhd", "vhdx", "zip", "rar", "7z", "cab", "tar", "gz", "xz", "bz2", "ace", "arj", "lzh", "doc", "docx", "docm", "dot", "dotm", "xls", "xlsx",
        "xlsm", "xlsb", "xlam", "ppt", "pptx", "pptm", "ppsm", "rtf", "one", "accdb", "mdb", "pub", "html", "htm", "mht", "svg", "xll", "pdf",
    ]
    .contains(&ext.as_str())
}
