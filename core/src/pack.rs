//! Making archives and changing them.

use crate::archive::{Access, Archive};
use crate::seven::{file_time, library, prop, Data, Error, Fresh, Line, Opening, Out, Outcome, Passwords, Reins, Setting, Step, Stream, Target, Volumes, Writing};
use crate::{names, rar};
use crate::tree::{Tree, ROOT};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, Metadata};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Zip,
    Rar,
    #[serde(rename = "7z")]
    Seven,
    Tar,
    #[serde(rename = "tar.gz")]
    TarGz,
    #[serde(rename = "tar.xz")]
    TarXz,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Rar => "rar",
            Self::Seven => "7z",
            Self::Tar => "tar",
            Self::TarGz => "tar.gz",
            Self::TarXz => "tar.xz",
        }
    }
}

/// What 7-Zip calls the kind of RAR that is written here; it only reads them.
pub const RAR: &str = "Rar5";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    None,
    Fast,
    Normal,
    Best,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    pub kind: Kind,
    pub level: Level,
    pub password: Option<String>,
    /// The names are secret too; only 7z and RAR can do it.
    #[serde(default)]
    pub hide: bool,
    /// Cut into files of this many bytes.
    pub part: Option<u64>,
}

impl Default for Options {
    fn default() -> Self {
        Self { kind: Kind::Zip, level: Level::Normal, password: None, hide: false, part: None }
    }
}

/// The end of the name of something that is not ready yet, never the same twice.
pub fn unfinished() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!("{}{:x}~", mark(), NEXT.fetch_add(1, Ordering::Relaxed))
}

fn mark() -> String {
    format!(".{:x}-", std::process::id())
}

fn is_unfinished(name: &str) -> bool {
    // volumes have a number after it
    name.trim_end_matches(|c: char| c.is_ascii_digit()).ends_with('~') && name.contains(&mark())
}

/// Files that could not be read and were left out.
pub type Missed = Vec<(String, io::Error)>;

/// Packs files and folders. The result appears under its name only when whole.
/// Returns its files, of which there are several when it is cut into volumes.
pub fn create(files: &[PathBuf], to: &Path, options: &Options, access: &Access) -> Result<(Vec<PathBuf>, Missed), Error> {
    let mut missed = Missed::new();
    let mut lines = Vec::new();
    for file in files {
        let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
        gather(file, name, &mut lines, &mut missed, access)?;
    }
    let folder = to.parent().unwrap_or(Path::new("."));
    let parts = Parts::new(folder, to, options.part)?;
    let result = match options.kind {
        Kind::Rar => write_rar(lines, options, &parts, access),
        _ => parts.target().map_err(Error::from).and_then(|to| write(lines, options, to, access)),
    };
    match result.and_then(|m| Ok((m, parts.finish(to, options.kind)?))) {
        Ok((more, made)) => {
            missed.extend(more);
            Ok((made, missed))
        }
        Err(e) => {
            parts.throw_away();
            Err(e)
        }
    }
}

fn write(lines: Vec<Line>, options: &Options, target: Box<dyn Target>, access: &Access) -> Result<Missed, Error> {
    let library = library()?;
    let format = |name| library.format(name).ok_or_else(|| Error::Missing(String::new()));
    let level = match options.level {
        Level::None => 0,
        Level::Fast => 3,
        Level::Normal => 5,
        Level::Best => 9,
    };
    let mut settings = vec![("x", Setting::Number(level))];
    let password = options.password.clone().filter(|p| !p.is_empty());
    let plain = |settings, password| Writing { lines: Vec::new(), settings, password, tick: access.tick.clone() };
    match options.kind {
        Kind::Zip => {
            settings.push(("cu", Setting::On)); // names that a Mac can read too
            if password.is_some() {
                settings.push(("em", Setting::Text("AES256")));
            }
            library.write(format("zip")?, None, Out::File(target), Writing { lines, ..plain(settings, password) })
        }
        Kind::Seven => {
            if password.is_some() && options.hide {
                settings.push(("he", Setting::On));
            }
            library.write(format("7z")?, None, Out::File(target), Writing { lines, ..plain(settings, password) })
        }
        Kind::Rar => Err(Error::Missing(String::new())), // 7-Zip only reads it
        Kind::Tar => library.write(format("tar")?, None, Out::File(target), Writing { lines, ..plain(vec![], None) }),
        Kind::TarGz | Kind::TarXz => {
            let outer = format(if options.kind == Kind::TarGz { "gzip" } else { "xz" })?;
            let tar = format("tar")?;
            let size = lines.iter().filter_map(|l| l.fresh.as_ref()).map(|f| f.size.next_multiple_of(512) + 512).sum::<u64>() + 1024;
            let (to, from) = pipe();
            std::thread::scope(|s| {
                let end = to.0.clone();
                let inner = s.spawn(move || {
                    let done = library.write(tar, None, Out::Pipe(Box::new(to)), Writing { lines, ..plain(vec![], None) });
                    if done.is_ok() {
                        let _ = end.send(None);
                    }
                    done
                });
                let one = Fresh { path: String::new(), dir: false, size, attrib: None, mtime: None, ctime: None, atime: None, data: Data::Pipe(Mutex::new(Some(Box::new(from)))) };
                // the bytes are counted where they are read, not here
                let cancel = access.cancel.clone();
                let job = Writing { lines: vec![Line { old: None, fresh: Some(one) }], settings, password: None, tick: std::sync::Arc::new(move |_, _| !cancel.is()) };
                let packed = library.write(outer, None, Out::File(target), job);
                // whoever failed first knows why
                let missed = inner.join().unwrap_or(Err(Error::Memory));
                match (missed, packed) {
                    (Ok(missed), Ok(_)) => Ok(missed),
                    (Err(Error::Disk(e)), packed) if e.kind() == io::ErrorKind::BrokenPipe => Err(packed.err().unwrap_or(Error::Disk(e))),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            })
        }
    }
}

/// Only a part of the way: from so many eighths on, and so many of them.
fn share(access: &Access, from: u64, of: u64) -> Access {
    let tick = access.tick.clone();
    Access { tick: std::sync::Arc::new(move |done, all| tick(all * from + done.min(all) * of, all * 8)), ..access.clone() }
}

fn write_rar(lines: Vec<Line>, options: &Options, parts: &Parts, access: &Access) -> Result<Missed, Error> {
    let files: Vec<Fresh> = lines.into_iter().filter_map(|l| l.fresh).collect();
    let (written, missed) = rar::write(&files, options, parts, &share(access, 0, 7))?;
    prove(parts, &options.password, &written, 0, &share(access, 7, 1))?;
    Ok(missed)
}

/// Reads a RAR back with 7-Zip, which has its own idea of what one is: an archive
/// that only its maker could open would be worth nothing. The first `old` files were
/// good before.
fn prove(parts: &Parts, password: &Option<String>, written: &rar::Written, old: usize, access: &Access) -> Result<(), Error> {
    let library = library()?;
    let files = parts.made.lock().unwrap().clone();
    let reins = Reins::default();
    reins.hand(access.cancel.clone());
    let (stream, failure) = Stream::new(Box::new(File::open(&files[0])?), reins.clone());
    let password = password.clone().filter(|p| !p.is_empty());
    let passwords: Passwords = std::sync::Arc::new(move || password.clone());
    let volumes = Some(Volumes::Known(files));
    let format = library.format(RAR).ok_or_else(|| Error::Missing(String::new()))?;
    let handle = library.open(format, 0, &stream, &Opening { passwords: passwords.clone(), volumes, reins });
    let handle = handle.map_err(|e| failure.lock().unwrap().take().map_or(e, Error::Disk))?.ok_or(Error::Unsound)?;
    let same = written.len() == handle.count() as usize
        && written.iter().zip(0..).all(|((_, size), i)| handle.get(i, prop::SIZE).number().unwrap_or(0) == *size);
    if !same {
        return Err(Error::Unsound);
    }
    let new: Vec<u32> = (old as u32..written.len() as u32).collect();
    let good = std::sync::Arc::new(Mutex::new(Proof(0)));
    if !new.is_empty() {
        handle.extract(Some(&new), true, good.clone(), passwords, access.tick.clone())?;
    }
    let good = good.lock().unwrap().0;
    if good == new.len() { Ok(()) } else { Err(Error::Unsound) }
}

/// Counts the files that came out whole.
struct Proof(usize);
impl crate::seven::Receiver for Proof {
    fn item(&mut self, _: u32) -> Step {
        Step::Write(Box::new(io::sink()))
    }
    fn done(&mut self, _: u32, outcome: Outcome, _: bool) -> bool {
        self.0 += (outcome == Outcome::Good) as usize;
        true
    }
}

/// Lists a file, or a folder with everything in it.
fn gather(file: &Path, inside: String, to: &mut Vec<Line>, missed: &mut Missed, access: &Access) -> Result<(), Error> {
    if access.cancel.is() {
        return Err(Error::Cancelled);
    }
    if is_unfinished(&inside) {
        return Ok(()); // the archive that is being made, seen by itself
    }
    let about = match fs::symlink_metadata(file).and_then(|m| if m.is_symlink() { fs::metadata(file) } else { Ok(m) }) {
        Ok(about) => about,
        Err(e) => {
            missed.push((inside, e));
            return Ok(());
        }
    };
    let link = fs::symlink_metadata(file).is_ok_and(|m| m.is_symlink());
    to.push(Line { old: None, fresh: Some(describe(file, inside.clone(), &about)) });
    // a folder that is only a link may lead in circles
    if about.is_dir() && !link {
        match fs::read_dir(file) {
            Ok(entries) => {
                let mut entries: Vec<_> = entries.flatten().map(|e| e.file_name()).collect();
                entries.sort();
                for name in entries {
                    gather(&names::below(file, &name), format!("{inside}/{}", name.to_string_lossy()), to, missed, access)?;
                }
            }
            Err(e) => missed.push((inside, e)),
        }
    }
    Ok(())
}

fn describe(file: &Path, inside: String, about: &Metadata) -> Fresh {
    let dir = about.is_dir();
    #[cfg(windows)]
    let attrib = std::os::windows::fs::MetadataExt::file_attributes(about) & 0x27 | if dir { 0x10 } else { 0 };
    #[cfg(not(windows))]
    let attrib = std::os::unix::fs::PermissionsExt::mode(&about.permissions()) << 16 | 0x8000 | if dir { 0x10 } else { 0x20 };
    Fresh {
        path: inside,
        dir,
        size: if dir { 0 } else { about.len() },
        attrib: Some(attrib),
        mtime: about.modified().ok().map(file_time),
        ctime: about.created().ok().map(file_time),
        atime: None,
        data: if dir { Data::None } else { Data::Disk(file.into()) },
    }
}

// -------------------------------------------------------------------- where it is written

/// One file, or several of a given size, first under names of their own.
pub struct Parts {
    base: PathBuf,
    pub size: Option<u64>,
    made: std::sync::Arc<Mutex<Vec<PathBuf>>>,
}

struct Pieces {
    base: PathBuf,
    size: u64,
    files: Vec<File>,
    at: u64,
    made: std::sync::Arc<Mutex<Vec<PathBuf>>>,
}

impl Parts {
    fn new(folder: &Path, to: &Path, size: Option<u64>) -> io::Result<Self> {
        let name = to.file_name().unwrap_or_default().to_string_lossy();
        let base = folder.join(format!("{name}{}", unfinished()));
        Ok(Self { base, size: size.filter(|s| *s > 0), made: Default::default() })
    }

    /// One more file, for archives that know themselves where a volume ends.
    pub fn more(&self) -> io::Result<File> {
        let mut made = self.made.lock().unwrap();
        let path = PathBuf::from(format!("{}{:03}", self.base.display(), made.len() + 1));
        let file = File::create(&path)?;
        made.push(path);
        Ok(file)
    }

    /// Opens a file that is written already, to mend something in it.
    pub fn again(&self, i: usize) -> io::Result<File> {
        File::options().write(true).open(&self.made.lock().unwrap()[i])
    }

    fn target(&self) -> io::Result<Box<dyn Target>> {
        Ok(match self.size {
            None => {
                let file = File::create(&self.base)?;
                self.made.lock().unwrap().push(self.base.clone());
                Box::new(file)
            }
            Some(size) => Box::new(Pieces { base: self.base.clone(), size: size.max(1 << 16), files: Vec::new(), at: 0, made: self.made.clone() }),
        })
    }

    fn finish(&self, to: &Path, kind: Kind) -> io::Result<Vec<PathBuf>> {
        let mut made = self.made.lock().unwrap();
        // a single piece needs no number
        if self.size.is_none() || made.len() == 1 {
            fs::rename(&made[0], to)?;
            return Ok(vec![to.into()]);
        }
        let digits = made.len().to_string().len();
        for (i, file) in made.iter_mut().enumerate() {
            let name = volume(to, kind, i + 1, digits);
            fs::rename(&*file, &name)?;
            // if one of the others cannot be, this one goes with them
            *file = name;
        }
        Ok(made.clone())
    }

    fn throw_away(&self) {
        self.made.lock().unwrap().iter().for_each(|f| drop(fs::remove_file(f)));
    }
}

/// What a volume is called.
fn volume(to: &Path, kind: Kind, i: usize, digits: usize) -> PathBuf {
    let name = to.file_name().unwrap_or_default().to_string_lossy();
    to.with_file_name(match kind {
        Kind::Rar => format!("{}.part{i:0digits$}.rar", name.strip_suffix(".rar").unwrap_or(&name)),
        _ => format!("{name}.{i:03}"),
    })
}

/// Is there an archive of this name already, whole or in volumes?
pub fn is_taken(to: &Path, kind: Kind) -> bool {
    names::exists(to) || (1..=4).any(|digits| names::exists(&volume(to, kind, 1, digits)))
}

impl Pieces {
    fn piece(&mut self, i: usize) -> io::Result<&mut File> {
        while self.files.len() <= i {
            let path = PathBuf::from(format!("{}{:03}", self.base.display(), self.files.len() + 1));
            self.files.push(File::options().read(true).write(true).create(true).truncate(true).open(&path)?);
            self.made.lock().unwrap().push(path);
        }
        Ok(&mut self.files[i])
    }
    fn length(&mut self) -> io::Result<u64> {
        match self.files.last() {
            Some(last) => Ok((self.files.len() as u64 - 1) * self.size + last.metadata()?.len()),
            None => Ok(0),
        }
    }
}

impl Write for Pieces {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let (piece, inside) = ((self.at / self.size) as usize, self.at % self.size);
        let n = data.len().min((self.size - inside) as usize);
        let file = self.piece(piece)?;
        file.seek(SeekFrom::Start(inside))?;
        let n = file.write(&data[..n])?;
        self.at += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Pieces {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = crate::spool::target(to, self.at, || self.length())?;
        Ok(self.at)
    }
}

impl Target for Pieces {
    fn set_len(&mut self, size: u64) -> io::Result<()> {
        for i in 0..self.files.len() as u64 {
            self.files[i as usize].set_len(size.saturating_sub(i * self.size).min(self.size))?;
        }
        Ok(())
    }
}

/// Bytes on their way from one archive into another; `None` is the proper end.
struct PipeIn(SyncSender<Option<Vec<u8>>>);
struct PipeOut {
    from: Receiver<Option<Vec<u8>>>,
    now: Vec<u8>,
    at: usize,
    over: bool,
}

fn pipe() -> (PipeIn, PipeOut) {
    let (to, from) = sync_channel(16);
    (PipeIn(to), PipeOut { from, now: Vec::new(), at: 0, over: false })
}

impl Write for PipeIn {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.0.send(Some(data.to_vec())).map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Read for PipeOut {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        while self.at == self.now.len() && !self.over {
            match self.from.recv() {
                Ok(Some(data)) => (self.now, self.at) = (data, 0),
                Ok(None) => self.over = true,
                Err(_) => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        }
        let n = to.len().min(self.now.len() - self.at);
        to[..n].copy_from_slice(&self.now[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

// -------------------------------------------------------------------- changing

pub enum Change<'a> {
    /// Files of the disk go into a folder of the archive under the given names;
    /// what is called the same there is replaced.
    Add { files: &'a [(PathBuf, String)], to: u32 },
    Remove(&'a [u32]),
    Rename { node: u32, name: &'a str },
    Folder { to: u32, name: &'a str },
}

/// When a new version takes the place of the old one, there is neither of them for
/// an instant. This counts the beginnings and the ends of such instants.
static SWAPS: AtomicU64 = AtomicU64::new(0);
static SWAP: Mutex<()> = Mutex::new(());

/// Odd in the middle of a swap.
pub fn swaps() -> u64 {
    SWAPS.load(Ordering::SeqCst)
}
pub fn wait_for_swap() {
    drop(SWAP.lock().unwrap_or_else(|e| e.into_inner()));
}

/// Writes the next version of an archive and puts it in the place of the old one.
/// Everybody else has to have closed it before the last step, which `release` does.
pub fn change(archive: &Archive, what: Change, access: &Access, release: impl FnOnce()) -> Result<Missed, Error> {
    let file = archive.file_to_change().ok_or(Error::Engine(0))?.to_path_buf();
    // better now than after an hour of writing
    if fs::metadata(&file)?.permissions().readonly() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
    }
    let tree = &archive.tree;
    let mut missed = Missed::new();
    let mut fresh = Vec::new();
    let mut gone: HashSet<u32> = HashSet::new();
    let mut renamed: Option<(u32, String)> = None;
    let inside = |node: u32, name: &str| if node == ROOT { name.to_string() } else { format!("{}/{name}", tree.path(node)) };
    match what {
        Change::Add { files, to } => {
            for (from, name) in files {
                gather(from, inside(to, name), &mut fresh, &mut missed, access)?;
            }
            gone.extend(fresh.iter().filter_map(|l| {
                let new = l.fresh.as_ref()?;
                let node = locate(tree, &new.path)?;
                (!tree.get(node).dir).then_some(tree.get(node).index?)
            }));
            // folders that are there already stay as they are
            fresh.retain(|l| l.fresh.as_ref().is_none_or(|f| !f.dir || locate(tree, &f.path).is_none()));
        }
        Change::Remove(nodes) => gone.extend(nodes.iter().flat_map(|n| tree.under(*n)).filter_map(|n| tree.get(n).index)),
        Change::Rename { node, name } => renamed = Some((node, inside(tree.get(node).parent, name))),
        Change::Folder { to, name } => fresh.push(Line {
            old: None,
            fresh: Some(Fresh { path: inside(to, name), dir: true, size: 0, attrib: Some(0x10), mtime: Some(file_time(std::time::SystemTime::now())), ctime: None, atime: None, data: Data::None }),
        }),
    }
    let mut lines = Vec::new();
    let mut names = std::collections::HashMap::new();
    if let Some((top, path)) = &renamed {
        let old = tree.path(*top);
        for node in tree.under(*top) {
            if let Some(index) = tree.get(node).index {
                names.insert(index, (node, format!("{path}{}", &tree.path(node)[old.len()..])));
            }
        }
    }
    let secret = archive.secret();
    let parts = Parts::new(file.parent().unwrap_or(Path::new(".")), &file, None)?;
    let result = archive.with_handle(access, |handle, format| {
        // where the old files are secret, the new ones are as well
        let locked = tree.nodes.iter().any(|n| n.locked);
        let password = if locked || handle.is_locked() { secret.or_else(|| (access.ask)(false)) } else { None };
        if locked && password.is_none() {
            return Err(Error::Cancelled);
        }
        if archive.format == RAR {
            let names = names.into_iter().map(|(i, (_, name))| (i, name)).collect();
            let fresh = fresh.into_iter().filter_map(|l| l.fresh).collect();
            let what = rar::Next { gone: &gone, names: &names, count: handle.count(), fresh, password: password.clone() };
            let (written, old, missed) = rar::change(&file, what, &parts, &share(access, 0, 7))?;
            prove(&parts, &password, &written, old, &share(access, 7, 1))?;
            return Ok(missed);
        }
        for index in (0..handle.count()).filter(|i| !gone.contains(i)) {
            let fresh = names.remove(&index).map(|(node, path)| {
                let n = tree.get(node);
                let time = n.time.map(|t| file_time(crate::seven::system_time(t)));
                Fresh { path, dir: n.dir, size: n.size.unwrap_or(0), attrib: n.attrib, mtime: time, ctime: None, atime: None, data: Data::None }
            });
            lines.push(Line { old: Some(index), fresh });
        }
        lines.extend(fresh);
        let mut settings = Vec::new();
        if archive.format == "zip" {
            settings.push(("cu", Setting::On));
        }
        if archive.format == "7z" && handle.is_locked() {
            settings.push(("he", Setting::On));
        } else if archive.format == "zip" && locked {
            settings.push(("em", Setting::Text("AES256")));
        }
        let job = Writing { lines, settings, password, tick: access.tick.clone() };
        library()?.write(format, Some(handle), Out::File(parts.target()?), job)
    });
    match result {
        Ok(more) => {
            missed.extend(more);
            let base = parts.made.lock().unwrap()[0].clone();
            let _swap = SWAP.lock().unwrap_or_else(|e| e.into_inner());
            SWAPS.fetch_add(1, Ordering::SeqCst);
            archive.relax();
            release();
            let done = replace(&base, &file);
            SWAPS.fetch_add(1, Ordering::SeqCst);
            // of the two versions one has to stay in any case
            done.inspect_err(|_| if names::exists(&file) { drop(fs::remove_file(&base)) })?;
            Ok(missed)
        }
        Err(e) => {
            parts.throw_away();
            Err(e)
        }
    }
}

pub fn locate(tree: &Tree, path: &str) -> Option<u32> {
    crate::tree::parts(path).try_fold(ROOT, |at, part| tree.find(at, part))
}

/// The new file takes the place of the old one, and its dates, rights and marks.
#[cfg(windows)]
pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{ReplaceFileW, REPLACEFILE_IGNORE_MERGE_ERRORS};
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (a, b) = (wide(old), wide(new));
    let mut patience = 12;
    loop {
        let done = unsafe { ReplaceFileW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), PCWSTR::null(), REPLACEFILE_IGNORE_MERGE_ERRORS, None, None) };
        match done.or_else(|_| fs::rename(new, old)) {
            // a scanner may be looking at it, and will be done in a moment
            Err(e) if patience > 0 && matches!(e.raw_os_error(), Some(5 | 32 | 33 | 1175 | 1176 | 1224)) => {
                patience -= 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            other => return other,
        }
    }
}
#[cfg(not(windows))]
pub fn replace(new: &Path, old: &Path) -> io::Result<()> {
    fs::rename(new, old)
}
