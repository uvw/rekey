//! The Microsoft Store package: whether Rekey runs from one, the package's startup task, and
//! where Windows keeps the files a packaged Rekey writes under `AppData`.
//!
//! The startup task is a Windows Runtime class. Rekey calls it through raw vtables rather than
//! the `windows` crate, which would add a second copy of the Windows Runtime support code for
//! three methods.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows_sys::core::GUID;

/// The `TaskId` of the startup task in `installer/msix/AppxManifest.xml`.
pub const TASK_ID: &str = "RekeyStartup";

const APPMODEL_ERROR_NO_PACKAGE: u32 = 15700;
const RO_INIT_MULTITHREADED: i32 = 1;
static IID_STARTUP_TASK_STATICS: GUID = GUID::from_u128(0xee5b60bd_a148_41a7_b26e_e8b88a1e62f8);
static IID_ASYNC_INFO: GUID = GUID::from_u128(0x00000036_0000_0000_c000_000000000046);

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> u32;
    fn GetCurrentPackageFamilyName(length: *mut u32, name: *mut u16) -> u32;
}

#[link(name = "runtimeobject")]
unsafe extern "system" {
    fn RoInitialize(kind: i32) -> i32;
    fn RoUninitialize();
    fn RoGetActivationFactory(class: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> i32;
    fn WindowsCreateString(text: *const u16, length: u32, out: *mut *mut c_void) -> i32;
    fn WindowsDeleteString(text: *mut c_void) -> i32;
}

/// Whether Rekey runs from an MSIX package, such as the Microsoft Store's.
pub fn is_packaged() -> bool {
    let mut length = 0u32;
    // SAFETY: a zero length with a null buffer only asks for the name's length.
    let code = unsafe { GetCurrentPackageFullName(&raw mut length, std::ptr::null_mut()) };
    has_package(code)
}

/// `GetCurrentPackageFullName` answers "no package", or anything else when there is one.
pub fn has_package(code: u32) -> bool {
    code != APPMODEL_ERROR_NO_PACKAGE
}

/// The package family name, such as `uvw.Rekey_<publisher id>`, for a packaged copy.
pub fn family_name() -> Option<String> {
    let mut length = 0u32;
    // SAFETY: the first call asks for the length, the second fills a buffer that long.
    unsafe {
        GetCurrentPackageFamilyName(&raw mut length, std::ptr::null_mut());
        if length == 0 {
            return None;
        }
        let mut name = vec![0u16; length as usize];
        if GetCurrentPackageFamilyName(&raw mut length, name.as_mut_ptr()) != 0 {
            return None;
        }
        Some(
            String::from_utf16_lossy(&name)
                .trim_end_matches('\0')
                .to_owned(),
        )
    }
}

/// Where Windows puts a file a packaged app creates under `AppData`, which other programs
/// can't see at its `AppData` path: `<local>\Packages\<family>\LocalCache\<Roaming|Local>\...`.
pub fn redirected(path: &Path, family: &str, roaming: &Path, local: &Path) -> Option<PathBuf> {
    let cache = local.join("Packages").join(family).join("LocalCache");
    if let Ok(rest) = path.strip_prefix(roaming) {
        Some(cache.join("Roaming").join(rest))
    } else if let Ok(rest) = path.strip_prefix(local) {
        Some(cache.join("Local").join(rest))
    } else {
        None
    }
}

/// The file other programs, such as Notepad, must open to see what a packaged Rekey sees at
/// `path`. Windows reads the redirected copy first and falls back to the real one, so this
/// does too. Outside a package, it's `path` itself.
pub fn shared_path(path: &Path) -> PathBuf {
    if !is_packaged() {
        return path.to_path_buf();
    }
    let (Some(family), Some(roaming), Some(local)) = (
        family_name(),
        std::env::var_os("APPDATA"),
        std::env::var_os("LOCALAPPDATA"),
    ) else {
        return path.to_path_buf();
    };
    match redirected(path, &family, Path::new(&roaming), Path::new(&local)) {
        Some(copy) if copy.exists() => copy,
        _ => path.to_path_buf(),
    }
}

/// The startup task's state, as `Windows.ApplicationModel.StartupTaskState` numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskState {
    Disabled,
    /// Turned off in Task Manager or Settings. Only the user can turn it back on there.
    DisabledByUser,
    Enabled,
    DisabledByPolicy,
    EnabledByPolicy,
}

impl TaskState {
    pub fn from_raw(raw: i32) -> Option<Self> {
        Some(match raw {
            0 => Self::Disabled,
            1 => Self::DisabledByUser,
            2 => Self::Enabled,
            3 => Self::DisabledByPolicy,
            4 => Self::EnabledByPolicy,
            _ => return None,
        })
    }

    pub fn is_on(self) -> bool {
        matches!(self, Self::Enabled | Self::EnabledByPolicy)
    }
}

#[repr(C)]
struct InspectableVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    _add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    _get_iids: usize,
    _get_runtime_class_name: usize,
    _get_trust_level: usize,
}

#[repr(C)]
struct StaticsVtbl {
    base: InspectableVtbl,
    _get_for_current_package_async: usize,
    get_async: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> i32,
}

#[repr(C)]
struct TaskVtbl {
    base: InspectableVtbl,
    request_enable_async: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32,
    disable: unsafe extern "system" fn(*mut c_void) -> i32,
    state: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
    _task_id: usize,
}

#[repr(C)]
struct AsyncInfoVtbl {
    base: InspectableVtbl,
    _id: usize,
    status: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
    error_code: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32,
    _cancel: usize,
    _close: usize,
}

/// `IAsyncOperation<T>`'s own methods, whatever `T` is. `T` arrives through `results`.
#[repr(C)]
struct AsyncOperationVtbl {
    base: InspectableVtbl,
    _set_completed: usize,
    _completed: usize,
    results: unsafe extern "system" fn(*mut c_void, *mut c_void) -> i32,
}

/// An owned interface pointer, never null, released when dropped.
struct Object(*mut c_void);

impl Object {
    /// Takes the reference a successful call handed back. Success doesn't promise an object:
    /// the Windows Runtime lets an operation's result be null.
    fn new(raw: *mut c_void, doing: &str) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::other(format!("{doing}: no object")))
        } else {
            Ok(Self(raw))
        }
    }

    /// The vtable, read as `V`.
    ///
    /// # Safety
    ///
    /// The object must implement the interface whose vtable `V` describes.
    unsafe fn vtable<V>(&self) -> &V {
        // SAFETY: a COM object starts with a pointer to its vtable; the caller vouches for V.
        unsafe { &**self.0.cast::<*const V>() }
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: every Object holds one reference, given up here.
        unsafe { (self.vtable::<InspectableVtbl>().release)(self.0) };
    }
}

fn check(hresult: i32, doing: &str) -> io::Result<()> {
    if hresult >= 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{doing}: HRESULT {hresult:#010x}"
        )))
    }
}

/// An HSTRING, deleted when dropped.
struct HString(*mut c_void);

impl HString {
    fn new(text: &str) -> io::Result<Self> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut string = std::ptr::null_mut();
        // SAFETY: the pointer and length describe `wide`, which the string copies.
        let hresult = unsafe {
            WindowsCreateString(
                wide.as_ptr(),
                u32::try_from(wide.len()).unwrap_or(0),
                &raw mut string,
            )
        };
        check(hresult, "creating a string")?;
        Ok(Self(string))
    }
}

impl Drop for HString {
    fn drop(&mut self) {
        // SAFETY: the string came from WindowsCreateString and is deleted once.
        unsafe { WindowsDeleteString(self.0) };
    }
}

/// Waits for an `IAsyncOperation` to finish and reads its result into `out`.
///
/// # Safety
///
/// `out` must point to storage for the operation's result type.
unsafe fn wait(operation: &Object, out: *mut c_void) -> io::Result<()> {
    let mut info = std::ptr::null_mut();
    // SAFETY: every async operation implements IAsyncInfo.
    let hresult = unsafe {
        (operation.vtable::<InspectableVtbl>().query_interface)(
            operation.0,
            &raw const IID_ASYNC_INFO,
            &raw mut info,
        )
    };
    check(hresult, "reading the operation's progress")?;
    let info = Object::new(info, "reading the operation's progress")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut status = 0;
        // SAFETY: `info` is an IAsyncInfo.
        check(
            unsafe { (info.vtable::<AsyncInfoVtbl>().status)(info.0, &raw mut status) },
            "reading the operation's status",
        )?;
        match status {
            0 if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            0 => return Err(io::Error::other("the startup task didn't answer in time")),
            1 => break,
            _ => {
                let mut code = 0;
                // SAFETY: `info` is an IAsyncInfo.
                unsafe { (info.vtable::<AsyncInfoVtbl>().error_code)(info.0, &raw mut code) };
                return Err(io::Error::other(format!(
                    "the startup task failed: HRESULT {code:#010x}"
                )));
            }
        }
    }
    // SAFETY: the operation finished, and the caller vouches for `out`.
    check(
        unsafe { (operation.vtable::<AsyncOperationVtbl>().results)(operation.0, out) },
        "reading the operation's result",
    )
}

/// The package's startup task, as `StartupTask.GetAsync(TASK_ID)` returns it.
fn startup_task() -> io::Result<Object> {
    let class = HString::new("Windows.ApplicationModel.StartupTask")?;
    let mut statics = std::ptr::null_mut();
    // SAFETY: the class name is a valid HSTRING and `statics` a valid out pointer.
    let hresult = unsafe {
        RoGetActivationFactory(
            class.0,
            &raw const IID_STARTUP_TASK_STATICS,
            &raw mut statics,
        )
    };
    check(hresult, "loading StartupTask")?;
    let statics = Object::new(statics, "loading StartupTask")?;
    let id = HString::new(TASK_ID)?;
    let mut operation = std::ptr::null_mut();
    // SAFETY: `statics` is an IStartupTaskStatics.
    let hresult =
        unsafe { (statics.vtable::<StaticsVtbl>().get_async)(statics.0, id.0, &raw mut operation) };
    check(hresult, "finding the startup task")?;
    let operation = Object::new(operation, "finding the startup task")?;
    let mut task = std::ptr::null_mut::<c_void>();
    // SAFETY: the operation's result is a StartupTask, an interface pointer.
    unsafe { wait(&operation, (&raw mut task).cast())? };
    Object::new(task, "finding the startup task")
}

fn state_of(task: &Object) -> io::Result<TaskState> {
    let mut raw = 0;
    // SAFETY: `task` is an IStartupTask.
    check(
        unsafe { (task.vtable::<TaskVtbl>().state)(task.0, &raw mut raw) },
        "reading the startup task",
    )?;
    TaskState::from_raw(raw)
        .ok_or_else(|| io::Error::other(format!("unknown startup task state {raw}")))
}

/// Runs `work` on a thread of its own in the Windows Runtime's multithreaded apartment, so
/// the caller's apartment, such as the settings window's, doesn't matter.
fn in_runtime<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    std::thread::spawn(move || {
        // SAFETY: initializes this new thread, and uninitializes it only if that worked.
        let hresult = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        check(hresult, "starting the Windows Runtime")?;
        let result = work();
        // SAFETY: balances the RoInitialize above.
        unsafe { RoUninitialize() };
        result
    })
    .join()
    .map_err(|_| io::Error::other("the startup task thread panicked"))?
}

/// The startup task's state.
///
/// # Errors
///
/// When the package has no task named [`TASK_ID`] or Windows doesn't answer.
pub fn task_state() -> io::Result<TaskState> {
    in_runtime(|| state_of(&startup_task()?))
}

/// Turns the startup task on or off and returns its state afterwards. Turning it on can't
/// override the user or a policy, so the state may stay off.
///
/// # Errors
///
/// When the package has no task named [`TASK_ID`] or Windows doesn't answer.
pub fn set_task(on: bool) -> io::Result<TaskState> {
    in_runtime(move || {
        let task = startup_task()?;
        if !on {
            // SAFETY: `task` is an IStartupTask.
            check(
                unsafe { (task.vtable::<TaskVtbl>().disable)(task.0) },
                "turning off the startup task",
            )?;
            return state_of(&task);
        }
        let mut operation = std::ptr::null_mut();
        // SAFETY: `task` is an IStartupTask.
        check(
            unsafe { (task.vtable::<TaskVtbl>().request_enable_async)(task.0, &raw mut operation) },
            "turning on the startup task",
        )?;
        let operation = Object::new(operation, "turning on the startup task")?;
        let mut raw = 0i32;
        // SAFETY: the operation's result is a StartupTaskState, an i32.
        unsafe { wait(&operation, (&raw mut raw).cast())? };
        TaskState::from_raw(raw)
            .ok_or_else(|| io::Error::other(format!("unknown startup task state {raw}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_no_package_code_means_unpackaged() {
        assert!(!has_package(APPMODEL_ERROR_NO_PACKAGE));
        assert!(
            has_package(122),
            "ERROR_INSUFFICIENT_BUFFER: there is a name to read"
        );
        assert!(has_package(0));
    }

    #[test]
    fn a_test_build_is_not_packaged() {
        assert!(!is_packaged());
        let path = Path::new(r"C:\Users\u\AppData\Roaming\rekey\config.toml");
        assert_eq!(shared_path(path), path);
    }

    #[test]
    fn appdata_files_map_to_the_package_cache() {
        let roaming = Path::new(r"C:\Users\u\AppData\Roaming");
        let local = Path::new(r"C:\Users\u\AppData\Local");
        let family = "uvw.Rekey_abc123";
        assert_eq!(
            redirected(&roaming.join(r"rekey\config.toml"), family, roaming, local),
            Some(PathBuf::from(
                r"C:\Users\u\AppData\Local\Packages\uvw.Rekey_abc123\LocalCache\Roaming\rekey\config.toml"
            ))
        );
        assert_eq!(
            redirected(&local.join(r"rekey\rekey.log"), family, roaming, local),
            Some(PathBuf::from(
                r"C:\Users\u\AppData\Local\Packages\uvw.Rekey_abc123\LocalCache\Local\rekey\rekey.log"
            ))
        );
        assert_eq!(
            redirected(Path::new(r"D:\scratch\config.toml"), family, roaming, local),
            None
        );
    }

    #[test]
    fn a_call_that_returns_no_object_fails() {
        let error = Object::new(std::ptr::null_mut(), "finding the startup task")
            .err()
            .expect("a null object is refused");
        assert_eq!(error.to_string(), "finding the startup task: no object");
    }

    #[test]
    fn task_states_follow_the_runtime_numbers() {
        let states: Vec<_> = (0..5)
            .map(|raw| TaskState::from_raw(raw).unwrap())
            .collect();
        assert_eq!(
            states,
            [
                TaskState::Disabled,
                TaskState::DisabledByUser,
                TaskState::Enabled,
                TaskState::DisabledByPolicy,
                TaskState::EnabledByPolicy,
            ]
        );
        assert_eq!(TaskState::from_raw(5), None);
        assert!(TaskState::Enabled.is_on() && TaskState::EnabledByPolicy.is_on());
        assert!(!TaskState::DisabledByUser.is_on() && !TaskState::DisabledByPolicy.is_on());
    }
}
