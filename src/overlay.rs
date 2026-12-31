//! Native layered window. Core Audio lives in the child audio module; its
//! callbacks only post messages. All window rendering occurs on the GUI thread.
mod audio;
mod media;
mod system;

use audio::{AudioMonitor, WM_AUDIO_DEVICE, WM_AUDIO_VOLUME};
use media::{MediaWatch, WM_MEDIA};
use pulse::{
    Activity, ContentMotion, Layout, Popup, ResizeMotion, Shape, RESIZE_FRAME_MS, VOLUME_HOLD_MS,
};
use std::{
    ffi::c_void,
    io,
    mem::size_of,
    ptr,
    time::{Duration, Instant},
};
use system::{
    BrightnessSubscription, Locks, ModeWatch, PrivacyWatch, WM_BRIGHTNESS, WM_INPUT,
    WM_POWERBROADCAST,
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
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
// Not WS_EX_TRANSPARENT: the pill accepts pointer input but never activates.
const EX_STYLE: u32 = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;
const WM_DESTROY: u32 = 0x0002;
const WM_QUIT: u32 = 0x0012;
const WM_SETCURSOR: u32 = 0x0020;
const WM_SETTINGCHANGE: u32 = 0x001a;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_DISPLAYCHANGE: u32 = 0x007e;
const WM_NCHITTEST: u32 = 0x0084;
const WM_DPICHANGED: u32 = 0x02e0;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_MOUSELEAVE: u32 = 0x02a3;
const WM_REFRESH: u32 = 0x8000 + 1;
const TME_LEAVE: u32 = 0x0000_0002;
const HTCLIENT: Lresult = 1;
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
const IDC_ARROW: *const u16 = 32512 as *const u16;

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
struct TrackMouseEvent {
    cb_size: u32,
    flags: u32,
    track: Hwnd,
    hover_time: u32,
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
    fn SetCapture(hwnd: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> Bool;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn SetCursor(cursor: Handle) -> Handle;
    fn GetFileAttributesW(path: *const u16) -> u32;
    fn TrackMouseEvent(event: *mut TrackMouseEvent) -> Bool;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: Hwnd,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show: i32,
    ) -> isize;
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

#[derive(Clone, Copy)]
struct Viewport {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: u32,
    shape: Shape,
}

impl Viewport {
    fn layout(self, dimensions: (f64, f64)) -> io::Result<Layout> {
        Layout::for_motion(
            self.left,
            self.top,
            self.right,
            self.bottom,
            self.dpi,
            dimensions,
            self.shape,
        )
        .ok_or_else(|| io::Error::other("Invalid monitor layout"))
    }
}

fn resolve_viewport(hwnd: Hwnd, shape: Shape) -> io::Result<Viewport> {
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
        Ok(Viewport {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
            dpi: GetDpiForWindow(hwnd),
            shape,
        })
    }
}

fn upload(hwnd: Hwnd, layout: Layout, pixels: &[u32]) -> io::Result<()> {
    // SAFETY: the layout is validated by the renderer and all GDI data is local.
    unsafe {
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

struct Presentation {
    viewport: Viewport,
    resize: ResizeMotion,
    content: ContentMotion,
    next_frame: Option<Instant>,
    offset: (f64, f64),
    offset_vel: (f64, f64),
    offset_active: bool,
    scale: f64,
    scale_vel: f64,
    pressed: bool,
}

const PRESS_GROWTH_DIP: f64 = 4.0;

impl Presentation {
    fn new(hwnd: Hwnd, activity: &Activity, shape: Shape, now: Instant) -> io::Result<Self> {
        Ok(Self {
            viewport: resolve_viewport(hwnd, shape)?,
            resize: ResizeMotion::new(activity.dimensions(), now),
            content: ContentMotion::new(activity.clone(), now),
            next_frame: None,
            offset: (0.0, 0.0),
            offset_vel: (0.0, 0.0),
            offset_active: false,
            scale: 0.0,
            scale_vel: 0.0,
            pressed: false,
        })
    }

    fn draw(&mut self, hwnd: Hwnd, shown: &Activity, frame: u8, now: Instant) -> io::Result<()> {
        self.resize.retarget(shown.dimensions(), now);
        self.content.retarget(shown, now);
        self.step(now);
        let (width, height) = self.resize.dimensions(now);
        let mut layout = self
            .viewport
            .layout((width + self.scale, height + self.scale))?;
        layout.x += self.offset.0.round() as i32;
        // A notch stays flush with the top screen edge during elastic drags.
        if layout.shape == Shape::Island {
            layout.y += self.offset.1.round() as i32;
        }
        let pixels = self
            .content
            .render(layout, frame, now)
            .ok_or_else(|| io::Error::other("Invalid capsule size"))?;
        upload(hwnd, layout, &pixels)?;
        self.next_frame = (self.resize.active(now)
            || self.content.active(now)
            || self.offset_active
            || self.pressed
            || self.scale.abs() > 0.05
            || self.scale_vel.abs() > 0.05)
            .then(|| now + Duration::from_millis(RESIZE_FRAME_MS));
        Ok(())
    }

    fn step(&mut self, _now: Instant) {
        let dt = RESIZE_FRAME_MS as f64 / 1000.0;
        if self.offset_active {
            // Spring back to origin with light damping; retains a small
            // overshoot on release before settling at the exact anchor.
            for (p, v) in [
                (&mut self.offset.0, &mut self.offset_vel.0),
                (&mut self.offset.1, &mut self.offset_vel.1),
            ] {
                *v += (-220.0 * *p - 18.0 * *v) * dt;
                *p += *v * dt;
            }
            if self.offset.0.abs() < 0.2
                && self.offset.1.abs() < 0.2
                && self.offset_vel.0.abs() < 0.2
                && self.offset_vel.1.abs() < 0.2
            {
                self.offset = (0.0, 0.0);
                self.offset_vel = (0.0, 0.0);
                self.offset_active = false;
            }
        }
        let growing = self.pressed || self.scale.abs() > 0.05 || self.scale_vel.abs() > 0.05;
        if growing {
            let target = if self.pressed { PRESS_GROWTH_DIP } else { 0.0 };
            self.scale_vel += (-260.0 * (self.scale - target) - 20.0 * self.scale_vel) * dt;
            self.scale += self.scale_vel * dt;
            if !self.pressed && self.scale.abs() < 0.05 && self.scale_vel.abs() < 0.05 {
                self.scale = 0.0;
                self.scale_vel = 0.0;
            }
        }
    }

    fn press(&mut self, dx: f64, dy: f64) {
        self.pressed = true;
        self.offset.0 = (self.offset.0 + dx).clamp(-18.0, 18.0);
        self.offset.1 = if self.viewport.shape == Shape::Notch {
            0.0
        } else {
            (self.offset.1 + dy).clamp(-14.0, 14.0)
        };
        self.offset_active = true;
    }

    fn follow(&mut self, dx: f64, dy: f64) {
        self.offset.0 = (dx * 0.18).clamp(-18.0, 18.0);
        self.offset.1 = if self.viewport.shape == Shape::Notch {
            0.0
        } else {
            (dy * 0.18).clamp(-14.0, 14.0)
        };
        self.offset_vel = (0.0, 0.0);
        self.offset_active = true;
    }

    fn release(&mut self) {
        self.pressed = false;
        if self.offset.0 != 0.0
            || self.offset.1 != 0.0
            || self.offset_vel.0 != 0.0
            || self.offset_vel.1 != 0.0
        {
            self.offset_active = true;
        }
    }

    fn layout(&self, now: Instant) -> io::Result<Layout> {
        let (width, height) = self.resize.dimensions(now);
        let mut layout = self
            .viewport
            .layout((width + self.scale, height + self.scale))?;
        layout.x += self.offset.0.round() as i32;
        if layout.shape == Shape::Island {
            layout.y += self.offset.1.round() as i32;
        }
        Ok(layout)
    }
}

unsafe extern "system" fn window_proc(
    hwnd: Hwnd,
    msg: u32,
    wparam: Wparam,
    lparam: Lparam,
) -> Lresult {
    match msg {
        // Every point of the layered window accepts pointer input (never
        // click-through). The visible capsule remains rounded by alpha.
        WM_NCHITTEST => HTCLIENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_SETCURSOR => {
            // Never show the system wait/busy cursor over the idle overlay.
            unsafe { SetCursor(LoadCursorW(NULL, IDC_ARROW)) };
            0
        }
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
        let arrow = LoadCursorW(NULL, IDC_ARROW);
        if arrow.is_null() {
            return Err(io::Error::last_os_error());
        }
        let class = WindowClass {
            style: 0,
            proc: Some(window_proc),
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: NULL,
            cursor: arrow,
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
        let now = Instant::now();
        let mode = ModeWatch::new();
        let shape = mode.as_ref().map_or(Shape::Island, ModeWatch::snapshot);
        let idle = Activity::default();
        let initial = Presentation::new(hwnd, &idle, shape, now)
            .and_then(|mut display| display.draw(hwnd, &idle, 0, now));
        if let Err(error) = initial {
            DestroyWindow(hwnd);
            return Err(error);
        }
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        let result = message_loop(hwnd, mode);
        // Audio registrations have been released before destroying the window.
        DestroyWindow(hwnd);
        result
    }
}

fn open_target(target: &str) {
    let op = wide("open");
    let file = wide(target);
    // Shell execution can block briefly; keep the overlay animation responsive.
    let _ = std::thread::Builder::new()
        .name("pulse-launch".into())
        .spawn(move || {
            // SAFETY: null-terminated UTF-16 strings live in this thread;
            // no window owner is required.
            unsafe {
                ShellExecuteW(
                    NULL,
                    op.as_ptr(),
                    file.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    1,
                );
            }
        });
}

fn launch_media_source(source: &str) {
    let Some(target) = media::activation_target(source) else {
        return;
    };
    if target.starts_with("shell:AppsFolder\\") {
        open_target(&target);
    } else {
        // SAFETY: null-terminated UTF-16 path; validate it is a real, non-reparse file.
        let attrs = unsafe { GetFileAttributesW(wide(&target).as_ptr()) };
        if attrs == INVALID_FILE_ATTRIBUTES
            || attrs & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        {
            return;
        }
        open_target(&target);
    }
}

fn cursor_point(lparam: Lparam) -> (i32, i32) {
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    (x, y)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag {
    Volume,
    Brightness,
}

const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

/// Block on native messages, registry notification handles, or a UI deadline.
/// Short resize/content deadlines run only during transitions. The 8-fps
/// music deadline is disabled when playback stops. Neither queries the OS.
fn message_loop(hwnd: Hwnd, mut mode: Option<ModeWatch>) -> io::Result<()> {
    let mut audio = AudioMonitor::new(hwnd).ok();
    let _brightness = BrightnessSubscription::new(hwnd);
    let mut brightness_baseline = None;
    let mut locks = Locks::new(hwnd);
    let mut privacy = PrivacyWatch::new();
    let media = MediaWatch::start(hwnd);
    let mut activity = Activity::default();
    let shape = mode.as_ref().map_or(Shape::Island, ModeWatch::snapshot);
    let mut display = Presentation::new(hwnd, &activity, shape, Instant::now())?;
    let mut dirty = false;
    if let Some(watch) = privacy.as_ref() {
        activity.privacy = watch.snapshot();
        dirty = activity.privacy.active();
    }
    let mut deadline: Option<Instant> = None;
    let mut animation: Option<Instant> = None;
    let mut frame = 0u8;
    let mut drag: Option<Drag> = None;
    let mut music_source: Option<String> = None;
    let mut hovered = false;
    let mut tracking_mouse = false;
    let mut press: Option<(i32, i32)> = None;
    let mut content_hidden = false;
    let mut visual_drag = false;
    // SAFETY: only the GUI thread owns window and registry handles; messages
    // carry scalar signals. The optional wait handle is valid for the wait.
    unsafe {
        let mut msg: Message = std::mem::zeroed();
        loop {
            let now = Instant::now();
            if deadline.is_some_and(|until| now >= until) {
                deadline = None;
                activity.popup = None;
                dirty = true;
            }
            if animation.is_some_and(|until| now >= until) {
                frame = frame.wrapping_add(1);
                animation = activity
                    .music
                    .then(|| now + Duration::from_millis(FRAME_MS));
                dirty = true;
            }
            let want_controls = hovered && activity.music && activity.popup.is_none();
            if activity.controls != want_controls {
                activity.controls = want_controls;
                dirty = true;
            }
            if dirty || display.next_frame.is_some_and(|until| now >= until) {
                let shown = if content_hidden {
                    Activity::default()
                } else {
                    activity.clone()
                };
                display.draw(hwnd, &shown, frame, now)?;
                dirty = false;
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
                    match msg.message {
                        WM_MOUSELEAVE => {
                            hovered = false;
                            tracking_mouse = false;
                            continue;
                        }
                        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP | WM_CAPTURECHANGED => {
                            let (x, y) = cursor_point(msg.lparam);
                            let layout = display.layout(Instant::now()).ok();
                            let bar = layout.and_then(|l| l.bar_percent_at(x, y));
                            let inside = layout.is_some_and(|l| l.in_capsule(x, y));
                            if msg.message == WM_MOUSEMOVE {
                                if !tracking_mouse {
                                    let mut tme = TrackMouseEvent {
                                        cb_size: size_of::<TrackMouseEvent>() as u32,
                                        flags: TME_LEAVE,
                                        track: hwnd,
                                        hover_time: 0,
                                    };
                                    TrackMouseEvent(&mut tme);
                                    tracking_mouse = true;
                                }
                                if hovered != inside {
                                    hovered = inside;
                                }
                            }
                            match msg.message {
                                WM_LBUTTONDOWN => {
                                    press = Some((x, y));
                                    visual_drag = false;
                                    if inside {
                                        SetCapture(hwnd);
                                    }
                                    if inside {
                                        // Subtle elastic press feedback in the
                                        // direction of the pointer, plus slight growth.
                                        if let Some(l) = layout {
                                            let cx = l.width as f64 / 2.0;
                                            let cy = l.height.max(1) as f64 / 2.0;
                                            let dx =
                                                ((x as f64 - cx) / cx.max(1.0)).clamp(-1.0, 1.0);
                                            let dy =
                                                ((y as f64 - cy) / cy.max(1.0)).clamp(-1.0, 1.0);
                                            display.press(dx * 2.5, dy * 2.0);
                                            dirty = true;
                                        }
                                    }
                                    if content_hidden {
                                        SetCapture(hwnd);
                                        continue;
                                    }
                                    match activity.popup {
                                        Some(Popup::Volume(_)) => {
                                            if let Some(percent) = bar {
                                                if let Some(level) = audio
                                                    .as_mut()
                                                    .and_then(|m| m.set_volume_percent(percent))
                                                {
                                                    drag = Some(Drag::Volume);
                                                    SetCapture(hwnd);
                                                    activity.popup = Some(Popup::Volume(level));
                                                    deadline = Some(
                                                        Instant::now()
                                                            + Duration::from_millis(VOLUME_HOLD_MS),
                                                    );
                                                    dirty = true;
                                                }
                                            } else if layout.is_some_and(|l| l.in_lower_strip(x, y))
                                            {
                                                // Click beside the track (speaker icon) toggles mute.
                                                if let Some(level) =
                                                    audio.as_mut().and_then(|m| m.toggle_mute())
                                                {
                                                    activity.popup = Some(Popup::Volume(level));
                                                    deadline = Some(
                                                        Instant::now()
                                                            + Duration::from_millis(VOLUME_HOLD_MS),
                                                    );
                                                    dirty = true;
                                                }
                                            }
                                        }
                                        Some(Popup::Brightness(_)) => {
                                            let applied = bar.and_then(|percent| {
                                                system::set_brightness(percent)
                                            });
                                            if let Some(value) = applied {
                                                drag = Some(Drag::Brightness);
                                                SetCapture(hwnd);
                                                activity.popup = Some(Popup::Brightness(value));
                                                deadline = Some(
                                                    Instant::now()
                                                        + Duration::from_millis(VOLUME_HOLD_MS),
                                                );
                                                dirty = true;
                                            } else {
                                                // Unsupported monitor or WMI: open Display settings.
                                                open_target("ms-settings:display");
                                            }
                                        }
                                        _ if activity.music => {
                                            if activity.controls {
                                                if let Some(hit) =
                                                    layout.and_then(|l| l.media_control_at(x, y))
                                                {
                                                    if let Some(m) = media.as_ref() {
                                                        let cmd = match hit {
                                                            0 => media::MediaCommand::Previous,
                                                            1 => media::MediaCommand::Toggle,
                                                            _ => media::MediaCommand::Next,
                                                        };
                                                        m.command(cmd);
                                                    }
                                                    continue;
                                                }
                                            }
                                            if let Some(source) = music_source.as_deref() {
                                                launch_media_source(source);
                                            }
                                        }
                                        _ if activity.privacy.active() => {
                                            let target = if activity.privacy.camera
                                                && !activity.privacy.mic
                                            {
                                                "ms-settings:privacy-webcam"
                                            } else if activity.privacy.mic
                                                && !activity.privacy.camera
                                            {
                                                "ms-settings:privacy-microphone"
                                            } else {
                                                "ms-settings:privacy"
                                            };
                                            open_target(target);
                                        }
                                        _ => {}
                                    }
                                    continue;
                                }
                                WM_MOUSEMOVE => {
                                    let dragged = layout.and_then(|l| l.bar_percent_for_drag(x));
                                    if drag.is_none() {
                                        if let Some((px, py)) = press {
                                            let dx = (x - px) as f64;
                                            let dy = (y - py) as f64;
                                            if dx * dx + dy * dy > 16.0 {
                                                visual_drag = true;
                                                display.follow(dx, dy);
                                                dirty = true;
                                            }
                                        }
                                    }
                                    match drag {
                                        Some(Drag::Volume) => {
                                            if let (Some(percent), Some(Popup::Volume(_))) =
                                                (dragged, activity.popup)
                                            {
                                                if let Some(level) = audio
                                                    .as_mut()
                                                    .and_then(|m| m.set_volume_percent(percent))
                                                {
                                                    activity.popup = Some(Popup::Volume(level));
                                                    deadline = Some(
                                                        Instant::now()
                                                            + Duration::from_millis(VOLUME_HOLD_MS),
                                                    );
                                                    dirty = true;
                                                }
                                            }
                                        }
                                        Some(Drag::Brightness) => {
                                            if let Some(percent) = dragged {
                                                if let Some(value) = system::set_brightness(percent)
                                                {
                                                    activity.popup = Some(Popup::Brightness(value));
                                                    deadline = Some(
                                                        Instant::now()
                                                            + Duration::from_millis(VOLUME_HOLD_MS),
                                                    );
                                                    dirty = true;
                                                } else {
                                                    drag = None;
                                                    ReleaseCapture();
                                                }
                                            }
                                        }
                                        None => {}
                                    }
                                    continue;
                                }
                                WM_LBUTTONUP | WM_CAPTURECHANGED => {
                                    if drag.is_some() {
                                        drag = None;
                                        ReleaseCapture();
                                        deadline = Some(
                                            Instant::now() + Duration::from_millis(VOLUME_HOLD_MS),
                                        );
                                    }
                                    if let Some((px, py)) = press.take() {
                                        ReleaseCapture();
                                        if let Some(l) = layout {
                                            let cx = l.width as i32 / 2;
                                            let cy = l.height as i32 / 2;
                                            let start_dist = (px - cx).abs().max((py - cy).abs());
                                            let end_dist = (x - cx).abs().max((y - cy).abs());
                                            let short = l.width.min(l.height) as i32;
                                            let hide_edge = (short / 3).max(8);
                                            let center_zone = (short / 2).max(12);
                                            let outward = (short / 2).max(8);
                                            // Edge-to-center hides content; a forgiving
                                            // central zone dragged outward restores it.
                                            if visual_drag
                                                && start_dist > hide_edge
                                                && end_dist < start_dist / 2
                                            {
                                                content_hidden = true;
                                                dirty = true;
                                            } else if visual_drag
                                                && start_dist <= center_zone
                                                && end_dist >= start_dist + outward
                                            {
                                                content_hidden = false;
                                                dirty = true;
                                            }
                                        }
                                        display.release();
                                        if visual_drag {
                                            dirty = true;
                                        }
                                        visual_drag = false;
                                    }
                                    continue;
                                }
                                _ => {}
                            }
                            continue;
                        }
                        _ => {}
                    }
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
                                    dirty = true;
                                }
                            }
                            continue;
                        }
                        WM_MEDIA => {
                            if let Some(snapshot) = media.as_ref().and_then(MediaWatch::take) {
                                let was_playing = activity.music;
                                activity.music = snapshot.playing;
                                activity.artwork = snapshot.artwork;
                                music_source = snapshot.source;
                                if activity.music && !was_playing {
                                    frame = 0;
                                    animation =
                                        Some(Instant::now() + Duration::from_millis(FRAME_MS));
                                } else if !activity.music {
                                    animation = None;
                                    frame = 0;
                                }
                                dirty = true;
                            }
                            continue;
                        }
                        WM_REFRESH => {
                            // Only display/DPI/settings notifications query the monitor.
                            display.viewport = resolve_viewport(hwnd, display.viewport.shape)?;
                            dirty = true;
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
                        dirty = true;
                    }
                    continue;
                }
                DispatchMessageW(&msg);
                continue;
            }

            let next = [deadline, animation, display.next_frame]
                .into_iter()
                .flatten()
                .min();
            let timeout = next.map_or(INFINITE, |until| {
                let remaining = until.saturating_duration_since(Instant::now());
                remaining
                    .as_millis()
                    .saturating_add(1)
                    .min(u128::from(u32::MAX - 1)) as u32
            });
            let mut handles = [NULL; 2];
            let mut count = 0usize;
            let privacy_slot = privacy.as_ref().map(|watch| {
                let slot = count;
                handles[slot] = watch.handle();
                count += 1;
                slot
            });
            let mode_slot = mode.as_ref().map(|watch| {
                let slot = count;
                handles[slot] = watch.handle();
                count += 1;
                slot
            });
            let result = MsgWaitForMultipleObjectsEx(
                count as u32,
                handles.as_ptr(),
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if result == WAIT_FAILED {
                return Err(io::Error::last_os_error());
            }
            if privacy_slot.is_some_and(|slot| result == slot as u32) {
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
                    dirty = true;
                }
            } else if mode_slot.is_some_and(|slot| result == slot as u32) {
                let next = if mode.as_ref().is_some_and(ModeWatch::arm) {
                    mode.as_ref()
                        .map(ModeWatch::snapshot)
                        .unwrap_or(Shape::Island)
                } else {
                    mode = None;
                    Shape::Island
                };
                if next != display.viewport.shape {
                    display.viewport.shape = next;
                    dirty = true;
                }
            }
        }
    }
}
