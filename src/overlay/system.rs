//! Passive Windows notifications for display brightness, three lock keys and
//! current-user privacy usage markers. No global hooks or device activation.
use pulse::{LockKey, Privacy};
use std::{ffi::c_void, mem::size_of, ptr};
type Raw = *mut c_void;
pub(super) const WM_BRIGHTNESS: u32 = 0x8000 + 4;
pub(super) const WM_POWERBROADCAST: u32 = 0x0218;
pub(super) const WM_INPUT: u32 = 0x00ff;
const PBT_POWERSETTINGCHANGE: usize = 0x8013;
const NULL: Raw = ptr::null_mut();

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid {
    a: u32,
    b: u16,
    c: u16,
    d: [u8; 8],
}
// GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS (Windows SDK winnt.h).
const BRIGHTNESS: Guid = Guid {
    a: 0x8ffee2c6,
    b: 0x2d01,
    c: 0x46be,
    d: [0xad, 0xb9, 0x39, 0x8a, 0xdd, 0xc5, 0xb4, 0xff],
};
#[repr(C)]
struct RawInputDevice {
    page: u16,
    usage: u16,
    flags: u32,
    target: Raw,
}
#[repr(C)]
struct RawHeader {
    kind: u32,
    size: u32,
    device: Raw,
    wparam: usize,
}
#[repr(C)]
struct RawKeyboard {
    make: u16,
    flags: u16,
    reserved: u16,
    vkey: u16,
    message: u32,
    extra: u32,
}
#[repr(C)]
struct KeyboardInput {
    header: RawHeader,
    key: RawKeyboard,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterPowerSettingNotification(recipient: Raw, setting: *const Guid, flags: u32) -> Raw;
    fn UnregisterPowerSettingNotification(handle: Raw) -> i32;
    fn PostMessageW(hwnd: Raw, msg: u32, wparam: usize, lparam: isize) -> i32;
    fn RegisterRawInputDevices(devices: *const RawInputDevice, count: u32, size: u32) -> i32;
    fn GetRawInputData(
        input: Raw,
        command: u32,
        data: Raw,
        size: *mut u32,
        header_size: u32,
    ) -> u32;
    fn GetKeyState(vkey: i32) -> i16;
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateEventW(attributes: Raw, manual: i32, initial: i32, name: *const u16) -> Raw;
    fn CloseHandle(handle: Raw) -> i32;
}
#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        key: Raw,
        subkey: *const u16,
        options: u32,
        access: u32,
        result: *mut Raw,
    ) -> i32;
    fn RegCloseKey(key: Raw) -> i32;
    fn RegNotifyChangeKeyValue(
        key: Raw,
        subtree: i32,
        filter: u32,
        event: Raw,
        asynchronous: i32,
    ) -> i32;
    fn RegEnumKeyExW(
        key: Raw,
        index: u32,
        name: *mut u16,
        length: *mut u32,
        reserved: Raw,
        class: Raw,
        class_len: Raw,
        last_write: Raw,
    ) -> i32;
    fn RegGetValueW(
        key: Raw,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: Raw,
        bytes: *mut u32,
    ) -> i32;
}

pub(super) struct BrightnessSubscription(Raw);
impl BrightnessSubscription {
    pub(super) fn new(hwnd: Raw) -> Option<Self> {
        let handle = unsafe { RegisterPowerSettingNotification(hwnd, &BRIGHTNESS, 0) };
        (!handle.is_null()).then_some(Self(handle))
    }
}
impl Drop for BrightnessSubscription {
    fn drop(&mut self) {
        unsafe { UnregisterPowerSettingNotification(self.0) };
    }
}

/// Called in the window procedure, while the OS-owned notification is valid.
/// Only the bounded numeric percentage is posted, never the borrowed pointer.
pub(super) unsafe fn power_message(hwnd: Raw, wparam: usize, lparam: isize) {
    if wparam != PBT_POWERSETTINGCHANGE || lparam == 0 {
        return;
    }
    let data = lparam as *const u8;
    // SAFETY: WM_POWERBROADCAST/PBT_POWERSETTINGCHANGE provides a POWERBROADCAST_SETTING.
    // Read only header until length and GUID match.
    let setting = unsafe { ptr::read_unaligned(data.cast::<Guid>()) };
    let length = unsafe { ptr::read_unaligned(data.add(16).cast::<u32>()) };
    if setting == BRIGHTNESS && length == 4 {
        let value = unsafe { ptr::read_unaligned(data.add(20).cast::<u32>()) };
        if value <= 100 {
            unsafe { PostMessageW(hwnd, WM_BRIGHTNESS, value as usize, 0) };
        }
    }
}

pub(super) struct Locks {
    pressed: [bool; 3],
    state: [bool; 3],
}
impl Locks {
    pub(super) fn new(hwnd: Raw) -> Option<Self> {
        let device = RawInputDevice {
            page: 1,
            usage: 6,
            flags: 0x100,
            target: hwnd,
        }; // INPUTSINK, not NOLEGACY
        if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RawInputDevice>() as u32) } == 0 {
            return None;
        }
        let state = [0x14, 0x90, 0x91].map(|vk| unsafe { GetKeyState(vk) & 1 != 0 });
        Some(Self {
            pressed: [false; 3],
            state,
        })
    }
    pub(super) fn input(&mut self, handle: Raw) -> Option<(LockKey, bool)> {
        let mut data: KeyboardInput = unsafe { std::mem::zeroed() };
        let mut bytes = size_of::<KeyboardInput>() as u32;
        let count = unsafe {
            GetRawInputData(
                handle,
                0x10000003,
                (&mut data as *mut KeyboardInput).cast(),
                &mut bytes,
                size_of::<RawHeader>() as u32,
            )
        };
        if count != size_of::<KeyboardInput>() as u32 || data.header.kind != 1 {
            return None;
        }
        // Filter immediately; no text translation, other-key retention or logs.
        let (index, key) = match data.key.vkey {
            0x14 => (0, LockKey::Caps),
            0x90 => (1, LockKey::Num),
            0x91 => (2, LockKey::Scroll),
            _ => return None,
        };
        if data.key.flags & 1 != 0 {
            self.pressed[index] = false;
            return None;
        }
        if self.pressed[index] {
            return None;
        }
        self.pressed[index] = true;
        // Background raw-input state can lag foreground key state. Use the
        // observed toggle if it changed, otherwise the physical toggle edge.
        let observed = unsafe { GetKeyState(i32::from(data.key.vkey)) & 1 != 0 };
        let on = if observed != self.state[index] {
            observed
        } else {
            !self.state[index]
        };
        self.state[index] = on;
        Some((key, on))
    }
}
impl Drop for Locks {
    fn drop(&mut self) {
        let device = RawInputDevice {
            page: 1,
            usage: 6,
            flags: 1,
            target: NULL,
        }; // REMOVE
        unsafe { RegisterRawInputDevices(&device, 1, size_of::<RawInputDevice>() as u32) };
    }
}

struct Key(Raw);
impl Key {
    fn open(parent: Raw, path: &[u16]) -> Option<Self> {
        let mut out = NULL;
        let result = unsafe { RegOpenKeyExW(parent, path.as_ptr(), 0, 0x20019, &mut out) };
        (result == 0 && !out.is_null()).then_some(Self(out))
    }
    fn value(&self, name: &str) -> Option<u64> {
        let name = wide(name);
        let mut value = 0u64;
        let mut len = 8u32;
        let status = unsafe {
            RegGetValueW(
                self.0,
                ptr::null(),
                name.as_ptr(),
                0x40,
                ptr::null_mut(),
                (&mut value as *mut u64).cast(),
                &mut len,
            )
        };
        (status == 0 && len == 8).then_some(value)
    }
    fn active(&self, depth: u32, budget: &mut u32) -> bool {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        if self.value("LastUsedTimeStart").is_some_and(|v| v != 0)
            && self.value("LastUsedTimeStop") == Some(0)
        {
            return true;
        }
        if depth == 0 {
            return false;
        }
        for index in 0..1024 {
            if *budget == 0 {
                break;
            }
            let mut name = [0u16; 512];
            let mut len = 511u32;
            let status = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut len,
                    NULL,
                    NULL,
                    NULL,
                    NULL,
                )
            };
            if status == 259 {
                break;
            } // ERROR_NO_MORE_ITEMS
            if status != 0 || len >= 512 {
                continue;
            }
            name[len as usize] = 0;
            if let Some(child) = Key::open(self.0, &name[..=len as usize]) {
                if child.active(depth - 1, budget) {
                    return true;
                }
            }
        }
        false
    }
}
impl Drop for Key {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RegCloseKey(self.0) };
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Read-only watcher for the current user's ConsentStore. This is Windows
/// implementation detail, not a universal public sensor-use event contract.
pub(super) struct PrivacyWatch {
    root: Key,
    event: Raw,
}
impl PrivacyWatch {
    pub(super) fn new() -> Option<Self> {
        let hkcu = 0x80000001u32 as i32 as isize as Raw;
        let root=Key::open(hkcu,&wide("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore"))?;
        let event = unsafe { CreateEventW(NULL, 0, 0, ptr::null()) };
        if event.is_null() {
            return None;
        }
        let watch = Self { root, event };
        if watch.arm() {
            Some(watch)
        } else {
            None
        }
    }
    pub(super) fn handle(&self) -> Raw {
        self.event
    }
    pub(super) fn arm(&self) -> bool {
        // Call once at startup and once after each completed wait only.
        unsafe { RegNotifyChangeKeyValue(self.root.0, 1, 1 | 4, self.event, 1) == 0 }
    }
    pub(super) fn snapshot(&self) -> Privacy {
        let active = |name: &str| {
            let mut budget = 2048;
            Key::open(self.root.0, &wide(name)).is_some_and(|k| k.active(2, &mut budget))
        };
        Privacy {
            camera: active("webcam"),
            mic: active("microphone"),
        }
    }
}
impl Drop for PrivacyWatch {
    fn drop(&mut self) {
        // Closing the registry key cancels pending notifications before event close.
        let handle = std::mem::replace(&mut self.root.0, NULL);
        unsafe {
            RegCloseKey(handle);
            CloseHandle(self.event);
        }
    }
}
