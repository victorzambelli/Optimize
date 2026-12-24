//! Temporary stop of a Windows service, only in the elevated helper.
use crate::w;
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Services::*;

struct Handle(*mut std::ffi::c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handles opened by this module.
        unsafe { CloseServiceHandle(self.0) };
    }
}
/// Starts the service again when dropped, only if it was running before.
pub struct Paused {
    service: Handle,
    running: bool,
}
fn state(h: &Handle) -> Option<u32> {
    // SAFETY: live handle and a plain output record.
    unsafe {
        let mut s: SERVICE_STATUS = std::mem::zeroed();
        (QueryServiceStatus(h.0, &mut s) != 0).then_some(s.dwCurrentState)
    }
}
fn wait(h: &Handle, wanted: u32) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if state(h) == Some(wanted) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}
pub fn pause(name: &'static str) -> Result<Paused, &'static str> {
    const FAILED: &str = "serviço do Windows em uso";
    // SAFETY: terminated names, minimal rights, handles owned by the wrappers.
    let service = unsafe {
        let manager = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if manager.is_null() {
            return Err(FAILED);
        }
        let manager = Handle(manager);
        let raw = OpenServiceW(
            manager.0,
            w(name).as_ptr(),
            SERVICE_QUERY_STATUS | SERVICE_START | SERVICE_STOP,
        );
        if raw.is_null() {
            return Err(FAILED);
        }
        Handle(raw)
    };
    if state(&service) == Some(SERVICE_STOPPED) {
        return Ok(Paused {
            service,
            running: false,
        });
    }
    // From here on the guard restores the service, also after a slow stop.
    let guard = Paused {
        service,
        running: true,
    };
    // SAFETY: plain output record.
    unsafe {
        let mut s: SERVICE_STATUS = std::mem::zeroed();
        ControlService(guard.service.0, SERVICE_CONTROL_STOP, &mut s);
    }
    if wait(&guard.service, SERVICE_STOPPED) {
        Ok(guard)
    } else {
        Err(FAILED)
    }
}
impl Drop for Paused {
    fn drop(&mut self) {
        if self.running {
            // SAFETY: live handle, no arguments. Already running is not an error here.
            unsafe { StartServiceW(self.service.0, 0, std::ptr::null()) };
        }
    }
}
