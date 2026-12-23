//! Dynamic FFI binding to `ViGEmClient.dll` — the user-space client of the
//! ViGEmBus kernel driver.
//!
//! Hoc loads the DLL at runtime (from the application directory first,
//! then the standard search path, where the ViGEmBus setup installs it)
//! via `libloading`, so no import-library linking step is needed and a
//! missing driver becomes a friendly error message instead of a startup
//! crash.
//!
//! The wrapped API surface (ViGEmClient 1.17):
//!
//! ```c
//! PVIGEM_CLIENT   vigem_alloc(void);
//! void            vigem_free(PVIGEM_CLIENT);
//! VIGEM_ERROR     vigem_connect(PVIGEM_CLIENT);
//! void            vigem_disconnect(PVIGEM_CLIENT);
//! PVIGEM_TARGET   vigem_target_x360_alloc(void);
//! void            vigem_target_free(PVIGEM_TARGET);
//! void            vigem_target_set_vid(PVIGEM_TARGET, USHORT);
//! void            vigem_target_set_pid(PVIGEM_TARGET, USHORT);
//! VIGEM_ERROR     vigem_target_add(PVIGEM_CLIENT, PVIGEM_TARGET);
//! VIGEM_ERROR     vigem_target_remove(PVIGEM_CLIENT, PVIGEM_TARGET);
//! VIGEM_ERROR     vigem_update_x360_report(PVIGEM_CLIENT, PVIGEM_TARGET, PXUSB_REPORT);
//! VIGEM_ERROR     vigem_target_x360_get_user_index(PVIGEM_CLIENT, PVIGEM_TARGET, PULONG);
//! void            vigem_target_x360_register_notification(PVIGEM_CLIENT, PVIGEM_TARGET, CB, LPVOID);
//! void            vigem_target_x360_unregister_notification(PVIGEM_TARGET);
//! ```
//!
//! Feedback (game rumble) arrives on a ViGEm worker thread through the
//! registered callback; the callback writes the motor values into an
//! atomic cell owned by the controller worker.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::{VigemClientHandle, VigemError, VigemTargetHandle};

/// `XUSB_REPORT` — the 12-byte Xbox 360 report struct from ViGEmClient.h.
/// `#repr(C)` gives the exact packed C layout: u16 at 0, u8 at 2/3, four
/// i16 at 4/6/8/10 — size 12, no padding either way.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct XUsbReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

/// Where the rumble feedback of one target is parked for the worker thread.
#[derive(Debug, Default)]
pub struct FeedbackCell {
    /// Left/heavy motor, 0..255.
    pub large_motor: AtomicU8,
    /// Right/light motor, 0..255.
    pub small_motor: AtomicU8,
}

/// Rumble + LED feedback callback (runs on ViGEm's own thread).
type X360NotificationCb = unsafe extern "system" fn(
    client: VigemClientHandle,
    target: VigemTargetHandle,
    large_motor: u8,
    small_motor: u8,
    led_number: u8,
    user_data: *mut c_void,
);

unsafe extern "system" fn x360_feedback_trampoline(
    _client: VigemClientHandle,
    _target: VigemTargetHandle,
    large_motor: u8,
    small_motor: u8,
    _led_number: u8,
    user_data: *mut c_void,
) {
    // user_data is a leaked Box<FeedbackCell>; it lives as long as the
    // target, so dereferencing is sound while ViGEm still delivers callbacks.
    let cell = unsafe { &*(user_data as *const FeedbackCell) };
    cell.large_motor.store(large_motor, Ordering::Relaxed);
    cell.small_motor.store(small_motor, Ordering::Relaxed);
}

// --- raw function pointer types ------------------------------------------------

type FnAlloc = unsafe extern "system" fn() -> VigemClientHandle;
type FnFree = unsafe extern "system" fn(VigemClientHandle);
type FnConnect = unsafe extern "system" fn(VigemClientHandle) -> u32;
type FnDisconnect = unsafe extern "system" fn(VigemClientHandle);
type FnTargetX360Alloc = unsafe extern "system" fn() -> VigemTargetHandle;
type FnTargetFree = unsafe extern "system" fn(VigemTargetHandle);
type FnTargetSetVid = unsafe extern "system" fn(VigemTargetHandle, u16);
type FnTargetSetPid = unsafe extern "system" fn(VigemTargetHandle, u16);
type FnTargetAdd = unsafe extern "system" fn(VigemClientHandle, VigemTargetHandle) -> u32;
type FnTargetRemove =
    unsafe extern "system" fn(VigemClientHandle, VigemTargetHandle) -> u32;
type FnUpdateX360 =
    unsafe extern "system" fn(VigemClientHandle, VigemTargetHandle, *mut XUsbReport) -> u32;
type FnX360UserIndex =
    unsafe extern "system" fn(VigemClientHandle, VigemTargetHandle, *mut u32) -> u32;
type FnX360Register = unsafe extern "system" fn(
    VigemClientHandle,
    VigemTargetHandle,
    X360NotificationCb,
    *mut c_void,
);
type FnX360Unregister = unsafe extern "system" fn(VigemTargetHandle);

/// Function pointers every target carries (copied out of the loaded DLL;
/// valid for the process lifetime because the library is never unloaded).
#[derive(Clone, Copy)]
struct VigemFns {
    alloc: FnAlloc,
    free: FnFree,
    connect: FnConnect,
    disconnect: FnDisconnect,
    target_x360_alloc: FnTargetX360Alloc,
    target_free: FnTargetFree,
    target_set_vid: FnTargetSetVid,
    target_set_pid: FnTargetSetPid,
    target_add: FnTargetAdd,
    target_remove: FnTargetRemove,
    update_x360: FnUpdateX360,
    x360_user_index: FnX360UserIndex,
    x360_register: FnX360Register,
    x360_unregister: FnX360Unregister,
}

/// The loaded ViGEm client library plus the connected client handle.
///
/// The `Library` is never unloaded (leaked intentionally) so the copied
/// function pointers stay valid for the process lifetime.
pub struct Vigem {
    client: VigemClientHandle,
    fns: VigemFns,
}

// The manager owns the handles; usage is single-threaded through the
// manager or from the dedicated controller workers via targets.
unsafe impl Send for Vigem {}
unsafe impl Sync for Vigem {}

impl Vigem {
    /// Load `ViGEmClient.dll` and connect to the ViGEmBus driver.
    pub fn connect() -> Result<Vigem, String> {
        let (lib, load_err) = unsafe {
            // 1. Beside the executable (bundled copy).
            let mut loaded: Option<libloading::Library> = None;
            let mut last_err = String::new();
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    let local = dir.join("ViGEmClient.dll");
                    match libloading::Library::new(&local) {
                        Ok(l) => loaded = Some(l),
                        Err(e) => last_err = format!("{}: {e}", local.display()),
                    }
                }
            }
            // 2. Standard search path (System32 when installed by the driver
            //    setup).
            if loaded.is_none() {
                match libloading::Library::new("ViGEmClient.dll") {
                    Ok(l) => loaded = Some(l),
                    Err(e) => last_err = format!("{last_err}; ViGEmClient.dll: {e}"),
                }
            }
            match loaded {
                Some(l) => (Some(l), String::new()),
                None => (None, last_err),
            }
        };
        let lib = match lib {
            Some(l) => l,
            None => {
                return Err(format!(
                    "ViGEmClient.dll could not be loaded. Install the ViGEmBus driver \
                     (https://vigembusdriver.com) or place ViGEmClient.dll next to hoc.exe. \
                     Details: {load_err}"
                ))
            }
        };

        unsafe {
            let sym_ptr = |name: &[u8]| -> Result<*mut c_void, String> {
                unsafe {
                    lib.get::<*mut c_void>(name)
                        .map(|s| *s)
                        .map_err(|e| {
                            format!(
                                "missing export {}: {e}",
                                String::from_utf8_lossy(name)
                            )
                        })
                }
            };
            // Fetch every symbol while `lib` is borrowed, transmute the
            // void pointers into typed fn pointers.
            let fns = VigemFns {
                alloc: std::mem::transmute::<*mut c_void, FnAlloc>(sym_ptr(b"vigem_alloc\0")?),
                free: std::mem::transmute::<*mut c_void, FnFree>(sym_ptr(b"vigem_free\0")?),
                connect: std::mem::transmute::<*mut c_void, FnConnect>(
                    sym_ptr(b"vigem_connect\0")?,
                ),
                disconnect: std::mem::transmute::<*mut c_void, FnDisconnect>(
                    sym_ptr(b"vigem_disconnect\0")?,
                ),
                target_x360_alloc: std::mem::transmute::<*mut c_void, FnTargetX360Alloc>(
                    sym_ptr(b"vigem_target_x360_alloc\0")?,
                ),
                target_free: std::mem::transmute::<*mut c_void, FnTargetFree>(
                    sym_ptr(b"vigem_target_free\0")?,
                ),
                target_set_vid: std::mem::transmute::<*mut c_void, FnTargetSetVid>(
                    sym_ptr(b"vigem_target_set_vid\0")?,
                ),
                target_set_pid: std::mem::transmute::<*mut c_void, FnTargetSetPid>(
                    sym_ptr(b"vigem_target_set_pid\0")?,
                ),
                target_add: std::mem::transmute::<*mut c_void, FnTargetAdd>(
                    sym_ptr(b"vigem_target_add\0")?,
                ),
                target_remove: std::mem::transmute::<*mut c_void, FnTargetRemove>(
                    sym_ptr(b"vigem_target_remove\0")?,
                ),
                update_x360: std::mem::transmute::<*mut c_void, FnUpdateX360>(
                    sym_ptr(b"vigem_update_x360_report\0")?,
                ),
                x360_user_index: std::mem::transmute::<*mut c_void, FnX360UserIndex>(
                    sym_ptr(b"vigem_target_x360_get_user_index\0")?,
                ),
                x360_register: std::mem::transmute::<*mut c_void, FnX360Register>(
                    sym_ptr(b"vigem_target_x360_register_notification\0")?,
                ),
                x360_unregister: std::mem::transmute::<*mut c_void, FnX360Unregister>(
                    sym_ptr(b"vigem_target_x360_unregister_notification\0")?,
                ),
            };

            let client = (fns.alloc)();
            if client.is_null() {
                return Err("vigem_alloc returned null".into());
            }
            let err = VigemError::from_raw((fns.connect)(client));
            if !err.is_ok() {
                (fns.free)(client);
                return Err(format!(
                    "ViGEmBus connection failed ({err:?}). Is the driver installed?"
                ));
            }
            // Leak the library on purpose: the copied fn pointers must stay
            // valid for the process lifetime.
            std::mem::forget(lib);

            Ok(Vigem { client, fns })
        }
    }

    /// The raw client handle (targets carry a copy).
    pub fn client_handle(&self) -> VigemClientHandle {
        self.client
    }

    /// Allocate a fresh Xbox 360 target carrying a copy of the client handle.
    pub fn new_x360_target(&self) -> X360Target {
        let handle = unsafe { (self.fns.target_x360_alloc)() };
        // Xbox 360 wired controller VID/PID, the ViGEm default look.
        unsafe {
            (self.fns.target_set_vid)(handle, 0x045E);
            (self.fns.target_set_pid)(handle, 0x028E);
        }
        X360Target {
            client: self.client,
            handle,
            registered: None,
            fns: self.fns,
        }
    }

    /// Attach a target to the bus (make it visible to games).
    pub fn target_add(&self, target: &mut X360Target) -> Result<(), String> {
        if target.handle.is_null() {
            return Err("target handle is null".into());
        }
        let err = VigemError::from_raw(unsafe { (self.fns.target_add)(self.client, target.handle) });
        if err.is_ok() {
            Ok(())
        } else {
            Err(format!("vigem_target_add failed ({err:?})"))
        }
    }

    /// Detach a target from the bus and free it.
    pub fn target_remove(&mut self, target: &mut X360Target) {
        if !target.handle.is_null() {
            // Stop feedback first so the callback cell can be dropped.
            target.unregister_notification();
            unsafe { (self.fns.target_remove)(self.client, target.handle) };
            unsafe { (self.fns.target_free)(target.handle) };
            target.handle = std::ptr::null_mut();
            target.client = std::ptr::null_mut();
        }
    }

    /// Detach a raw target handle from the bus and free it.
    ///
    /// Used by the service manager after a worker thread has already
    /// dropped its [`X360Target`] (whose `Drop` only unregisters the
    /// feedback callback, never frees the handle).
    pub fn remove_target_handle(&self, handle: VigemTargetHandle) {
        if handle.is_null() {
            return;
        }
        unsafe {
            (self.fns.target_remove)(self.client, handle);
            (self.fns.target_free)(handle);
        }
    }
}

impl Drop for Vigem {
    fn drop(&mut self) {
        if !self.client.is_null() {
            unsafe {
                (self.fns.disconnect)(self.client);
                (self.fns.free)(self.client);
            }
        }
    }
}

/// A virtual Xbox 360 controller target.
pub struct X360Target {
    client: VigemClientHandle,
    handle: VigemTargetHandle,
    /// Feedback cell registered with ViGEm (dropped after unregistering).
    registered: Option<Box<FeedbackCell>>,
    fns: VigemFns,
}

// The target is used from exactly one controller worker thread; the
// registered cell is written from ViGEm's callback thread through atomics.
unsafe impl Send for X360Target {}

impl X360Target {
    /// Push a report to the bus.
    pub fn update_report(&self, report: &XUsbReport) -> Result<(), String> {
        if self.handle.is_null() {
            return Err("target not connected".into());
        }
        let mut r = *report;
        let err = VigemError::from_raw(unsafe {
            (self.fns.update_x360)(self.client, self.handle, &mut r as *mut XUsbReport)
        });
        if err.is_ok() {
            Ok(())
        } else {
            Err(format!("vigem_update_x360_report failed ({err:?})"))
        }
    }

    /// XInput user index (0..3) assigned by the bus.
    pub fn user_index(&self) -> Option<u32> {
        if self.handle.is_null() {
            return None;
        }
        let mut index: u32 = 0;
        let err = VigemError::from_raw(unsafe {
            (self.fns.x360_user_index)(self.client, self.handle, &mut index)
        });
        if err.is_ok() {
            Some(index)
        } else {
            None
        }
    }

    /// Register rumble feedback. The returned reference stays valid until
    /// [`X360Target::unregister_notification`] or drop.
    pub fn register_notification(&mut self) -> Result<&FeedbackCell, String> {
        if self.handle.is_null() {
            return Err("target not connected".into());
        }
        if self.registered.is_some() {
            return Ok(self.registered.as_ref().unwrap());
        }
        // Leak the cell: ViGEm holds the raw pointer until unregistered;
        // drop() reclaims it.
        let cell: Box<FeedbackCell> = Box::default();
        let raw = Box::into_raw(cell) as *mut c_void;
        unsafe {
            (self.fns.x360_register)(
                self.client,
                self.handle,
                x360_feedback_trampoline,
                raw,
            );
        }
        self.registered = Some(unsafe { Box::from_raw(raw as *mut FeedbackCell) });
        Ok(self.registered.as_ref().unwrap())
    }

    /// Stop feedback notifications and reclaim the cell.
    pub fn unregister_notification(&mut self) {
        if !self.handle.is_null() {
            unsafe { (self.fns.x360_unregister)(self.handle) };
        }
        self.registered = None;
    }

    /// Current rumble values (large/heavy, small/light).
    pub fn feedback(&self) -> (u8, u8) {
        match &self.registered {
            Some(cell) => (
                cell.large_motor.load(Ordering::Relaxed),
                cell.small_motor.load(Ordering::Relaxed),
            ),
            None => (0, 0),
        }
    }

    /// Whether the target still has a live handle.
    pub fn is_connected(&self) -> bool {
        !self.handle.is_null()
    }

    /// Raw ViGEm target handle (used by the manager to detach the target
    /// from the bus after this worker exits).
    pub fn raw_handle(&self) -> VigemTargetHandle {
        self.handle
    }
}

impl Drop for X360Target {
    fn drop(&mut self) {
        // Targets are removed through the manager; this safety net only
        // unregisters feedback so no callback fires into freed memory.
        self.unregister_notification();
    }
}
