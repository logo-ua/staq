//! 7-Zip as a library: knows some sixty formats, reads all of them and writes a few.

mod ffi;
mod objects;
mod texts;

use ffi::*;
use objects::*;
pub use objects::{Failure, Line, Source, Stream, Target, Volumes};
use std::ffi::c_void;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Numbers of the properties of files and archives.
pub mod prop {
    pub const MAIN_SUBFILE: u32 = 1;
    pub const PATH: u32 = 3;
    pub const NAME: u32 = 4;
    pub const IS_DIR: u32 = 6;
    pub const SIZE: u32 = 7;
    pub const PACK_SIZE: u32 = 8;
    pub const ATTRIB: u32 = 9;
    pub const CTIME: u32 = 10;
    pub const ATIME: u32 = 11;
    pub const MTIME: u32 = 12;
    pub const SOLID: u32 = 13;
    pub const ENCRYPTED: u32 = 15;
    pub const CRC: u32 = 19;
    pub const IS_ANTI: u32 = 21;
    pub const METHOD: u32 = 22;
    pub const COMMENT: u32 = 28;
    pub const POSIX_ATTRIB: u32 = 53;
    pub const SYM_LINK: u32 = 54;
    pub const ERROR: u32 = 55;
    pub const IS_ALT_STREAM: u32 = 63;
    pub const IS_AUX: u32 = 64;
    pub const ERROR_FLAGS: u32 = 71;
    pub const HARD_LINK: u32 = 90;
}

/// Set from anywhere to make a long piece of work stop.
#[derive(Clone, Default, Debug)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn set(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    pub fn is(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// Asked for a password when one is needed; nothing means there is none to give.
pub type Passwords = Arc<dyn Fn() -> Option<String> + Send + Sync>;
/// Told how far things are, in bytes out of bytes; false means stop.
pub type Tick = Arc<dyn Fn(u64, u64) -> bool + Send + Sync>;

#[derive(Debug)]
pub enum Error {
    Cancelled,
    NotArchive,
    /// Needed and not given, or given and wrong.
    Password { wrong: bool },
    Disk(io::Error),
    Memory,
    Engine(i32),
    Missing(String),
    /// What was written does not read back.
    Unsound,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Disk(e)
    }
}

/// How one file came out of an archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Good,
    /// Packed in a way nobody here knows.
    Unsupported,
    Damaged,
    /// The archive ends too early, or a volume is missing.
    Cut,
    WrongPassword,
}

impl Outcome {
    fn from(code: i32) -> Self {
        match code {
            0 => Self::Good,
            1 => Self::Unsupported,
            4 | 5 => Self::Cut,
            9 => Self::WrongPassword,
            _ => Self::Damaged,
        }
    }
}

pub enum Step {
    Write(Box<dyn Write + Send>),
    Skip,
    Stop,
}

/// Decides where every file goes and hears how it went.
pub trait Receiver: Send {
    fn item(&mut self, index: u32) -> Step;
    /// `written` when the item had a writer; false means stop.
    fn done(&mut self, index: u32, outcome: Outcome, written: bool) -> bool;
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nothing,
    Yes(bool),
    Number(u64),
    Time(u64),
    Text(String),
}

impl Value {
    unsafe fn take(v: Variant) -> Self {
        match v.vt {
            VT_BSTR => Self::Text(unsafe { texts::take(v.value as *mut WChar) }),
            VT_BOOL => Self::Yes(v.value as u16 != 0),
            VT_UI1 => Self::Number(v.value & 0xff),
            VT_UI2 => Self::Number(v.value & 0xffff),
            VT_UI4 | 3 | 22 | 23 => Self::Number(v.value & 0xffff_ffff),
            VT_UI8 | 20 => Self::Number(v.value),
            VT_FILETIME => Self::Time(v.value),
            _ => Self::Nothing,
        }
    }
    pub fn text(self) -> Option<String> {
        if let Self::Text(t) = self { Some(t) } else { None }
    }
    pub fn number(self) -> Option<u64> {
        if let Self::Number(n) = self { Some(n) } else { None }
    }
    pub fn yes(self) -> bool {
        self == Self::Yes(true)
    }
    /// Milliseconds since 1970.
    pub fn time(self) -> Option<i64> {
        if let Self::Time(t @ 1..) = self { Some((t / 10_000) as i64 - 11_644_473_600_000) } else { None }
    }
}

pub fn file_time(t: SystemTime) -> u64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => (d.as_nanos() / 100) as u64 + 116_444_736_000_000_000,
        Err(e) => 116_444_736_000_000_000u64.saturating_sub((e.duration().as_nanos() / 100) as u64),
    }
}

pub fn system_time(ms: i64) -> SystemTime {
    if ms >= 0 { UNIX_EPOCH + Duration::from_millis(ms as u64) } else { UNIX_EPOCH - Duration::from_millis(ms.unsigned_abs()) }
}

// -------------------------------------------------------------------- the library

#[derive(Debug, Clone, Default)]
pub struct Format {
    pub name: String,
    class: Vec<u8>,
    pub extensions: Vec<String>,
    signatures: Vec<Vec<u8>>,
    offset: usize,
    pub writes: bool,
    /// Holds a single nameless file, like GZ.
    pub wraps: bool,
    finds: bool,
}

type GetProperty2 = unsafe extern "system" fn(u32, u32, *mut Variant) -> Hresult;
type IsArc = unsafe extern "system" fn(*const u8, usize) -> u32;

pub struct Library {
    _library: libloading::Library,
    create: unsafe extern "system" fn(*const Guid, *const Guid, *mut *mut c_void) -> Hresult,
    is_arc: unsafe extern "system" fn(u32, *mut Option<IsArc>) -> Hresult,
    pub formats: Vec<Format>,
}

/// The library next to the program, or where HAVAN_ENGINE points in tests.
pub fn library() -> Result<&'static Library, Error> {
    static LIBRARY: OnceLock<Result<Library, String>> = OnceLock::new();
    LIBRARY
        .get_or_init(|| {
            let name = if cfg!(windows) { "7z.dll" } else { "7z.so" };
            let near = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(name)));
            let path = std::env::var_os("HAVAN_ENGINE").map(PathBuf::from).or(near).unwrap_or_else(|| name.into());
            Library::load(&path).map_err(|e| format!("{}: {e}", path.display()))
        })
        .as_ref()
        .map_err(|e| Error::Missing(e.clone()))
}

impl Library {
    fn load(path: &Path) -> Result<Self, libloading::Error> {
        unsafe {
            let library = libloading::Library::new(path)?;
            #[cfg(not(windows))]
            texts::learn(&library)?;
            let count: unsafe extern "system" fn(*mut u32) -> Hresult = *library.get(b"GetNumberOfFormats")?;
            let get: GetProperty2 = *library.get(b"GetHandlerProperty2")?;
            let create = *library.get(b"CreateObject")?;
            let is_arc = *library.get(b"GetIsArc")?;
            let mut n = 0;
            count(&mut n);
            let formats = (0..n).map(|i| Format::read(get, i)).collect();
            Ok(Self { _library: library, create, is_arc, formats })
        }
    }

    pub fn format(&self, name: &str) -> Option<usize> {
        self.formats.iter().position(|f| f.name.eq_ignore_ascii_case(name))
    }

    fn make<V>(&self, format: usize, iid: &Guid) -> Result<Ptr<V>, Error> {
        let class = &self.formats[format].class;
        let mut out = null_mut();
        let code = unsafe { (self.create)(class.as_ptr().cast(), iid, &mut out) };
        unsafe { Ptr::own(out) }.ok_or(Error::Engine(code))
    }

    /// Which formats this could be, the most likely first; the number is how far
    /// from the beginning the archive may start.
    pub fn guesses(&self, head: &[u8], tail: &[u8], extension: &str) -> Vec<(usize, u64)> {
        let signed: Vec<usize> = (0..self.formats.len()).filter(|i| self.formats[*i].signed(head)).collect();
        let named: Vec<usize> =
            (0..self.formats.len()).filter(|i| self.formats[*i].extensions.iter().any(|e| e == extension)).collect();
        let mut out: Vec<(usize, u64)> = Vec::new();
        let mut add = |i: usize, start: u64| {
            if !out.contains(&(i, start)) {
                out.push((i, start));
            }
        };
        let is = |i: usize, name: &str| self.formats[i].name.eq_ignore_ascii_case(name);
        // a file cut in pieces; RAR looks for the next ones itself
        if extension == "001" && !head.starts_with(b"Rar!") {
            self.format("Split").into_iter().for_each(|i| add(i, 0));
        }
        // a program: perhaps an archive that unpacks itself, or an installer
        if signed.iter().any(|i| is(*i, "PE") || is(*i, "ELF")) {
            for name in ["7z", "Rar5", "Rar", "Nsis", "zip", "Cab"] {
                if let Some(i) = self.format(name) {
                    add(i, 1 << 23);
                }
            }
        }
        signed.iter().filter(|i| named.contains(i)).for_each(|i| add(*i, 0));
        if tail.len() >= 512 && tail[tail.len() - 512..].starts_with(b"koly") {
            self.format("Dmg").into_iter().for_each(|i| add(i, 0));
        }
        // the longer the signature, the surer the guess
        let mut signed = signed.clone();
        signed.sort_by_key(|i| std::cmp::Reverse(self.formats[*i].longest(head)));
        signed.iter().for_each(|i| add(*i, 0));
        named.iter().for_each(|i| add(*i, 0));
        // the rest can only look at the beginning and say yes or no
        for i in 0..self.formats.len() {
            let mut check: Option<IsArc> = None;
            unsafe { (self.is_arc)(i as u32, &mut check) };
            if check.is_some_and(|check| unsafe { check(head.as_ptr(), head.len()) } == 1) {
                add(i, 0);
            }
        }
        // a table of partitions says very little about itself
        if head.get(510..512) == Some(&[0x55, 0xaa]) {
            self.format("MBR").into_iter().for_each(|i| add(i, 0));
        }
        // something was put in front of the archive
        named.iter().filter(|i| self.formats[**i].finds).for_each(|i| add(*i, 1 << 23));
        if out.is_empty() {
            // nothing is known at all: look for one that begins further on
            for name in ["zip", "7z", "Rar5", "Rar", "Cab", "Nsis"] {
                out.extend(self.format(name).map(|i| (i, 1 << 23)));
            }
        }
        out
    }

    /// `Ok(None)` when it is something else.
    pub fn open(&self, format: usize, start: u64, stream: &Stream, how: &Opening) -> Result<Option<Handle>, Error> {
        let arc: Ptr<InArchiveV> = self.make(format, &IID_IN_ARCHIVE)?;
        let asker = Asker::new(how.passwords.clone());
        let callback =
            Object::new(OpenFace { asker: asker.clone(), volumes: how.volumes.clone(), reins: how.reins.clone() });
        let mut stream = stream.clone();
        stream.seek(SeekFrom::Start(0))?;
        let code = unsafe { (arc.v().open)(arc.raw(), stream.0.raw(), &start, callback.raw()) };
        let asked = asker.asked.load(Ordering::Relaxed);
        match code {
            S_OK => Ok(Some(Handle { arc, format, asker })),
            _ if how.reins.is() => Err(Error::Cancelled),
            E_ABORT if asked => Err(Error::Password { wrong: false }),
            S_FALSE if asked => Err(Error::Password { wrong: true }),
            S_FALSE => Ok(None),
            E_OUTOFMEMORY => Err(Error::Memory),
            e => Err(Error::Engine(e)),
        }
    }

    /// Writes a new archive, or the next version of `old`.
    pub fn write(&self, format: usize, old: Option<&Handle>, target: Out, job: Writing) -> Result<Vec<(String, io::Error)>, Error> {
        let out: Ptr<OutArchiveV> = match old {
            Some(old) => old.arc.query(&IID_OUT_ARCHIVE).ok_or(Error::Engine(E_NOTIMPL))?,
            None => self.make(format, &IID_OUT_ARCHIVE)?,
        };
        set_properties(&out, &job.settings)?;
        let (failure, missed) = (Failure::default(), Arc::new(Mutex::new(Vec::new())));
        let count = job.lines.len() as u32;
        let callback = Object::new(UpdateFace {
            lines: job.lines,
            password: job.password,
            tick: job.tick,
            total: AtomicU64::new(0),
            failure: failure.clone(),
            missed: missed.clone(),
        });
        let code = match target {
            Out::File(file) => {
                let to = Object::new(OutFace(Mutex::new(file), failure.clone()));
                unsafe { (out.v().update)(out.raw(), to.raw(), count, callback.raw()) }
            }
            Out::Pipe(pipe) => {
                let to = Object::new(SeqOutFace(Arc::new(Mutex::new(Some(pipe))), failure.clone()));
                unsafe { (out.v().update)(out.raw(), to.raw(), count, callback.raw()) }
            }
        };
        drop(callback);
        finish(code, &failure)?;
        let missed = std::mem::take(&mut *missed.lock().unwrap());
        Ok(missed)
    }
}

fn finish(code: Hresult, failure: &Failure) -> Result<(), Error> {
    if let Some(e) = failure.lock().unwrap().take() {
        return Err(Error::Disk(e));
    }
    match code {
        S_OK => Ok(()),
        E_ABORT => Err(Error::Cancelled),
        E_OUTOFMEMORY => Err(Error::Memory),
        e => Err(Error::Engine(e)),
    }
}

impl Format {
    unsafe fn read(get: GetProperty2, i: u32) -> Self {
        let raw = |id: u32| {
            let mut v = Variant::EMPTY;
            unsafe { get(i, id, &mut v) };
            v
        };
        let text = |id| unsafe { Value::take(raw(id)) }.text().unwrap_or_default();
        let bytes = |id| {
            let v = raw(id);
            if v.vt == VT_BSTR { unsafe { texts::take_bytes(v.value as *mut WChar) } } else { Vec::new() }
        };
        let flags = unsafe { Value::take(raw(11)) }.number().unwrap_or(0);
        let mut signatures = Vec::new();
        let several = bytes(7);
        let mut rest = &several[..];
        while let Some((n, more)) = rest.split_first() {
            let n = (*n as usize).min(more.len());
            signatures.push(more[..n].to_vec());
            rest = &more[n..];
        }
        let single = bytes(6);
        if !single.is_empty() {
            signatures.push(single);
        }
        Self {
            name: text(0),
            class: bytes(1),
            extensions: text(2).split(' ').filter(|e| !e.is_empty()).map(str::to_ascii_lowercase).collect(),
            signatures,
            offset: unsafe { Value::take(raw(8)) }.number().unwrap_or(0) as usize,
            writes: unsafe { Value::take(raw(4)) }.yes(),
            wraps: flags & 1 != 0,
            finds: flags & 8 != 0,
        }
    }

    fn longest(&self, head: &[u8]) -> usize {
        let at = |s: &&Vec<u8>| head.get(self.offset..).is_some_and(|h| h.starts_with(s));
        self.signatures.iter().filter(at).map(Vec::len).max().unwrap_or(0)
    }
    fn signed(&self, head: &[u8]) -> bool {
        self.longest(head) > 0
    }
}

// -------------------------------------------------------------------- an open archive

pub struct Opening {
    pub passwords: Passwords,
    pub volumes: Option<Volumes>,
    pub reins: Reins,
}

/// An open archive outlives the work it was opened for, so what can stop its
/// reading changes hands.
#[derive(Clone, Default)]
pub struct Reins(Arc<Mutex<Cancel>>);

impl Reins {
    pub fn hand(&self, to: Cancel) {
        *self.0.lock().unwrap() = to;
    }
    fn is(&self) -> bool {
        self.0.lock().unwrap().is()
    }
}

impl Stream {
    pub fn new(source: Box<dyn Source>, reins: Reins) -> (Self, Failure) {
        let failure = Failure::default();
        (Self(Object::new(InFace { source: Mutex::new(source), reins, failure: failure.clone() })), failure)
    }
}

/// An archive the library has open. It may be used by one thread at a time.
pub struct Handle {
    arc: Ptr<InArchiveV>,
    pub format: usize,
    asker: Arc<Asker>,
}

impl Handle {
    pub fn count(&self) -> u32 {
        let mut n = 0;
        unsafe { (self.arc.v().count)(self.arc.raw(), &mut n) };
        n
    }

    pub fn get(&self, index: u32, id: u32) -> Value {
        let mut v = Variant::EMPTY;
        unsafe {
            (self.arc.v().property)(self.arc.raw(), index, id, &mut v);
            Value::take(v)
        }
    }

    pub fn about(&self, id: u32) -> Value {
        let mut v = Variant::EMPTY;
        unsafe {
            (self.arc.v().arc_property)(self.arc.raw(), id, &mut v);
            Value::take(v)
        }
    }

    /// A password was needed to open it.
    pub fn is_locked(&self) -> bool {
        self.asker.asked.load(Ordering::Relaxed)
    }

    /// A file inside that can be read from any place without unpacking.
    pub fn stream(&self, index: u32) -> Option<Stream> {
        let getter: Ptr<ArcGetStreamV> = self.arc.query(&IID_ARC_GET_STREAM)?;
        let mut out = null_mut();
        let code = unsafe { (getter.v().get)(getter.raw(), index, &mut out) };
        let stream = unsafe { Ptr::<SeqInV>::own(out) }?;
        if code == S_OK { stream.query(&IID_IN).map(Stream) } else { None }
    }

    /// Takes files out; `which` in ascending order, or everything. `test` only
    /// checks that they are whole.
    pub fn extract(&self, which: Option<&[u32]>, test: bool, receiver: Arc<Mutex<dyn Receiver>>, passwords: Passwords, tick: Tick) -> Result<(), Error> {
        let failure = Failure::default();
        let asker = Asker::new(passwords);
        let callback = Object::new(ExtractFace {
            receiver,
            asker: asker.clone(),
            tick,
            total: AtomicU64::new(0),
            failure: failure.clone(),
            current: Mutex::new((0, None)),
        });
        let (list, n) = which.map_or((std::ptr::null(), u32::MAX), |w| (w.as_ptr(), w.len() as u32));
        let code = unsafe { (self.arc.v().extract)(self.arc.raw(), list, n, test as i32, callback.raw()) };
        drop(callback);
        finish(code, &failure)
    }

    /// It holds a file system, not files that somebody packed.
    pub fn is_disk(&self) -> bool {
        ["NTFS", "Ext", "FAT", "HFS", "APFS", "Iso", "Udf"].iter().any(|n| self.is(n))
    }

    pub fn is(&self, format: &str) -> bool {
        library().is_ok_and(|l| l.formats[self.format].name == format)
    }

    pub fn can_change(&self) -> bool {
        self.arc.query::<OutArchiveV>(&IID_OUT_ARCHIVE).is_some()
    }
}

// -------------------------------------------------------------------- writing

pub enum Out {
    File(Box<dyn Target>),
    Pipe(Box<dyn Write + Send>),
}

pub enum Setting {
    Number(u32),
    Text(&'static str),
    On,
}

pub struct Writing {
    pub lines: Vec<Line>,
    pub settings: Vec<(&'static str, Setting)>,
    pub password: Option<String>,
    pub tick: Tick,
}

fn set_properties<V>(to: &Ptr<V>, settings: &[(&str, Setting)]) -> Result<(), Error> {
    let Some(target) = to.query::<SetPropsV>(&IID_SET_PROPS) else { return Ok(()) };
    let names: Vec<Vec<WChar>> = settings.iter().map(|(n, _)| texts::wide(n)).collect();
    let pointers: Vec<*const WChar> = names.iter().map(|n| n.as_ptr()).collect();
    let values: Vec<Variant> = settings
        .iter()
        .map(|(_, s)| match s {
            Setting::Number(n) => Variant::new(VT_UI4, *n as u64),
            Setting::Text(t) => Variant::new(VT_BSTR, texts::give(t) as u64),
            Setting::On => Variant::new(VT_BOOL, 0xffff),
        })
        .collect();
    let code = unsafe { (target.v().set)(target.raw(), pointers.as_ptr(), values.as_ptr(), values.len() as u32) };
    values.into_iter().for_each(|v| drop(unsafe { Value::take(v) }));
    if code == S_OK { Ok(()) } else { Err(Error::Engine(code)) }
}

/// Where the data of a new file comes from.
pub enum Data {
    /// A folder, or an old file that only changes its name.
    None,
    Disk(PathBuf),
    Bytes(Arc<[u8]>),
    /// Can be read once, for what comes out of another program thread.
    Pipe(Mutex<Option<Box<dyn Read + Send>>>),
}

/// A file as it should appear in the archive.
pub struct Fresh {
    /// With `/` between the parts.
    pub path: String,
    pub dir: bool,
    pub size: u64,
    pub attrib: Option<u32>,
    /// As Windows counts it: tenths of a microsecond since 1601.
    pub mtime: Option<u64>,
    pub ctime: Option<u64>,
    pub atime: Option<u64>,
    pub data: Data,
}

impl Fresh {
    fn has_data(&self, old: bool) -> bool {
        !(old && matches!(self.data, Data::None))
    }

    fn property(&self, id: u32) -> Variant {
        let time = |t: Option<u64>| t.map_or(Variant::EMPTY, |t| Variant::new(VT_FILETIME, t));
        match id {
            prop::PATH => {
                let path = if cfg!(windows) { self.path.replace('/', "\\") } else { self.path.clone() };
                Variant::new(VT_BSTR, texts::give(&path) as u64)
            }
            prop::IS_DIR => Variant::new(VT_BOOL, if self.dir { 0xffff } else { 0 }),
            prop::IS_ANTI => Variant::new(VT_BOOL, 0),
            prop::SIZE => Variant::new(VT_UI8, self.size),
            prop::ATTRIB => self.attrib.map_or(Variant::EMPTY, |a| Variant::new(VT_UI4, a as u64)),
            prop::MTIME => time(self.mtime),
            prop::CTIME => time(self.ctime),
            prop::ATIME => time(self.atime),
            _ => Variant::EMPTY,
        }
    }

    fn open(&self) -> io::Result<Option<Box<dyn Read + Send>>> {
        Ok(match &self.data {
            Data::None => None,
            Data::Disk(path) => Some(Box::new(std::fs::File::open(path)?)),
            Data::Bytes(bytes) => Some(Box::new(io::Cursor::new(bytes.clone()))),
            Data::Pipe(once) => once.lock().unwrap().take(),
        })
    }
}
