//! Native layered window. Core Audio lives in the child audio module; its
//! callbacks only post messages. All window rendering occurs on the GUI thread.
mod audio;
mod media;
mod system;

use audio::{AudioMonitor, WM_AUDIO_DEVICE, WM_AUDIO_VOLUME};
use media::{MediaWatch, WM_MEDIA};
use pulse::{Activity, Layout, Popup, VOLUME_HOLD_MS};
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    ptr,
    time::{Duration, Instant},
};
use system::{
    BrightnessSubscription, Locks, PrivacyWatch, WM_BRIGHTNESS, WM_INPUT, WM_POWERBROADCAST,
};

type Handle = *mut c_void;
type Hwnd = Handle;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;
type Bool = i32;

const NULL: Handle = ptr::null_mut();
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const EX_STYLE: u32 =
    WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
const WM_DESTROY: u32 = 0x0002;
const WM_QUIT: u32 = 0x0012;
const WM_SETTINGCHANGE: u32 = 0x001a;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_DISPLAYCHANGE: u32 = 0x007e;
const WM_NCHITTEST: u32 = 0x0084;
const WM_DPICHANGED: u32 = 0x02e0;
const WM_REFRESH: u32 = 0x8000 + 1;
const HTTRANSPARENT: Lresult = -1;
const MA_NOACTIVATE: Lresult = 3;
const SW_SHOWNOACTIVATE: i32 = 4;
const ULW_ALPHA: u32 = 2;
const ERROR_ALREADY_EXISTS: u32 = 183;
const PM_REMOVE: u32 = 1;
const QS_ALLINPUT: u32 = 0x04ff;
const MWMO_INPUTAVAILABLE: u32 = 4;
const WAIT_FAILED: u32 = 0xffff_ffff;
const INFINITE: u32 = 0xffff_ffff;
const FRAME_MS: u64 = 125;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct WindowClass {
    style: u32,
    proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct Message {
    hwnd: Hwnd,
    message: u32,
    wparam: Wparam,
    lparam: Lparam,
    time: u32,
    pt: Point,
    private: u32,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pixels_per_meter: i32,
    y_pixels_per_meter: i32,
    colors_used: u32,
    colors_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn CreateMutexW(attributes: Handle, initial_owner: Bool, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: Handle) -> Bool;
}

#[link(name = "user32")]
extern "system" {
    fn SetProcessDpiAwarenessContext(context: Handle) -> Bool;
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: Handle,
        instance: Handle,
        param: Handle,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Lresult;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn MonitorFromPoint(pt: Point, flags: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> Bool;
    fn UpdateLayeredWindow(
        hwnd: Hwnd,
        dst_dc: Handle,
        dst: *const Point,
        size: *const Size,
        src_dc: Handle,
        src: *const Point,
        key: u32,
        blend: *const BlendFunction,
        flags: u32,
    ) -> Bool;
    fn ShowWindow(hwnd: Hwnd, cmd: i32) -> Bool;
    fn DestroyWindow(hwnd: Hwnd) -> Bool;
    fn PeekMessageW(msg: *mut Message, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> Bool;
    fn MsgWaitForMultipleObjectsEx(
        count: u32,
        handles: *const Handle,
        milliseconds: u32,
        wake_mask: u32,
        flags: u32,
    ) -> u32;
    fn DispatchMessageW(msg: *const Message) -> Lresult;
    fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: Wparam, lparam: Lparam) -> Bool;
    fn PostQuitMessage(code: i32);
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn DeleteDC(dc: Handle) -> Bool;
    fn CreateDIBSection(
        dc: Handle,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: Handle,
        offset: u32,
    ) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> Bool;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn checked(result: Bool) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct MutexHandle(Handle);

impl Drop for MutexHandle {
    fn drop(&mut self) {
        // SAFETY: this handle is returned by CreateMutexW and uniquely owned.
        unsafe { CloseHandle(self.0) };
    }
}

struct Surface {
    dc: Handle,
    bitmap: Handle,
    previous: Handle,
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: owned DC/bitmap. Restore the original object before deleting
        // the bitmap; the original object itself is owned by the DC.
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.dc, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            DeleteDC(self.dc);
        }
    }
}

fn resolve_layout(hwnd: Hwnd, activity: &Activity) -> io::Result<Layout> {
    // SAFETY: hwnd is a live, same-thread window supplied by run/window_proc.
    // All native structures use C layouts, and out-pointers refer to initialized
    // storage. Layout bounds cap the DIB allocation and byte count.
    unsafe {
        let primary = MonitorFromPoint(Point { x: 0, y: 0 }, 1);
        if primary.is_null() {
            return Err(io::Error::other("Primary monitor unavailable"));
        }
        let mut info = MonitorInfo {
            cb_size: size_of::<MonitorInfo>() as u32,
            monitor: Rect::default(),
            work: Rect::default(),
            flags: 0,
        };
        checked(GetMonitorInfoW(primary, &mut info))?;
        let r = info.monitor;
        Layout::for_activity(
            r.left,
            r.top,
            r.right,
            r.bottom,
            GetDpiForWindow(hwnd),
            activity,
        )
        .ok_or_else(|| io::Error::other("Invalid monitor layout"))
    }
}

fn upload(hwnd: Hwnd, layout: Layout, activity: &Activity, frame: u8) -> io::Result<()> {
    // SAFETY: the layout is validated by the renderer and all GDI data is local.
    unsafe {
        let pixels = activity
            .render(layout, frame)
            .ok_or_else(|| io::Error::other("Invalid capsule size"))?;

        let dc = CreateCompatibleDC(NULL);
        if dc.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut surface = Surface {
            dc,
            bitmap: NULL,
            previous: NULL,
        };
        let bitmap_info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: layout.width as i32,
                height: -(layout.height as i32), // Top-down BGRA.
                planes: 1,
                bit_count: 32,
                compression: 0, // BI_RGB
                size_image: 0,
                x_pixels_per_meter: 0,
                y_pixels_per_meter: 0,
                colors_used: 0,
                colors_important: 0,
            },
            colors: [0],
        };
        let mut bits = NULL;
        surface.bitmap = CreateDIBSection(dc, &bitmap_info, 0, &mut bits, NULL, 0);
        if surface.bitmap.is_null() || bits.is_null() {
            return Err(io::Error::last_os_error());
        }
        // 32-bit rows are naturally DWORD-aligned; the DIB is exactly w*h*4.
        ptr::copy_nonoverlapping(pixels.as_ptr(), bits.cast::<u32>(), pixels.len());
        let previous = SelectObject(dc, surface.bitmap);
        if previous.is_null() || previous as isize == -1 {
            return Err(io::Error::last_os_error());
        }
        surface.previous = previous;

        let dst = Point {
            x: layout.x,
            y: layout.y,
        };
        let size = Size {
            cx: layout.width as i32,
            cy: layout.height as i32,
        };
        let src = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            blend_op: 0,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: 1,
        };
        // Windows copies the supplied surface during this call. No retained
        // buffer, paint loop or timer is needed after the upload.
        checked(UpdateLayeredWindow(
            hwnd, NULL, &dst, &size, dc, &src, 0, &blend, ULW_ALPHA,
        ))
    }
}

fn refresh(hwnd: Hwnd, activity: &Activity, frame: u8) -> io::Result<Layout> {
    let layout = resolve_layout(hwnd, activity)?;
    upload(hwnd, layout, activity, frame)?;
    Ok(layout)
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wparam: Wparam,
    lparam: Lparam,
) -> Lresult {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            // Defer refresh: repositioning the window can itself send a DPI
            // notification synchronously. Deferring avoids recursive rendering.
            unsafe { PostMessageW(hwnd, WM_REFRESH, 0, 0) };
            0
        }
        WM_POWERBROADCAST => {
            unsafe { system::power_message(hwnd, wparam, lparam) };
            1
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

pub fn run() -> io::Result<()> {
    // SAFETY: all Win32 calls and the message pump remain on this thread.
    // Class/title/mutex strings are NUL terminated and live through their calls.
    // The process is a single-purpose ordinary user-mode GUI application.
    unsafe {
        let name = wide("Local\\Winova.Pulse.StaticOverlay.v1");
        let mutex = CreateMutexW(NULL, 0, name.as_ptr());
        if mutex.is_null() {
            return Err(io::Error::last_os_error());
        }
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        let _instance_guard = MutexHandle(mutex);
        if already_running {
            return Ok(());
        }

        // PER_MONITOR_AWARE_V2 (-4). Called before any window is created.
        checked(SetProcessDpiAwarenessContext(-4isize as Handle))?;
        let instance = GetModuleHandleW(ptr::null());
        if instance.is_null() {
            return Err(io::Error::last_os_error());
        }
        let class_name = wide("Winova.Pulse.Static");
        let title = wide("Pulse");
        let class = WindowClass {
            style: 0,
            proc: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: NULL,
            cursor: NULL,
            background: NULL,
            menu_name: ptr::null(),
            class_name: class_name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        // Initially invisible; upload alpha content before showing it.
        let hwnd = CreateWindowExW(
            EX_STYLE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            NULL,
            NULL,
            instance,
            NULL,
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        if let Err(error) = refresh(hwnd, &Activity::default(), 0) {
            DestroyWindow(hwnd);
            return Err(error);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let result = message_loop(hwnd);
        // Audio registrations have been released before destroying the window.
        DestroyWindow(hwnd);
        result
    }
}

/// Block on native messages, registry notification handles, or a UI deadline.
/// Music frames are the only periodic presentation work, and the deadline is
/// disabled the instant playback stops. No periodic device or media queries.
fn message_loop(hwnd: Hwnd) -> io::Result<()> {
    let mut audio = AudioMonitor::new(hwnd).ok();
    let _brightness = BrightnessSubscription::new(hwnd);
    let mut brightness_baseline = None;
    let mut locks = Locks::new(hwnd);
    let mut privacy = PrivacyWatch::new();
    let media = MediaWatch::start(hwnd);
    let mut activity = Activity::default();
    let mut layout = resolve_layout(hwnd, &activity)?;
    if let Some(watch) = privacy.as_ref() {
        activity.privacy = watch.snapshot();
        if activity.privacy.active() {
            layout = refresh(hwnd, &activity, 0)?;
        }
    }
    let mut deadline: Option<Instant> = None;
    let mut animation: Option<Instant> = None;
    let mut frame = 0u8;
    // SAFETY: only the GUI thread owns window and registry handles; messages
    // carry scalar signals. The optional wait handle is valid for the wait.
    unsafe {
        let mut msg: Message = std::mem::zeroed();
        loop {
            let now = Instant::now();
            let mut dirty = false;
            let mut relayout = false;
            if deadline.is_some_and(|until| now >= until) {
                deadline = None;
                activity.popup = None;
                dirty = true;
                relayout = true;
            }
            if animation.is_some_and(|until| now >= until) {
                frame = frame.wrapping_add(1);
                animation = activity
                    .music
                    .then(|| now + Duration::from_millis(FRAME_MS));
                dirty = true;
            }
            if dirty {
                if relayout {
                    layout = refresh(hwnd, &activity, frame)?;
                } else {
                    upload(hwnd, layout, &activity, frame)?;
                }
            }
            if PeekMessageW(&mut msg, NULL, 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    return if msg.wparam == 0 {
                        Ok(())
                    } else {
                        Err(io::Error::other("Pulse message loop stopped"))
                    };
                }
                if msg.hwnd == hwnd {
                    let popup = match msg.message {
                        WM_AUDIO_VOLUME => audio
                            .as_mut()
                            .and_then(|monitor| monitor.changed(msg.wparam))
                            .map(Popup::Volume),
                        WM_BRIGHTNESS if msg.wparam <= 100 => {
                            let value = msg.wparam as u8;
                            let old = brightness_baseline.replace(value);
                            // Registration delivers an initial value; don't pop on launch.
                            old.filter(|old| *old != value)
                                .map(|_| Popup::Brightness(value))
                        }
                        WM_INPUT => {
                            let result = locks
                                .as_mut()
                                .and_then(|keys| keys.input(msg.lparam as Handle))
                                .map(|(key, on)| Popup::Lock(key, on));
                            // DefWindowProc performs required raw input cleanup.
                            DispatchMessageW(&msg);
                            result
                        }
                        WM_AUDIO_DEVICE => {
                            if let Some(monitor) = audio.as_mut() {
                                monitor.rebind();
                                if matches!(activity.popup, Some(Popup::Volume(_))) {
                                    activity.popup = None;
                                    deadline = None;
                                    layout = refresh(hwnd, &activity, frame)?;
                                }
                            }
                            continue;
                        }
                        WM_MEDIA => {
                            if let Some(snapshot) = media.as_ref().and_then(MediaWatch::take) {
                                let was_playing = activity.music;
                                activity.music = snapshot.playing;
                                activity.artwork = snapshot.artwork;
                                if activity.music && !was_playing {
                                    frame = 0;
                                    animation =
                                        Some(Instant::now() + Duration::from_millis(FRAME_MS));
                                } else if !activity.music {
                                    animation = None;
                                    frame = 0;
                                }
                                layout = refresh(hwnd, &activity, frame)?;
                            }
                            continue;
                        }
                        WM_REFRESH => {
                            layout = refresh(hwnd, &activity, frame)?;
                            continue;
                        }
                        _ => {
                            DispatchMessageW(&msg);
                            continue;
                        }
                    };
                    if let Some(popup) = popup {
                        activity.popup = Some(popup);
                        deadline = Some(Instant::now() + Duration::from_millis(VOLUME_HOLD_MS));
                        layout = refresh(hwnd, &activity, frame)?;
                    }
                    continue;
                }
                DispatchMessageW(&msg);
                continue;
            }

            let next = match (deadline, animation) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            let timeout = next.map_or(INFINITE, |until| {
                let remaining = until.saturating_duration_since(Instant::now());
                remaining
                    .as_millis()
                    .saturating_add(1)
                    .min(u128::from(u32::MAX - 1)) as u32
            });
            let handle = privacy.as_ref().map_or(NULL, PrivacyWatch::handle);
            let count = (!handle.is_null()) as u32;
            let handles: *const Handle = if count == 0 { ptr::null() } else { &handle };
            let result = MsgWaitForMultipleObjectsEx(
                count,
                handles,
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if result == WAIT_FAILED {
                return Err(io::Error::last_os_error());
            }
            if count == 1 && result == 0 {
                // A completed registry subscription is rearmed before reading,
                // so changes racing the snapshot signal the next wait.
                let next = if privacy.as_ref().is_some_and(PrivacyWatch::arm) {
                    privacy
                        .as_ref()
                        .map(PrivacyWatch::snapshot)
                        .unwrap_or_default()
                } else {
                    privacy = None;
                    pulse::Privacy::default()
                };
                if activity.privacy != next {
                    activity.privacy = next;
                    layout = refresh(hwnd, &activity, frame)?;
                }
            }
        }
    }
}
