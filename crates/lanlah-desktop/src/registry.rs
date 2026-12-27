//! What Windows keeps for the current user.

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
    RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};

/// The longest text that is read, in units of UTF-16. Commands are not longer than this.
const LONGEST: usize = 32_768;

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// Whatever is not there cannot be removed, and that is fine.
fn forgive(code: WIN32_ERROR) -> io::Result<()> {
    if code == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        check(code)
    }
}

/// A text below a key, or `None` if there is none.
pub(crate) fn text(key: &str, name: &str) -> Option<String> {
    let mut text = vec![0_u16; LONGEST];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: There is room for as many bytes as it says.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            text.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    check(code).ok()?;
    let length = text.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&text[..length]))
}

/// The first byte of what is below a key, or `None` if there is nothing.
pub(crate) fn first_byte(key: &str, name: &str) -> Option<u8> {
    let mut bytes = [0_u8; 64];
    let mut size = bytes.len() as u32;
    // SAFETY: There is room for as many bytes as it says.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            bytes.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    check(code).ok()?;
    (size > 0).then_some(bytes[0])
}

/// Writes a text below a key, which is made if necessary. Without a name, it is the text of
/// the key itself.
pub(crate) fn set_text(key: &str, name: Option<&str>, value: &str) -> io::Result<()> {
    let (value, name) = (wide(value), name.map(wide));
    // SAFETY: All texts end with a zero, and it says how long the value is.
    check(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            name.as_ref().map_or(null(), Vec::as_ptr),
            REG_SZ,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        )
    })
}

/// Removes a value.
pub(crate) fn remove(key: &str, name: &str) -> io::Result<()> {
    // SAFETY: Both texts end with a zero.
    forgive(unsafe {
        RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr())
    })
}

/// Removes a key and everything below it.
pub(crate) fn remove_all(key: &str) -> io::Result<()> {
    // SAFETY: The text ends with a zero.
    forgive(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(key).as_ptr()) })
}

/// Only for tests, which write what usually others do.
#[cfg(test)]
pub(crate) mod tests {
    use windows_sys::Win32::System::Registry::REG_BINARY;

    use super::*;

    pub(crate) fn set_bytes(key: &str, name: &str, bytes: &[u8]) {
        // SAFETY: Both texts end with a zero, and it says how many bytes there are.
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                REG_BINARY,
                bytes.as_ptr().cast(),
                bytes.len() as u32,
            )
        };
        check(code).unwrap();
    }

    #[test]
    fn values_come_and_go() {
        let key = format!(r"Software\LANlah test values {}", std::process::id());
        assert_eq!(text(&key, "a"), None);
        remove(&key, "a").unwrap();
        set_text(&key, Some("a"), "سلام").unwrap();
        set_text(&key, None, "own").unwrap();
        set_bytes(&key, "b", &[3, 0]);
        assert_eq!(text(&key, "a").as_deref(), Some("سلام"));
        assert_eq!(text(&key, "").as_deref(), Some("own"));
        assert_eq!(first_byte(&key, "b"), Some(3));
        assert_eq!(first_byte(&key, "a"), None, "it is a text");
        remove(&key, "a").unwrap();
        assert_eq!(text(&key, "a"), None);
        remove_all(&key).unwrap();
        assert_eq!(text(&key, ""), None);
        remove_all(&key).unwrap();
    }
}
