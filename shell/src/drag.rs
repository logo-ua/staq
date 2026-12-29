//! Dragging files out of the window and into it.

use crate::clipboard::read_list;
use crate::com::Pidl;
use crate::{Effect, Picture};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use windows::core::{implement, Ref, Result, BOOL, HRESULT};
use windows::Win32::Foundation::{COLORREF, DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, LPARAM, POINT, POINTL, SIZE, S_OK};
use windows::Win32::Graphics::Gdi::{CreateDIBSection, ScreenToClient, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lets the window live while its thread waits for something.
pub fn pump() {
    let mut message = MSG::default();
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn effects(e: DROPEFFECT) -> Vec<Effect> {
    [(DROPEFFECT_COPY, Effect::Copy), (DROPEFFECT_MOVE, Effect::Move), (DROPEFFECT_LINK, Effect::Link)].into_iter().filter(|(b, _)| e.0 & b.0 != 0).map(|(_, e)| e).collect()
}

fn code(e: Effect) -> DROPEFFECT {
    match e {
        Effect::None => DROPEFFECT_NONE,
        Effect::Copy => DROPEFFECT_COPY,
        Effect::Move => DROPEFFECT_MOVE,
        Effect::Link => DROPEFFECT_LINK,
    }
}

// -------------------------------------------------------------------- out

/// Files on their way out of the window.
pub struct Outgoing {
    pub files: Vec<PathBuf>,
    /// Drawn under the pointer, which is at the given point of it.
    pub picture: Option<(Picture, i32, i32)>,
    /// Files of an archive can only be copied.
    pub can_move: bool,
    /// Called when the button is let go outside of our own window: the last
    /// moment to make the files. False calls everything off.
    pub prepare: Option<Box<dyn FnOnce() -> bool>>,
}

#[implement(IDropSource)]
struct Source {
    prepare: RefCell<Option<Box<dyn FnOnce() -> bool>>>,
    own: HWND,
}

#[allow(non_snake_case)]
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.contains(MK_RBUTTON) {
            return DRAGDROP_S_CANCEL;
        }
        if keys.contains(MK_LBUTTON) {
            return S_OK;
        }
        // in our own window everybody knows where the files really are
        if !is_over(self.own) {
            if let Some(prepare) = self.prepare.take() {
                if !prepare() {
                    return DRAGDROP_S_CANCEL;
                }
            }
        }
        DRAGDROP_S_DROP
    }
    fn GiveFeedback(&self, _: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

fn is_over(window: HWND) -> bool {
    let mut at = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut at);
        let under = WindowFromPoint(at);
        !under.is_invalid() && GetAncestor(under, GA_ROOT) == window
    }
}

/// The same object Explorer would give for these files.
fn data_of(files: &[PathBuf]) -> Result<IDataObject> {
    unsafe {
        let ids = files.iter().map(|f| Pidl::new(f)).collect::<Result<Vec<_>>>()?;
        let one_folder = files.windows(2).all(|p| p[0].parent() == p[1].parent());
        if one_folder {
            let mut folder: Option<IShellFolder> = None;
            let mut children: Vec<*const ITEMIDLIST> = Vec::new();
            for id in &ids {
                let mut child = std::ptr::null_mut();
                folder = Some(SHBindToParent(id.0, Some(&mut child))?);
                children.push(child);
            }
            if let Some(folder) = folder {
                return folder.GetUIObjectOf(HWND::default(), &children, None);
            }
        }
        let all: Vec<*const ITEMIDLIST> = ids.iter().map(|i| i.0 as *const _).collect();
        SHCreateShellItemArrayFromIDLists(&all)?.BindToHandler(None, &BHID_DataObject)
    }
}

/// Goes on until the files are dropped or taken back. Has to be called on the
/// thread of the window, while the button is held.
pub fn drag(window: isize, what: Outgoing) -> Result<Effect> {
    unsafe {
        let _ = OleInitialize(None);
        let data = data_of(&what.files)?;
        if let Some((picture, x, y)) = &what.picture {
            let _ = attach(&data, picture, *x, *y);
        }
        let source: IDropSource = Source { prepare: RefCell::new(what.prepare), own: HWND(window as _) }.into();
        let may = if what.can_move { DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK } else { DROPEFFECT_COPY };
        let mut done = DROPEFFECT_NONE;
        let result = DoDragDrop(&data, &source, may, &mut done);
        Ok(if result == DRAGDROP_S_DROP { effects(done).first().copied().unwrap_or(Effect::None) } else { Effect::None })
    }
}

unsafe fn attach(data: &IDataObject, picture: &Picture, x: i32, y: i32) -> Result<()> {
    unsafe {
        let helper: IDragSourceHelper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER)?;
        let how = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: picture.width as i32,
                biHeight: -(picture.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut to = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &how, DIB_RGB_COLORS, &mut to, None, 0)?;
        let to = std::slice::from_raw_parts_mut(to as *mut u8, picture.rgba.len());
        for (to, from) in to.chunks_exact_mut(4).zip(picture.rgba.chunks_exact(4)) {
            let a = from[3] as u32;
            let soft = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            to.copy_from_slice(&[soft(from[2]), soft(from[1]), soft(from[0]), from[3]]);
        }
        let image = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: picture.width as i32, cy: picture.height as i32 },
            ptOffset: POINT { x, y },
            hbmpDragImage: bitmap,
            crColorKey: COLORREF(0xffff_ffff),
        };
        helper.InitializeFromBitmap(&image, data)
    }
}

// -------------------------------------------------------------------- in

/// What happens to files that are dragged over the window. Points are in pixels
/// of the window.
pub trait Harbor {
    fn enter(&self, files: &[PathBuf], x: i32, y: i32);
    /// Which effect a drop would have here.
    fn over(&self, x: i32, y: i32, ctrl: bool, shift: bool, allowed: &[Effect]) -> Effect;
    fn leave(&self);
    fn dropped(&self, files: Vec<PathBuf>, effect: Effect, x: i32, y: i32);
}

#[implement(IDropTarget)]
struct Quay {
    window: HWND,
    harbor: Rc<dyn Harbor>,
    /// Draws the picture of the files while they are over the window.
    helper: Option<IDropTargetHelper>,
    welcome: Cell<bool>,
}

impl Quay {
    fn files(data: &Ref<IDataObject>) -> Vec<PathBuf> {
        let format = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        unsafe {
            let Some(Ok(mut medium)) = data.as_ref().map(|d| d.GetData(&format)) else { return Vec::new() };
            let files = read_list(HDROP(medium.u.hGlobal.0));
            ReleaseStgMedium(&mut medium);
            files
        }
    }
    fn point(&self, at: &POINTL) -> POINT {
        let mut p = POINT { x: at.x, y: at.y };
        let _ = unsafe { ScreenToClient(self.window, &mut p) };
        p
    }
    fn effect(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, allowed: DROPEFFECT) -> Effect {
        if !self.welcome.get() {
            return Effect::None;
        }
        let p = self.point(at);
        self.harbor.over(p.x, p.y, keys.contains(MK_CONTROL), keys.contains(MK_SHIFT), &effects(allowed))
    }
}

#[allow(non_snake_case)]
impl IDropTarget_Impl for Quay_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let files = Quay::files(&data);
        self.welcome.set(!files.is_empty());
        let p = self.point(at);
        if !files.is_empty() {
            self.harbor.enter(&files, p.x, p.y);
        }
        unsafe {
            *effect = code(self.effect(keys, at, *effect));
            if let (Some(helper), Some(data)) = (&self.helper, data.as_ref()) {
                let _ = helper.DragEnter(self.window, data, &POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *effect = code(self.effect(keys, at, *effect));
            if let Some(helper) = &self.helper {
                let _ = helper.DragOver(&POINT { x: at.x, y: at.y }, *effect);
            }
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(helper) = &self.helper {
            let _ = unsafe { helper.DragLeave() };
        }
        if self.welcome.replace(false) {
            self.harbor.leave();
        }
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            let done = self.effect(keys, at, *effect);
            if let (Some(helper), Some(data)) = (&self.helper, data.as_ref()) {
                let _ = helper.Drop(data, &POINT { x: at.x, y: at.y }, code(done));
            }
            // whoever sent the files must not delete them: they are moved by us
            *effect = if done == Effect::None { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
            let p = self.point(at);
            if self.welcome.replace(false) {
                self.harbor.dropped(Quay::files(&data), done, p.x, p.y);
            }
        }
        Ok(())
    }
}

/// Lets files be dropped anywhere on the window, instead of whoever was in
/// charge of it. The page inside has windows of its own, all of them are taken.
pub fn accept(window: isize, harbor: Rc<dyn Harbor>) -> Vec<IDropTarget> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(window) };
        true.into()
    }
    unsafe {
        let _ = OleInitialize(None);
        let root = HWND(window as _);
        let mut windows = vec![root];
        let _ = EnumChildWindows(Some(root), Some(each), LPARAM(&raw mut windows as isize));
        let helper: Option<IDropTargetHelper> = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        windows
            .into_iter()
            .filter_map(|w| {
                let quay: IDropTarget = Quay { window: root, harbor: harbor.clone(), helper: helper.clone(), welcome: Cell::new(false) }.into();
                let _ = RevokeDragDrop(w);
                RegisterDragDrop(w, &quay).ok().map(|_| quay)
            })
            .collect()
    }
}
