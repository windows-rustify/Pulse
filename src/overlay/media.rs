//! WinRT Global System Media Transport Controls (GSMTC) observer.
//! The worker blocks on event notifications and decodes only changed artwork;
//! UI animation never queries media APIs. No capture, controls, or networking.
use pulse::{Artwork, ART_SIZE};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex,
    },
    thread,
};
use windows::{
    core::Interface,
    Foundation::TypedEventHandler,
    Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    },
    Media::{
        Control::{
            CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
            MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs,
            SessionsChangedEventArgs,
        },
        MediaPlaybackType,
    },
};

type Raw = *mut c_void;
pub(super) const WM_MEDIA: u32 = 0x8000 + 5;
const SESSIONS: u8 = 1;
const PLAYBACK: u8 = 2;
const PROPERTIES: u8 = 4;
const STOP: u8 = 8;
const MAX_ART_BYTES: u64 = 8 * 1024 * 1024;
const MAX_SOURCE_DIMENSION: u32 = 4096;

#[link(name = "runtimeobject")]
extern "system" {
    fn RoInitialize(kind: u32) -> i32;
    fn RoUninitialize();
}
#[link(name = "user32")]
extern "system" {
    fn PostMessageW(hwnd: Raw, msg: u32, wparam: usize, lparam: isize) -> i32;
}

#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub playing: bool,
    pub artwork: Option<Artwork>,
}
type Shared = Arc<Mutex<Option<Snapshot>>>;
#[derive(Clone)]
struct Wake {
    pending: Arc<AtomicU8>,
    signal: SyncSender<()>,
}
impl Wake {
    fn set(&self, reason: u8) {
        self.pending.fetch_or(reason, Ordering::Release);
        let _ = self.signal.try_send(());
    }
}

pub(super) struct MediaWatch {
    wake: Wake,
    latest: Shared,
}
impl MediaWatch {
    pub(super) fn start(hwnd: Raw) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let wake = Wake {
            pending: Arc::new(AtomicU8::new(SESSIONS)),
            signal: tx,
        };
        let latest: Shared = Arc::new(Mutex::new(None));
        let worker_wake = wake.clone();
        let worker_latest = latest.clone();
        let window = hwnd as usize;
        thread::Builder::new()
            .name("pulse-media".into())
            .spawn(move || {
                observe(window, worker_latest, worker_wake, rx);
            })
            .ok()?;
        Some(Self { wake, latest })
    }
    pub(super) fn take(&self) -> Option<Snapshot> {
        self.latest.lock().ok()?.take()
    }
}
impl Drop for MediaWatch {
    fn drop(&mut self) {
        self.wake.set(STOP);
    }
}

fn publish(hwnd: usize, latest: &Shared, snapshot: Snapshot) {
    if let Ok(mut slot) = latest.lock() {
        *slot = Some(snapshot);
        drop(slot);
        // Pointer-free wake-up; data stays within process-owned shared storage.
        unsafe { PostMessageW(hwnd as Raw, WM_MEDIA, 0, 0) };
    }
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

struct SessionEvents {
    session: Session,
    playback: Option<i64>,
    properties: Option<i64>,
}
impl SessionEvents {
    fn new(session: Session, wake: &Wake) -> Self {
        let w = wake.clone();
        let playback = session
            .PlaybackInfoChanged(
                &TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new(move |_, _| {
                    w.set(PLAYBACK);
                    Ok(())
                }),
            )
            .ok();
        let w = wake.clone();
        let properties = session
            .MediaPropertiesChanged(
                &TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new(move |_, _| {
                    w.set(PROPERTIES);
                    Ok(())
                }),
            )
            .ok();
        Self {
            session,
            playback,
            properties,
        }
    }
}
impl Drop for SessionEvents {
    fn drop(&mut self) {
        if let Some(token) = self.playback {
            let _ = self.session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.properties {
            let _ = self.session.RemoveMediaPropertiesChanged(token);
        }
    }
}
struct ManagerEvents {
    manager: Manager,
    sessions: Option<i64>,
    current: Option<i64>,
}
impl ManagerEvents {
    fn new(manager: Manager, wake: &Wake) -> Self {
        let w = wake.clone();
        let sessions = manager
            .SessionsChanged(
                &TypedEventHandler::<Manager, SessionsChangedEventArgs>::new(move |_, _| {
                    w.set(SESSIONS);
                    Ok(())
                }),
            )
            .ok();
        let w = wake.clone();
        let current = manager
            .CurrentSessionChanged(
                &TypedEventHandler::<Manager, CurrentSessionChangedEventArgs>::new(move |_, _| {
                    w.set(PLAYBACK);
                    Ok(())
                }),
            )
            .ok();
        Self {
            manager,
            sessions,
            current,
        }
    }
    fn subscriptions(&self, wake: &Wake) -> Vec<SessionEvents> {
        let Ok(sessions) = self.manager.GetSessions() else {
            return Vec::new();
        };
        let count = sessions.Size().unwrap_or(0).min(128);
        (0..count)
            .filter_map(|i| sessions.GetAt(i).ok())
            .map(|s| SessionEvents::new(s, wake))
            .collect()
    }
}
impl Drop for ManagerEvents {
    fn drop(&mut self) {
        if let Some(token) = self.sessions {
            let _ = self.manager.RemoveSessionsChanged(token);
        }
        if let Some(token) = self.current {
            let _ = self.manager.RemoveCurrentSessionChanged(token);
        }
    }
}

fn is_playing_music(session: &Session) -> bool {
    let Ok(info) = session.GetPlaybackInfo() else {
        return false;
    };
    if info.PlaybackStatus().ok() != Some(PlaybackStatus::Playing) {
        return false;
    }
    // Some players omit type information. Include unknown type, but exclude
    // applications explicitly reporting video or images.
    match info.PlaybackType().ok().and_then(|v| v.Value().ok()) {
        Some(kind) => kind == MediaPlaybackType::Music || kind == MediaPlaybackType::Unknown,
        None => true,
    }
}

fn artwork(session: &Session) -> Option<Artwork> {
    let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let thumb = properties.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.join().ok()?;
    if stream.Size().ok()? > MAX_ART_BYTES {
        return None;
    }
    let stream = stream
        .cast::<windows::Storage::Streams::IRandomAccessStream>()
        .ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.join().ok()?;
    if decoder.PixelWidth().ok()? > MAX_SOURCE_DIMENSION
        || decoder.PixelHeight().ok()? > MAX_SOURCE_DIMENSION
    {
        return None;
    }
    let transform = BitmapTransform::new().ok()?;
    transform.SetScaledWidth(ART_SIZE as u32).ok()?;
    transform.SetScaledHeight(ART_SIZE as u32).ok()?;
    let data = decoder
        .GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )
        .ok()?
        .join()
        .ok()?
        .DetachPixelData()
        .ok()?;
    Artwork::from_bgra(&data)
}

fn observe(hwnd: usize, latest: Shared, wake: Wake, rx: mpsc::Receiver<()>) {
    // Blocking async joins are isolated to this worker's MTA.
    if unsafe { RoInitialize(1) } < 0 {
        return;
    }
    let _apartment = Apartment;
    let Ok(request) = Manager::RequestAsync() else {
        return;
    };
    let Ok(manager) = request.join() else {
        return;
    };
    let manager = ManagerEvents::new(manager, &wake);
    let mut subscriptions = Vec::<SessionEvents>::new();
    let mut selected: Option<Session> = None;
    let mut cached_art: Option<Artwork> = None;
    loop {
        let flags = wake.pending.swap(0, Ordering::AcqRel);
        if flags & STOP != 0 {
            break;
        }
        if flags & SESSIONS != 0 {
            subscriptions = manager.subscriptions(&wake);
        }
        if flags & (SESSIONS | PLAYBACK | PROPERTIES) != 0 {
            let current = manager
                .manager
                .GetCurrentSession()
                .ok()
                .filter(is_playing_music);
            let next = current.or_else(|| {
                subscriptions
                    .iter()
                    .map(|s| &s.session)
                    .find(|s| is_playing_music(s))
                    .cloned()
            });
            let changed = selected != next;
            selected = next;
            if let Some(session) = selected.as_ref() {
                if changed || flags & PROPERTIES != 0 {
                    // Make geometry visible immediately, then publish art if
                    // available. Never display the previous track's cover.
                    cached_art = None;
                    publish(
                        hwnd,
                        &latest,
                        Snapshot {
                            playing: true,
                            artwork: None,
                        },
                    );
                    cached_art = artwork(session);
                }
                if wake.pending.load(Ordering::Acquire) & STOP != 0 {
                    break;
                }
                publish(
                    hwnd,
                    &latest,
                    Snapshot {
                        playing: true,
                        artwork: cached_art.clone(),
                    },
                );
            } else {
                cached_art = None;
                publish(hwnd, &latest, Snapshot::default());
            }
        }
        if rx.recv().is_err() {
            break;
        }
    }
}
