//! The shell speaks COM, and wants a thread that is prepared for it.

use havan_core::names;
use std::ffi::c_void;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::core::{Interface, Result, PCWSTR, PWSTR};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFree, IShellItem, SHCreateItemFromParsingName, SHParseDisplayName};

struct Ready;
impl Drop for Ready {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Runs work of the shell on a thread of its own, so that nothing else waits.
pub fn apart<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        s.spawn(|| {
            let _ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok().then_some(Ready);
            work()
        })
        .join()
        .unwrap()
    })
}

pub fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// The shell does not like `\\?\` in front of a path. It is left only where
/// without it another file would be meant: a refusal is better than a mistake.
pub fn wide_path(path: &Path) -> Vec<u16> {
    if names::has_strange(path) {
        return wide(names::exact(path));
    }
    let text: Vec<u16> = path.as_os_str().encode_wide().collect();
    let strip = |p: &str| text.strip_prefix(&p.encode_utf16().collect::<Vec<_>>()[..]);
    let mut out = match strip(r"\\?\UNC\") {
        Some(rest) => r"\\".encode_utf16().chain(rest.iter().copied()).collect(),
        None => strip(r"\\?\").unwrap_or(&text).to_vec(),
    };
    out.push(0);
    out
}

/// Text that came from the shell, freed on the way.
pub unsafe fn text(p: PWSTR) -> String {
    let out = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    out
}
pub unsafe fn path(p: PWSTR) -> PathBuf {
    let out = std::ffi::OsString::from_wide(unsafe { p.as_wide() }).into();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    out
}

pub fn item<T: Interface>(path: &Path) -> Result<T> {
    let path = wide_path(path);
    unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }
}

pub fn shell_item(name: &str) -> Result<IShellItem> {
    let name = wide(name);
    unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }
}

/// How the shell names files: a list of ids.
pub struct Pidl(pub *mut ITEMIDLIST);
impl Pidl {
    pub fn new(path: &Path) -> Result<Self> {
        let path = wide_path(path);
        let mut out = std::ptr::null_mut();
        unsafe { SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut out, 0, None)? };
        Ok(Self(out))
    }
}
impl Drop for Pidl {
    fn drop(&mut self) {
        unsafe { ILFree(Some(self.0)) };
    }
}
