//! The bin. Nothing is deleted for good here unless it is asked for by name.

use crate::com::*;
use crate::Binned;
use havan_core::names;
use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::core::{implement, Interface, Ref, HRESULT, PCWSTR};
use windows::Win32::Foundation::{FILETIME, PROPERTYKEY};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::*;

/// What `recycle` could not do.
#[derive(Debug)]
pub enum Kept {
    /// This place has no bin, or the file is too big for it.
    NoBin(PathBuf),
    Failed(PathBuf, io::Error),
}

type Log = Rc<RefCell<Vec<Kept>>>;

#[implement(IFileOperationProgressSink)]
struct Watch {
    log: Log,
}

fn path_of(item: &Ref<IShellItem>) -> PathBuf {
    item.as_ref().and_then(|i| unsafe { i.GetDisplayName(SIGDN_FILESYSPATH).ok().map(|p| path(p)) }).unwrap_or_default()
}

/// The copy engine of the shell has numbers of its own, for which the system has
/// no words, or even has words about something else.
pub(crate) fn error(code: HRESULT) -> io::Error {
    let known = match code {
        COPYENGINE_E_ACCESS_DENIED_SRC | COPYENGINE_E_ACCESS_DENIED_DEST | COPYENGINE_E_REQUIRES_ELEVATION => 5,
        COPYENGINE_E_SHARING_VIOLATION_SRC | COPYENGINE_E_SHARING_VIOLATION_DEST => 32,
        COPYENGINE_E_PATH_NOT_FOUND_SRC | COPYENGINE_E_PATH_NOT_FOUND_DEST => 2,
        COPYENGINE_E_PATH_TOO_DEEP_SRC | COPYENGINE_E_PATH_TOO_DEEP_DEST => 206,
        COPYENGINE_E_NET_DISCONNECT_SRC | COPYENGINE_E_NET_DISCONNECT_DEST => 59,
        COPYENGINE_E_DISK_FULL | COPYENGINE_E_DISK_FULL_CLEAN => 112,
        COPYENGINE_E_INTERNET_ITEM_UNAVAILABLE | COPYENGINE_E_INTERNET_ITEM_STORAGE_PROVIDER_ERROR | COPYENGINE_E_INTERNET_ITEM_STORAGE_PROVIDER_PAUSED => 362,
        c if (c.0 as u32) >> 16 == 0x8007 => c.0 & 0xffff,
        c => {
            let text = if (c.0 as u32) >> 16 == 0x8027 { String::new() } else { c.message() };
            // without words of the system the window finds its own for the number
            return io::Error::other(format!("{text} ({:#x})", c.0).trim_start().to_owned());
        }
    };
    io::Error::from_raw_os_error(known)
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for Watch_Impl {
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, item: Ref<IShellItem>, code: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if code.is_err() {
            self.log.borrow_mut().push(Kept::Failed(path_of(&item), error(code)));
        }
        Ok(())
    }
    fn PostMoveItem(&self, _: u32, item: Ref<IShellItem>, _: Ref<IShellItem>, name: &PCWSTR, code: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        if code.is_err() {
            let name = if name.is_null() { path_of(&item) } else { unsafe { name.to_string() }.unwrap_or_default().into() };
            self.log.borrow_mut().push(Kept::Failed(name, error(code)));
        }
        Ok(())
    }
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

fn operate(flags: FILEOPERATION_FLAGS, fill: impl FnOnce(&IFileOperation, &Log) -> windows::core::Result<()>) -> Vec<Kept> {
    let log = Log::default();
    let done = (|| unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        work.SetOperationFlags(FOF_NO_UI | flags)?;
        let watch: IFileOperationProgressSink = Watch { log: log.clone() }.into();
        let seat = work.Advise(&watch)?;
        fill(&work, &log)?;
        let done = work.PerformOperations();
        let _ = work.Unadvise(seat);
        done
    })();
    let mut log = log.take();
    if let Err(e) = done.map_err(|e| e.code()) {
        if log.is_empty() {
            log.push(Kept::Failed(PathBuf::new(), error(e)));
        }
    }
    log
}

/// Moves files to the bin, telling before each how many are there already;
/// false stops. What does not fit into the bin, or has none, stays where it is.
///
/// This is not the usual way of the shell: `IFileOperation` deletes such files
/// for good and asks nobody. `RecycleItem` can only recycle.
pub fn recycle(files: &[PathBuf], told: &(dyn Fn(usize) -> bool + Sync)) -> Vec<Kept> {
    apart(|| {
        let bin = unsafe { SHGetKnownFolderItem::<IShellItem>(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) };
        let mut kept = Vec::new();
        for (i, file) in files.iter().enumerate() {
            if !told(i) {
                break;
            }
            let file = names::real(file);
            if !names::exists(&file) {
                kept.push(Kept::Failed(file, io::ErrorKind::NotFound.into()));
                continue;
            }
            let trouble = bin.clone().and_then(|bin| put(&file, &bin)).err().map(|e| e.code()).filter(|c| c.is_err());
            if names::exists(&file) {
                kept.push(match trouble {
                    Some(code) if !has_no_place(code) => Kept::Failed(file, error(code)),
                    // either the bin is the trouble, or nobody complained and nothing happened
                    _ => Kept::NoBin(file),
                });
            }
        }
        kept
    })
}

fn put(file: &Path, bin: &IShellItem) -> windows::core::Result<()> {
    unsafe {
        // a name the shell cannot say is no name for its bin either
        let item: IShellItem = item(file).map_err(|_| COPYENGINE_E_RECYCLE_PATH_TOO_LONG)?;
        let source: ITransferSource = item.GetParent()?.BindToHandler(None, &BHID_Transfer)?;
        source.RecycleItem(&item, bin, TSF_NORMAL.0 as u32).map(drop)
    }
}

/// The bin itself is the trouble, not the file.
fn has_no_place(code: HRESULT) -> bool {
    matches!(
        code,
        COPYENGINE_E_RECYCLE_UNKNOWN_ERROR
            | COPYENGINE_E_RECYCLE_FORCE_NUKE
            | COPYENGINE_E_RECYCLE_SIZE_TOO_BIG
            | COPYENGINE_E_RECYCLE_PATH_TOO_LONG
            | COPYENGINE_E_RECYCLE_BIN_NOT_FOUND
    )
}

/// Whether what is deleted here can be brought back.
pub fn has_bin(path: &Path) -> bool {
    let Some(root) = path.ancestors().last() else { return false };
    let root = wide_path(root);
    let mut about = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { matches!(GetDriveTypeW(PCWSTR(root.as_ptr())), 3) && SHQueryRecycleBinW(PCWSTR(root.as_ptr()), &mut about).is_ok() }
}

/// How many things are in the bin and how much room they take.
pub fn bin_state() -> (u64, u64) {
    let mut about = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(None, &mut about) } {
        Ok(()) => (about.i64NumItems.max(0) as u64, about.i64Size.max(0) as u64),
        Err(_) => (0, 0),
    }
}

const DISPLACED: windows::core::GUID = windows::core::GUID::from_u128(0x9b174b33_40ff_11d2_a27e_00c04fc30871);
const FROM: PROPERTYKEY = PROPERTYKEY { fmtid: DISPLACED, pid: 2 };
const WHEN: PROPERTYKEY = PROPERTYKEY { fmtid: DISPLACED, pid: 3 };
const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x41cf5ae0_f75a_4806_bd87_59c7d9248eb9), pid: 100 };
const SIZE: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac), pid: 12 };

pub fn bin_list() -> Vec<Binned> {
    apart(|| list().unwrap_or_default())
}

fn list() -> windows::core::Result<Vec<Binned>> {
    unsafe {
        let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
        let all: IEnumShellItems = bin.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = Vec::new();
        loop {
            let mut one = [None];
            let mut n = 0;
            if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                return Ok(out);
            }
            let Some(one) = one[0].take() else { return Ok(out) };
            let Ok(more) = one.cast::<IShellItem2>() else { continue };
            let Ok(id) = one.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).map(|p| text(p)) else { continue };
            // what is shown for a name may lack its ending, if Explorer was told to hide them
            let name = more.GetString(&NAME).or_else(|_| one.GetDisplayName(SIGDN_PARENTRELATIVE)).map(|p| text(p)).unwrap_or_default();
            let kind = one.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).unwrap_or_default();
            let dir = kind.contains(SFGAO_FOLDER) && !kind.contains(SFGAO_STREAM);
            let time = more.GetFileTime(&WHEN).ok().map(|t: FILETIME| {
                ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as i64 / 10_000 - 11_644_473_600_000
            });
            out.push(Binned {
                id,
                name,
                from: more.GetString(&FROM).map(|p| text(p)).unwrap_or_default(),
                dir,
                size: more.GetUInt64(&SIZE).ok(),
                gone: time,
            });
        }
    }
}

/// Puts things back where they were. A taken place gives them another name.
pub fn bin_restore(what: &[Binned]) -> Vec<(String, io::Error)> {
    move_out(what, |work, one| {
        let folder = PathBuf::from(&one.from);
        std::fs::create_dir_all(&folder).map_err(|e| windows::core::Error::from_hresult(HRESULT(0x8007_0000u32 as i32 | e.raw_os_error().unwrap_or(5))))?;
        let name = wide(&one.name);
        unsafe { work.MoveItem(&shell_item(&one.id)?, &item::<IShellItem>(&folder)?, PCWSTR(name.as_ptr()), None) }
    })
}

/// Deletes some things in the bin for good.
pub fn bin_purge(what: &[Binned]) -> Vec<(String, io::Error)> {
    move_out(what, |work, one| unsafe { work.DeleteItem(&shell_item(&one.id)?, None) })
}

fn move_out(what: &[Binned], add: impl Fn(&IFileOperation, &Binned) -> windows::core::Result<()> + Send + Sync) -> Vec<(String, io::Error)> {
    apart(|| {
        let log = operate(FOF_RENAMEONCOLLISION, |work, log| {
            for one in what {
                if let Err(e) = add(work, one) {
                    log.borrow_mut().push(Kept::Failed(PathBuf::from(&one.name), error(e.code())));
                }
            }
            Ok(())
        });
        let plain = log.into_iter().map(|k| match k {
            Kept::NoBin(p) => (p, io::ErrorKind::Other.into()),
            Kept::Failed(p, e) => (p, e),
        });
        plain.map(|(p, e)| (p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()), e)).collect()
    })
}

pub fn bin_empty() -> io::Result<()> {
    apart(|| unsafe { SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.map_err(|e| error(e.code())))
}
