//! What Windows keeps for the current user.

use std::io;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, REG_ROUTINE_FLAGS, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW,
    RegSetKeyValueW,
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

/// Whom something is about.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Whose {
    /// The current user.
    Own,
    /// Everybody who uses this computer.
    Everybody,
}

/// A text below a key, or `None` if there is none.
pub(crate) fn text(key: &str, name: &str) -> Option<String> {
    text_of(Whose::Own, key, name)
}

/// The same for somebody else.
pub(crate) fn text_of(whose: Whose, key: &str, name: &str) -> Option<String> {
    let text = units(whose, key, name, RRF_RT_REG_SZ)?;
    let length = text.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&text[..length]))
}

/// A list of texts below a key, which is empty if there is none.
pub(crate) fn texts(key: &str, name: &str) -> Vec<String> {
    let text = units(Whose::Own, key, name, RRF_RT_REG_MULTI_SZ).unwrap_or_default();
    let texts = text.split(|unit| *unit == 0);
    let texts = texts.filter(|text| !text.is_empty());
    texts.map(String::from_utf16_lossy).collect()
}

/// The units of UTF-16 below a key, if they are of this kind.
fn units(whose: Whose, key: &str, name: &str, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u16>> {
    let root = match whose {
        Whose::Own => HKEY_CURRENT_USER,
        Whose::Everybody => HKEY_LOCAL_MACHINE,
    };
    let mut text = vec![0_u16; LONGEST];
    let mut size = (text.len() * 2) as u32;
    // SAFETY: There is room for as many bytes as it says.
    let code = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            kind,
            null_mut(),
            text.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    check(code).ok()?;
    text.truncate(size as usize / 2);
    Some(text)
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

/// A number below a key, or `None` if there is none.
pub(crate) fn number(key: &str, name: &str) -> Option<u32> {
    let mut number = 0_u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: There is room for as many bytes as it says.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut number).cast(),
            &raw mut size,
        )
    };
    check(code).ok()?;
    Some(number)
}

/// The names of all keys right below a key.
pub(crate) fn keys(key: &str) -> Vec<String> {
    list(key, |opened, index, name, size| {
        // SAFETY: The key is open, and there is room for as many units as it says.
        unsafe {
            let nobody = null_mut();
            RegEnumKeyExW(
                opened,
                index,
                name,
                size,
                null(),
                nobody,
                null_mut(),
                null_mut(),
            )
        }
    })
}

/// The names of all values below a key.
pub(crate) fn names(key: &str) -> Vec<String> {
    list(key, |opened, index, name, size| {
        // SAFETY: The key is open, and there is room for as many units as it says.
        unsafe {
            let nobody = null_mut();
            RegEnumValueW(
                opened,
                index,
                name,
                size,
                null(),
                nobody,
                null_mut(),
                null_mut(),
            )
        }
    })
}

/// Asks for one name after the other until there are no more.
fn list(key: &str, ask: impl Fn(HKEY, u32, *mut u16, *mut u32) -> WIN32_ERROR) -> Vec<String> {
    let mut opened: HKEY = null_mut();
    // SAFETY: The text ends with a zero, and there is a place for the answer.
    let code = unsafe {
        let key = wide(key);
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            KEY_READ,
            &raw mut opened,
        )
    };
    if code != ERROR_SUCCESS {
        return Vec::new();
    }
    let mut name = vec![0_u16; LONGEST];
    let mut names = Vec::new();
    for index in 0.. {
        let mut size = name.len() as u32;
        if ask(opened, index, name.as_mut_ptr(), &raw mut size) != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..size as usize]));
    }
    // SAFETY: It was opened above, and nobody uses it any more.
    unsafe { RegCloseKey(opened) };
    names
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
    use windows_sys::Win32::System::Registry::{
        REG_BINARY, REG_DWORD, REG_MULTI_SZ, REG_VALUE_TYPE,
    };

    use super::*;

    pub(crate) fn set_bytes(key: &str, name: &str, bytes: &[u8]) {
        set(key, name, REG_BINARY, bytes);
    }

    pub(crate) fn set_texts(key: &str, name: &str, texts: &[&str]) {
        let all = texts.iter().flat_map(|text| wide(text)).chain([0]);
        let bytes: Vec<u8> = all.flat_map(u16::to_le_bytes).collect();
        set(key, name, REG_MULTI_SZ, &bytes);
    }

    fn set(key: &str, name: &str, kind: REG_VALUE_TYPE, bytes: &[u8]) {
        // SAFETY: Both texts end with a zero, and it says how many bytes there are.
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(key).as_ptr(),
                wide(name).as_ptr(),
                kind,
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
        set(&key, "n", REG_DWORD, &7_u32.to_le_bytes());
        assert_eq!(number(&key, "n"), Some(7));
        assert_eq!(number(&key, "a"), None, "it is a text");
        remove(&key, "n").unwrap();
        assert_eq!(text(&key, "a").as_deref(), Some("سلام"));
        assert_eq!(text(&key, "").as_deref(), Some("own"));
        assert_eq!(first_byte(&key, "b"), Some(3));
        assert_eq!(first_byte(&key, "a"), None, "it is a text");
        set_texts(&key, "c", &["x", "سلام"]);
        assert_eq!(texts(&key, "c"), ["x", "سلام"]);
        assert_eq!(texts(&key, "a"), [""; 0], "it is only one");
        remove(&key, "c").unwrap();
        set_text(&format!(r"{key}\below"), Some("c"), "x").unwrap();
        assert_eq!(keys(&key), ["below"]);
        // Windows has an order of its own.
        let mut all = names(&key);
        all.sort();
        assert_eq!(all, ["", "a", "b"]);
        assert_eq!(keys(&format!(r"{key}\nothing")), [""; 0]);
        remove(&key, "a").unwrap();
        assert_eq!(text(&key, "a"), None);
        remove_all(&key).unwrap();
        assert_eq!(text(&key, ""), None);
        remove_all(&key).unwrap();
    }
}
