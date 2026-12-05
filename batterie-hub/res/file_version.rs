use std::path::Path;

use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW};
use windows::core::{HSTRING, w};

/// The four numeric parts of the Windows executable product version.
pub fn product_version(path: &Path) -> Option<[u16; 4]> {
    let path = HSTRING::from(path.as_os_str());
    unsafe {
        let bytes = GetFileVersionInfoSizeW(&path, None);
        if bytes == 0 {
            return None;
        }
        let mut data = vec![0u32; (bytes as usize).div_ceil(size_of::<u32>())];
        GetFileVersionInfoW(&path, None, bytes, data.as_mut_ptr().cast()).ok()?;
        let mut info = std::ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut info, &mut len).as_bool()
            || info.is_null() || (len as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let fixed = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        if fixed.dwSignature != 0xFEEF04BD {
            return None;
        }
        Some([(fixed.dwProductVersionMS >> 16) as u16, fixed.dwProductVersionMS as u16,
            (fixed.dwProductVersionLS >> 16) as u16, fixed.dwProductVersionLS as u16])
    }
}
