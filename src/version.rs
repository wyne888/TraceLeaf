// Metadata only. Never run a DLL or command supplied by the scanned program.
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, ignored: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, unused: u32, len: u32, out: *mut c_void) -> i32;
    fn VerQueryValueW(
        buffer: *const c_void,
        part: *const u16,
        value: *mut *const c_void,
        len: *mut u32,
    ) -> i32;
}

fn query<'a>(data: &'a [u32], key: &str, unit: usize) -> Option<&'a [u8]> {
    let name: Vec<u16> = key.encode_utf16().chain([0]).collect();
    let mut pos = std::ptr::null();
    let mut n = 0;
    // For a translation table the length is in bytes, for a string UTF-16 units.
    if unsafe { VerQueryValueW(data.as_ptr().cast(), name.as_ptr(), &mut pos, &mut n) } == 0 {
        return None;
    }
    let start = (pos as usize).checked_sub(data.as_ptr() as usize)?;
    let end = start.checked_add((n as usize).checked_mul(unit)?)?;
    if end > size_of_val(data) {
        return None;
    }
    // The returned range is checked against the owned, aligned version block.
    Some(unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(start), end - start) })
}

pub fn description(path: &Path) -> Option<String> {
    let file: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), null_mut()) };
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    let mut data = vec![0u32; (size as usize).div_ceil(4)];
    if unsafe { GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr().cast()) } == 0 {
        return None;
    }
    for pair in query(&data, r"\VarFileInfo\Translation", 1)?
        .as_chunks::<4>()
        .0
        .iter()
        .take(16)
    {
        let lang = u16::from_le_bytes([pair[0], pair[1]]);
        let page = u16::from_le_bytes([pair[2], pair[3]]);
        let key = format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription");
        if let Some(raw) = query(&data, &key, 2) {
            let units: Vec<_> = raw
                .as_chunks::<2>()
                .0
                .iter()
                .map(|u| u16::from_le_bytes([u[0], u[1]]))
                .take_while(|n| *n != 0)
                .take(240)
                .collect();
            if let Ok(text) = String::from_utf16(&units)
                && !text.trim().is_empty()
                && !text.chars().any(char::is_control)
            {
                return Some(text.trim().into());
            }
        }
    }
    None
}
