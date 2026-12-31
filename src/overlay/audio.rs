//! Read-only Core Audio bridge. COM callbacks only post pointer-free messages;
//! the GUI thread owns all endpoint interfaces and queries the current level.
use pulse::VolumeLevel;
use std::{
    ffi::c_void,
    io, ptr,
    sync::atomic::{AtomicU32, Ordering},
};

pub(super) const WM_AUDIO_VOLUME: u32 = 0x8000 + 2;
pub(super) const WM_AUDIO_DEVICE: u32 = 0x8000 + 3;
const E_RENDER: i32 = 0;
const E_CONSOLE: i32 = 0;
const CLSCTX_ALL: u32 = 23;
const S_OK: i32 = 0;
const E_NOINTERFACE: i32 = 0x8000_4002u32 as i32;
const E_POINTER: i32 = 0x8000_4003u32 as i32;
type Raw = *mut c_void;
type Hr = i32;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl Guid {
    const fn new(data1: u32, data2: u16, data3: u16, data4: [u8; 8]) -> Self {
        Self {
            data1,
            data2,
            data3,
            data4,
        }
    }
}

const IID_UNKNOWN: Guid = Guid::new(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const CLSID_ENUMERATOR: Guid = Guid::new(
    0xbcde0395,
    0xe52f,
    0x467c,
    [0x8e, 0x3d, 0xc4, 0x57, 0x92, 0x91, 0x69, 0x2e],
);
const IID_ENUMERATOR: Guid = Guid::new(
    0xa95664d2,
    0x9614,
    0x4f35,
    [0xa7, 0x46, 0xde, 0x8d, 0xb6, 0x36, 0x17, 0xe6],
);
const IID_VOLUME: Guid = Guid::new(
    0x5cdf2c82,
    0x841e,
    0x4546,
    [0x97, 0x22, 0x0c, 0xf7, 0x40, 0x78, 0x22, 0x9a],
);
const IID_VOLUME_CALLBACK: Guid = Guid::new(
    0x657804fa,
    0xd6ad,
    0x4496,
    [0x8a, 0x60, 0x35, 0x27, 0x52, 0xaf, 0x4f, 0x89],
);
const IID_NOTIFICATION_CLIENT: Guid = Guid::new(
    0x7991eec9,
    0x7e89,
    0x4d85,
    [0x83, 0x90, 0x6c, 0x70, 0x3c, 0xec, 0x60, 0xc0],
);

#[repr(C)]
struct UnknownVtable {
    query: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> Hr,
    add_ref: unsafe extern "system" fn(Raw) -> u32,
    release: unsafe extern "system" fn(Raw) -> u32,
}

#[repr(C)]
struct EnumeratorVtable {
    unknown: UnknownVtable,
    enum_audio_endpoints: unsafe extern "system" fn(Raw, i32, u32, *mut Raw) -> Hr,
    get_default_audio_endpoint: unsafe extern "system" fn(Raw, i32, i32, *mut Raw) -> Hr,
    get_device: unsafe extern "system" fn(Raw, *const u16, *mut Raw) -> Hr,
    register_notification: unsafe extern "system" fn(Raw, Raw) -> Hr,
    unregister_notification: unsafe extern "system" fn(Raw, Raw) -> Hr,
}

#[repr(C)]
struct DeviceVtable {
    unknown: UnknownVtable,
    activate: unsafe extern "system" fn(Raw, *const Guid, u32, Raw, *mut Raw) -> Hr,
}

// ABI order matches endpointvolume.h. Setter slots are only used for explicit
// user-initiated volume control from the overlay (no background changes).
#[repr(C)]
struct VolumeVtable {
    unknown: UnknownVtable,
    register: unsafe extern "system" fn(Raw, Raw) -> Hr,
    unregister: unsafe extern "system" fn(Raw, Raw) -> Hr,
    _get_channel_count: unsafe extern "system" fn(Raw, *mut u32) -> Hr,
    _set_master_db: unsafe extern "system" fn(Raw, f32, *const Guid) -> Hr,
    set_master_scalar: unsafe extern "system" fn(Raw, f32, *const Guid) -> Hr,
    _get_master_db: unsafe extern "system" fn(Raw, *mut f32) -> Hr,
    get_master_scalar: unsafe extern "system" fn(Raw, *mut f32) -> Hr,
    _set_channel_db: unsafe extern "system" fn(Raw, u32, f32, *const Guid) -> Hr,
    _set_channel_scalar: unsafe extern "system" fn(Raw, u32, f32, *const Guid) -> Hr,
    _get_channel_db: unsafe extern "system" fn(Raw, u32, *mut f32) -> Hr,
    _get_channel_scalar: unsafe extern "system" fn(Raw, u32, *mut f32) -> Hr,
    set_mute: unsafe extern "system" fn(Raw, i32, *const Guid) -> Hr,
    get_mute: unsafe extern "system" fn(Raw, *mut i32) -> Hr,
}

#[repr(C)]
struct PropertyKey {
    format: Guid,
    property: u32,
}

#[repr(C)]
struct VolumeCallbackVtable {
    unknown: UnknownVtable,
    notify: unsafe extern "system" fn(Raw, Raw) -> Hr,
}

#[repr(C)]
struct DeviceCallbackVtable {
    unknown: UnknownVtable,
    state_changed: unsafe extern "system" fn(Raw, *const u16, u32) -> Hr,
    added: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    removed: unsafe extern "system" fn(Raw, *const u16) -> Hr,
    default_changed: unsafe extern "system" fn(Raw, i32, i32, *const u16) -> Hr,
    property_changed: unsafe extern "system" fn(Raw, *const u16, PropertyKey) -> Hr,
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: Raw, concurrency: u32) -> Hr;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Raw,
        context: u32,
        iid: *const Guid,
        result: *mut Raw,
    ) -> Hr;
}

#[link(name = "user32")]
extern "system" {
    fn PostMessageW(hwnd: Raw, msg: u32, wparam: usize, lparam: isize) -> i32;
}

struct Apartment;
impl Apartment {
    fn new() -> io::Result<Self> {
        // SAFETY: run once on the GUI thread; MTA callbacks can arrive on COM
        // worker threads and only post messages. Every success is balanced.
        check(unsafe { CoInitializeEx(ptr::null_mut(), 0) })?;
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn check(hr: Hr) -> io::Result<()> {
    if hr >= 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Core Audio HRESULT 0x{:08x}",
            hr as u32
        )))
    }
}

/// Owns one COM reference. All server interfaces are used on the GUI thread.
struct ComPtr(Raw);
impl ComPtr {
    fn from_result(hr: Hr, raw: Raw) -> io::Result<Self> {
        check(hr)?;
        if raw.is_null() {
            return Err(io::Error::other("Null Core Audio interface"));
        }
        Ok(Self(raw))
    }

    // SAFETY: caller must name the vtable corresponding to the interface IID.
    unsafe fn table<T>(&self) -> &T {
        unsafe { &**self.0.cast::<*const T>() }
    }
}
impl Drop for ComPtr {
    fn drop(&mut self) {
        // SAFETY: every COM interface begins with IUnknown.
        unsafe { (self.table::<UnknownVtable>().release)(self.0) };
    }
}

/// Client COM object. All fields except the atomic reference count are
/// immutable after allocation; callbacks do not retain endpoint interfaces,
/// dereference notification data, or wait on the GUI thread.
#[repr(C)]
struct Callback {
    vtable: *const c_void,
    refs: AtomicU32,
    hwnd: usize,
    generation: usize,
    iid: Guid,
}

impl Callback {
    fn allocate(hwnd: Raw, generation: usize, device: bool) -> ComPtr {
        let (vtable, iid) = if device {
            (
                (&DEVICE_CALLBACK_VTABLE as *const DeviceCallbackVtable).cast::<c_void>(),
                IID_NOTIFICATION_CLIENT,
            )
        } else {
            (
                (&VOLUME_CALLBACK_VTABLE as *const VolumeCallbackVtable).cast::<c_void>(),
                IID_VOLUME_CALLBACK,
            )
        };
        ComPtr(
            Box::into_raw(Box::new(Self {
                vtable,
                refs: AtomicU32::new(1),
                hwnd: hwnd as usize,
                generation,
                iid,
            }))
            .cast(),
        )
    }
}

unsafe extern "system" fn query(this: Raw, iid: *const Guid, out: *mut Raw) -> Hr {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    // SAFETY: COM supplies a live callback and valid out/IID pointers.
    unsafe {
        *out = ptr::null_mut();
        let callback = &*this.cast::<Callback>();
        if *iid == IID_UNKNOWN || *iid == callback.iid {
            add_ref(this);
            *out = this;
            S_OK
        } else {
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(this: Raw) -> u32 {
    unsafe {
        (*this.cast::<Callback>())
            .refs
            .fetch_add(1, Ordering::Relaxed)
            + 1
    }
}

unsafe extern "system" fn release(this: Raw) -> u32 {
    let left = unsafe {
        (*this.cast::<Callback>())
            .refs
            .fetch_sub(1, Ordering::AcqRel)
            - 1
    };
    if left == 0 {
        // SAFETY: the last COM reference uniquely owns the allocation.
        unsafe { drop(Box::from_raw(this.cast::<Callback>())) };
    }
    left
}

unsafe extern "system" fn notify(this: Raw, _data: Raw) -> Hr {
    // Only an integer generation is posted; actual level is queried later
    // on the GUI thread. No borrowed COM pointer crosses the message queue.
    let callback = unsafe { &*this.cast::<Callback>() };
    unsafe {
        PostMessageW(
            callback.hwnd as Raw,
            WM_AUDIO_VOLUME,
            callback.generation,
            0,
        )
    };
    S_OK
}

unsafe extern "system" fn state_changed(_this: Raw, _id: *const u16, _state: u32) -> Hr {
    S_OK
}
unsafe extern "system" fn added_or_removed(_this: Raw, _id: *const u16) -> Hr {
    S_OK
}
unsafe extern "system" fn property_changed(_this: Raw, _id: *const u16, _key: PropertyKey) -> Hr {
    S_OK
}
unsafe extern "system" fn default_changed(this: Raw, flow: i32, role: i32, _id: *const u16) -> Hr {
    if flow == E_RENDER && role == E_CONSOLE {
        let callback = unsafe { &*this.cast::<Callback>() };
        unsafe { PostMessageW(callback.hwnd as Raw, WM_AUDIO_DEVICE, 0, 0) };
    }
    S_OK
}

static VOLUME_CALLBACK_VTABLE: VolumeCallbackVtable = VolumeCallbackVtable {
    unknown: UnknownVtable {
        query,
        add_ref,
        release,
    },
    notify,
};
static DEVICE_CALLBACK_VTABLE: DeviceCallbackVtable = DeviceCallbackVtable {
    unknown: UnknownVtable {
        query,
        add_ref,
        release,
    },
    state_changed,
    added: added_or_removed,
    removed: added_or_removed,
    default_changed,
    property_changed,
};

struct Endpoint {
    volume: ComPtr,
    callback: ComPtr,
    generation: usize,
    last: Option<VolumeLevel>,
}
impl Endpoint {
    fn sample(&self) -> Option<VolumeLevel> {
        let mut scalar = 0.0;
        let mut muted = 0;
        // SAFETY: volume is IAudioEndpointVolume, out values are local.
        unsafe {
            let vtable = self.volume.table::<VolumeVtable>();
            check((vtable.get_master_scalar)(self.volume.0, &mut scalar)).ok()?;
            check((vtable.get_mute)(self.volume.0, &mut muted)).ok()?;
        }
        VolumeLevel::from_scalar(scalar, muted != 0)
    }

    fn set_scalar(&self, percent: u8) -> Option<VolumeLevel> {
        let scalar = f32::from(percent.min(100)) / 100.0;
        // SAFETY: endpoint volume is a live GUI-thread COM interface; null context means no event context.
        unsafe {
            let vtable = self.volume.table::<VolumeVtable>();
            check((vtable.set_master_scalar)(
                self.volume.0,
                scalar,
                ptr::null(),
            ))
            .ok()?;
            let mut muted = 0;
            check((vtable.get_mute)(self.volume.0, &mut muted)).ok()?;
            if muted != 0 {
                let _ = check((vtable.set_mute)(self.volume.0, 0, ptr::null()));
            }
        }
        self.sample()
    }

    fn toggle_mute(&self) -> Option<VolumeLevel> {
        // SAFETY: endpoint volume is a live GUI-thread COM interface.
        unsafe {
            let vtable = self.volume.table::<VolumeVtable>();
            let mut muted = 0;
            check((vtable.get_mute)(self.volume.0, &mut muted)).ok()?;
            let next = if muted == 0 { 1 } else { 0 };
            check((vtable.set_mute)(self.volume.0, next, ptr::null())).ok()?;
        }
        self.sample()
    }
}
impl Drop for Endpoint {
    fn drop(&mut self) {
        // SAFETY: this registration succeeded, and both references remain
        // alive until after unregister. Never called from a COM callback.
        unsafe { (self.volume.table::<VolumeVtable>().unregister)(self.volume.0, self.callback.0) };
    }
}

struct DeviceNotifications {
    enumerator: ComPtr,
    callback: ComPtr,
}
impl Drop for DeviceNotifications {
    fn drop(&mut self) {
        // Keep the client's own callback reference until unregister returns;
        // IMMDeviceEnumerator does not necessarily hold an AddRef.
        unsafe {
            (self
                .enumerator
                .table::<EnumeratorVtable>()
                .unregister_notification)(self.enumerator.0, self.callback.0)
        };
    }
}

pub(super) struct AudioMonitor {
    // Rust drops fields in declaration order: endpoint first, device
    // registration second, COM apartment last.
    endpoint: Option<Endpoint>,
    notifications: DeviceNotifications,
    hwnd: Raw,
    generation: usize,
    _apartment: Apartment,
}

impl AudioMonitor {
    pub(super) fn new(hwnd: Raw) -> io::Result<Self> {
        let apartment = Apartment::new()?;
        let mut raw = ptr::null_mut();
        // SAFETY: known CLSID/IID, null aggregation, valid output pointer.
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_ENUMERATOR,
                ptr::null_mut(),
                CLSCTX_ALL,
                &IID_ENUMERATOR,
                &mut raw,
            )
        };
        let enumerator = ComPtr::from_result(hr, raw)?;
        let callback = Callback::allocate(hwnd, 0, true);
        // SAFETY: enumerator/callback have their matching registered IIDs.
        check(unsafe {
            (enumerator.table::<EnumeratorVtable>().register_notification)(enumerator.0, callback.0)
        })?;
        let mut monitor = Self {
            endpoint: None,
            notifications: DeviceNotifications {
                enumerator,
                callback,
            },
            hwnd,
            generation: 0,
            _apartment: apartment,
        };
        // No playback device is not fatal; remain black and wait for a device.
        monitor.rebind();
        Ok(monitor)
    }

    pub(super) fn rebind(&mut self) {
        self.endpoint = None;
        self.generation = self.generation.wrapping_add(1).max(1);
        self.endpoint = self.bind_endpoint().ok();
    }

    fn bind_endpoint(&self) -> io::Result<Endpoint> {
        // SAFETY: each interface is returned with the IID required by its
        // vtable; pointers are used only while their owned references live.
        unsafe {
            let enumerator = &self.notifications.enumerator;
            let mut raw = ptr::null_mut();
            let hr = (enumerator
                .table::<EnumeratorVtable>()
                .get_default_audio_endpoint)(
                enumerator.0, E_RENDER, E_CONSOLE, &mut raw
            );
            let device = ComPtr::from_result(hr, raw)?;
            raw = ptr::null_mut();
            let hr = (device.table::<DeviceVtable>().activate)(
                device.0,
                &IID_VOLUME,
                CLSCTX_ALL,
                ptr::null_mut(),
                &mut raw,
            );
            let volume = ComPtr::from_result(hr, raw)?;
            let callback = Callback::allocate(self.hwnd, self.generation, false);
            check((volume.table::<VolumeVtable>().register)(
                volume.0, callback.0,
            ))?;
            let mut endpoint = Endpoint {
                volume,
                callback,
                generation: self.generation,
                last: None,
            };
            // Establish baseline silently, so launch never opens the pill.
            endpoint.last = endpoint.sample();
            Ok(endpoint)
        }
    }

    pub(super) fn changed(&mut self, generation: usize) -> Option<VolumeLevel> {
        let endpoint = self.endpoint.as_mut()?;
        if endpoint.generation != generation {
            return None; // notification queued by an old playback device
        }
        let current = endpoint.sample()?;
        if endpoint.last == Some(current) {
            return None; // channel-only or duplicate notification
        }
        endpoint.last = Some(current);
        Some(current)
    }

    pub(super) fn set_volume_percent(&mut self, percent: u8) -> Option<VolumeLevel> {
        let endpoint = self.endpoint.as_mut()?;
        let level = endpoint.set_scalar(percent)?;
        endpoint.last = Some(level);
        Some(level)
    }

    pub(super) fn toggle_mute(&mut self) -> Option<VolumeLevel> {
        let endpoint = self.endpoint.as_mut()?;
        let level = endpoint.toggle_mute()?;
        endpoint.last = Some(level);
        Some(level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callback_iunknown_reference_count_and_interface() {
        let callback = Callback::allocate(ptr::null_mut(), 1, false);
        let mut out = ptr::null_mut();
        unsafe {
            assert_eq!(query(callback.0, &IID_UNKNOWN, &mut out), S_OK);
            assert_eq!(out, callback.0);
            assert_eq!(release(out), 1);
            assert_eq!(query(callback.0, &IID_VOLUME_CALLBACK, &mut out), S_OK);
            assert_eq!(release(out), 1);
            assert_eq!(
                query(callback.0, &IID_NOTIFICATION_CLIENT, &mut out),
                E_NOINTERFACE
            );
            assert!(out.is_null());
        }
    }
}
