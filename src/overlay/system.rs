//! Windows brightness notifications and explicit brightness adjustment, three
//! lock keys, current-user privacy usage markers, and the read-only presentation
//! mode registry. No global hooks.
use pulse::{LockKey, Privacy, Shape};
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

// Minimal WMI COM surface for WmiMonitorBrightnessMethods::WmiSetBrightness.
// All calls are synchronous on the GUI thread and use fixed class/method names.
#[repr(C)]
struct UnknownVtable {
    query: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> i32,
    add_ref: unsafe extern "system" fn(Raw) -> u32,
    release: unsafe extern "system" fn(Raw) -> u32,
}
#[repr(C)]
struct LocatorVtable {
    unknown: UnknownVtable,
    connect_server: unsafe extern "system" fn(
        Raw,
        *const u16,
        *const u16,
        *const u16,
        *const u16,
        i32,
        *const u16,
        Raw,
        *mut Raw,
    ) -> i32,
}
#[repr(C)]
struct ServicesVtable {
    unknown: UnknownVtable,
    _open_namespace: unsafe extern "system" fn() -> i32,
    _cancel_async_call: unsafe extern "system" fn() -> i32,
    _query_object_sink: unsafe extern "system" fn() -> i32,
    get_object: unsafe extern "system" fn(Raw, *const u16, i32, Raw, *mut Raw, *mut Raw) -> i32,
    _get_object_async: unsafe extern "system" fn() -> i32,
    _put_class: unsafe extern "system" fn() -> i32,
    _put_class_async: unsafe extern "system" fn() -> i32,
    _delete_class: unsafe extern "system" fn() -> i32,
    _delete_class_async: unsafe extern "system" fn() -> i32,
    _create_class_enum: unsafe extern "system" fn() -> i32,
    _create_class_enum_async: unsafe extern "system" fn() -> i32,
    _put_instance: unsafe extern "system" fn() -> i32,
    _put_instance_async: unsafe extern "system" fn() -> i32,
    _delete_instance: unsafe extern "system" fn() -> i32,
    _delete_instance_async: unsafe extern "system" fn() -> i32,
    _create_instance_enum: unsafe extern "system" fn() -> i32,
    _create_instance_enum_async: unsafe extern "system" fn() -> i32,
    exec_query: unsafe extern "system" fn(Raw, *const u16, *const u16, i32, Raw, *mut Raw) -> i32,
    _exec_query_async: unsafe extern "system" fn() -> i32,
    _exec_notification_query: unsafe extern "system" fn() -> i32,
    _exec_notification_query_async: unsafe extern "system" fn() -> i32,
    exec_method: unsafe extern "system" fn(
        Raw,
        *const u16,
        *const u16,
        i32,
        Raw,
        Raw,
        *mut Raw,
        *mut Raw,
    ) -> i32,
    _exec_method_async: unsafe extern "system" fn() -> i32,
}
#[repr(C)]
struct EnumVtable {
    unknown: UnknownVtable,
    _reset: unsafe extern "system" fn() -> i32,
    next: unsafe extern "system" fn(Raw, i32, u32, *mut Raw, *mut u32) -> i32,
}
// ABI order matches wbemcli.h IWbemClassObjectVtbl (indices 3..=19 used).
#[repr(C)]
struct ClassObjectVtable {
    unknown: UnknownVtable,
    _get_qualifier_set: unsafe extern "system" fn() -> i32,
    get: unsafe extern "system" fn(Raw, *const u16, i32, *mut Variant, *mut u32, *mut i32) -> i32,
    put: unsafe extern "system" fn(Raw, *const u16, i32, *mut Variant, u32) -> i32,
    _delete: unsafe extern "system" fn() -> i32,
    _get_names: unsafe extern "system" fn() -> i32,
    _begin_enumeration: unsafe extern "system" fn() -> i32,
    _next: unsafe extern "system" fn() -> i32,
    _end_enumeration: unsafe extern "system" fn() -> i32,
    _get_property_qualifier_set: unsafe extern "system" fn() -> i32,
    _clone: unsafe extern "system" fn() -> i32,
    _get_object_text: unsafe extern "system" fn() -> i32,
    _spawn_derived_class: unsafe extern "system" fn() -> i32,
    spawn_instance: unsafe extern "system" fn(Raw, i32, *mut Raw) -> i32,
    _compare_to: unsafe extern "system" fn() -> i32,
    _get_property_origin: unsafe extern "system" fn() -> i32,
    _inherits_from: unsafe extern "system" fn() -> i32,
    get_method: unsafe extern "system" fn(Raw, *const u16, i32, *mut Raw, *mut Raw) -> i32,
}
// Win64 VARIANT is 24 bytes: 8-byte header plus 16-byte union (DECIMAL).
#[repr(C)]
struct Variant {
    vt: u16,
    reserved: [u16; 3],
    value: [u8; 16],
}
impl Variant {
    const EMPTY: Self = Self {
        vt: 0,
        reserved: [0; 3],
        value: [0; 16],
    };
    fn i4(value: i32) -> Self {
        let mut v = Self::EMPTY;
        v.vt = 3; // VT_I4
        v.value[..4].copy_from_slice(&value.to_ne_bytes());
        v
    }
    fn ui1(value: u8) -> Self {
        let mut v = Self::EMPTY;
        v.vt = 17; // VT_UI1
        v.value[0] = value;
        v
    }
    fn as_bstr(&self) -> Option<String> {
        if self.vt != 8 {
            return None;
        }
        let ptr =
            usize::from_ne_bytes(self.value[..size_of::<usize>()].try_into().ok()?) as *const u16;
        if ptr.is_null() {
            return None;
        }
        // SAFETY: VT_BSTR points to a valid, NUL-terminated BSTR owned by this variant.
        unsafe {
            let mut len = 0;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                ptr, len,
            )))
        }
    }
    fn as_u32(&self) -> Option<u32> {
        match self.vt {
            3 | 22 => Some(i32::from_ne_bytes(self.value[..4].try_into().ok()?) as u32),
            19 | 23 => Some(u32::from_ne_bytes(self.value[..4].try_into().ok()?)),
            18 => Some(u16::from_ne_bytes(self.value[..2].try_into().ok()?) as u32),
            _ => None,
        }
    }
}
impl Drop for Variant {
    fn drop(&mut self) {
        // SAFETY: VariantClear is a no-op for empty/integer variants and frees BSTRs.
        unsafe { VariantClear(self) };
    }
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct WmiGuid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}
impl WmiGuid {
    const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}
const CLSID_WBEM_LOCATOR: WmiGuid = WmiGuid::new(
    0x4590_f811,
    0x1d3a,
    0x11d0,
    [0x89, 0x1f, 0x00, 0xaa, 0x00, 0x4b, 0x2e, 0x24],
);
const IID_IWBEM_LOCATOR: WmiGuid = WmiGuid::new(
    0xdc12_a687,
    0x737f,
    0x11cf,
    [0x88, 0x4d, 0x00, 0xaa, 0x00, 0x4b, 0x2e, 0x24],
);
const WBEM_FLAG_RETURN_IMMEDIATELY: i32 = 0x10;
const WBEM_FLAG_FORWARD_ONLY: i32 = 0x20;
const WBEM_INFINITE: i32 = -1;

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: Raw, concurrency: u32) -> i32;
    fn CoSetProxyBlanket(
        proxy: Raw,
        authn_service: u32,
        authz_service: u32,
        server_principal_name: *const u16,
        authn_level: u32,
        impersonation_level: u32,
        auth_info: Raw,
        capabilities: u32,
    ) -> i32;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const WmiGuid,
        outer: Raw,
        context: u32,
        iid: *const WmiGuid,
        result: *mut Raw,
    ) -> i32;
}
#[link(name = "oleaut32")]
extern "system" {
    fn SysAllocString(value: *const u16) -> *mut u16;
    fn SysFreeString(bstr: *mut u16);
    fn VariantClear(variant: *mut Variant) -> i32;
}

struct Com(Raw);
impl Com {
    fn from_result(hr: i32, raw: Raw) -> Option<Self> {
        (hr >= 0 && !raw.is_null()).then_some(Self(raw))
    }
    // SAFETY: caller must pass the vtable matching the interface IID.
    unsafe fn table<T>(&self) -> &T {
        unsafe { &**self.0.cast::<*const T>() }
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: every WMI interface begins with IUnknown and owns one reference.
        unsafe { (self.table::<UnknownVtable>().release)(self.0) };
    }
}

struct Bstr(*mut u16);
fn bstr(text: &[u16]) -> *mut u16 {
    // SAFETY: text is NUL-terminated; SysAllocString copies it.
    unsafe { SysAllocString(text.as_ptr()) }
}
impl Drop for Bstr {
    fn drop(&mut self) {
        // SAFETY: BSTR was allocated by SysAllocString and uniquely owned.
        unsafe { SysFreeString(self.0) };
    }
}

struct Apartment {
    owned: bool,
}
impl Apartment {
    fn new() -> Option<Self> {
        // COINIT_MULTITHREADED (0), matching the Core Audio GUI-thread apartment.
        let hr = unsafe { CoInitializeEx(NULL, 0) };
        if hr == 0 {
            Some(Self { owned: true })
        } else if hr == 1 {
            Some(Self { owned: false }) // S_FALSE: already initialized compatibly
        } else {
            None
        }
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.owned {
            unsafe { CoUninitialize() };
        }
    }
}

/// Explicit, user-initiated internal-panel brightness change via documented
/// WMI method. Returns the applied percentage, or None if unsupported/failed.
pub(super) fn set_brightness(percent: u8) -> Option<u8> {
    let percent = percent.min(100);
    let _apartment = Apartment::new()?;
    let mut raw = NULL;
    let locator = Com::from_result(
        unsafe { CoCreateInstance(&CLSID_WBEM_LOCATOR, NULL, 23, &IID_IWBEM_LOCATOR, &mut raw) },
        raw,
    )?;
    let root = wide("root\\WMI");
    let mut services_raw = NULL;
    let services = Com::from_result(
        unsafe {
            (locator.table::<LocatorVtable>().connect_server)(
                locator.0,
                root.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                0,
                ptr::null(),
                NULL,
                &mut services_raw,
            )
        },
        services_raw,
    )?;
    // WMI requires impersonation and encryption on the proxy; process-level COM
    // security may already be owned by another in-process client (RPC_E_TOO_LATE).
    let blanket = unsafe { CoSetProxyBlanket(services.0, 10, 0, ptr::null(), 6, 3, NULL, 0) };
    if blanket < 0 {
        return None;
    }
    let wql = wide("WQL");
    let query = wide("SELECT __RELPATH FROM WmiMonitorBrightnessMethods WHERE Active=TRUE");
    let mut enum_raw = NULL;
    let enumerator = Com::from_result(
        unsafe {
            (services.table::<ServicesVtable>().exec_query)(
                services.0,
                wql.as_ptr(),
                query.as_ptr(),
                WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY,
                NULL,
                &mut enum_raw,
            )
        },
        enum_raw,
    )?;
    let mut instance_raw = NULL;
    let mut returned = 0u32;
    let ok = unsafe {
        (enumerator.table::<EnumVtable>().next)(
            enumerator.0,
            WBEM_INFINITE,
            1,
            &mut instance_raw,
            &mut returned,
        )
    };
    if ok < 0 || returned != 1 {
        return None;
    }
    let instance = Com(instance_raw);
    let rel_path = wide("__RELPATH");
    let mut path_variant = Variant::EMPTY;
    let ok = unsafe {
        (instance.table::<ClassObjectVtable>().get)(
            instance.0,
            rel_path.as_ptr(),
            0,
            &mut path_variant,
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if ok < 0 {
        return None;
    }
    let path = path_variant.as_bstr()?;
    drop(path_variant);
    if !path.starts_with("WmiMonitorBrightnessMethods.") {
        return None;
    }

    let class_name = wide("WmiMonitorBrightnessMethods");
    let mut class_raw = NULL;
    let class_obj = Com::from_result(
        unsafe {
            (services.table::<ServicesVtable>().get_object)(
                services.0,
                class_name.as_ptr(),
                0,
                NULL,
                &mut class_raw,
                ptr::null_mut(),
            )
        },
        class_raw,
    )?;
    let method_name = wide("WmiSetBrightness");
    let mut def_raw = NULL;
    let in_def = Com::from_result(
        unsafe {
            (class_obj.table::<ClassObjectVtable>().get_method)(
                class_obj.0,
                method_name.as_ptr(),
                0,
                &mut def_raw,
                ptr::null_mut(),
            )
        },
        def_raw,
    )?;
    let mut params_raw = NULL;
    let in_params = Com::from_result(
        unsafe {
            (in_def.table::<ClassObjectVtable>().spawn_instance)(in_def.0, 0, &mut params_raw)
        },
        params_raw,
    )?;
    let mut timeout = Variant::i4(0);
    let mut brightness = Variant::ui1(percent);
    let timeout_name = wide("Timeout");
    let brightness_name = wide("Brightness");
    let timeout_hr = unsafe {
        (in_params.table::<ClassObjectVtable>().put)(
            in_params.0,
            timeout_name.as_ptr(),
            0,
            &mut timeout,
            0,
        )
    };
    let brightness_hr = unsafe {
        (in_params.table::<ClassObjectVtable>().put)(
            in_params.0,
            brightness_name.as_ptr(),
            0,
            &mut brightness,
            0,
        )
    };
    let ok = timeout_hr >= 0 && brightness_hr >= 0;
    drop(timeout);
    drop(brightness);
    if !ok {
        return None;
    }
    let path = Bstr(bstr(&wide(&path)));
    if path.0.is_null() {
        return None;
    }
    let method = Bstr(bstr(&method_name));
    if method.0.is_null() {
        return None;
    }
    let mut out_raw = NULL;
    let ok = unsafe {
        (services.table::<ServicesVtable>().exec_method)(
            services.0,
            path.0,
            method.0,
            0,
            NULL,
            in_params.0,
            &mut out_raw,
            ptr::null_mut(),
        )
    };
    if ok < 0 {
        return None;
    }
    if let Some(out) = Com::from_result(0, out_raw) {
        let return_value = wide("ReturnValue");
        let mut result = Variant::EMPTY;
        let status = unsafe {
            (out.table::<ClassObjectVtable>().get)(
                out.0,
                return_value.as_ptr(),
                0,
                &mut result,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if status < 0 || result.as_u32() != Some(0) {
            return None;
        }
    }
    Some(percent)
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
    fn RegQueryValueExW(
        key: Raw,
        name: *const u16,
        reserved: Raw,
        kind: *mut u32,
        data: Raw,
        length: *mut u32,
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
    fn dword(&self, name: &str) -> Option<u32> {
        let name = wide(name);
        let mut value = 0u32;
        let mut len = 4u32;
        let mut kind = 0u32;
        // SAFETY: NUL-terminated name and 4-byte DWORD buffer live through the call.
        let status = unsafe {
            RegQueryValueExW(
                self.0,
                name.as_ptr(),
                NULL,
                &mut kind,
                (&mut value as *mut u32).cast(),
                &mut len,
            )
        };
        (status == 0 && kind == 4 && len == 4).then_some(value)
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

/// Read-only watcher for `HKCU\Software\Winova\Pulse\Mode` (DWORD 0 = island,
/// 1 = notch; missing or invalid values default to island). Watching the Winova
/// parent subkeys also picks up creation/removal of the Pulse key.
pub(super) struct ModeWatch {
    root: Key,
    event: Raw,
}
impl ModeWatch {
    pub(super) fn new() -> Option<Self> {
        let hkcu = 0x80000001u32 as i32 as isize as Raw;
        let root = Key::open(hkcu, &wide("Software\\Winova"))?;
        let event = unsafe { CreateEventW(NULL, 0, 0, ptr::null()) };
        if event.is_null() {
            return None;
        }
        let watch = Self { root, event };
        watch.arm().then_some(watch)
    }
    pub(super) fn handle(&self) -> Raw {
        self.event
    }
    pub(super) fn arm(&self) -> bool {
        // Call once at startup and once after each completed wait only.
        unsafe { RegNotifyChangeKeyValue(self.root.0, 1, 1 | 4, self.event, 1) == 0 }
    }
    pub(super) fn snapshot(&self) -> Shape {
        let mode = Key::open(self.root.0, &wide("Pulse")).and_then(|key| key.dword("Mode"));
        match mode {
            Some(1) => Shape::Notch,
            _ => Shape::Island,
        }
    }
}
impl Drop for ModeWatch {
    fn drop(&mut self) {
        let handle = std::mem::replace(&mut self.root.0, NULL);
        unsafe {
            RegCloseKey(handle);
            CloseHandle(self.event);
        }
    }
}
