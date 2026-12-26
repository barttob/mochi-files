//! Values in HKEY_CURRENT_USER just as they are, so that what was there can be put back the same: `mochi_windows::registry`
//! reads text only, and gives no reason when it cannot.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_ANY, RegCloseKey,
    RegDeleteKeyValueW, RegDeleteKeyW, RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegSetKeyValueW,
};
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::core::{HSTRING, Result};

/// What a value is, of whatever type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    kind: u32,
    bytes: Vec<u8>,
}

impl Value {
    pub fn text(text: &str) -> Self {
        let bytes = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        Self { kind: REG_SZ.0, bytes }
    }
}

/// The value `name` of `key`; None when there is none.
pub fn read(key: &str, name: &str) -> Result<Option<Value>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let flags = RRF_RT_ANY | RRF_NOEXPAND;
    let mut bytes = vec![0; 512];
    loop {
        let (mut size, mut kind) = (bytes.len() as u32, REG_VALUE_TYPE::default());
        let into = Some(bytes.as_mut_ptr().cast());
        let done =
            unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, flags, Some(&mut kind), into, Some(&mut size)) };
        match done {
            ERROR_FILE_NOT_FOUND => return Ok(None),
            ERROR_MORE_DATA => bytes.resize((size as usize).max(bytes.len() * 2), 0),
            done => {
                done.ok()?;
                bytes.truncate(size as usize);
                return Ok(Some(Value { kind: kind.0, bytes }));
            }
        }
    }
}

/// Writes it, and makes the key when there is none.
pub fn write(key: &str, name: &str, value: &Value) -> Result<()> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let (data, size) = (value.bytes.as_ptr().cast(), value.bytes.len() as u32);
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, value.kind, Some(data), size) }.ok()
}

/// Removes it. One that is not there is no mistake.
pub fn remove(key: &str, name: &str) -> Result<()> {
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        done => done.ok(),
    }
}

/// Removes `key` if there is nothing in it, neither values nor keys. Whether it is gone.
pub fn remove_empty(key: &str) -> Result<bool> {
    let key = HSTRING::from(key);
    let mut open = HKEY::default();
    match unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &key, None, KEY_READ, &mut open) } {
        ERROR_FILE_NOT_FOUND => return Ok(true),
        opened => opened.ok()?,
    }
    let (mut keys, mut values) = (0, 0);
    let (keys_to, values_to) = (Some(&raw mut keys), Some(&raw mut values));
    let asked =
        unsafe { RegQueryInfoKeyW(open, None, None, None, keys_to, None, None, values_to, None, None, None, None) };
    let _ = unsafe { RegCloseKey(open) };
    asked.ok()?;
    if keys > 0 || values > 0 {
        return Ok(false);
    }
    // It does nothing to a key that has others in it by now.
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &key) }.ok().map(|()| true)
}

/// Tells Windows and its programs that other programs open things now.
pub fn openers_changed() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::REG_EXPAND_SZ;

    #[test]
    fn a_value_comes_back_as_it_was_and_only_empty_keys_go() {
        let root = format!(r"Software\MochiFilesTest-registry-{}", std::process::id());
        let below = format!(r"{root}\a\b");
        let long = "%PATH% ".repeat(500);
        let kept = Value { kind: REG_EXPAND_SZ.0, ..Value::text(&long) };
        assert_eq!(read(&below, "").unwrap(), None);
        write(&below, "", &kept).unwrap();
        assert_eq!(read(&below, "").unwrap(), Some(kept), "neither shortened nor filled in");
        assert!(!remove_empty(&root).unwrap() && !remove_empty(&below).unwrap());
        remove(&below, "").unwrap();
        remove(&below, "").unwrap();
        for key in [below.clone(), format!(r"{root}\a"), root] {
            assert!(remove_empty(&key).unwrap(), "{key}");
        }
        assert!(remove_empty(&below).unwrap());
    }
}
