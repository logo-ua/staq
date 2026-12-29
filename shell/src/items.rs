//! Files as the shell sees them: opened, shown, explained.

use crate::com::*;
use crate::{Drive, Known, Picture};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{w, Interface, GUID, PCWSTR};
use windows::Win32::Foundation::{HWND, SIZE};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HBITMAP};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn io(e: windows::core::Error) -> io::Error {
    match e.code().0 as u32 {
        c if c >> 16 == 0x8007 => io::Error::from_raw_os_error((c & 0xffff) as i32),
        _ => io::Error::other(e.message()),
    }
}

/// Without this the system would put a box on the screen for every card reader
/// that is asked how full it is and has no card in it.
pub fn quiet() {
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS) };
}

pub fn known() -> Vec<Known> {
    let of = |kind, id: &GUID| Some(Known { kind, path: unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().map(|p| path(p))? } });
    let all: Vec<Known> = [
        of("downloads", &FOLDERID_Downloads),
        of("desktop", &FOLDERID_Desktop),
        of("documents", &FOLDERID_Documents),
        of("pictures", &FOLDERID_Pictures),
        of("music", &FOLDERID_Music),
        of("videos", &FOLDERID_Videos),
        of("home", &FOLDERID_Profile),
        of("onedrive", &FOLDERID_SkyDrive),
    ]
    .into_iter()
    .flatten()
    .collect();
    // a folder may have been moved to a computer that is off now: it is not waited
    // for, and is shown all the same
    let (to, from) = channel();
    for (i, k) in all.iter().enumerate() {
        let (to, path) = (to.clone(), k.path.clone());
        std::thread::spawn(move || to.send((i, path.is_dir())));
    }
    drop(to);
    let end = Instant::now() + Duration::from_millis(700);
    let mut there = vec![true; all.len()];
    while let Ok((i, yes)) = from.recv_timeout(end.saturating_duration_since(Instant::now())) {
        there[i] = yes;
    }
    all.into_iter().zip(there).filter(|(_, yes)| *yes).map(|(k, _)| k).collect()
}

/// Which letters are taken, one bit for each: a cheap way to notice a stick.
pub fn letters() -> u32 {
    unsafe { GetLogicalDrives() }
}

pub fn drives() -> Vec<Drive> {
    let mask = letters();
    (0..26u8).filter(|i| mask >> i & 1 == 1).filter_map(|i| drive(&format!("{}:\\", (b'A' + i) as char))).collect()
}

fn drive(root: &str) -> Option<Drive> {
    let name = wide(root);
    let name = PCWSTR(name.as_ptr());
    let kind = match unsafe { GetDriveTypeW(name) } {
        2 => "removable",
        3 | 6 => "fixed",
        4 => "network",
        5 => "optical",
        _ => return None,
    };
    let Fill { free, total, label } = if kind == "network" { far(root) } else { fill(root) };
    // floppy drives and empty card readers would only make noise
    Some(Drive { path: root.into(), label, kind, free, total }).filter(|d| d.total > 0 || matches!(kind, "optical" | "network"))
}

/// How full a disk is, and what it is called.
#[derive(Default, Clone)]
struct Fill {
    free: u64,
    total: u64,
    label: String,
}

fn fill(root: &str) -> Fill {
    let name = wide(root);
    let name = PCWSTR(name.as_ptr());
    let (mut free, mut total) = (0, 0);
    let mut label = [0u16; 261];
    let _ = unsafe { GetDiskFreeSpaceExW(name, Some(&mut free), Some(&mut total), None) };
    if total > 0 {
        let _ = unsafe { GetVolumeInformationW(name, Some(&mut label), None, None, None, None) };
    }
    let end = label.iter().position(|c| *c == 0).unwrap_or(0);
    Fill { free, total, label: String::from_utf16_lossy(&label[..end]) }
}

/// A computer on the network that is off keeps everybody waiting for half a
/// minute. So it is asked on the side, and until it answers what was known is told.
fn far(root: &str) -> Fill {
    /// What was known, and whether it is being asked just now.
    static KNOWN: Mutex<BTreeMap<String, (Fill, bool)>> = Mutex::new(BTreeMap::new());
    let asked = std::mem::replace(&mut KNOWN.lock().unwrap().entry(root.into()).or_default().1, true);
    if !asked {
        let (to, from) = channel();
        let root = root.to_string();
        std::thread::spawn(move || {
            let new = fill(&root);
            KNOWN.lock().unwrap().insert(root, (new, false));
            let _ = to.send(());
        });
        let _ = from.recv_timeout(Duration::from_millis(250));
    }
    KNOWN.lock().unwrap().get(root).map(|k| k.0.clone()).unwrap_or_default()
}

fn execute(path: &Path, verb: PCWSTR, mask: u32) -> io::Result<()> {
    let file = wide_path(path);
    // an address like `ms-settings:` is in no folder
    let folder = path.parent().filter(|p| !p.as_os_str().is_empty()).map(wide_path);
    let mut how = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: mask,
        lpVerb: verb,
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: folder.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut how) }.map_err(io)
}

/// Opens a file the way a double click does.
pub fn open(path: &Path) -> io::Result<()> {
    // the thread does not live long enough for work left for later
    let done = apart(|| execute(path, PCWSTR::null(), SEE_MASK_NOASYNC));
    match done.as_ref().map_err(|e| e.raw_os_error()) {
        // the system has told about these itself: taken back, nothing to open it with
        Err(Some(1223 | 1155)) => Ok(()),
        _ => done,
    }
}

/// Lets choose a program. The dialog is of the system.
pub fn open_with(path: &Path) -> io::Result<()> {
    apart(|| {
        let file = wide_path(path);
        let what = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_EXEC | OAIF_ALLOW_REGISTRATION };
        unsafe { SHOpenWithDialog(None, &what) }.map_err(io)
    })
}

/// The sheet with everything the system knows about a file. It lives as long as
/// the thread that asked for it, so this has to be the thread of a window.
pub fn properties(window: isize, path: &Path) -> io::Result<()> {
    let file = wide_path(path);
    let shown = unsafe { SHObjectProperties(Some(HWND(window as _)), SHOP_FILEPATH, PCWSTR(file.as_ptr()), PCWSTR::null()) };
    if shown.as_bool() { Ok(()) } else { Err(io::ErrorKind::NotFound.into()) }
}

/// Where a shortcut leads.
pub fn follow(path: &Path) -> Option<PathBuf> {
    apart(|| unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file = wide_path(path);
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        let mut to = [0u16; 1024];
        link.GetPath(&mut to, std::ptr::null_mut::<WIN32_FIND_DATAW>(), 0).ok()?;
        let end = to.iter().position(|c| *c == 0)?;
        Some(PathBuf::from(String::from_utf16(&to[..end]).ok()?)).filter(|p| !p.as_os_str().is_empty())
    })
}

/// What Explorer would show for a file: a small copy of its contents, or, when
/// asked for, the icon.
pub fn image(path: &Path, size: u32, icon: bool) -> Option<Picture> {
    apart(|| unsafe {
        let factory: IShellItemImageFactory = item(path).ok()?;
        let how = if icon { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY } | SIIGBF_BIGGERSIZEOK;
        let bitmap = factory.GetImage(SIZE { cx: size as i32, cy: size as i32 }, how).ok()?;
        let picture = picture(bitmap);
        let _ = DeleteObject(bitmap.into());
        picture
    })
}

unsafe fn picture(bitmap: HBITMAP) -> Option<Picture> {
    unsafe {
        let mut about = BITMAP::default();
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&raw mut about as *mut _)) == 0 {
            return None;
        }
        let (width, height) = (about.bmWidth, about.bmHeight.abs());
        if width <= 0 || height <= 0 || width > 4096 || height > 4096 {
            return None;
        }
        let mut how = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut data = vec![0u8; (width * height * 4) as usize];
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, height as u32, Some(data.as_mut_ptr() as *mut _), &mut how, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        // pictures without transparency leave its place empty
        let solid = data.chunks_exact(4).all(|p| p[3] == 0);
        for p in data.chunks_exact_mut(4) {
            p.swap(0, 2);
            match p[3] {
                _ if solid => p[3] = 255,
                0 | 255 => {}
                a => p[..3].iter_mut().for_each(|c| *c = ((*c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8),
            }
        }
        Some(Picture { width: width as u32, height: height as u32, rgba: data })
    }
}

/// What the system calls this kind of files, «Документ Microsoft Word».
pub fn kind(path: &Path) -> Option<String> {
    apart(|| {
        let file = wide_path(path);
        let mut about = SHFILEINFOW::default();
        unsafe { SHGetFileInfoW(PCWSTR(file.as_ptr()), Default::default(), Some(&mut about), size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME) };
        let end = about.szTypeName.iter().position(|c| *c == 0)?;
        Some(String::from_utf16_lossy(&about.szTypeName[..end])).filter(|t| !t.is_empty())
    })
}

/// Lets a stick or a disc go.
pub fn eject(root: &Path) -> io::Result<()> {
    apart(|| crate::menu::verb(root, w!("Eject")).map_err(io))
}
