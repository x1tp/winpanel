use windows::{
    Win32::{Foundation::RPC_E_CHANGED_MODE, System::Com::*},
    core::{GUID, Interface},
};

pub(crate) struct ComApartment(bool);

impl ComApartment {
    pub(crate) fn enter() -> windows::core::Result<Self> {
        Self::initialize(COINIT_MULTITHREADED)
    }

    pub(crate) fn initialize(mode: COINIT) -> windows::core::Result<Self> {
        let status = unsafe { CoInitializeEx(None, mode) };
        if status == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        status.ok()?;
        Ok(Self(true))
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

pub(crate) fn with_instance<I: Interface, T>(
    class: &GUID,
    run: impl FnOnce(I) -> windows::core::Result<T>,
) -> Result<T, String> {
    let invoke = || {
        let _apartment = ComApartment::enter()?;
        let instance = unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }?;
        run(instance)
    };
    invoke().map_err(|error| error.to_string())
}
