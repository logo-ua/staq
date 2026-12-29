//! What the library is given to work with: streams to read and write, and
//! somebody to report to.

use super::ffi::*;
use super::{texts, Fresh, Outcome, Passwords, Receiver, Reins, Step, Tick};
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type This = *mut c_void;

pub trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

/// Where a new archive is written.
pub trait Target: Write + Seek + Send {
    fn set_len(&mut self, size: u64) -> io::Result<()>;
}
impl Target for File {
    fn set_len(&mut self, size: u64) -> io::Result<()> {
        File::set_len(self, size)
    }
}

/// The first thing that went wrong with a disk, to be told in its own words.
pub type Failure = Arc<Mutex<Option<io::Error>>>;

fn code(e: &io::Error) -> Hresult {
    match e.raw_os_error() {
        #[cfg(windows)]
        Some(n) => (0x8007_0000u32 | (n as u32 & 0xffff)) as i32,
        _ => E_FAIL,
    }
}

fn place(whence: u32, offset: i64) -> SeekFrom {
    match whence {
        0 => SeekFrom::Start(offset.max(0) as u64),
        1 => SeekFrom::Current(offset),
        _ => SeekFrom::End(offset),
    }
}

unsafe fn put<T>(to: *mut T, value: T) {
    if !to.is_null() {
        unsafe { *to = value };
    }
}

// -------------------------------------------------------------------- reading

pub struct InFace {
    pub source: Mutex<Box<dyn Source>>,
    pub reins: Reins,
    pub failure: Failure,
}

impl Face for InFace {
    type Table = InV;
    const TABLE: &'static InV = &InV { base: SeqInV { base: unknown::<Self>(), read: in_read }, seek: in_seek };
    const NAMES: &'static [Guid] = &[IID_SEQ_IN, IID_IN];
}

unsafe extern "system" fn in_read(this: This, to: *mut u8, size: u32, got: *mut u32) -> Hresult {
    unsafe {
        put(got, 0);
        let me = Object::<InFace>::state(this);
        if me.reins.is() {
            return E_ABORT;
        }
        if size == 0 {
            return S_OK;
        }
        let buffer = std::slice::from_raw_parts_mut(to, size as usize);
        match retry(|| me.source.lock().unwrap().read(buffer)) {
            Ok(n) => {
                put(got, n as u32);
                S_OK
            }
            Err(e) => {
                let c = code(&e);
                me.failure.lock().unwrap().get_or_insert(e);
                c
            }
        }
    }
}

unsafe extern "system" fn in_seek(this: This, offset: i64, whence: u32, at: *mut u64) -> Hresult {
    unsafe {
        if whence == 0 && offset < 0 {
            return 0x80070083u32 as i32; // before the beginning
        }
        match Object::<InFace>::state(this).source.lock().unwrap().seek(place(whence, offset)) {
            Ok(n) => {
                put(at, n);
                S_OK
            }
            Err(e) => code(&e),
        }
    }
}

fn retry<T>(mut work: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match work() {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            done => return done,
        }
    }
}

/// A stream that only goes forward: a file on its way into an archive.
pub struct SeqInFace(pub Mutex<Box<dyn Read + Send>>, pub Failure);

impl Face for SeqInFace {
    type Table = SeqInV;
    const TABLE: &'static SeqInV = &SeqInV { base: unknown::<Self>(), read: seq_read };
    const NAMES: &'static [Guid] = &[IID_SEQ_IN];
}

unsafe extern "system" fn seq_read(this: This, to: *mut u8, size: u32, got: *mut u32) -> Hresult {
    unsafe {
        put(got, 0);
        if size == 0 {
            return S_OK;
        }
        let me = Object::<SeqInFace>::state(this);
        let buffer = std::slice::from_raw_parts_mut(to, size as usize);
        match retry(|| me.0.lock().unwrap().read(buffer)) {
            Ok(n) => {
                put(got, n as u32);
                S_OK
            }
            Err(e) => {
                let c = code(&e);
                me.1.lock().unwrap().get_or_insert(e);
                c
            }
        }
    }
}

/// A stream that belongs to the library, usable as any other in Rust.
#[derive(Clone)]
pub struct Stream(pub Ptr<InV>);

impl Read for Stream {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let mut got = 0;
        let size = to.len().min(1 << 30) as u32;
        match unsafe { (self.0.v().base.read)(self.0.raw(), to.as_mut_ptr(), size, &mut got) } {
            S_OK => Ok(got as usize),
            e => Err(io::Error::other(format!("{e:#x}"))),
        }
    }
}

impl Seek for Stream {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (whence, offset) = match to {
            SeekFrom::Start(n) => (0, n as i64),
            SeekFrom::Current(n) => (1, n),
            SeekFrom::End(n) => (2, n),
        };
        let mut at = 0;
        match unsafe { (self.0.v().seek)(self.0.raw(), offset, whence, &mut at) } {
            S_OK => Ok(at),
            e => Err(io::Error::other(format!("{e:#x}"))),
        }
    }
}

// -------------------------------------------------------------------- writing

pub type Slot = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

pub struct SeqOutFace(pub Slot, pub Failure);

impl Face for SeqOutFace {
    type Table = SeqOutV;
    const TABLE: &'static SeqOutV = &SeqOutV { base: unknown::<Self>(), write: seq_write };
    const NAMES: &'static [Guid] = &[IID_SEQ_OUT];
}

unsafe extern "system" fn seq_write(this: This, from: *const u8, size: u32, took: *mut u32) -> Hresult {
    unsafe {
        put(took, 0);
        if size == 0 {
            return S_OK;
        }
        let me = Object::<SeqOutFace>::state(this);
        let data = std::slice::from_raw_parts(from, size as usize);
        match me.0.lock().unwrap().as_mut().map(|to| to.write_all(data)) {
            Some(Ok(())) | None => {
                put(took, size);
                S_OK
            }
            Some(Err(e)) => {
                let c = code(&e);
                me.1.lock().unwrap().get_or_insert(e);
                c
            }
        }
    }
}

pub struct OutFace(pub Mutex<Box<dyn Target>>, pub Failure);

impl Face for OutFace {
    type Table = OutV;
    const TABLE: &'static OutV =
        &OutV { base: SeqOutV { base: unknown::<Self>(), write: out_write }, seek: out_seek, set_size: out_size };
    const NAMES: &'static [Guid] = &[IID_SEQ_OUT, IID_OUT];
}

unsafe fn out<T>(this: This, work: impl FnOnce(&mut Box<dyn Target>) -> io::Result<T>) -> Result<T, Hresult> {
    let me = unsafe { Object::<OutFace>::state(this) };
    work(&mut me.0.lock().unwrap()).map_err(|e| {
        let c = code(&e);
        me.1.lock().unwrap().get_or_insert(e);
        c
    })
}

unsafe extern "system" fn out_write(this: This, from: *const u8, size: u32, took: *mut u32) -> Hresult {
    unsafe {
        let data = if size == 0 { &[] } else { std::slice::from_raw_parts(from, size as usize) };
        match out(this, |to| to.write_all(data)) {
            Ok(()) => {
                put(took, size);
                S_OK
            }
            Err(e) => {
                put(took, 0);
                e
            }
        }
    }
}

unsafe extern "system" fn out_seek(this: This, offset: i64, whence: u32, at: *mut u64) -> Hresult {
    unsafe {
        match out(this, |to| to.seek(place(whence, offset))) {
            Ok(n) => {
                put(at, n);
                S_OK
            }
            Err(e) => e,
        }
    }
}

unsafe extern "system" fn out_size(this: This, size: u64) -> Hresult {
    unsafe { out(this, |to| to.set_len(size)).err().unwrap_or(S_OK) }
}

// -------------------------------------------------------------------- passwords

/// Remembers whether a password was needed at all.
pub struct Asker {
    pub passwords: Passwords,
    pub asked: AtomicBool,
}

impl Asker {
    pub fn new(passwords: Passwords) -> Arc<Self> {
        Arc::new(Self { passwords, asked: AtomicBool::new(false) })
    }
    fn answer(&self) -> Option<String> {
        self.asked.store(true, Ordering::Relaxed);
        (self.passwords)()
    }
}

struct PasswordFace(Arc<Asker>);

impl Face for PasswordFace {
    type Table = PasswordV;
    const TABLE: &'static PasswordV = &PasswordV { base: unknown::<Self>(), get: password };
    const NAMES: &'static [Guid] = &[IID_PASSWORD];
}

unsafe extern "system" fn password(this: This, to: *mut *mut WChar) -> Hresult {
    unsafe {
        match Object::<PasswordFace>::state(this).0.answer() {
            Some(text) => {
                *to = texts::give(&text);
                S_OK
            }
            None => E_ABORT,
        }
    }
}

struct Password2Face(Option<String>);

impl Face for Password2Face {
    type Table = Password2V;
    const TABLE: &'static Password2V = &Password2V { base: unknown::<Self>(), get: password_2 };
    const NAMES: &'static [Guid] = &[IID_PASSWORD_2];
}

unsafe extern "system" fn password_2(this: This, defined: *mut i32, to: *mut *mut WChar) -> Hresult {
    unsafe {
        let text = &Object::<Password2Face>::state(this).0;
        put(defined, text.is_some() as i32);
        *to = texts::give(text.as_deref().unwrap_or(""));
        S_OK
    }
}

// -------------------------------------------------------------------- opening

/// Where the other volumes of the file being opened are.
#[derive(Clone)]
pub enum Volumes {
    /// Next to it, under names that follow from its own.
    Beside { folder: PathBuf, name: String },
    /// These, whatever they are called.
    Known(Vec<PathBuf>),
}

impl Volumes {
    fn name(&self) -> &str {
        match self {
            Self::Beside { name, .. } => name,
            Self::Known(_) => "a.part1.rar",
        }
    }
    fn find(&self, name: &str) -> Option<PathBuf> {
        match self {
            // only neighbours: the name comes from a file nobody vouches for
            Self::Beside { folder, .. } => (!name.contains(['/', '\\', ':'])).then(|| folder.join(name)),
            Self::Known(files) => {
                let number: usize = name.strip_prefix("a.part")?.strip_suffix(".rar")?.parse().ok()?;
                files.get(number.checked_sub(1)?).cloned()
            }
        }
    }
}

pub struct OpenFace {
    pub asker: Arc<Asker>,
    pub volumes: Option<Volumes>,
    pub reins: Reins,
}

impl Face for OpenFace {
    type Table = OpenCallbackV;
    const TABLE: &'static OpenCallbackV = &OpenCallbackV { base: unknown::<Self>(), total: open_tick, completed: open_tick };
    const NAMES: &'static [Guid] = &[IID_OPEN_CALLBACK];
    fn other(&self, iid: &Guid) -> This {
        match (iid, &self.volumes) {
            (&IID_PASSWORD, _) => Object::raw(PasswordFace(self.asker.clone())),
            (&IID_VOLUME_CALLBACK, Some(v)) => Object::raw(VolumeFace(v.clone(), self.reins.clone())),
            _ => null_mut(),
        }
    }
}

unsafe extern "system" fn open_tick(this: This, _: *const u64, _: *const u64) -> Hresult {
    if unsafe { Object::<OpenFace>::state(this) }.reins.is() { E_ABORT } else { S_OK }
}

struct VolumeFace(Volumes, Reins);

impl Face for VolumeFace {
    type Table = VolumeCallbackV;
    const TABLE: &'static VolumeCallbackV =
        &VolumeCallbackV { base: unknown::<Self>(), property: volume_property, stream: volume_stream };
    const NAMES: &'static [Guid] = &[IID_VOLUME_CALLBACK];
}

unsafe extern "system" fn volume_property(this: This, id: u32, to: *mut Variant) -> Hresult {
    unsafe {
        let me = &Object::<VolumeFace>::state(this).0;
        *to = match id {
            super::prop::NAME => Variant::new(VT_BSTR, texts::give(me.name()) as u64),
            super::prop::SIZE => {
                Variant::new(VT_UI8, me.find(me.name()).and_then(|f| std::fs::metadata(f).ok()).map_or(0, |m| m.len()))
            }
            _ => Variant::EMPTY,
        };
        S_OK
    }
}

unsafe extern "system" fn volume_stream(this: This, name: *const WChar, to: *mut This) -> Hresult {
    unsafe {
        *to = null_mut();
        let VolumeFace(me, reins) = Object::<VolumeFace>::state(this);
        let Some(path) = me.find(&texts::read(name)) else { return S_FALSE };
        match File::open(path) {
            Ok(file) => {
                *to = Object::raw(InFace {
                    source: Mutex::new(Box::new(file)),
                    reins: reins.clone(),
                    failure: Failure::default(),
                });
                S_OK
            }
            Err(_) => S_FALSE,
        }
    }
}

// -------------------------------------------------------------------- taking out

pub struct ExtractFace {
    pub receiver: Arc<Mutex<dyn Receiver>>,
    pub asker: Arc<Asker>,
    pub tick: Tick,
    pub total: AtomicU64,
    pub failure: Failure,
    pub current: Mutex<(u32, Option<Slot>)>,
}

impl Face for ExtractFace {
    type Table = ExtractCallbackV;
    const TABLE: &'static ExtractCallbackV = &ExtractCallbackV {
        base: ProgressV { base: unknown::<Self>(), total: extract_total, completed: extract_done },
        stream: extract_stream,
        prepare: extract_prepare,
        result: extract_result,
    };
    const NAMES: &'static [Guid] = &[IID_PROGRESS, IID_EXTRACT_CALLBACK];
    fn other(&self, iid: &Guid) -> This {
        if *iid == IID_PASSWORD { Object::raw(PasswordFace(self.asker.clone())) } else { null_mut() }
    }
}

unsafe extern "system" fn extract_total(this: This, total: u64) -> Hresult {
    unsafe { Object::<ExtractFace>::state(this) }.total.store(total, Ordering::Relaxed);
    S_OK
}

unsafe extern "system" fn extract_done(this: This, done: *const u64) -> Hresult {
    let me = unsafe { Object::<ExtractFace>::state(this) };
    let done = if done.is_null() { 0 } else { unsafe { *done } };
    if (me.tick)(done, me.total.load(Ordering::Relaxed)) { S_OK } else { E_ABORT }
}

unsafe extern "system" fn extract_stream(this: This, index: u32, to: *mut This, mode: i32) -> Hresult {
    unsafe {
        *to = null_mut();
        let me = Object::<ExtractFace>::state(this);
        *me.current.lock().unwrap() = (index, None);
        if mode != 0 {
            return S_OK; // a test, or something on the way to what is wanted
        }
        let step = me.receiver.lock().unwrap().item(index);
        match step {
            Step::Write(writer) => {
                let slot: Slot = Arc::new(Mutex::new(Some(writer)));
                me.current.lock().unwrap().1 = Some(slot.clone());
                *to = Object::raw(SeqOutFace(slot, me.failure.clone()));
                S_OK
            }
            Step::Skip => S_OK,
            Step::Stop => E_ABORT,
        }
    }
}

unsafe extern "system" fn extract_prepare(_: This, _: i32) -> Hresult {
    S_OK
}

unsafe extern "system" fn extract_result(this: This, result: i32) -> Hresult {
    let me = unsafe { Object::<ExtractFace>::state(this) };
    let (index, slot) = {
        let mut current = me.current.lock().unwrap();
        (current.0, current.1.take())
    };
    // close the file now, although the library may still hold on to its stream
    let mut writer = slot.and_then(|s| s.lock().unwrap().take());
    if let Some(Err(e)) = writer.as_mut().map(|w| w.flush()) {
        me.failure.lock().unwrap().get_or_insert(e);
    }
    let written = writer.is_some();
    drop(writer);
    if me.receiver.lock().unwrap().done(index, Outcome::from(result), written) { S_OK } else { E_ABORT }
}

// -------------------------------------------------------------------- putting in

/// One line of the archive to be: something new, something old, or both.
pub struct Line {
    pub old: Option<u32>,
    pub fresh: Option<Fresh>,
}

pub struct UpdateFace {
    pub lines: Vec<Line>,
    pub password: Option<String>,
    pub tick: Tick,
    pub total: AtomicU64,
    pub failure: Failure,
    /// Files that could not be read and are left out.
    pub missed: Arc<Mutex<Vec<(String, io::Error)>>>,
}

impl Face for UpdateFace {
    type Table = UpdateCallbackV;
    const TABLE: &'static UpdateCallbackV = &UpdateCallbackV {
        base: ProgressV { base: unknown::<Self>(), total: update_total, completed: update_done },
        info: update_info,
        property: update_property,
        stream: update_stream,
        result: update_result,
    };
    const NAMES: &'static [Guid] = &[IID_PROGRESS, IID_UPDATE_CALLBACK];
    fn other(&self, iid: &Guid) -> This {
        match iid {
            &IID_PASSWORD_2 => Object::raw(Password2Face(self.password.clone())),
            // to unpack the old blocks that lose some of their files
            &IID_PASSWORD => {
                let password = self.password.clone();
                Object::raw(PasswordFace(Asker::new(Arc::new(move || password.clone()))))
            }
            _ => null_mut(),
        }
    }
}

unsafe extern "system" fn update_total(this: This, total: u64) -> Hresult {
    unsafe { Object::<UpdateFace>::state(this) }.total.store(total, Ordering::Relaxed);
    S_OK
}

unsafe extern "system" fn update_done(this: This, done: *const u64) -> Hresult {
    let me = unsafe { Object::<UpdateFace>::state(this) };
    let done = if done.is_null() { 0 } else { unsafe { *done } };
    if (me.tick)(done, me.total.load(Ordering::Relaxed)) { S_OK } else { E_ABORT }
}

unsafe extern "system" fn update_info(this: This, i: u32, data: *mut i32, props: *mut i32, old: *mut u32) -> Hresult {
    unsafe {
        let line = &Object::<UpdateFace>::state(this).lines[i as usize];
        let has_data = line.fresh.as_ref().is_some_and(|f| f.has_data(line.old.is_some()));
        put(data, has_data as i32);
        put(props, line.fresh.is_some() as i32);
        put(old, line.old.unwrap_or(u32::MAX));
        S_OK
    }
}

unsafe extern "system" fn update_property(this: This, i: u32, id: u32, to: *mut Variant) -> Hresult {
    unsafe {
        let line = &Object::<UpdateFace>::state(this).lines[i as usize];
        *to = line.fresh.as_ref().map_or(Variant::EMPTY, |f| f.property(id));
        S_OK
    }
}

unsafe extern "system" fn update_stream(this: This, i: u32, to: *mut This) -> Hresult {
    unsafe {
        *to = null_mut();
        let me = Object::<UpdateFace>::state(this);
        let Some(fresh) = &me.lines[i as usize].fresh else { return S_OK };
        match fresh.open() {
            Ok(Some(reader)) => {
                *to = Object::raw(SeqInFace(Mutex::new(reader), me.failure.clone()));
                S_OK
            }
            Ok(None) => S_OK,
            Err(e) => {
                me.missed.lock().unwrap().push((fresh.path.clone(), e));
                S_FALSE
            }
        }
    }
}

unsafe extern "system" fn update_result(_: This, _: i32) -> Hresult {
    S_OK
}
