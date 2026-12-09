use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration: Option<Duration>,
    pub position: Duration,
    pub staleness: Duration,
    pub playing: bool,
    pub app_id: String,
}

impl Snapshot {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn has_track(&self) -> bool {
        !self.title.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Prev,
    Toggle,
    Next,
    Forward10,
}

pub fn is_target_app(app_id: &str, apps: &[String]) -> bool {
    let id = app_id.to_lowercase();
    apps.iter().any(|a| id.contains(&a.to_lowercase()))
}

fn span_ms(t: windows::Foundation::TimeSpan) -> u64 {
    (t.duration.max(0) / 10_000) as u64
}

fn pick_session(manager: &Manager, apps: &[String]) -> Option<Session> {
    let sessions = manager.GetSessions().ok()?;
    let count = sessions.Size().ok()?;
    let mut fallback = None;
    for i in 0..count {
        let Ok(s) = sessions.GetAt(i) else { continue };
        let app = s
            .SourceAppUserModelId()
            .map(|h| h.to_string_lossy())
            .unwrap_or_default();
        if !is_target_app(&app, apps) {
            continue;
        }
        let playing = s
            .GetPlaybackInfo()
            .ok()
            .and_then(|i| i.PlaybackStatus().ok())
            == Some(Status::Playing);
        if playing {
            return Some(s);
        }
        if fallback.is_none() {
            fallback = Some(s);
        }
    }
    fallback
}

fn hstr(r: windows::core::Result<windows::core::HSTRING>) -> String {
    r.map(|h| h.to_string_lossy()).unwrap_or_default()
}

fn read_snapshot(manager: &Manager, apps: &[String]) -> Snapshot {
    let Some(s) = pick_session(manager, apps) else {
        return Snapshot::none();
    };
    let app_id = s
        .SourceAppUserModelId()
        .map(|h| h.to_string_lossy())
        .unwrap_or_default();

    let (title, artist, album) = match s
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.join().ok())
    {
        Some(p) => (hstr(p.Title()), hstr(p.Artist()), hstr(p.AlbumTitle())),
        None => (String::new(), String::new(), String::new()),
    };

    let mut position = Duration::ZERO;
    let mut duration = None;
    let mut staleness = Duration::ZERO;

    if let Ok(tl) = s.GetTimelineProperties() {
        if let Ok(pos) = tl.Position() {
            position = Duration::from_millis(span_ms(pos));
        }
        if let (Ok(start), Ok(end)) = (tl.StartTime(), tl.EndTime()) {
            let d = span_ms(end).saturating_sub(span_ms(start));
            if d > 0 {
                duration = Some(Duration::from_millis(d));
            }
        }
        if let Ok(updated) = tl.LastUpdatedTime() {
            staleness = freshness(updated);
        }
    }

    let playing = s
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        == Some(Status::Playing);

    Snapshot {
        title,
        artist,
        album,
        duration,
        position,
        staleness,
        playing,
        app_id,
    }
}

/// Selisih "sekarang" dengan waktu laporan timeline, dalam detik (0..5).
fn freshness(updated: windows::Foundation::DateTime) -> Duration {
    // Sesi yang tidak melaporkan LastUpdatedTime (0) jangan dikompensasi:
    // menganggapnya basi 5 detik akan membuat jam lirik lari dua kali lipat.
    if updated.universal_time <= 0 {
        return Duration::ZERO;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    // DateTime = 100ns ticks sejak 1601-01-01.
    let reported = updated.universal_time as f64 / 10_000_000.0 - 11_644_473_600.0;
    let stale = (now - reported).clamp(0.0, 5.0);
    Duration::from_secs_f64(stale)
}

fn apply(manager: &Manager, apps: &[String], cmd: Command) {
    let Some(s) = pick_session(manager, apps) else {
        return;
    };
    let op = match cmd {
        Command::Prev => s.TrySkipPreviousAsync(),
        Command::Toggle => s.TryTogglePlayPauseAsync(),
        Command::Next => s.TrySkipNextAsync(),
        Command::Forward10 => s.TryFastForwardAsync(),
    };
    if let Ok(op) = op {
        let _ = op.join();
    }
}

pub fn spawn(tx: Sender<Snapshot>, rx: Receiver<Command>, apps: Vec<String>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
        loop {
            while let Ok(cmd) = rx.try_recv() {
                if let Some(m) = manager.as_ref() {
                    apply(m, &apps, cmd);
                }
            }
            if manager.is_none() {
                manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
            }
            let snap = match manager.as_ref() {
                Some(m) => read_snapshot(m, &apps),
                None => Snapshot::none(),
            };
            if tx.send(snap).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_chromium_sessions_only() {
        let apps = vec!["chrome".into(), "msedge".into()];
        assert!(is_target_app("Chrome", &apps));
        assert!(is_target_app("MSEdge", &apps));
        assert!(!is_target_app("Spotify.exe", &apps));
    }
}
