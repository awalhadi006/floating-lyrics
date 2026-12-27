use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arc_swap::ArcSwap;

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
    /// Byte gambar sampul album (JPEG/PNG), di-share antar-snapshot; hanya
    /// berubah saat lagu berganti. `None` bila sesi tidak menyediakan.
    pub thumbnail: Option<Arc<Vec<u8>>>,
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
    Back10,
    Forward10,
}

/// Satu sesi pemutar yang punya lagu. Dipakai menu "sumber pemutar".
#[derive(Debug, Clone, Default)]
pub struct SessionInfo {
    pub app_id: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

/// Cocokkan app id persis (case-insensitive), bukan substring: pilihan user
/// tidak boleh diam-diam mengenai aplikasi lain.
fn matches_source(app_id: &str, source: &str) -> bool {
    app_id.eq_ignore_ascii_case(source)
}

fn session_app_id(s: &Session) -> String {
    s.SourceAppUserModelId()
        .map(|h| h.to_string_lossy())
        .unwrap_or_default()
}

fn session_playing(s: &Session) -> bool {
    s.GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok())
        == Some(Status::Playing)
}

/// Sesi SMTC yang sedang membawa lagu, yang diputar lebih dulu. Properti media
/// dibaca ulang maksimal 1 dtk sekali; enumerasi tiap 50 ms terlalu mahal.
fn list_sessions(manager: &Manager, cache: &mut Vec<SessionInfo>, last: &mut Instant) -> Vec<SessionInfo> {
    let Ok(sessions) = manager.GetSessions() else {
        return cache.clone();
    };
    let Ok(count) = sessions.Size() else {
        return cache.clone();
    };
    let fresh = last.elapsed() >= Duration::from_secs(1);
    if fresh {
        *last = Instant::now();
    }
    let mut out: Vec<SessionInfo> = Vec::new();
    for i in 0..count {
        let Ok(s) = sessions.GetAt(i) else { continue };
        let app_id = session_app_id(&s);
        if app_id.is_empty() {
            continue;
        }
        let prev = cache.iter().find(|c| c.app_id == app_id);
        let (mut title, mut artist) = prev
            .map(|c| (c.title.clone(), c.artist.clone()))
            .unwrap_or_default();
        if fresh || title.is_empty() {
            if let Some(p) = s
                .TryGetMediaPropertiesAsync()
                .ok()
                .and_then(|op| op.join().ok())
            {
                title = hstr(p.Title());
                artist = hstr(p.Artist());
            }
        }
        if title.is_empty() || out.iter().any(|c| c.app_id == app_id) {
            continue;
        }
        out.push(SessionInfo {
            app_id,
            title,
            artist,
            playing: session_playing(&s),
        });
    }
    out.sort_by_key(|s| !s.playing);
    *cache = out.clone();
    out
}

fn span_ms(t: windows::Foundation::TimeSpan) -> u64 {
    (t.duration.max(0) / 10_000) as u64
}

fn pick_session(manager: &Manager, source: Option<&str>) -> Option<Session> {
    let sessions = manager.GetSessions().ok()?;
    let count = sessions.Size().ok()?;
    let mut all: Vec<Session> = Vec::with_capacity(count as usize);
    for i in 0..count {
        let Ok(s) = sessions.GetAt(i) else { continue };
        if session_app_id(&s).is_empty() {
            continue;
        }
        all.push(s);
    }

    // Otomatis: tepat satu pemutar yang sedang berjalan -> itu sumbernya,
    // apa pun aplikasinya (browser maupun pemutar bawaan Windows).
    let mut playing_count = 0;
    let mut playing_idx = None;
    for (i, s) in all.iter().enumerate() {
        if session_playing(s) {
            playing_count += 1;
            playing_idx = Some(i);
        }
    }
    if playing_count == 1 {
        return Some(all.swap_remove(playing_idx.unwrap()));
    }

    // Ambig (0 atau >1 yang berjalan): pilihan manual user menang.
    if let Some(want) = source {
        for (i, s) in all.iter().enumerate() {
            if matches_source(&session_app_id(s), want) {
                return Some(all.swap_remove(i));
            }
        }
    }

    // Tanpa pilihan manual: pemutar yang berjalan, lalu sesi pertama.
    if let Some(i) = playing_idx {
        return Some(all.swap_remove(i));
    }
    all.into_iter().next()
}

fn hstr(r: windows::core::Result<windows::core::HSTRING>) -> String {
    r.map(|h| h.to_string_lossy()).unwrap_or_default()
}

#[derive(Default)]
struct Props {
    title: String,
    artist: String,
    album: String,
    app_id: String,
    thumb: Option<Arc<Vec<u8>>>,
    thumb_key: String,
}

/// Baca seluruh byte thumbnail sampul dari properti media sesi.
/// Shortcut: kegagalan apa pun berarti tanpa sampul (ikon not tetap tampil).
fn read_thumbnail(
    p: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Arc<Vec<u8>>> {
    use windows::Storage::Streams::{DataReader, IInputStream, IRandomAccessStream};
    use windows::core::Interface;
    let stream = p.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.cast::<IRandomAccessStream>().ok()?.Size().ok()?;
    if size == 0 || size > 10 * 1024 * 1024 {
        return None;
    }
    let input: IInputStream = stream.cast().ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size as u32).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(Arc::new(buf))
}

fn read_snapshot(
    manager: &Manager,
    source: Option<&str>,
    refresh: bool,
    cache: &mut Props,
) -> Snapshot {
    let Some(s) = pick_session(manager, source) else {
        return Snapshot::none();
    };
    let app_id = session_app_id(&s);

    // Metadata cukup 4x/detik; timeline tetap 20x/detik supaya seek cepat
    // tertangkap. Gagal baca jangan mengosongkan judul (dianggap ganti lagu).
    if refresh || cache.app_id != app_id {
        if let Some(p) = s
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.join().ok())
        {
            cache.title = hstr(p.Title());
            cache.artist = hstr(p.Artist());
            cache.album = hstr(p.AlbumTitle());
            cache.app_id = app_id.clone();
            // Sampul hanya dibaca ulang saat lagu (atau sesinya) berganti;
            // stream thumbnail membuka koneksi baru tiap dibaca.
            let thumb_key = format!(
                "{}|{}|{}|{}",
                cache.app_id, cache.title, cache.artist, cache.album
            );
            if thumb_key != cache.thumb_key {
                cache.thumb_key = thumb_key;
                cache.thumb = read_thumbnail(&p);
            }
        }
    }
    let (title, artist, album) = (
        cache.title.clone(),
        cache.artist.clone(),
        cache.album.clone(),
    );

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
        thumbnail: cache.thumb.clone(),
    }
}

/// Selisih "sekarang" dengan waktu laporan timeline.
fn freshness(updated: windows::Foundation::DateTime) -> Duration {
    // Sesi yang tidak melaporkan LastUpdatedTime (0) jangan dikompensasi:
    // menganggapnya basi akan membuat jam lirik lari dua kali lipat.
    if updated.universal_time <= 0 {
        return Duration::ZERO;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    // DateTime = 100ns ticks sejak 1601-01-01.
    let reported = updated.universal_time as f64 / 10_000_000.0 - 11_644_473_600.0;
    // Chromium hanya mengisi timeline sekali saat lagu mulai; posisinya harus
    // diekstrapolasi dari LastUpdatedTime, bukan dibatasi beberapa detik.
    Duration::from_secs_f64((now - reported).max(0.0))
}

fn apply(manager: &Manager, source: Option<&str>, cmd: Command) {
    let Some(s) = pick_session(manager, source) else {
        return;
    };
    let op = match cmd {
        Command::Prev => s.TrySkipPreviousAsync(),
        Command::Toggle => s.TryTogglePlayPauseAsync(),
        Command::Next => s.TrySkipNextAsync(),
        Command::Back10 => s.TryRewindAsync(),
        Command::Forward10 => s.TryFastForwardAsync(),
    };
    if let Ok(op) = op {
        let _ = op.join();
    }
}

pub fn spawn(
    tx: Sender<Snapshot>,
    rx: Receiver<Command>,
    source: Arc<ArcSwap<Option<String>>>,
    sessions: Arc<ArcSwap<Vec<SessionInfo>>>,
) -> JoinHandle<()> {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
        let mut cache = Props::default();
        let mut session_cache: Vec<SessionInfo> = Vec::new();
        let mut last_sessions = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        let mut last_props = Instant::now()
            .checked_sub(Duration::from_secs(1))
            .unwrap_or_else(Instant::now);
        loop {
            let picked = source.load();
            while let Ok(cmd) = rx.try_recv() {
                if let Some(m) = manager.as_ref() {
                    apply(m, picked.as_deref(), cmd);
                }
            }
            if manager.is_none() {
                manager = Manager::RequestAsync().ok().and_then(|op| op.join().ok());
            }
            let refresh_props = last_props.elapsed() >= Duration::from_millis(250);
            if refresh_props {
                last_props = Instant::now();
            }
            let snap = match manager.as_ref() {
                Some(m) => {
                    // Daftar sesi cukup 4x/detik, sama dengan metadata.
                    if refresh_props {
                        let live = list_sessions(m, &mut session_cache, &mut last_sessions);
                        sessions.store(Arc::new(live));
                    }
                    read_snapshot(m, picked.as_deref(), refresh_props, &mut cache)
                }
                None => Snapshot::none(),
            };
            if tx.send(snap).is_err() {
                break;
            }
            // Timeline 20x/detik: seek/ganti lagu terdeteksi dalam ~50 ms.
            std::thread::sleep(Duration::from_millis(50));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_match_is_exact_not_substring() {
        assert!(matches_source("Spotify.exe", "spotify.exe"));
        assert!(!matches_source("Spotify.exe", "spotify"));
        assert!(!matches_source("Chrome", "msedge"));
    }
}
