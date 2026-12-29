//! The menu Explorer would show for files, with everything other programs have
//! added to it.

use crate::com::Pidl;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{Interface, Result, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The files have to be in one folder.
fn menu_of(window: HWND, files: &[PathBuf]) -> Result<IContextMenu> {
    unsafe {
        let ids = files.iter().map(|f| Pidl::new(f)).collect::<Result<Vec<_>>>()?;
        let mut folder: Option<IShellFolder> = None;
        let mut children: Vec<*const ITEMIDLIST> = Vec::new();
        for id in &ids {
            let mut child = std::ptr::null_mut();
            folder = Some(SHBindToParent(id.0, Some(&mut child))?);
            children.push(child);
        }
        let folder = folder.ok_or(windows::Win32::Foundation::E_INVALIDARG)?;
        folder.GetUIObjectOf(window, &children, None)
    }
}

unsafe extern "system" fn forward(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, menu: usize) -> LRESULT {
    unsafe {
        if matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            // the submenus fill and draw themselves
            let menu = &*(menu as *const IContextMenu);
            if let Ok(menu) = menu.cast::<IContextMenu3>() {
                let mut result = LRESULT(0);
                if menu.HandleMenuMsg2(message, w, l, Some(&mut result)).is_ok() {
                    return if message == WM_MENUCHAR { result } else { LRESULT((message != WM_INITMENUPOPUP) as isize) };
                }
            } else if let Ok(menu) = menu.cast::<IContextMenu2>() {
                if menu.HandleMenuMsg(message, w, l).is_ok() {
                    return LRESULT(0);
                }
            }
        }
        DefSubclassProc(window, message, w, l)
    }
}

/// Shows the menu at a point of the screen and does what is chosen. Has to be
/// called on the thread of the window.
pub fn system_menu(window: isize, files: &[PathBuf], x: i32, y: i32) -> Result<()> {
    unsafe {
        let window = HWND(window as _);
        let menu = menu_of(window, files)?;
        let popup = CreatePopupMenu()?;
        let more = if GetKeyState(VK_SHIFT.0 as i32) < 0 { CMF_EXTENDEDVERBS } else { CMF_NORMAL };
        let mut result = menu.QueryContextMenu(popup, 0, 1, 0x7fff, CMF_EXPLORE | more).ok();
        if result.is_ok() {
            let _ = SetWindowSubclass(window, Some(forward), 77, &raw const menu as usize);
            let _ = SetForegroundWindow(window);
            let chosen = TrackPopupMenuEx(popup, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, window, None);
            let _ = RemoveWindowSubclass(window, Some(forward), 77);
            if chosen.0 > 0 {
                result = invoke(&menu, window, (chosen.0 - 1) as usize as *const u8, (chosen.0 - 1) as usize as *const u16, Some(POINT { x, y }));
            }
        }
        let _ = DestroyMenu(popup);
        result
    }
}

/// `verb` is the address of a text, or a small number.
unsafe fn invoke(menu: &IContextMenu, window: HWND, verb: *const u8, verb_w: *const u16, at: Option<POINT>) -> Result<()> {
    let how = CMINVOKECOMMANDINFOEX {
        cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
        fMask: SEE_MASK_UNICODE | if at.is_some() { CMIC_MASK_PTINVOKE } else { 0 },
        hwnd: window,
        lpVerb: PCSTR(verb),
        lpVerbW: PCWSTR(verb_w),
        nShow: SW_SHOWNORMAL.0,
        ptInvoke: at.unwrap_or_default(),
        ..Default::default()
    };
    unsafe { menu.InvokeCommand(&raw const how as *const CMINVOKECOMMANDINFO) }
}

/// Does what a line of the menu would do, by its name.
pub(crate) fn verb(file: &Path, name: PCWSTR) -> Result<()> {
    unsafe {
        let menu = menu_of(HWND::default(), &[file.into()])?;
        let popup = CreatePopupMenu()?;
        let result = menu.QueryContextMenu(popup, 0, 1, 0x7fff, CMF_NORMAL).ok().and_then(|_| {
            let plain: Vec<u8> = name.to_string().unwrap_or_default().bytes().chain([0]).collect();
            invoke(&menu, HWND::default(), plain.as_ptr(), name.0, None)
        });
        let _ = DestroyMenu(popup);
        result?;
        // it goes on by itself for a while, and needs this thread to live
        let root = crate::com::wide_path(file);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(6) && GetDriveTypeW(PCWSTR(root.as_ptr())) != 1 {
            crate::drag::pump();
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}
