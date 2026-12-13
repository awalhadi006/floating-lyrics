use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct PlayClock {
    pos_ref: Duration,
    anchor: Option<Instant>,
    playing: bool,
    // Posisi beku: (position, staleness) sama tiga kali berturut-turut.
    last_pair: Option<(u64, u64)>,
    frozen_hits: u8,
    trusted: bool,
}

impl Default for PlayClock {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayClock {
    pub fn new() -> Self {
        Self {
            pos_ref: Duration::ZERO,
            anchor: None,
            playing: false,
            last_pair: None,
            frozen_hits: 0,
            trusted: true,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn reanchor(&mut self, position: Duration, staleness: Duration, playing: bool, now: Instant) {
        let stale = staleness;
        let pos_ref = if playing {
            position.saturating_add(stale)
        } else {
            position
        };

        let pair = (pos_ref.as_millis() as u64, stale.as_millis() as u64);
        if self.playing && self.last_pair == Some(pair) {
            self.frozen_hits = self.frozen_hits.saturating_add(1);
            if self.frozen_hits >= 3 {
                self.trusted = false;
            }
        } else {
            self.frozen_hits = 0;
            self.trusted = true;
        }
        self.last_pair = Some(pair);

        if !self.trusted {
            self.playing = playing;
            if self.anchor.is_none() {
                self.pos_ref = pos_ref;
                self.anchor = Some(now);
            }
            return;
        }

        let current = self.now(now);
        let diff = pos_ref.abs_diff(current);
        let corrected = if diff > Duration::from_secs(1) || self.anchor.is_none() {
            pos_ref
        } else {
            // Koreksi halus 10% supaya lirik tidak melompat (dua arah).
            let cur = current.as_millis() as i64;
            let target = pos_ref.as_millis() as i64;
            Duration::from_millis((cur + (target - cur) / 10).max(0) as u64)
        };

        self.pos_ref = corrected;
        self.anchor = Some(now);
        self.playing = playing;
    }

    pub fn now(&self, now: Instant) -> Duration {
        if !self.playing {
            return self.pos_ref;
        }
        match self.anchor {
            Some(anchor) => self
                .pos_ref
                .saturating_add(now.saturating_duration_since(anchor)),
            None => self.pos_ref,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_while_playing() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_secs(10), Duration::ZERO, true, t0);
        assert_eq!(c.now(t0 + Duration::from_secs(3)), Duration::from_secs(13));
    }

    #[test]
    fn compensates_stale_report() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_secs(10), Duration::from_secs(2), true, t0);
        let got = c.now(t0);
        assert!(
            got >= Duration::from_secs(12) && got <= Duration::from_secs(14),
            "got {got:?}"
        );
    }

    #[test]
    fn extrapolates_long_stale_report() {
        // Chromium hanya melaporkan posisi sekali saat lagu mulai.
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_millis(78), Duration::from_secs(182), true, t0);
        let got = c.now(t0);
        assert!(
            got >= Duration::from_secs(181) && got <= Duration::from_secs(183),
            "got {got:?}"
        );
        assert_eq!(
            c.now(t0 + Duration::from_secs(5)),
            Duration::from_millis(78 + 187_000)
        );
    }

    #[test]
    fn freezes_when_paused() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_secs(5), Duration::ZERO, false, t0);
        assert_eq!(c.now(t0 + Duration::from_secs(9)), Duration::from_secs(5));
    }

    #[test]
    fn jumps_on_seek() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_secs(5), Duration::ZERO, true, t0);
        c.reanchor(
            Duration::from_secs(90),
            Duration::ZERO,
            true,
            t0 + Duration::from_millis(500),
        );
        assert_eq!(
            c.now(t0 + Duration::from_millis(500)),
            Duration::from_secs(90)
        );
    }

    #[test]
    fn smooths_small_drift() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        c.reanchor(Duration::from_secs(10), Duration::ZERO, true, t0);
        // 500 ms kemudian laporan bilang 10.4 s: selisih 100 ms, dikoreksi 10%.
        c.reanchor(
            Duration::from_millis(10_400),
            Duration::ZERO,
            true,
            t0 + Duration::from_millis(500),
        );
        assert_eq!(
            c.now(t0 + Duration::from_millis(500)),
            Duration::from_millis(10_490)
        );
    }

    #[test]
    fn detects_frozen_reports() {
        let mut c = PlayClock::new();
        let t0 = Instant::now();
        let p = Duration::from_secs(30);
        c.reanchor(p, Duration::ZERO, true, t0);
        for i in 1..=3u64 {
            c.reanchor(p, Duration::ZERO, true, t0 + Duration::from_millis(i * 500));
        }
        // Setelah beku, jam tetap maju sendiri alih-alih mentok di 30 s.
        assert!(
            c.now(t0 + Duration::from_secs(2)) > Duration::from_secs(30),
            "clock did not free-run"
        );
    }
}
