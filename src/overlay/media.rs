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
    pub source: Option<String>,
}
type Shared = Arc<Mutex<Option<Snapshot>>>;
#[derive(Clone, Copy, Debug)]
pub(super) enum MediaCommand {
    Toggle,
    Next,
    Previous,
}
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
    commands: mpsc::Sender<MediaCommand>,
}
impl MediaWatch {
    pub(super) fn start(hwnd: Raw) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let (cmd_tx, cmd_rx) = mpsc::channel();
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
                observe(window, worker_latest, worker_wake, rx, cmd_rx);
            })
            .ok()?;
        Some(Self {
            wake,
            latest,
            commands: cmd_tx,
        })
    }
    pub(super) fn take(&self) -> Option<Snapshot> {
        self.latest.lock().ok()?.take()
    }
    pub(super) fn command(&self, command: MediaCommand) {
        let _ = self.commands.send(command);
        self.wake.set(SESSIONS | PLAYBACK);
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

fn source_id(session: &Session) -> Option<String> {
    session
        .SourceAppUserModelId()
        .ok()
        .map(|s| s.to_string_lossy())
        .filter(|s| !s.is_empty())
}

/// Converts a GSMTC source AUMID/exe path into a narrowly validated launch
/// target. Rejects URLs, scripts, arguments, relative paths and traversal.
pub(super) fn activation_target(source: &str) -> Option<String> {
    if source.is_empty() || source.len() > 1024 || source.chars().any(|c| c.is_control()) {
        return None;
    }
    if let Some((package, app)) = source.split_once('!') {
        let valid = |part: &str| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        };
        if valid(package) && valid(app) {
            return Some(format!("shell:AppsFolder\\{source}"));
        }
        return None;
    }
    let bytes = source.as_bytes();
    let absolute =
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    if !absolute || source.contains("..") || source.contains('/') {
        return None;
    }
    let exe = source.rsplit('\\').next().unwrap_or("");
    let lower = exe.to_ascii_lowercase();
    if lower.ends_with(".exe") && exe.len() > 4 {
        Some(source.to_owned())
    } else {
        None
    }
}

fn observe(
    hwnd: usize,
    latest: Shared,
    wake: Wake,
    rx: mpsc::Receiver<()>,
    cmd_rx: mpsc::Receiver<MediaCommand>,
) {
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
    let mut cached_source: Option<String> = None;
    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            let Some(session) = selected.as_ref() else {
                continue;
            };
            match cmd {
                MediaCommand::Toggle => {
                    let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.join());
                }
                MediaCommand::Next => {
                    let _ = session.TrySkipNextAsync().and_then(|op| op.join());
                }
                MediaCommand::Previous => {
                    let _ = session.TrySkipPreviousAsync().and_then(|op| op.join());
                }
            }
        }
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
                    cached_source = source_id(session);
                    // Make geometry visible immediately, then publish art if
                    // available. Never display the previous track's cover.
                    publish(
                        hwnd,
                        &latest,
                        Snapshot {
                            playing: true,
                            artwork: None,
                            source: cached_source.clone(),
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
                        source: cached_source.clone(),
                    },
                );
            } else {
                cached_art = None;
                cached_source = None;
                publish(hwnd, &latest, Snapshot::default());
            }
        }
        if rx.recv().is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_target_allows_only_packaged_aumids_and_absolute_exes() {
        assert_eq!(
            activation_target("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify").as_deref(),
            Some("shell:AppsFolder\\SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify")
        );
        assert_eq!(
            activation_target("C:\\Program Files\\Player\\player.exe").as_deref(),
            Some("C:\\Program Files\\Player\\player.exe")
        );
        for rejected in [
            "",
            "cmd.exe /c calc",
            "https://example.com",
            "C:\\Player\\..\\evil.exe",
            "C:\\Player\\script.bat",
            "player.exe",
            "Pkg!App!Extra",
            "Pkg!../App",
        ] {
            assert_eq!(activation_target(rejected), None, "accepted {rejected}");
        }
    }
}
