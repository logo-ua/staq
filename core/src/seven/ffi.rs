//! The binary interface of 7-Zip: tables of functions, the same on Windows and
//! Linux except for the width of a letter.

use std::ffi::c_void;
use std::marker::PhantomData;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

pub type Hresult = i32;
pub const S_OK: Hresult = 0;
pub const S_FALSE: Hresult = 1;
pub const E_NOTIMPL: Hresult = 0x80004001u32 as i32;
pub const E_NOINTERFACE: Hresult = 0x80004002u32 as i32;
pub const E_ABORT: Hresult = 0x80004004u32 as i32;
pub const E_FAIL: Hresult = 0x80004005u32 as i32;
pub const E_OUTOFMEMORY: Hresult = 0x8007000eu32 as i32;

#[cfg(windows)]
pub type WChar = u16;
#[cfg(not(windows))]
pub type WChar = u32;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Guid(pub u32, pub u16, pub u16, pub [u8; 8]);

const fn iid(group: u8, sub: u8) -> Guid {
    Guid(0x23170f69, 0x40c1, 0x278a, [0, 0, 0, group, 0, sub, 0, 0])
}

pub const IID_UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const IID_PROGRESS: Guid = iid(0, 5);
pub const IID_SEQ_IN: Guid = iid(3, 1);
pub const IID_SEQ_OUT: Guid = iid(3, 2);
pub const IID_IN: Guid = iid(3, 3);
pub const IID_OUT: Guid = iid(3, 4);
pub const IID_PASSWORD: Guid = iid(5, 0x10);
pub const IID_PASSWORD_2: Guid = iid(5, 0x11);
pub const IID_SET_PROPS: Guid = iid(6, 0x03);
pub const IID_OPEN_CALLBACK: Guid = iid(6, 0x10);
pub const IID_EXTRACT_CALLBACK: Guid = iid(6, 0x20);
pub const IID_VOLUME_CALLBACK: Guid = iid(6, 0x30);
pub const IID_ARC_GET_STREAM: Guid = iid(6, 0x40);
pub const IID_IN_ARCHIVE: Guid = iid(6, 0x60);
pub const IID_UPDATE_CALLBACK: Guid = iid(6, 0x80);
pub const IID_OUT_ARCHIVE: Guid = iid(6, 0xa0);

/// PROPVARIANT, with the extra word it has on 64-bit Windows.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    pub vt: u16,
    pub pad: [u16; 3],
    pub value: u64,
    #[cfg(windows)]
    pub extra: u64,
}

impl Variant {
    pub const EMPTY: Self = Self {
        vt: 0,
        pad: [0; 3],
        value: 0,
        #[cfg(windows)]
        extra: 0,
    };
    pub fn new(vt: u16, value: u64) -> Self {
        Self { vt, value, ..Self::EMPTY }
    }
}

pub const VT_BSTR: u16 = 8;
pub const VT_BOOL: u16 = 11;
pub const VT_UI1: u16 = 17;
pub const VT_UI2: u16 = 18;
pub const VT_UI4: u16 = 19;
pub const VT_UI8: u16 = 21;
pub const VT_FILETIME: u16 = 64;

type This = *mut c_void;

#[repr(C)]
pub struct UnknownV {
    pub query: unsafe extern "system" fn(This, *const Guid, *mut This) -> Hresult,
    pub add: unsafe extern "system" fn(This) -> u32,
    pub release: unsafe extern "system" fn(This) -> u32,
}

#[repr(C)]
pub struct SeqInV {
    pub base: UnknownV,
    pub read: unsafe extern "system" fn(This, *mut u8, u32, *mut u32) -> Hresult,
}

#[repr(C)]
pub struct InV {
    pub base: SeqInV,
    pub seek: unsafe extern "system" fn(This, i64, u32, *mut u64) -> Hresult,
}

#[repr(C)]
pub struct SeqOutV {
    pub base: UnknownV,
    pub write: unsafe extern "system" fn(This, *const u8, u32, *mut u32) -> Hresult,
}

#[repr(C)]
pub struct OutV {
    pub base: SeqOutV,
    pub seek: unsafe extern "system" fn(This, i64, u32, *mut u64) -> Hresult,
    pub set_size: unsafe extern "system" fn(This, u64) -> Hresult,
}

#[repr(C)]
pub struct ProgressV {
    pub base: UnknownV,
    pub total: unsafe extern "system" fn(This, u64) -> Hresult,
    pub completed: unsafe extern "system" fn(This, *const u64) -> Hresult,
}

#[repr(C)]
pub struct OpenCallbackV {
    pub base: UnknownV,
    pub total: unsafe extern "system" fn(This, *const u64, *const u64) -> Hresult,
    pub completed: unsafe extern "system" fn(This, *const u64, *const u64) -> Hresult,
}

#[repr(C)]
pub struct VolumeCallbackV {
    pub base: UnknownV,
    pub property: unsafe extern "system" fn(This, u32, *mut Variant) -> Hresult,
    pub stream: unsafe extern "system" fn(This, *const WChar, *mut This) -> Hresult,
}

#[repr(C)]
pub struct PasswordV {
    pub base: UnknownV,
    pub get: unsafe extern "system" fn(This, *mut *mut WChar) -> Hresult,
}

#[repr(C)]
pub struct Password2V {
    pub base: UnknownV,
    pub get: unsafe extern "system" fn(This, *mut i32, *mut *mut WChar) -> Hresult,
}

#[repr(C)]
pub struct ExtractCallbackV {
    pub base: ProgressV,
    pub stream: unsafe extern "system" fn(This, u32, *mut This, i32) -> Hresult,
    pub prepare: unsafe extern "system" fn(This, i32) -> Hresult,
    pub result: unsafe extern "system" fn(This, i32) -> Hresult,
}

#[repr(C)]
pub struct UpdateCallbackV {
    pub base: ProgressV,
    pub info: unsafe extern "system" fn(This, u32, *mut i32, *mut i32, *mut u32) -> Hresult,
    pub property: unsafe extern "system" fn(This, u32, u32, *mut Variant) -> Hresult,
    pub stream: unsafe extern "system" fn(This, u32, *mut This) -> Hresult,
    pub result: unsafe extern "system" fn(This, i32) -> Hresult,
}

#[repr(C)]
pub struct InArchiveV {
    pub base: UnknownV,
    pub open: unsafe extern "system" fn(This, This, *const u64, This) -> Hresult,
    pub close: unsafe extern "system" fn(This) -> Hresult,
    pub count: unsafe extern "system" fn(This, *mut u32) -> Hresult,
    pub property: unsafe extern "system" fn(This, u32, u32, *mut Variant) -> Hresult,
    pub extract: unsafe extern "system" fn(This, *const u32, u32, i32, This) -> Hresult,
    pub arc_property: unsafe extern "system" fn(This, u32, *mut Variant) -> Hresult,
    pub _rest: [usize; 4],
}

#[repr(C)]
pub struct ArcGetStreamV {
    pub base: UnknownV,
    pub get: unsafe extern "system" fn(This, u32, *mut This) -> Hresult,
}

#[repr(C)]
pub struct OutArchiveV {
    pub base: UnknownV,
    pub update: unsafe extern "system" fn(This, This, u32, This) -> Hresult,
    pub time_type: unsafe extern "system" fn(This, *mut u32) -> Hresult,
}

#[repr(C)]
pub struct SetPropsV {
    pub base: UnknownV,
    pub set: unsafe extern "system" fn(This, *const *const WChar, *const Variant, u32) -> Hresult,
}

// -------------------------------------------------------------------- objects of the library

/// A counted reference to an object; `V` is its table of functions.
pub struct Ptr<V>(This, PhantomData<V>);

unsafe impl<V> Send for Ptr<V> {}
unsafe impl<V> Sync for Ptr<V> {}

impl<V> Ptr<V> {
    /// Takes over one reference.
    pub unsafe fn own(raw: This) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw, PhantomData))
    }
    pub fn raw(&self) -> This {
        self.0
    }
    pub fn v(&self) -> &V {
        unsafe { &**(self.0 as *const *const V) }
    }
    pub fn query<W>(&self, iid: &Guid) -> Option<Ptr<W>> {
        let mut out = null_mut();
        unsafe {
            let table = &**(self.0 as *const *const UnknownV);
            if (table.query)(self.0, iid, &mut out) == S_OK { Ptr::own(out) } else { None }
        }
    }
}

impl<V> Clone for Ptr<V> {
    fn clone(&self) -> Self {
        unsafe { ((**(self.0 as *const *const UnknownV)).add)(self.0) };
        Self(self.0, PhantomData)
    }
}

impl<V> Drop for Ptr<V> {
    fn drop(&mut self) {
        unsafe { ((**(self.0 as *const *const UnknownV)).release)(self.0) };
    }
}

// -------------------------------------------------------------------- objects of our own

/// Something the library may call. Every kind has one table; other interfaces of
/// the same thing are separate small objects that share its state.
pub trait Face: Send + Sync + Sized + 'static {
    type Table: 'static;
    const TABLE: &'static Self::Table;
    const NAMES: &'static [Guid];
    fn other(&self, _: &Guid) -> *mut c_void {
        null_mut()
    }
}

#[repr(C)]
pub struct Object<T: Face> {
    table: *const T::Table,
    count: AtomicU32,
    state: T,
}

impl<T: Face> Object<T> {
    pub fn new(state: T) -> Ptr<T::Table> {
        let raw = Self::raw(state);
        unsafe { Ptr::own(raw).unwrap() }
    }
    /// For handing over to the library, which will release it.
    pub fn raw(state: T) -> *mut c_void {
        Box::into_raw(Box::new(Self { table: T::TABLE, count: AtomicU32::new(1), state })).cast()
    }
    pub unsafe fn state<'a>(this: *mut c_void) -> &'a T {
        unsafe { &(*(this as *const Self)).state }
    }
}

pub const fn unknown<T: Face>() -> UnknownV {
    UnknownV { query: query::<T>, add: add::<T>, release: release::<T> }
}

unsafe extern "system" fn query<T: Face>(this: This, iid: *const Guid, out: *mut This) -> Hresult {
    unsafe {
        let iid = &*iid;
        if *iid == IID_UNKNOWN || T::NAMES.contains(iid) {
            add::<T>(this);
            *out = this;
        } else {
            *out = Object::<T>::state(this).other(iid);
        }
        if (*out).is_null() { E_NOINTERFACE } else { S_OK }
    }
}

unsafe extern "system" fn add<T: Face>(this: This) -> u32 {
    unsafe { (*(this as *const Object<T>)).count.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release<T: Face>(this: This) -> u32 {
    unsafe {
        let left = (*(this as *const Object<T>)).count.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            drop(Box::from_raw(this as *mut Object<T>));
        }
        left
    }
}
