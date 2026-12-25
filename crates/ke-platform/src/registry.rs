use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6432KEY, RegGetValueW,
};
use windows::core::HSTRING;

/// A part of the registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hive {
    /// What belongs to the Windows user.
    User,
    /// What belongs to the whole computer, as 32-bit programs see it. The installers of the games are such programs.
    Computer,
}

/// Reads a text from the registry. `None` when there is no such value or it isn't a text.
pub fn registry_text(hive: Hive, key: &str, name: &str) -> Option<String> {
    let root = match hive {
        Hive::User => HKEY_CURRENT_USER,
        Hive::Computer => HKEY_LOCAL_MACHINE,
    };
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    // Paths are what we look for, and none of the installers can make one that is longer.
    let mut text = [0_u16; 1024];
    let mut size = size_of_val(&text) as u32;
    let flags = RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY;
    // SAFETY: both names end with a zero and live until after the call, and the pointer and the size describe `text`.
    let result =
        unsafe { RegGetValueW(root, &key, &name, flags, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    if result != ERROR_SUCCESS {
        return None;
    }
    let length = text.iter().position(|unit| *unit == 0)?;
    String::from_utf16(&text[..length]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_every_windows_has_is_read() {
        let version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let root = registry_text(Hive::Computer, version, "SystemRoot").expect("Windows says where it is");
        assert!(root.to_ascii_lowercase().contains(r":\windows"), "{root}");
        assert_eq!(registry_text(Hive::Computer, version, "InstallDate"), None, "a number is no text");
        assert_eq!(registry_text(Hive::User, r"Software\Nobody\Has\This", "Path"), None);
    }
}
