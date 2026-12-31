//! Which mic and output Windows gives to programs that do not ask for one by name.
use windows::{Win32::{Media::Audio::{ERole, eCommunications, eConsole, eMultimedia}, System::{Com::{CLSCTX_ALL, CoCreateInstance}, WinRT::RoGetActivationFactory}}, core::{GUID, HRESULT, HSTRING, IInspectable, IUnknown, Interface, PCWSTR}};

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
/// Gives one running program its own default mic, as *Settings, Sound, Volume mixer* does; none gives it the usual one
/// back. Windows remembers it for that program. It only counts for the next time the program opens the mic, and not
/// at all when the program chose a mic by name. Also what EarTrumpet uses; Microsoft offers no public call.
pub fn set_for(pid: u32, device_id: Option<&str>) -> windows::core::Result<()> {
    const POLICY: GUID = GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);
    const WINDOWS_10: GUID = GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
    type SetFor = unsafe extern "system" fn(*mut core::ffi::c_void, u32, i32, i32, *mut core::ffi::c_void) -> HRESULT;
    let id = HSTRING::from(device_id.map_or(String::new(), |d| format!(r"\\?\SWD#MMDEVAPI#{d}#{{2eef81be-33fa-4800-9670-1cd474972c3f}}")));
    // SAFETY: slot 25 of this interface is SetPersistedDefaultAudioEndpoint(this, process, flow, role, id). We only
    // get here when Windows answered to that exact interface, `p` is released by `_owner`, and `id` outlives the calls.
    unsafe {
        let factory: IInspectable = RoGetActivationFactory(&HSTRING::from("Windows.Media.Internal.AudioPolicyConfig"))?;
        let mut p = std::ptr::null_mut();
        factory.query(&POLICY, &mut p).ok().or_else(|_| factory.query(&WINDOWS_10, &mut p).ok())?;
        let _owner = IUnknown::from_raw(p);
        let set: SetFor = std::mem::transmute(*(*p.cast::<*const *const core::ffi::c_void>()).add(25));
        for role in [eConsole, eMultimedia, eCommunications] { set(p, pid, 1, role.0, std::mem::transmute_copy(&id)).ok()?; }
    }
    Ok(())
}
