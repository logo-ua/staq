//! Strings the way the library passes them: with their length in front, and
//! allocated by the same hand that will free them.

use super::ffi::WChar;

#[cfg(windows)]
#[link(name = "oleaut32")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    fn SysFreeString(text: *mut u16);
    fn SysStringLen(text: *const u16) -> u32;
    fn SysStringByteLen(text: *const u16) -> u32;
}

/// On other systems the library brings these functions along.
#[cfg(not(windows))]
mod own {
    use super::WChar;
    use std::sync::OnceLock;
    pub struct Own {
        pub alloc: unsafe extern "C" fn(*const WChar, u32) -> *mut WChar,
        pub free: unsafe extern "C" fn(*mut WChar),
        pub length: unsafe extern "C" fn(*const WChar) -> u32,
        pub bytes: unsafe extern "C" fn(*const WChar) -> u32,
    }
    pub static OWN: OnceLock<Own> = OnceLock::new();
}
#[cfg(not(windows))]
#[allow(non_snake_case)]
unsafe fn SysAllocStringLen(text: *const WChar, length: u32) -> *mut WChar {
    unsafe { (own::OWN.get().unwrap().alloc)(text, length) }
}
#[cfg(not(windows))]
#[allow(non_snake_case)]
unsafe fn SysFreeString(text: *mut WChar) {
    unsafe { (own::OWN.get().unwrap().free)(text) }
}
#[cfg(not(windows))]
#[allow(non_snake_case)]
unsafe fn SysStringLen(text: *const WChar) -> u32 {
    unsafe { (own::OWN.get().unwrap().length)(text) }
}
#[cfg(not(windows))]
#[allow(non_snake_case)]
unsafe fn SysStringByteLen(text: *const WChar) -> u32 {
    unsafe { (own::OWN.get().unwrap().bytes)(text) }
}

#[cfg(not(windows))]
pub unsafe fn learn(library: &libloading::Library) -> Result<(), libloading::Error> {
    unsafe extern "C" {
        fn setlocale(what: i32, to: *const std::ffi::c_char) -> *const std::ffi::c_char;
    }
    unsafe {
        setlocale(6, c"C.UTF-8".as_ptr());
        let _ = own::OWN.set(own::Own {
            alloc: *library.get(b"SysAllocStringLen")?,
            free: *library.get(b"SysFreeString")?,
            length: *library.get(b"SysStringLen")?,
            bytes: *library.get(b"SysStringByteLen")?,
        });
        Ok(())
    }
}

#[cfg(windows)]
pub fn wide(text: &str) -> Vec<WChar> {
    text.encode_utf16().chain([0]).collect()
}
#[cfg(not(windows))]
pub fn wide(text: &str) -> Vec<WChar> {
    text.chars().map(|c| c as u32).chain([0]).collect()
}

#[cfg(windows)]
fn narrow(text: &[WChar]) -> String {
    String::from_utf16_lossy(text)
}
#[cfg(not(windows))]
fn narrow(text: &[WChar]) -> String {
    text.iter().map(|c| char::from_u32(*c).unwrap_or('\u{fffd}')).collect()
}

/// A string that the library will free.
pub fn give(text: &str) -> *mut WChar {
    let wide = wide(text);
    unsafe { SysAllocStringLen(wide.as_ptr(), wide.len() as u32 - 1) }
}

/// Reads a string and frees it.
pub unsafe fn take(text: *mut WChar) -> String {
    if text.is_null() {
        return String::new();
    }
    unsafe {
        let out = narrow(std::slice::from_raw_parts(text, SysStringLen(text) as usize));
        SysFreeString(text);
        out
    }
}

/// The same for strings that hold bytes and not letters.
pub unsafe fn take_bytes(text: *mut WChar) -> Vec<u8> {
    if text.is_null() {
        return Vec::new();
    }
    unsafe {
        let out = std::slice::from_raw_parts(text.cast::<u8>(), SysStringByteLen(text) as usize).to_vec();
        SysFreeString(text);
        out
    }
}

/// Reads an ordinary string that ends with a zero.
pub unsafe fn read(text: *const WChar) -> String {
    unsafe {
        let mut n = 0;
        while *text.add(n) != 0 {
            n += 1;
        }
        narrow(std::slice::from_raw_parts(text, n))
    }
}
