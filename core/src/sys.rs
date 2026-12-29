//! The few things about files that differ between systems.

use std::fs::{self, File, Metadata};
use std::io;
use std::path::Path;
use std::time::SystemTime;

/// Told how many bytes of the file are ready; false means stop.
pub type Flow<'a> = dyn FnMut(u64) -> bool + 'a;

pub fn cancelled() -> io::Error {
    io::ErrorKind::ConnectionAborted.into()
}
pub fn is_cancelled(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::ConnectionAborted
}

pub fn set_time(path: &Path, dir: bool, time: SystemTime) -> io::Result<()> {
    let mut how = File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // only the attributes, and folders too
        how.access_mode(0x100).custom_flags(if dir { 0x0200_0000 } else { 0 });
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        how.read(true);
    }
    how.open(path)?.set_modified(time)
}

/// Whether something lies in a folder or is that folder, by whatever way the two
/// are reached: another disk letter, a link, other letters in the name.
pub fn is_in(what: &Path, folder: &Path) -> bool {
    let plain = |p: &Path| p.to_string_lossy().to_lowercase();
    match (fs::canonicalize(what), fs::canonicalize(folder)) {
        (Ok(a), Ok(b)) => a.starts_with(b),
        _ => Path::new(&plain(what)).starts_with(plain(folder)),
    }
}

#[cfg(windows)]
pub use windows_::*;
#[cfg(windows)]
mod windows_ {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::fs::MetadataExt;
    use windows::core::{BOOL, PCWSTR};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::*;

    /// For calls of Windows itself; long paths need a prefix.
    pub fn wide(path: &Path) -> Vec<u16> {
        let full = std::path::absolute(path).unwrap_or(path.into());
        let text: Vec<u16> = full.as_os_str().encode_wide().collect();
        let is = |p: &str| text.starts_with(&p.encode_utf16().collect::<Vec<_>>());
        let mut out: Vec<u16> = Vec::new();
        if text.len() > 240 && !is(r"\\?\") && !is(r"\\.\") {
            if is(r"\\") {
                out.extend(r"\\?\UNC".encode_utf16());
                out.extend(&text[1..]);
            } else {
                out.extend(r"\\?\".encode_utf16());
                out.extend(&text);
            }
        } else {
            out = text;
        }
        out.push(0);
        out
    }

    fn done(r: windows::core::Result<()>) -> io::Result<()> {
        r.map_err(|e| match e.code().0 as u32 {
            c if c >> 16 == 0x8007 => io::Error::from_raw_os_error((c & 0xffff) as i32),
            _ => io::Error::other(e.message()),
        })
    }

    struct Copying<'a, 'b> {
        flow: &'a mut Flow<'b>,
        stopped: bool,
    }

    unsafe extern "system" fn step(_: i64, ready: i64, _: i64, _: i64, _: u32, _: LPPROGRESS_ROUTINE_CALLBACK_REASON, _: HANDLE, _: HANDLE, data: *const c_void) -> COPYPROGRESSROUTINE_PROGRESS {
        let state = unsafe { &mut *(data as *mut Copying) };
        if (state.flow)(ready as u64) {
            PROGRESS_CONTINUE
        } else {
            state.stopped = true;
            PROGRESS_CANCEL
        }
    }

    /// Never writes over anything. Takes along dates, attributes and marks.
    pub fn copy_file(from: &Path, to: &Path, flow: &mut Flow) -> io::Result<()> {
        let (a, b) = (wide(from), wide(to));
        let mut state = Copying { flow, stopped: false };
        let flags = COPY_FILE_FAIL_IF_EXISTS | COPY_FILE_ALLOW_DECRYPTED_DESTINATION;
        let result = unsafe {
            CopyFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), Some(step), Some(&raw mut state as *const c_void), None, flags)
        };
        if state.stopped {
            return Err(cancelled());
        }
        done(result)
    }

    /// Never writes over anything, and does not leave the disk.
    pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
        let (a, b) = (wide(from), wide(to));
        done(unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), MOVE_FILE_FLAGS(0)) })
    }

    /// Bytes that are free and all there are.
    pub fn space(folder: &Path) -> Option<(u64, u64)> {
        let path = wide(folder);
        let (mut free, mut total) = (0, 0);
        unsafe { GetDiskFreeSpaceExW(PCWSTR(path.as_ptr()), Some(&mut free), Some(&mut total), None) }.ok()?;
        Some((free, total))
    }

    pub fn attributes(about: &Metadata) -> u32 {
        about.file_attributes()
    }

    pub fn set_attributes(path: &Path, bits: u32) -> io::Result<()> {
        let path = wide(path);
        done(unsafe { SetFileAttributesW(PCWSTR(path.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(if bits == 0 { 0x80 } else { bits })) })
    }

    /// Where a file came from, as the browser wrote it down.
    pub fn zone(path: &Path) -> Option<Vec<u8>> {
        fs::read(mark(path)).ok().filter(|z| z.len() < 65_536)
    }
    pub fn set_zone(path: &Path, zone: &[u8]) -> io::Result<()> {
        fs::write(mark(path), zone)
    }
    fn mark(path: &Path) -> std::ffi::OsString {
        let mut p = path.as_os_str().to_owned();
        p.push(":Zone.Identifier");
        p
    }

    /// Whether the two are on one disk, so that moving is only a new name.
    pub fn same_disk(a: &Path, b: &Path) -> bool {
        let root = |p: &Path| {
            let path = wide(p);
            let mut out = [0u16; 300];
            unsafe { GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut out) }.ok()?;
            Some(out)
        };
        root(a).is_some_and(|r| Some(r) == root(b))
    }

    /// Whether two paths lead to one and the same thing on the disk.
    pub fn same_file(a: &Path, b: &Path) -> bool {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        let who = |p: &Path| {
            // nothing is read; folders and links are asked about themselves
            let file = File::options().access_mode(0).custom_flags(0x0220_0000).open(p).ok()?;
            let mut about = BY_HANDLE_FILE_INFORMATION::default();
            unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut about) }.ok()?;
            let number = (about.nFileIndexHigh as u64) << 32 | about.nFileIndexLow as u64;
            // some drives of other makers have no numbers
            (number != 0).then_some((number, about.dwVolumeSerialNumber, about.nFileSizeHigh, about.nFileSizeLow, about.ftLastWriteTime.dwLowDateTime))
        };
        who(a).is_some_and(|x| Some(x) == who(b))
    }

    #[allow(unused)]
    fn _types(_: BOOL) {}
}

#[cfg(not(windows))]
pub use other::*;
#[cfg(not(windows))]
mod other {
    use super::*;
    use std::io::{Read, Write};
    use std::os::unix::fs::MetadataExt;

    pub fn copy_file(from: &Path, to: &Path, flow: &mut Flow) -> io::Result<()> {
        let mut a = File::open(from)?;
        let mut b = File::create_new(to)?;
        let mut buffer = vec![0; 1 << 18];
        let mut done = 0;
        let result = loop {
            if !flow(done) {
                break Err(cancelled());
            }
            match a.read(&mut buffer).and_then(|n| b.write_all(&buffer[..n]).map(|_| n)) {
                Ok(0) => break Ok(()),
                Ok(n) => done += n as u64,
                Err(e) => break Err(e),
            }
        };
        let result = result.and_then(|_| b.set_modified(a.metadata()?.modified()?)).and_then(|_| fs::set_permissions(to, a.metadata()?.permissions()));
        if result.is_err() {
            let _ = fs::remove_file(to);
        }
        result
    }

    pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
        if fs::symlink_metadata(to).is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to)
    }

    pub fn space(_: &Path) -> Option<(u64, u64)> {
        None
    }
    pub fn attributes(_: &Metadata) -> u32 {
        0
    }
    pub fn set_attributes(_: &Path, _: u32) -> io::Result<()> {
        Ok(())
    }
    pub fn zone(_: &Path) -> Option<Vec<u8>> {
        None
    }
    pub fn set_zone(_: &Path, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
    pub fn same_file(a: &Path, b: &Path) -> bool {
        let who = |p: &Path| fs::symlink_metadata(p).map(|m| (m.dev(), m.ino())).ok();
        who(a).is_some_and(|x| Some(x) == who(b))
    }
    pub fn same_disk(a: &Path, b: &Path) -> bool {
        let dev = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
        dev(a).is_some_and(|d| Some(d) == dev(b))
    }
}
