//! Starting Rekey again without administrator rights. An elevated package manager, such as
//! Chocolatey, starts `rekey.exe` elevated; Rekey then asks the desktop's Explorer to start it,
//! so it runs as the signed-in user at normal integrity. That's the person at the keyboard,
//! even when another account approved the elevation.
//!
//! Explorer's desktop window exposes the shell's `IShellDispatch2::ShellExecute`, reached
//! through `IShellWindows::FindWindowSW(SWC_DESKTOP)`, its top-level browser, its active view,
//! and the view's automation object. windows-sys has no COM interfaces, so each call goes
//! through its slot in the interface's vtable, as the Windows SDK headers order them.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, SysAllocString, SysFreeString,
};
use windows_sys::Win32::Security::{
    GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation,
    IsValidSid, PSID, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
    TOKEN_USER, TokenElevation, TokenElevationType, TokenElevationTypeDefault, TokenUser,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::Variant::{VARIANT, VT_BSTR, VT_I4};
use windows_sys::Win32::UI::Shell::{
    SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_sys::core::{BSTR, GUID, HRESULT};

use rekey_core::ipc;

use crate::win;

/// Marks the copy Explorer started. A marked copy that still runs elevated refuses instead of
/// relaunching again, so a shell that itself runs elevated can't start a loop.
pub const RELAUNCHED_ARG: &str = "--relaunched";

const IID_ISHELLWINDOWS: GUID = GUID::from_u128(0x85cb6900_4d95_11cf_960c_0080c7f4ee85);
const IID_ISERVICEPROVIDER: GUID = GUID::from_u128(0x6d5140c1_7436_11ce_8034_00aa006009fa);
const IID_ISHELLBROWSER: GUID = GUID::from_u128(0x000214e2_0000_0000_c000_000000000046);
const IID_IDISPATCH: GUID = GUID::from_u128(0x00020400_0000_0000_c000_000000000046);
const IID_ISHELLFOLDERVIEWDUAL: GUID = GUID::from_u128(0xe7a1af80_4d96_11cf_960c_0080c7f4ee85);
const IID_ISHELLDISPATCH2: GUID = GUID::from_u128(0xa4c6892c_3ba9_11d2_9dea_00c04fb16162);
const CSIDL_DESKTOP: i32 = 0;

/// Vtable slots, from the SDK's `exdisp.h`, `servprov.h`, `shobjidl_core.h`, and `shldisp.h`.
const QUERY_INTERFACE: usize = 0;
const RELEASE: usize = 2;
const FIND_WINDOW_SW: usize = 15;
const QUERY_SERVICE: usize = 3;
const QUERY_ACTIVE_SHELL_VIEW: usize = 15;
const GET_ITEM_OBJECT: usize = 15;
const GET_APPLICATION: usize = 7;
const SHELL_EXECUTE: usize = 31;

/// How Rekey's own token is elevated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Not,
    /// Elevated, with the user's unelevated token linked to it, as with UAC on.
    Split,
    /// Elevated with no unelevated token to go back to: UAC is off, it's the built-in
    /// Administrator account without Admin Approval Mode, or an account that signs in
    /// elevated with UAC on, such as on GitHub's Windows runners. Every program the user
    /// starts runs this way.
    Only,
    /// Elevated as an account no person signs in with, such as `LocalSystem` or a service's.
    /// Its token has no linked token either, but a person's programs never run this way.
    Service,
}

impl Elevation {
    /// From `GetTokenInformation`'s `TokenElevationType`, `TokenElevation`'s answer, and
    /// whether the token's user is a person's account. Without an elevation type, an
    /// elevated token counts as split, which keeps the refusal.
    pub fn from_token(kind: Option<TOKEN_ELEVATION_TYPE>, elevated: bool, person: bool) -> Self {
        if !elevated {
            Self::Not
        } else if !person {
            Self::Service
        } else if kind == Some(TokenElevationTypeDefault) {
            Self::Only
        } else {
            Self::Split
        }
    }
}

/// Whether a SID with this identifier authority and first subauthority names a person's
/// account: a local or domain account (`S-1-5-21-...`) or a Microsoft Entra ID account
/// (`S-1-12-1-...`). `LocalSystem` (`S-1-5-18`), the service accounts, and every other
/// well-known SID don't.
pub fn is_person(authority: [u8; 6], first: Option<u32>) -> bool {
    matches!(
        (authority, first),
        ([0, 0, 0, 0, 0, 5], Some(21)) | ([0, 0, 0, 0, 0, 12], Some(1))
    )
}

/// Whether `sid` names a person's account, as [`is_person`] decides.
///
/// # Safety
/// `sid` must point to a SID that stays alive through the call.
unsafe fn sid_is_person(sid: PSID) -> bool {
    // SAFETY: the caller passes a live SID; the getters read inside it once it's valid.
    unsafe {
        if IsValidSid(sid) == 0 {
            return false;
        }
        let authority = (*GetSidIdentifierAuthority(sid)).Value;
        let first = (*GetSidSubAuthorityCount(sid) > 0).then(|| *GetSidSubAuthority(sid, 0));
        is_person(authority, first)
    }
}

/// Whether the token's user is a person's account. A token whose user can't be read isn't.
fn user_is_person(token: HANDLE) -> bool {
    let mut len = 0u32;
    // SAFETY: a null buffer of length 0 asks only for the size.
    unsafe { GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &raw mut len) };
    // u64 words keep the TOKEN_USER at the start aligned.
    let mut buffer = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: the buffer holds `len` bytes.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            len,
            &raw mut len,
        )
    };
    if ok == 0 || buffer.len() * 8 < size_of::<TOKEN_USER>() {
        return false;
    }
    // SAFETY: GetTokenInformation filled the buffer with a TOKEN_USER whose SID lies inside
    // the buffer, which outlives the read.
    unsafe { sid_is_person((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid) }
}

/// Rekey's own elevation.
pub fn elevation() -> Elevation {
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    let process = unsafe { GetCurrentProcess() };
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` is a valid out pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) } == 0 {
        return Elevation::Not;
    }
    let kind = token_value::<TOKEN_ELEVATION_TYPE>(token, TokenElevationType);
    let elevated = token_value::<TOKEN_ELEVATION>(token, TokenElevation)
        .is_some_and(|elevation| elevation.TokenIsElevated != 0);
    let person = user_is_person(token);
    // SAFETY: the token came from OpenProcessToken and is closed once.
    unsafe { CloseHandle(token) };
    Elevation::from_token(kind, elevated, person)
}

/// One fixed-size value from `GetTokenInformation`.
fn token_value<T: Copy>(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    let mut value = std::mem::MaybeUninit::<T>::zeroed();
    let mut len = 0u32;
    // SAFETY: the buffer and its length describe `value`.
    let ok = unsafe {
        GetTokenInformation(
            token,
            class,
            value.as_mut_ptr().cast(),
            u32::try_from(size_of::<T>()).unwrap_or(0),
            &raw mut len,
        )
    };
    // SAFETY: GetTokenInformation filled the value when it succeeded.
    (ok != 0).then(|| unsafe { value.assume_init() })
}

/// What a start of the daemon or the settings window does about elevation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Run,
    /// Run as administrator, since no unelevated user exists to run as, and warn once.
    RunElevated,
    /// Ask Explorer to start Rekey as the signed-in user.
    Relaunch,
    Refuse,
}

/// The start for Rekey's `elevation`, `relaunched` when Explorer started this copy.
pub fn start(elevation: Elevation, relaunched: bool) -> Start {
    match elevation {
        Elevation::Not => Start::Run,
        Elevation::Only => Start::RunElevated,
        // Explorer started this copy and it's still elevated, so Explorer is too.
        Elevation::Split if relaunched => Start::Refuse,
        Elevation::Split => Start::Relaunch,
        Elevation::Service => Start::Refuse,
    }
}

/// How long a relaunch keeps another one from starting.
pub const RELAUNCH_GUARD: Duration = Duration::from_secs(10);
/// The guard's event, in the session's namespace. The fixed GUID keeps another program from
/// holding the name by chance and blocking every elevated start.
const RELAUNCH_EVENT: &str = r"Local\rekey-relaunch-e32645c0-160e-4c25-a358-af33f71b303e";

/// A relaunch in progress, held by the copy that asked Explorer, so a copy Explorer starts
/// without [`RELAUNCHED_ARG`] can't relaunch again and loop.
pub struct RelaunchGuard(HANDLE);

impl RelaunchGuard {
    /// Claims the relaunch, or `None` when another copy relaunched within
    /// [`RELAUNCH_GUARD`].
    pub fn claim() -> Option<Self> {
        Self::claim_named(RELAUNCH_EVENT)
    }

    fn claim_named(name: &str) -> Option<Self> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: the name is null-terminated and outlives the call; no security attributes.
        let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, name.as_ptr()) };
        // SAFETY: GetLastError has no preconditions. CreateEventW sets it on success too.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if event.is_null() || existed {
            if !event.is_null() {
                // SAFETY: the handle came from CreateEventW and is closed once.
                unsafe { CloseHandle(event) };
            }
            return None;
        }
        Some(Self(event))
    }

    /// Keeps the claim for [`RELAUNCH_GUARD`], while Explorer starts the new copy.
    pub fn hold(self) {
        std::thread::sleep(RELAUNCH_GUARD);
        drop(self);
    }
}

impl Drop for RelaunchGuard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateEventW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Splits off [`RELAUNCHED_ARG`] when it comes first.
pub fn strip_marker<'a>(args: &'a [&'a str]) -> (bool, &'a [&'a str]) {
    match args.split_first() {
        Some((first, rest)) if *first == RELAUNCHED_ARG => (true, rest),
        _ => (false, args),
    }
}

/// The arguments the relaunched copy gets: the marker, then the original ones, each quoted
/// the way `CommandLineToArgvW` splits them.
pub fn relaunch_parameters(args: &[&str]) -> String {
    std::iter::once(RELAUNCHED_ARG)
        .chain(args.iter().copied())
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `arg` as one command-line argument: in quotes when it's empty or holds a space, a tab, or
/// a quote, with each quote and the backslashes before it escaped.
fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                quoted.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
            }
            _ => {
                quoted.extend(std::iter::repeat_n('\\', backslashes));
                quoted.push(c);
                backslashes = 0;
            }
        }
    }
    quoted.extend(std::iter::repeat_n('\\', backslashes * 2));
    quoted.push('"');
    quoted
}

/// The Application ID in the package manifest, `installer/msix/AppxManifest.xml`.
const PACKAGE_APP_ID: &str = "Rekey";

/// What Explorer starts: the packaged app by its Application User Model ID for a copy from
/// a package, such as the Store's, so it keeps its package identity, or `exe` otherwise.
pub fn relaunch_target(exe: &Path, package_family: Option<&str>) -> PathBuf {
    match package_family {
        Some(family) => PathBuf::from(format!(r"shell:AppsFolder\{family}!{PACKAGE_APP_ID}")),
        None => exe.to_path_buf(),
    }
}

/// Starts this `rekey.exe` again through Explorer with `args`. Returns whether Explorer took
/// the request. A named instance or a copy with its own data folder doesn't relaunch: the new
/// copy gets Explorer's environment, so it would start as the user's own Rekey instead.
pub fn relaunch(args: &[&str]) -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    if set(ipc::INSTANCE_VAR) || set(ipc::DATA_DIR_VAR) {
        return false;
    }
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let dir = exe.parent().unwrap_or(Path::new("")).to_path_buf();
    let family = rekey_settings::autostart::package::family_name();
    let program = relaunch_target(&exe, family.as_deref());
    shell_execute(&program, &relaunch_parameters(args), &dir, SW_SHOWNORMAL).is_ok()
}

/// Asks the desktop's Explorer to start `program`, so it runs as the desktop's user at the
/// shell's integrity rather than as this process. `parameters` must already be quoted.
///
/// # Errors
/// The failing step and its `HRESULT`, such as when no Explorer desktop runs in this session.
pub fn shell_execute(
    program: &Path,
    parameters: &str,
    dir: &Path,
    show: i32,
) -> Result<(), String> {
    let _com = Apartment::enter()?;
    let windows = Com::create(&ShellWindows, &IID_ISHELLWINDOWS)?;
    let desktop = windows.find_desktop()?;
    let browser = desktop
        .query(&IID_ISERVICEPROVIDER)?
        .query_service(&SID_STopLevelBrowser, &IID_ISHELLBROWSER)?;
    let view = browser.active_shell_view()?;
    let automation = view
        .background_object(&IID_IDISPATCH)?
        .query(&IID_ISHELLFOLDERVIEWDUAL)?;
    let shell = automation.application()?.query(&IID_ISHELLDISPATCH2)?;
    shell.shell_execute(program, parameters, dir, show)
}

/// COM for this thread, single-threaded as the shell's objects expect.
pub(crate) struct Apartment;

impl Apartment {
    pub(crate) fn enter() -> Result<Self, String> {
        // SAFETY: no reserved pointer; paired with CoUninitialize in Drop on success.
        let hr = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).cast_unsigned(),
            )
        };
        check(hr, "CoInitializeEx").map(|()| Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances the successful CoInitializeEx in `enter`.
        unsafe { CoUninitialize() };
    }
}

fn check(hr: HRESULT, step: &str) -> Result<(), String> {
    if hr >= 0 {
        Ok(())
    } else {
        Err(format!("{step} failed: 0x{:08X}", hr.cast_unsigned()))
    }
}

/// An owned COM interface pointer, released on drop.
struct Com(*mut c_void);

impl Com {
    fn from_raw(raw: *mut c_void, step: &str) -> Result<Self, String> {
        if raw.is_null() {
            Err(format!("{step} returned nothing"))
        } else {
            Ok(Self(raw))
        }
    }

    /// The function in vtable slot `index`, typed as `F`.
    ///
    /// # Safety
    /// `F` must be the `extern "system"` signature of that slot for this interface.
    unsafe fn slot<F: Copy>(&self, index: usize) -> F {
        // SAFETY: a COM object starts with a pointer to its vtable of function pointers, and
        // the caller names a slot the interface has.
        unsafe {
            let vtable = *self.0.cast::<*const *const c_void>();
            std::mem::transmute_copy(&*vtable.add(index))
        }
    }

    fn create(class: &GUID, iid: &GUID) -> Result<Self, String> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: the GUIDs live through the call, and `raw` receives the interface.
        let hr = unsafe {
            CoCreateInstance(
                class,
                std::ptr::null_mut(),
                CLSCTX_LOCAL_SERVER,
                iid,
                &raw mut raw,
            )
        };
        check(hr, "CoCreateInstance(ShellWindows)")?;
        Self::from_raw(raw, "CoCreateInstance(ShellWindows)")
    }

    fn query(&self, iid: &GUID) -> Result<Self, String> {
        type QueryInterface =
            unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: slot 0 of every interface is IUnknown::QueryInterface.
        let hr = unsafe { self.slot::<QueryInterface>(QUERY_INTERFACE)(self.0, iid, &raw mut raw) };
        check(hr, "QueryInterface")?;
        Self::from_raw(raw, "QueryInterface")
    }

    /// `IShellWindows::FindWindowSW` for the desktop, as `IDispatch`.
    fn find_desktop(&self) -> Result<Self, String> {
        type FindWindowSw = unsafe extern "system" fn(
            *mut c_void,
            *const VARIANT,
            *const VARIANT,
            i32,
            *mut i32,
            i32,
            *mut *mut c_void,
        ) -> HRESULT;
        let location = variant_i4(CSIDL_DESKTOP);
        let root = VARIANT::default();
        let mut hwnd = 0;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `self` is IShellWindows, whose slot 15 is FindWindowSW; the VARIANTs hold no
        // pointers, and the out parameters are valid.
        let hr = unsafe {
            self.slot::<FindWindowSw>(FIND_WINDOW_SW)(
                self.0,
                &raw const location,
                &raw const root,
                SWC_DESKTOP,
                &raw mut hwnd,
                SWFO_NEEDDISPATCH,
                &raw mut raw,
            )
        };
        check(hr, "FindWindowSW")?;
        // With no desktop in this session, it returns S_FALSE and no object.
        Self::from_raw(raw, "FindWindowSW")
    }

    /// `IServiceProvider::QueryService`.
    fn query_service(&self, service: &GUID, iid: &GUID) -> Result<Self, String> {
        type QueryService = unsafe extern "system" fn(
            *mut c_void,
            *const GUID,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `self` is IServiceProvider, whose slot 3 is QueryService.
        let hr =
            unsafe { self.slot::<QueryService>(QUERY_SERVICE)(self.0, service, iid, &raw mut raw) };
        check(hr, "QueryService")?;
        Self::from_raw(raw, "QueryService")
    }

    /// `IShellBrowser::QueryActiveShellView`.
    fn active_shell_view(&self) -> Result<Self, String> {
        type QueryActiveShellView =
            unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `self` is IShellBrowser, whose slot 15 is QueryActiveShellView.
        let hr = unsafe {
            self.slot::<QueryActiveShellView>(QUERY_ACTIVE_SHELL_VIEW)(self.0, &raw mut raw)
        };
        check(hr, "QueryActiveShellView")?;
        Self::from_raw(raw, "QueryActiveShellView")
    }

    /// `IShellView::GetItemObject(SVGIO_BACKGROUND)`.
    fn background_object(&self, iid: &GUID) -> Result<Self, String> {
        type GetItemObject =
            unsafe extern "system" fn(*mut c_void, u32, *const GUID, *mut *mut c_void) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `self` is IShellView, whose slot 15 is GetItemObject.
        let hr = unsafe {
            self.slot::<GetItemObject>(GET_ITEM_OBJECT)(
                self.0,
                SVGIO_BACKGROUND.cast_unsigned(),
                iid,
                &raw mut raw,
            )
        };
        check(hr, "GetItemObject")?;
        Self::from_raw(raw, "GetItemObject")
    }

    /// `IShellFolderViewDual::get_Application`.
    fn application(&self) -> Result<Self, String> {
        type GetApplication = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: `self` is IShellFolderViewDual, whose slot 7 is get_Application.
        let hr = unsafe { self.slot::<GetApplication>(GET_APPLICATION)(self.0, &raw mut raw) };
        check(hr, "get_Application")?;
        Self::from_raw(raw, "get_Application")
    }

    /// `IShellDispatch2::ShellExecute`.
    fn shell_execute(
        &self,
        program: &Path,
        parameters: &str,
        dir: &Path,
        show: i32,
    ) -> Result<(), String> {
        type ShellExecute = unsafe extern "system" fn(
            *mut c_void,
            BSTR,
            VARIANT,
            VARIANT,
            VARIANT,
            VARIANT,
        ) -> HRESULT;
        let file = Bstr::new(program.as_os_str())?;
        let parameters = Bstr::new(parameters)?;
        let dir = Bstr::new(dir.as_os_str())?;
        let open = Bstr::new("open")?;
        // SAFETY: `self` is IShellDispatch2, whose slot 31 is ShellExecute. The BSTRs outlive
        // the call, and the callee copies what it keeps.
        let hr = unsafe {
            self.slot::<ShellExecute>(SHELL_EXECUTE)(
                self.0,
                file.0,
                parameters.variant(),
                dir.variant(),
                open.variant(),
                variant_i4(show),
            )
        };
        check(hr, "ShellExecute")
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        type Release = unsafe extern "system" fn(*mut c_void) -> u32;
        // SAFETY: slot 2 of every interface is IUnknown::Release, and this owns one reference.
        unsafe { self.slot::<Release>(RELEASE)(self.0) };
    }
}

/// A BSTR, freed on drop.
struct Bstr(BSTR);

impl Bstr {
    fn new(text: impl AsRef<std::ffi::OsStr>) -> Result<Self, String> {
        let wide = win::wide(text);
        // SAFETY: `wide` is null-terminated; SysAllocString copies it.
        let bstr = unsafe { SysAllocString(wide.as_ptr()) };
        if bstr.is_null() {
            Err("SysAllocString failed".to_owned())
        } else {
            Ok(Self(bstr))
        }
    }

    /// A `VT_BSTR` VARIANT that borrows this string.
    fn variant(&self) -> VARIANT {
        let mut variant = VARIANT::default();
        variant.Anonymous.Anonymous.vt = VT_BSTR;
        variant.Anonymous.Anonymous.Anonymous.bstrVal = self.0;
        variant
    }
}

impl Drop for Bstr {
    fn drop(&mut self) {
        // SAFETY: the string came from SysAllocString and is freed once.
        unsafe { SysFreeString(self.0) };
    }
}

fn variant_i4(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    variant.Anonymous.Anonymous.vt = VT_I4;
    variant.Anonymous.Anonymous.Anonymous.lVal = value;
    variant
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_comes_off_first() {
        assert_eq!(strip_marker(&[]), (false, &[][..]));
        assert_eq!(
            strip_marker(&[RELAUNCHED_ARG, "settings"]),
            (true, &["settings"][..])
        );
        assert_eq!(
            strip_marker(&["settings", RELAUNCHED_ARG]),
            (false, &["settings", RELAUNCHED_ARG][..]),
            "only in first place"
        );
    }

    #[test]
    fn the_relaunch_carries_the_marker_and_the_arguments() {
        assert_eq!(relaunch_parameters(&[]), RELAUNCHED_ARG);
        assert_eq!(
            relaunch_parameters(&["settings", "--welcome"]),
            format!("{RELAUNCHED_ARG} settings --welcome")
        );
    }

    #[test]
    fn arguments_are_quoted_as_windows_splits_them() {
        let rows = [
            ("plain", "plain"),
            ("", r#""""#),
            ("two words", r#""two words""#),
            (r"C:\Program Files\", r#""C:\Program Files\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r"no\space", r"no\space"),
        ];
        for (arg, want) in rows {
            assert_eq!(quote(arg), want, "{arg}");
        }
        assert_eq!(
            relaunch_parameters(&["settings", "a b"]),
            format!(r#"{RELAUNCHED_ARG} settings "a b""#)
        );
    }

    #[test]
    fn a_packaged_copy_relaunches_through_its_app_id() {
        let exe = Path::new(r"C:\Program Files\WindowsApps\uvw.Rekey_1.0.0.0_x64__abc\rekey.exe");
        assert_eq!(
            relaunch_target(exe, Some("uvw.Rekey_abc")),
            PathBuf::from(r"shell:AppsFolder\uvw.Rekey_abc!Rekey")
        );
        let exe = Path::new(r"C:\Users\me\AppData\Local\Programs\Rekey\rekey.exe");
        assert_eq!(relaunch_target(exe, None), exe);
    }

    #[test]
    fn elevation_comes_from_the_token() {
        use windows_sys::Win32::Security::{TokenElevationTypeFull, TokenElevationTypeLimited};
        let rows = [
            (Some(TokenElevationTypeLimited), false, true, Elevation::Not),
            (Some(TokenElevationTypeDefault), false, true, Elevation::Not),
            (Some(TokenElevationTypeFull), true, true, Elevation::Split),
            (Some(TokenElevationTypeDefault), true, true, Elevation::Only),
            (None, true, true, Elevation::Split),
            (None, false, true, Elevation::Not),
            // LocalSystem: no linked token, and elevated.
            (
                Some(TokenElevationTypeDefault),
                true,
                false,
                Elevation::Service,
            ),
            (
                Some(TokenElevationTypeFull),
                true,
                false,
                Elevation::Service,
            ),
            (None, true, false, Elevation::Service),
            (
                Some(TokenElevationTypeDefault),
                false,
                false,
                Elevation::Not,
            ),
        ];
        for (kind, elevated, person, want) in rows {
            assert_eq!(
                Elevation::from_token(kind, elevated, person),
                want,
                "{kind:?} {elevated} {person}"
            );
        }
    }

    #[test]
    fn only_people_and_entra_accounts_count_as_people() {
        let nt = [0, 0, 0, 0, 0, 5];
        let entra = [0, 0, 0, 0, 0, 12];
        assert!(is_person(nt, Some(21)), "a local or domain account");
        assert!(is_person(entra, Some(1)), "a Microsoft Entra ID account");
        for (authority, first, name) in [
            (nt, Some(18), "LocalSystem"),
            (nt, Some(19), "LocalService"),
            (nt, Some(20), "NetworkService"),
            (nt, Some(80), "an NT SERVICE account"),
            (nt, Some(82), "an IIS app pool"),
            (nt, Some(32), "BUILTIN"),
            (nt, None, "NT AUTHORITY"),
            ([0, 0, 0, 0, 0, 1], Some(0), "Everyone"),
        ] {
            assert!(!is_person(authority, first), "{name}");
        }
    }

    #[test]
    fn a_sid_is_read_for_its_authority_and_first_subauthority() {
        use windows_sys::Win32::Security::{
            AllocateAndInitializeSid, FreeSid, SID_IDENTIFIER_AUTHORITY,
        };
        let nt = SID_IDENTIFIER_AUTHORITY {
            Value: [0, 0, 0, 0, 0, 5],
        };
        for (first, count, person) in [(18, 1, false), (21, 4, true), (80, 2, false)] {
            let mut sid: PSID = std::ptr::null_mut();
            // SAFETY: `nt` and `sid` outlive the call; FreeSid frees the result below.
            let ok = unsafe {
                AllocateAndInitializeSid(
                    &raw const nt,
                    count,
                    first,
                    1,
                    2,
                    3,
                    0,
                    0,
                    0,
                    0,
                    &raw mut sid,
                )
            };
            assert_ne!(ok, 0);
            // SAFETY: `sid` is live until FreeSid.
            assert_eq!(unsafe { sid_is_person(sid) }, person, "S-1-5-{first}");
            // SAFETY: `sid` came from AllocateAndInitializeSid.
            unsafe { FreeSid(sid) };
        }
    }

    #[test]
    fn only_a_split_token_relaunches_and_explorer_failing_still_refuses() {
        assert_eq!(start(Elevation::Not, false), Start::Run);
        assert_eq!(start(Elevation::Only, false), Start::RunElevated);
        assert_eq!(start(Elevation::Only, true), Start::RunElevated);
        assert_eq!(start(Elevation::Split, false), Start::Relaunch);
        assert_eq!(start(Elevation::Split, true), Start::Refuse);
        assert_eq!(start(Elevation::Service, false), Start::Refuse);
        assert_eq!(start(Elevation::Service, true), Start::Refuse);
    }

    #[test]
    fn a_relaunch_blocks_another_until_its_guard_goes() {
        let name = format!(r"Local\rekey-relaunch-test-{}", std::process::id());
        let first = RelaunchGuard::claim_named(&name).expect("nothing else relaunched");
        assert!(
            RelaunchGuard::claim_named(&name).is_none(),
            "a second copy refuses while the first holds the guard"
        );
        drop(first);
        assert!(RelaunchGuard::claim_named(&name).is_some());
    }

    /// Another program in the session holding an event of the obvious name doesn't make an
    /// elevated start refuse.
    #[test]
    fn a_program_holding_the_obvious_name_doesnt_block_a_relaunch() {
        let squatter =
            RelaunchGuard::claim_named(r"Local\rekey-relaunch").expect("nothing else holds it");
        let guard = RelaunchGuard::claim();
        assert!(guard.is_some(), "the relaunch claims its own name");
        drop(guard);
        drop(squatter);
    }

    /// Starts a hidden PowerShell through Explorer, which writes the name of its parent
    /// process. Needs an Explorer desktop in this session, so CI skips it: run with
    /// `--ignored`.
    #[test]
    #[ignore = "needs an interactive Explorer desktop"]
    fn explorer_starts_the_program() {
        let dir = std::env::temp_dir().join(format!("rekey-unelevate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("parent.txt");
        let powershell = crate::update::system_dir().join(r"WindowsPowerShell\v1.0\powershell.exe");
        let parameters = format!(
            "-NoProfile -NonInteractive -Command \"$p = (Get-CimInstance Win32_Process -Filter ('ProcessId=' + $PID)).ParentProcessId; (Get-Process -Id $p).ProcessName | Set-Content -LiteralPath '{}'\"",
            out.display()
        );
        shell_execute(&powershell, &parameters, &dir, 0).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        let mut parent = String::new();
        while parent.is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(200));
            parent = std::fs::read_to_string(&out).unwrap_or_default();
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(parent.trim().to_lowercase(), "explorer");
    }
}
