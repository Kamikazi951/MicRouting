//! Which mic and output Windows gives to programs that do not ask for one by name.
use windows::{Win32::{Media::Audio::{ERole, eCommunications, eConsole, eMultimedia}, System::Com::{CLSCTX_ALL, CoCreateInstance}}, core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR}};

/// Makes a device the "Default Device" and the "Default Communication Device", like the Windows Sound window does.
/// Microsoft offers no public call for this. The one behind that window has been the same since Windows 7 and is
/// what EarTrumpet and SoundSwitch use; the caller must check that it worked.
pub fn set(device_id: &str) -> windows::core::Result<()> {
    const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const POLICY: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    type SetDefault = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, ERole) -> HRESULT;
    let id = HSTRING::from(device_id);
    // SAFETY: slot 13 of this interface is SetDefaultEndpoint(this, id, role). We only get here when Windows
    // answered to that exact interface, `p` is released by `_owner`, and `id` outlives the calls.
    unsafe {
        let client: IUnknown = CoCreateInstance(&CLIENT, None, CLSCTX_ALL)?;
        let mut p = std::ptr::null_mut();
        client.query(&POLICY, &mut p).ok()?;
        let _owner = IUnknown::from_raw(p);
        let set: SetDefault = std::mem::transmute(*(*p.cast::<*const *const core::ffi::c_void>()).add(13));
        for role in [eConsole, eMultimedia, eCommunications] { set(p, PCWSTR(id.as_ptr()), role).ok()?; }
    }
    Ok(())
}
