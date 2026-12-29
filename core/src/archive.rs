//! Archives as folders: finds out what a file is, goes through the wrappings
//! (a TAR in a GZ, a disk in an image), asks for passwords and takes files out.

use crate::seven::{self, library, prop, Cancel, Error, Handle, Opening, Outcome, Passwords, Receiver, Reins, Source, Step, Stream, Tick, Volumes};
use crate::spool::Spool;
use crate::tree::{self, Node, Tree, ROOT};
use crate::{extra, pack, rar, retro, zip_names};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Asked for a password; told whether the last one did not fit.
pub type Ask = Arc<dyn Fn(bool) -> Option<String> + Send + Sync>;

/// What long work with an archive needs from whoever wants it.
#[derive(Clone)]
pub struct Access {
    pub ask: Ask,
    pub tick: Tick,
    pub cancel: Cancel,
}

impl Default for Access {
    fn default() -> Self {
        Self { ask: Arc::new(|_| None), tick: Arc::new(|_, _| true), cancel: Cancel::default() }
    }
}

const HEAD: usize = (1 << 16) + 4096;
const DEEPEST: usize = 12;

// -------------------------------------------------------------------- layers

enum Origin {
    Disk(PathBuf),
    /// Unpacked to memory or a temporary file.
    Spool(Spool),
    /// Readable right where it is, inside of another archive.
    Inner(Arc<Layer>, u32),
}

/// One archive of those that are wrapped into each other.
struct Layer {
    origin: Origin,
    /// Its file name, to guess what is inside when nothing else tells.
    name: String,
    /// A compact disc copied with everything that only a drive needs.
    raw_disc: bool,
    format: usize,
    start: u64,
    secret: Mutex<Option<String>>,
    /// Open and not in use.
    idle: Mutex<Vec<Opened>>,
}

struct Opened {
    // in this order: what stands on something goes first
    handle: Handle,
    failure: seven::Failure,
    reins: Reins,
    _below: Option<Box<Lease>>,
}

/// An open layer lent to one piece of work.
struct Lease {
    layer: Arc<Layer>,
    opened: Option<Opened>,
}

impl std::ops::Deref for Lease {
    type Target = Opened;
    fn deref(&self) -> &Opened {
        self.opened.as_ref().unwrap()
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        let opened = self.opened.take().unwrap();
        opened.reins.hand(Cancel::default());
        let mut idle = self.layer.idle.lock().unwrap();
        if idle.is_empty() {
            idle.push(opened);
        }
    }
}

impl Origin {
    fn source(&self, access: &Access) -> Result<(Box<dyn Source>, Option<Box<Lease>>), Error> {
        Ok(match self {
            Self::Disk(path) => (Box::new(File::open(path)?), None),
            Self::Spool(spool) => (Box::new(spool.reader()), None),
            Self::Inner(layer, index) => {
                let lease = layer.lease(access)?;
                let stream = lease.handle.stream(*index).ok_or(Error::Engine(0))?;
                (Box::new(stream), Some(Box::new(lease)))
            }
        })
    }
}

impl Layer {
    fn lease(self: &Arc<Self>, access: &Access) -> Result<Lease, Error> {
        let idle = self.idle.lock().unwrap().pop();
        let opened = match idle {
            Some(opened) => opened,
            None => self.open(self.format, self.start, access)?.ok_or(Error::NotArchive)?,
        };
        opened.reins.hand(access.cancel.clone());
        opened.failure.lock().unwrap().take();
        Ok(Lease { layer: self.clone(), opened: Some(opened) })
    }

    fn open(&self, format: usize, start: u64, access: &Access) -> Result<Option<Opened>, Error> {
        let mut wrong = false;
        loop {
            let (source, below) = self.origin.source(access)?;
            let source: Box<dyn Source> = if self.raw_disc {
                extra::RawDisc::find(&head(&mut *{ self.origin.source(access)?.0 })?, source).map_err(|_| Error::NotArchive).map(Box::new)?
            } else {
                source
            };
            let reins = Reins::default();
            reins.hand(access.cancel.clone());
            let (stream, failure) = Stream::new(source, reins.clone());
            let volumes = match &self.origin {
                Origin::Disk(path) => Some(Volumes::Beside { folder: path.parent().unwrap_or(Path::new("")).into(), name: self.name.clone() }),
                _ => None,
            };
            let (passwords, given) = self.passwords(&access.ask, wrong);
            let opened = library()?.open(format, start, &stream, &Opening { passwords, volumes, reins: reins.clone() });
            wrong = match opened {
                // some formats open even with a wrong password, and are empty then
                Ok(Some(handle)) if handle.is_locked() && handle.about(prop::ERROR_FLAGS).number().unwrap_or(0) & 4 != 0 => true,
                Ok(Some(handle)) => {
                    if let Some(p) = given.lock().unwrap().take() {
                        *self.secret.lock().unwrap() = Some(p);
                    }
                    return Ok(Some(Opened { handle, failure, reins, _below: below }));
                }
                Err(Error::Password { wrong: true }) => true,
                Err(Error::Password { wrong: false }) => return Err(Error::Cancelled),
                Err(e) => return Err(failure.lock().unwrap().take().map_or(e, Error::Disk)),
                Ok(None) => return Ok(None),
            };
            *self.secret.lock().unwrap() = None;
        }
    }

    /// Gives what is known, or asks and shows what was answered.
    fn passwords(&self, ask: &Ask, wrong: bool) -> (Passwords, Arc<Mutex<Option<String>>>) {
        let (known, ask) = (self.secret.lock().unwrap().clone(), ask.clone());
        let given = Arc::new(Mutex::new(None));
        let to = given.clone();
        let passwords: Passwords = Arc::new(move || {
            if known.is_some() {
                return known.clone();
            }
            let mut to = to.lock().unwrap();
            if to.is_none() {
                *to = ask(wrong);
            }
            to.clone()
        });
        (passwords, given)
    }

    /// Finds out what this is and opens it; `None` when nobody knows.
    fn detect(origin: Origin, name: &str, access: &Access) -> Result<Option<Arc<Self>>, Error> {
        let (mut source, below) = origin.source(access)?;
        let start = head(&mut *source)?;
        let mut tail = vec![0; 512];
        let size = source.seek(SeekFrom::End(0))?;
        if size >= 512 {
            source.seek(SeekFrom::End(-512))?;
            source.read_exact(&mut tail)?;
        }
        let raw_disc = extra::RawDisc::find(&start, &mut *source).is_ok();
        drop((source, below));
        let library = library()?;
        let mut layer =
            Self { origin, name: name.into(), raw_disc, format: 0, start: 0, secret: Mutex::default(), idle: Mutex::default() };
        let guesses = if raw_disc {
            ["Iso", "Udf"].iter().filter_map(|n| library.format(n)).map(|i| (i, 0)).collect()
        } else {
            library.guesses(&start, &tail, &extension(name))
        };
        let mut second = None;
        for (format, start) in guesses {
            let Some(opened) = layer.open(format, start, access)? else { continue };
            let flags = opened.handle.about(prop::ERROR_FLAGS).number().unwrap_or(0);
            let good = flags & 1 == 0 && (opened.handle.count() > 0 || flags == 0);
            if good {
                (layer.format, layer.start, layer.idle) = (format, start, Mutex::new(vec![opened]));
                return Ok(Some(Arc::new(layer)));
            }
            second.get_or_insert((format, start, opened));
        }
        // damaged, but still better than nothing
        Ok(second.filter(|s| s.2.handle.count() > 0).map(|(format, start, opened)| {
            (layer.format, layer.start, layer.idle) = (format, start, Mutex::new(vec![opened]));
            Arc::new(layer)
        }))
    }

    /// The file inside that is what this archive is all about, when there is one.
    fn heart(self: &Arc<Self>, access: &Access) -> Result<Option<(u32, String)>, Error> {
        let lease = self.lease(access)?;
        let format = &library()?.formats[self.format];
        let count = lease.handle.count();
        if let Some(index) = lease.handle.about(prop::MAIN_SUBFILE).number().filter(|i| *i < count as u64) {
            let index = index as u32;
            return Ok(Some((index, lease.handle.get(index, prop::PATH).text().filter(|p| !p.is_empty()).unwrap_or_else(|| inner_name(&self.name)))));
        }
        let own = lease.handle.get(0, prop::PATH).text().filter(|p| !p.is_empty());
        if count != 1 || !(format.wraps || own.is_none()) {
            return Ok(None);
        }
        let name = own.unwrap_or_else(|| inner_name(&self.name));
        if extension(&name) == "tar" || extension(&name) == "cpio" {
            return Ok(Some((0, name)));
        }
        // the name does not say, but the first bytes may
        drop(lease);
        let first = self.bytes(0, 512, access)?;
        let is_tar = first.len() == 512 && first[257..].starts_with(b"ustar");
        let is_cpio = first.starts_with(b"070701") || first.starts_with(b"070707");
        Ok((is_tar || is_cpio).then_some((0, name)))
    }

    /// The beginning of a file.
    fn bytes(self: &Arc<Self>, index: u32, most: usize, access: &Access) -> Result<Vec<u8>, Error> {
        struct Few(Arc<Mutex<Vec<u8>>>, usize);
        impl Write for Few {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                let mut to = self.0.lock().unwrap();
                let n = data.len().min(self.1 - to.len());
                to.extend(&data[..n]);
                if to.len() == self.1 { Err(io::ErrorKind::StorageFull.into()) } else { Ok(data.len()) }
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let done = self.take_out(&[index], Arc::new(Mutex::new(One(Some(Box::new(Few(bytes.clone(), most))), Outcome::Good))), access);
        match done {
            Err(Error::Disk(e)) if e.kind() == io::ErrorKind::StorageFull => {}
            Err(e @ (Error::Cancelled | Error::Password { .. })) => return Err(e),
            _ => {}
        }
        let bytes = std::mem::take(&mut *bytes.lock().unwrap());
        Ok(bytes)
    }

    /// A file inside as something that can be read from any place.
    fn inner(self: &Arc<Self>, index: u32, access: &Access) -> Result<Origin, Error> {
        {
            let lease = self.lease(access)?;
            if lease.handle.stream(index).is_some_and(|mut s| s.seek(SeekFrom::End(0)).is_ok_and(|n| Some(n) == lease.handle.get(index, prop::SIZE).number())) {
                return Ok(Origin::Inner(self.clone(), index));
            }
        }
        let spool = Spool::default();
        let one = Arc::new(Mutex::new(One(Some(Box::new(spool.clone())), Outcome::Good)));
        self.take_out(&[index], one.clone(), access)?;
        let outcome = one.lock().unwrap().1;
        match outcome {
            Outcome::Unsupported => Err(Error::Engine(0)),
            _ => Ok(Origin::Spool(spool)),
        }
    }

    /// Takes files out by their numbers, in ascending order. When the first
    /// locked one comes out spoilt, the password is asked for again.
    fn take_out(self: &Arc<Self>, which: &[u32], receiver: Arc<Mutex<dyn Taker>>, access: &Access) -> Result<(), Error> {
        let lease = self.lease(access)?;
        let mut left = which;
        let mut refused = None;
        let mut trust = Trust::None;
        loop {
            let (passwords, given) = self.passwords(&access.ask, refused.is_some());
            let locked = left.iter().filter(|i| lease.handle.get(**i, prop::ENCRYPTED).yes()).copied().collect();
            let guard = Arc::new(Mutex::new(Guard { to: receiver.clone(), locked, trust, failed: None }));
            let result = lease.handle.extract(Some(left), false, guard.clone(), passwords, access.tick.clone());
            if let Some(new) = given.lock().unwrap().take() {
                *self.secret.lock().unwrap() = Some(new);
            }
            let Some(failed) = guard.lock().unwrap().failed else {
                return result.map_err(|e| lease.failure.lock().unwrap().take().map_or(e, Error::Disk));
            };
            left = &left[left.binary_search(&failed).unwrap_or(0)..];
            let used = self.secret.lock().unwrap().clone();
            if refused == Some(used.clone()) {
                // the same answer again: the file is damaged, not the password wrong
                trust = Trust::Blind;
            } else {
                *self.secret.lock().unwrap() = None;
                refused = Some(used);
                trust = Trust::None;
            }
        }
    }
}

/// Like a receiver, but some files may come a second time.
pub trait Taker: Receiver {
    fn again(&mut self, index: u32);
}

/// How sure it is that the password fits.
#[derive(Clone, Copy, PartialEq)]
enum Trust {
    /// Any spoilt file may be the fault of the password.
    None,
    /// A locked file came out well.
    Proven,
    /// Nothing better will be given.
    Blind,
}

struct Guard {
    to: Arc<Mutex<dyn Taker>>,
    locked: Vec<u32>,
    trust: Trust,
    failed: Option<u32>,
}

impl Receiver for Guard {
    fn item(&mut self, index: u32) -> Step {
        self.to.lock().unwrap().item(index)
    }
    fn done(&mut self, index: u32, outcome: Outcome, written: bool) -> bool {
        if self.trust != Trust::Blind && self.locked.binary_search(&index).is_ok() {
            let spoilt = outcome == Outcome::WrongPassword || (outcome == Outcome::Damaged && self.trust == Trust::None);
            if spoilt {
                self.failed = Some(index);
                self.to.lock().unwrap().again(index);
                return false;
            }
            // what is only skipped proves nothing
            if written && outcome == Outcome::Good {
                self.trust = Trust::Proven;
            }
        }
        self.to.lock().unwrap().done(index, outcome, written)
    }
}

/// Takes a single file.
struct One(Option<Box<dyn Write + Send>>, Outcome);

impl Receiver for One {
    fn item(&mut self, _: u32) -> Step {
        self.0.take().map_or(Step::Skip, Step::Write)
    }
    fn done(&mut self, _: u32, outcome: Outcome, _: bool) -> bool {
        self.1 = outcome;
        true
    }
}
impl Taker for One {
    fn again(&mut self, _: u32) {}
}

fn head(from: &mut dyn Source) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    from.seek(SeekFrom::Start(0))?;
    from.take(HEAD as u64).read_to_end(&mut head)?;
    Ok(head)
}

pub fn extension(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// `letters.tgz` holds `letters.tar`.
pub fn inner_name(name: &str) -> String {
    let Some((stem, ext)) = name.rsplit_once('.').filter(|(s, _)| !s.is_empty()) else { return format!("{name}~") };
    match ext.to_ascii_lowercase().as_str() {
        "tgz" | "tpz" | "taz" | "tbz" | "tbz2" | "txz" | "tlz" | "tzst" | "tbr" | "tlz4" => format!("{stem}.tar"),
        "cpgz" => format!("{stem}.cpio"),
        "svgz" => format!("{stem}.svg"),
        _ => stem.into(),
    }
}

// -------------------------------------------------------------------- the archive

pub struct Archive {
    layers: Vec<Arc<Layer>>,
    pub tree: Tree,
    /// Something is wrong with it, although it could be opened.
    pub hurt: bool,
    pub comment: Option<String>,
    /// The only format here that is not asked for by name: what 7-Zip calls it.
    pub format: String,
    /// A RAR that has to stay as it is, for one of many reasons.
    settled: bool,
}

impl Archive {
    pub fn open(path: &Path, access: &Access) -> Result<Arc<Self>, Error> {
        let path = first_volume(path);
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Self::build(Origin::Disk(path), &name, access)
    }

    /// Opens an archive that lies in this one.
    pub fn enter(&self, node: u32, access: &Access) -> Result<Arc<Self>, Error> {
        let node = self.tree.get(node);
        let index = node.index.filter(|_| !node.dir).ok_or(Error::NotArchive)?;
        Self::build(self.top().inner(index, access)?, &node.name, access)
    }

    fn top(&self) -> &Arc<Layer> {
        self.layers.last().unwrap()
    }

    fn build(origin: Origin, name: &str, access: &Access) -> Result<Arc<Self>, Error> {
        let mut layers: Vec<Arc<Layer>> = Vec::new();
        let mut next = Some((origin, name.to_string()));
        while let Some((origin, name)) = next.take() {
            let (origin, name) = unwrap(origin, name, access)?;
            let layer = match Layer::detect(origin, &name, access) {
                Ok(Some(layer)) => layer,
                // what cannot be opened is shown as a file of the layer around it
                Ok(None) if layers.is_empty() => return Err(Error::NotArchive),
                Ok(None) => break,
                Err(e) => return Err(e),
            };
            if layers.len() < DEEPEST {
                if let Some((index, name)) = layer.heart(access)? {
                    next = layer.inner(index, access).ok().map(|o| (o, name));
                    if access.cancel.is() {
                        return Err(Error::Cancelled);
                    }
                }
            }
            layers.push(layer);
        }
        let top = layers.last().unwrap();
        let lease = top.lease(access)?;
        let format = &library()?.formats[top.format];
        let named = match (&top.origin, format.name.as_str()) {
            (origin, "zip") => old_names(origin, &lease.handle, access),
            _ => Vec::new(),
        };
        let tree = Tree::read(&lease.handle, &named, &inner_name(&top.name));
        let hurt = lease.handle.about(prop::ERROR_FLAGS).number().unwrap_or(0) != 0;
        let comment = layers.iter().find_map(|l| tree::text(l.lease(access).ok()?.handle.about(prop::COMMENT)));
        drop(lease);
        let settled = match &top.origin {
            Origin::Disk(path) if format.name == pack::RAR => !rar::may_change(path, top.secret.lock().unwrap().as_deref()),
            _ => false,
        };
        Ok(Arc::new(Self { format: format.name.clone(), tree, hurt, comment, settled, layers }))
    }

    /// Hands over the files among `nodes`; folders are only names here.
    pub fn take_out(&self, nodes: &[u32], sink: Arc<Mutex<dyn Sink>>, access: &Access) -> Result<(), Error> {
        let mut which: Vec<u32> = nodes.iter().map(|n| self.tree.get(*n)).filter(|n| !n.dir).filter_map(|n| n.index).collect();
        which.sort_unstable();
        which.dedup();
        if which.is_empty() {
            return Ok(());
        }
        let by_index = nodes.iter().filter_map(|n| Some((self.tree.get(*n).index?, *n))).collect();
        self.top().take_out(&which, Arc::new(Mutex::new(ByNode { by_index, sink })), access)
    }

    /// One file, wherever it fits.
    pub fn read(&self, node: u32, access: &Access) -> Result<Spool, Error> {
        let index = self.tree.get(node).index.ok_or(Error::NotArchive)?;
        let spool = Spool::default();
        let one = Arc::new(Mutex::new(One(Some(Box::new(spool.clone())), Outcome::Good)));
        self.top().take_out(&[index], one.clone(), access)?;
        let outcome = one.lock().unwrap().1;
        match outcome {
            Outcome::Unsupported => Err(Error::Engine(0)),
            Outcome::WrongPassword => Err(Error::Password { wrong: true }),
            _ => Ok(spool),
        }
    }

    /// The beginning of one file.
    pub fn peek(&self, node: u32, most: usize, access: &Access) -> Result<Vec<u8>, Error> {
        let index = self.tree.get(node).index.ok_or(Error::NotArchive)?;
        self.top().bytes(index, most, access)
    }

    /// Can files be added to it and taken away: a plain ZIP, RAR, 7z or TAR on a disk.
    pub fn file_to_change(&self) -> Option<&Path> {
        let Origin::Disk(path) = &self.layers[0].origin else { return None };
        let ext = extension(&self.layers[0].name);
        let several = (!ext.is_empty() && ext.bytes().all(|b| b.is_ascii_digit())) || path.with_extension("z01").exists();
        let ok = self.layers.len() == 1 && matches!(self.format.as_str(), "zip" | "7z" | "tar" | "wim" | pack::RAR) && self.top().start == 0;
        (ok && !several && !self.hurt && !self.settled).then_some(path)
    }

    /// Lets work with the open archive itself, for writing its next version.
    pub fn with_handle<T>(&self, access: &Access, work: impl FnOnce(&Handle, usize) -> Result<T, Error>) -> Result<T, Error> {
        let lease = self.top().lease(access)?;
        work(&lease.handle, self.top().format)
    }

    pub fn secret(&self) -> Option<String> {
        self.layers.iter().rev().find_map(|l| l.secret.lock().unwrap().clone())
    }

    /// Closes the files, so that others can have them; they open again when needed.
    pub fn relax(&self) {
        for layer in self.layers.iter().rev() {
            let idle = std::mem::take(&mut *layer.idle.lock().unwrap());
            drop(idle);
        }
    }

    /// Checks every file, telling about each one that is not whole.
    pub fn test(&self, access: &Access) -> Result<Vec<(u32, Outcome)>, Error> {
        struct Tester(Vec<(u32, Outcome)>);
        impl Sink for Tester {
            fn file(&mut self, _: u32) -> Step {
                Step::Write(Box::new(io::sink()))
            }
            fn done(&mut self, node: u32, outcome: Outcome, _: bool) -> bool {
                if outcome != Outcome::Good {
                    self.0.push((node, outcome));
                }
                true
            }
            fn again(&mut self, _: u32) {}
        }
        let tester = Arc::new(Mutex::new(Tester(Vec::new())));
        self.take_out(&self.tree.under(ROOT), tester.clone(), access)?;
        let bad = std::mem::take(&mut tester.lock().unwrap().0);
        Ok(bad)
    }
}

/// Decides where every file goes and hears how it went; speaks of places in the
/// tree.
pub trait Sink: Send {
    fn file(&mut self, node: u32) -> Step;
    fn done(&mut self, node: u32, outcome: Outcome, written: bool) -> bool;
    /// The password was wrong: throw away what came, it will come again.
    fn again(&mut self, node: u32);
}

struct ByNode {
    by_index: std::collections::HashMap<u32, u32>,
    sink: Arc<Mutex<dyn Sink>>,
}

impl Receiver for ByNode {
    fn item(&mut self, index: u32) -> Step {
        self.by_index.get(&index).map_or(Step::Skip, |n| self.sink.lock().unwrap().file(*n))
    }
    fn done(&mut self, index: u32, outcome: Outcome, written: bool) -> bool {
        self.by_index.get(&index).is_none_or(|n| self.sink.lock().unwrap().done(*n, outcome, written))
    }
}
impl Taker for ByNode {
    fn again(&mut self, index: u32) {
        if let Some(n) = self.by_index.get(&index) {
            self.sink.lock().unwrap().again(*n);
        }
    }
}

/// Takes off the wrappings 7-Zip does not know.
fn unwrap(origin: Origin, name: String, access: &Access) -> Result<(Origin, String), Error> {
    let (mut source, _below) = origin.source(access)?;
    let start = head(&mut *source)?;
    if let Some(kind) = retro::kind(&start, &extension(&name)) {
        let file = if let Origin::Disk(path) = &origin { Some(path.as_path()) } else { None };
        let spool = retro::unpack(kind, source, file, access)?;
        return if kind == retro::Kind::Lzo { alone(spool, name) } else { Ok((Origin::Spool(spool), name)) };
    }
    if start.starts_with(b"LZIP\x01") {
        let members = extra::lzip(&mut *source).map_err(|_| Error::NotArchive)?;
        let spool = Spool::default();
        for (dress, start, length) in members {
            let (from, _below) = origin.source(access)?;
            let part = extra::Dressed(io::Cursor::new(dress), extra::Window { from, start, length, at: 0 });
            let reins = Reins::default();
            reins.hand(access.cancel.clone());
            let (stream, _) = Stream::new(Box::new(part), reins.clone());
            let library = library()?;
            let format = library.format("lzma").ok_or(Error::NotArchive)?;
            let handle = library.open(format, 0, &stream, &Opening { passwords: Arc::new(|| None), volumes: None, reins })?.ok_or(Error::NotArchive)?;
            let one = Arc::new(Mutex::new(One(Some(Box::new(spool.clone())), Outcome::Good)));
            handle.extract(Some(&[0]), false, one, Arc::new(|| None), access.tick.clone())?;
        }
        return alone(spool, name);
    }
    match extra::unpack(&start, &extension(&name), source, &access.cancel) {
        None => Ok((origin, name)),
        Some(Ok(spool)) => alone(spool, name),
        Some(Err(_)) if access.cancel.is() => Err(Error::Cancelled),
        Some(Err(_)) => Err(Error::NotArchive),
    }
}

/// A file that is not an archive itself gets a TAR around it, so that everything
/// further on sees a folder with one file.
fn alone(spool: Spool, name: String) -> Result<(Origin, String), Error> {
    let inner = inner_name(&name);
    let mut first = Vec::new();
    spool.reader().take(512).read_to_end(&mut first)?;
    if extension(&inner) == "tar" || (first.len() == 512 && first[257..].starts_with(b"ustar")) {
        return Ok((Origin::Spool(spool), inner));
    }
    let size = spool.len()?;
    let mut tar = retro::Tar::default();
    tar.head(&inner, None, Some(size))?;
    io::copy(&mut spool.reader(), tar.body())?;
    tar.fill(size)?;
    Ok((Origin::Spool(tar.finish()?), inner))
}

/// Proper names for a ZIP that does not say what alphabet they are in.
fn old_names(origin: &Origin, handle: &Handle, access: &Access) -> Vec<Option<String>> {
    let Ok((mut source, _below)) = origin.source(access) else { return Vec::new() };
    let Some(names) = zip_names::doubtful(&mut *source) else { return Vec::new() };
    let same = names.len() == handle.count() as usize
        && names.iter().enumerate().all(|(i, n)| {
            let size = handle.get(i as u32, prop::SIZE).number().unwrap_or(0) as u32;
            size == n.size && handle.get(i as u32, prop::CRC).number().is_none_or(|c| c as u32 == n.crc)
        });
    if same { zip_names::read(&names) } else { Vec::new() }
}

/// An archive in several files begins with its first one.
pub fn first_volume(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let Some((stem, ext)) = name.rsplit_once('.') else { return path.into() };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let low = ext.to_ascii_lowercase();
    let first = if digits(ext) && ext.len() >= 3 {
        format!("{stem}.{:0>1$}", 1, ext.len())
    } else if low == "rar" || low == "exe" {
        match stem.rsplit_once('.') {
            Some((name, part)) if part.to_ascii_lowercase().strip_prefix("part").is_some_and(digits) => {
                format!("{name}.{}{:0>2$}.{ext}", &part[..4], 1, part.len() - 4)
            }
            _ => return path.into(),
        }
    } else if low.len() == 3 && digits(&low[1..]) {
        match &low[..1] {
            "r" => format!("{stem}.rar"),
            "z" => format!("{stem}.zip"),
            "a" => format!("{stem}.arj"),
            "c" => format!("{stem}.ace"),
            _ => return path.into(),
        }
    } else {
        return path.into();
    };
    let first = path.with_file_name(first);
    if first.exists() { first } else { path.into() }
}

// -------------------------------------------------------------------- ways through archives

/// Where a path leads.
pub enum Found {
    Disk(PathBuf),
    /// The file on the disk, the innermost archive, and the place in it.
    Inside { file: PathBuf, archive: Arc<Archive>, node: u32 },
}

#[derive(PartialEq, Clone, Debug)]
struct Key {
    file: PathBuf,
    stamp: (Option<SystemTime>, u64),
    inside: Vec<String>,
}

/// Remembers the archives that were opened last.
#[derive(Default)]
pub struct Archives(Mutex<Vec<(Key, Arc<Archive>)>>);

const REMEMBERED: usize = 8;

impl Archives {
    /// `as_folder` looks into an archive at the end of the path instead of
    /// taking it for a file.
    pub fn find(&self, path: &Path, as_folder: bool, access: &Access) -> Result<Found, Error> {
        loop {
            let before = crate::pack::swaps();
            match self.look_up(path, as_folder, access, before) {
                // perhaps the archive was not there because a new version of it was just coming
                Err(Error::Disk(_)) if before % 2 == 1 || crate::pack::swaps() != before => crate::pack::wait_for_swap(),
                other => return other,
            }
        }
    }

    /// `swaps` is how many there had been before the first look at the disk.
    fn look_up(&self, path: &Path, as_folder: bool, access: &Access, swaps: u64) -> Result<Found, Error> {
        let path = &crate::names::real(path);
        match std::fs::metadata(path) {
            Ok(m) if m.is_dir() || !as_folder => return Ok(Found::Disk(path.into())),
            // a link that leads nowhere is there all the same
            Err(_) if !as_folder && crate::names::exists(path) => return Ok(Found::Disk(path.into())),
            _ => {}
        }
        let file = path.ancestors().find(|p| p.exists()).filter(|p| p.is_file());
        let Some(file) = file else {
            return Err(Error::Disk(std::fs::metadata(path).err().unwrap_or(io::ErrorKind::NotFound.into())));
        };
        let rest: Vec<String> = path.strip_prefix(file).unwrap().iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let mut archive = self.open(file, &[], access, swaps, || Archive::open(file, access))?;
        let mut node = ROOT;
        for (i, name) in rest.iter().enumerate() {
            if !archive.tree.get(node).dir {
                let outer = archive.clone();
                archive = self.open(file, &rest[..i], access, swaps, || outer.enter(node, access))?;
                node = ROOT;
            }
            node = archive.tree.find(node, name).ok_or(io::Error::from(io::ErrorKind::NotFound))?;
        }
        if as_folder && !archive.tree.get(node).dir {
            let outer = archive.clone();
            archive = self.open(file, &rest, access, swaps, || outer.enter(node, access))?;
            node = ROOT;
        }
        Ok(Found::Inside { file: file.into(), archive, node })
    }

    fn open(&self, file: &Path, inside: &[String], access: &Access, swaps: u64, open: impl FnOnce() -> Result<Arc<Archive>, Error>) -> Result<Arc<Archive>, Error> {
        let about = std::fs::metadata(file)?;
        let key = Key { file: file.into(), stamp: (about.modified().ok(), about.len()), inside: inside.into() };
        let mut known = self.0.lock().unwrap();
        if let Some(i) = known.iter().position(|(k, _)| *k == key) {
            let found = known.remove(i);
            known.push(found.clone());
            return Ok(found.1);
        }
        drop(known);
        let archive = open()?;
        if access.cancel.is() {
            return Err(Error::Cancelled);
        }
        let mut known = self.0.lock().unwrap();
        // this may be the old version of an archive that was changed meanwhile. Its
        // date does not tell: clocks of disks are coarse, and changes are quick
        if swaps % 2 == 1 || crate::pack::swaps() != swaps {
            return Ok(archive);
        }
        known.retain(|(k, _)| k.file != key.file || k.stamp == key.stamp);
        known.push((key, archive.clone()));
        if known.len() > REMEMBERED {
            known.remove(0);
        }
        Ok(archive)
    }

    /// Lets go of everything at or below a path, which is about to change.
    pub fn forget(&self, path: &Path) {
        self.0.lock().unwrap().retain(|(k, _)| !k.file.starts_with(path));
    }

    /// Closes the files of all archives without forgetting what is in them.
    pub fn relax(&self) {
        self.0.lock().unwrap().iter().for_each(|(_, a)| a.relax());
    }
}

/// A list of what is in a folder of an archive.
pub fn children(archive: &Archive, node: u32) -> impl Iterator<Item = (u32, &Node)> {
    archive.tree.get(node).kids.iter().map(|k| (*k, archive.tree.get(*k)))
}
