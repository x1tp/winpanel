use crate::{decode_wide, wide};
use windows::{
    Win32::{Foundation::*, System::Registry::*},
    core::{PCWSTR, PWSTR},
};

pub(crate) struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    pub fn open(root: HKEY, path: &str, access: REG_SAM_FLAGS) -> Result<Self, String> {
        Self::open_optional(root, path, access)?.ok_or_else(|| format!("{path} is missing"))
    }

    pub fn open_optional(
        root: HKEY,
        path: &str,
        access: REG_SAM_FLAGS,
    ) -> Result<Option<Self>, String> {
        let mut handle = HKEY::default();
        let status =
            unsafe { RegOpenKeyExW(root, PCWSTR(wide(path).as_ptr()), None, access, &mut handle) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        status.ok().map_err(|e| format!("{path}: {e}"))?;
        Ok(Some(Self(handle)))
    }

    pub fn create(root: HKEY, path: &str) -> Result<Self, String> {
        Self::create_with_disposition(root, path, None)
    }

    pub fn create_with_disposition(
        root: HKEY,
        path: &str,
        disposition: Option<*mut REG_CREATE_KEY_DISPOSITION>,
    ) -> Result<Self, String> {
        let mut handle = HKEY::default();
        unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(wide(path).as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut handle,
                disposition,
            )
        }
        .ok()
        .map_err(|e| format!("{path}: {e}"))?;
        Ok(Self(handle))
    }

    pub fn child(&self, name: &str) -> Result<Self, String> {
        Self::open(self.0, name, KEY_READ)
    }

    pub fn subkeys(&self) -> Result<Vec<String>, String> {
        self.subkeys_limit(u32::MAX)
    }

    pub fn subkeys_limit(&self, limit: u32) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        let mut buffer = [0u16; 256];
        for index in 0..limit {
            let mut len = buffer.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            result.ok().map_err(|e| e.to_string())?;
            names.push(decode_wide(&buffer[..len as usize]));
        }
        Ok(names)
    }

    pub fn value_names(&self) -> Result<Vec<String>, String> {
        let mut names = Vec::new();
        let mut buffer = vec![0u16; 16_384];
        for index in 0.. {
            let mut len = buffer.len() as u32;
            let result = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    Some(PWSTR(buffer.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            result.ok().map_err(|e| e.to_string())?;
            names.push(decode_wide(&buffer[..len as usize]));
        }
        Ok(names)
    }

    fn read(&self, name: &str, flags: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
        self.read_value(name, flags).ok()
    }

    pub fn read_value(&self, name: &str, flags: REG_ROUTINE_FLAGS) -> Result<Vec<u8>, WIN32_ERROR> {
        let name = wide(name);
        let mut len = 0;
        let status = unsafe {
            RegGetValueW(
                self.0,
                PCWSTR::null(),
                PCWSTR(name.as_ptr()),
                flags,
                None,
                None,
                Some(&mut len),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        loop {
            let mut bytes = vec![0; len as usize];
            let result = unsafe {
                RegGetValueW(
                    self.0,
                    PCWSTR::null(),
                    PCWSTR(name.as_ptr()),
                    flags,
                    None,
                    Some(bytes.as_mut_ptr().cast()),
                    Some(&mut len),
                )
            };
            if result == ERROR_MORE_DATA {
                continue;
            }
            if result != ERROR_SUCCESS {
                return Err(result);
            }
            bytes.truncate(len as usize);
            return Ok(bytes);
        }
    }

    pub fn string(&self, name: &str) -> Option<String> {
        let bytes = self.read(name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND)?;
        Some(decode_wide(
            &bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        ))
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        Some(u32::from_le_bytes(
            self.read(name, RRF_RT_REG_DWORD)?.try_into().ok()?,
        ))
    }

    pub fn qword(&self, name: &str) -> Option<u64> {
        Some(u64::from_le_bytes(
            self.read(name, RRF_RT_REG_QWORD)?.try_into().ok()?,
        ))
    }

    pub fn binary(&self, name: &str) -> Option<Vec<u8>> {
        self.read(name, RRF_RT_REG_BINARY)
    }

    fn set(&self, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<(), String> {
        unsafe { RegSetValueExW(self.0, PCWSTR(wide(name).as_ptr()), None, kind, Some(data)) }
            .ok()
            .map_err(|e| format!("{name}: {e}"))
    }

    pub fn set_dword(&self, name: &str, value: u32) -> Result<(), String> {
        self.set(name, REG_DWORD, &value.to_le_bytes())
    }

    pub fn set_string(&self, name: &str, value: &str) -> Result<(), String> {
        self.set_typed_string(name, value, REG_SZ)
    }

    pub fn set_typed_string(
        &self,
        name: &str,
        value: &str,
        kind: REG_VALUE_TYPE,
    ) -> Result<(), String> {
        if value.contains('\0') {
            return Err(format!("{name} contains a null character"));
        }
        self.set(
            name,
            kind,
            &wide(value)
                .into_iter()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )
    }

    pub fn set_binary(&self, name: &str, value: &[u8]) -> Result<(), String> {
        self.set(name, REG_BINARY, value)
    }

    pub fn delete_value_if_present(&self, name: &str) -> Result<(), String> {
        missing_ok(unsafe { RegDeleteValueW(self.0, PCWSTR(wide(name).as_ptr())) })
    }

    pub fn delete_value(&self, name: &str) -> Result<(), String> {
        unsafe { RegDeleteValueW(self.0, PCWSTR(wide(name).as_ptr())) }
            .ok()
            .map_err(|e| e.to_string())
    }
}

pub(crate) fn missing_ok(status: WIN32_ERROR) -> Result<(), String> {
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    status.ok().map_err(|e| e.to_string())
}

pub(crate) fn read_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    Key::open(root, path, KEY_READ).ok()?.dword(name)
}

pub(crate) fn read_user_dword(path: &str, name: &str) -> Option<u32> {
    read_dword(HKEY_CURRENT_USER, path, name)
}

pub(crate) fn write_user_dword(path: &str, name: &str, value: u32) -> Result<(), String> {
    Key::create(HKEY_CURRENT_USER, path)?.set_dword(name, value)
}
