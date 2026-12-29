//! Files on the clipboard, the way Explorer puts them there.

use crate::com::wide_path;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

struct Open;
impl Open {
    fn new(owner: isize) -> io::Result<Self> {
        // somebody else may be looking at it just now
        for _ in 0..20 {
            if unsafe { OpenClipboard(Some(HWND(owner as _)).filter(|h| !h.is_invalid())) }.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(io::ErrorKind::ResourceBusy.into())
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

pub(crate) unsafe fn global(data: &[u8]) -> io::Result<HGLOBAL> {
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)).map_err(|_| io::ErrorKind::OutOfMemory)?;
        let to = GlobalLock(memory) as *mut u8;
        std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
        let _ = GlobalUnlock(memory);
        Ok(memory)
    }
}

unsafe fn put(format: u32, data: &[u8]) -> io::Result<()> {
    unsafe {
        let memory = global(data)?;
        SetClipboardData(format, Some(HANDLE(memory.0))).map(drop).map_err(|e| {
            let _ = GlobalFree(Some(memory));
            io::Error::other(e.message())
        })
    }
}

/// A list of files as the system passes it around.
pub(crate) fn file_list(files: &[PathBuf]) -> Vec<u8> {
    let head = DROPFILES { pFiles: size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
    let mut data = unsafe { std::slice::from_raw_parts(&raw const head as *const u8, size_of::<DROPFILES>()) }.to_vec();
    for file in files {
        data.extend(wide_path(file).iter().flat_map(|c| c.to_le_bytes()));
    }
    data.extend([0, 0]);
    data
}

pub(crate) unsafe fn read_list(list: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(list, u32::MAX, None);
        (0..count)
            .map(|i| {
                let mut name = vec![0u16; DragQueryFileW(list, i, None) as usize + 1];
                let n = DragQueryFileW(list, i, Some(&mut name)) as usize;
                std::ffi::OsString::from_wide(&name[..n]).into()
            })
            .collect()
    }
}

/// Puts files on the clipboard; cut ones go away when they are pasted. Without
/// files on the disk only the names go there, as text.
pub fn put_files(owner: isize, files: &[PathBuf], cut: bool, names: Option<&str>) -> io::Result<()> {
    let _open = Open::new(owner)?;
    unsafe {
        EmptyClipboard().map_err(|e| io::Error::other(e.message()))?;
        if !files.is_empty() {
            put(CF_HDROP.0 as u32, &file_list(files))?;
            let effect: u32 = if cut { 2 } else { 5 };
            put(RegisterClipboardFormatW(w!("Preferred DropEffect")), &effect.to_le_bytes())?;
        }
        if let Some(names) = names {
            put(CF_UNICODETEXT.0 as u32, &names.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())?;
        }
    }
    Ok(())
}

/// The files on the clipboard and whether they were cut.
pub fn get_files(owner: isize) -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        IsClipboardFormatAvailable(CF_HDROP.0 as u32).ok()?;
        let _open = Open::new(owner).ok()?;
        let list = HDROP(GetClipboardData(CF_HDROP.0 as u32).ok()?.0);
        let files = read_list(list);
        let mut cut = false;
        if let Ok(data) = GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))) {
            let memory = HGLOBAL(data.0);
            let at = GlobalLock(memory) as *const u32;
            if !at.is_null() && GlobalSize(memory) >= 4 {
                // copying is offered together with moving unless it was cut
                cut = at.read_unaligned() & 3 == 2;
            }
            let _ = GlobalUnlock(memory);
        }
        Some((files, cut)).filter(|(f, _)| !f.is_empty())
    }
}

/// Whether there is something to paste, without taking it.
pub fn has_files() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32) }.is_ok()
}

/// Changes whenever anybody puts something on the clipboard.
pub fn clipboard_age() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

pub fn clear_clipboard(owner: isize) {
    if let Ok(_open) = Open::new(owner) {
        let _ = unsafe { EmptyClipboard() };
    }
}
