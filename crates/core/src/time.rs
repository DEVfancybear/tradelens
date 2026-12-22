//! Times. MT5 reports the broker server's wall clock, with no zone. The journal keeps
//! those times as they are, and shifts them to the trader's zone for display and for
//! grouping by day, week and hour when the server's offset is known.

use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, Timelike, Weekday};

/// How server times become the trader's local times.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// Minutes the server is ahead of UTC; `None` keeps server times as they are.
    pub server_offset_min: Option<i32>,
    /// Minutes the trader is ahead of UTC (Vietnam: 420).
    pub local_offset_min: i32,
}

impl Default for Clock {
    fn default() -> Self {
        Self { server_offset_min: None, local_offset_min: 420 }
    }
}

impl Clock {
    /// The local wall clock of a server time.
    pub fn local(&self, server_ms: i64) -> NaiveDateTime {
        let shifted = match self.server_offset_min {
            Some(server) => server_ms + i64::from(self.local_offset_min - server) * 60_000,
            None => server_ms,
        };
        naive(shifted)
    }

    /// The server time (milliseconds) of a time on the local wall clock: what [`Clock::local`] undoes.
    pub fn server_ms(&self, local: NaiveDateTime) -> i64 {
        let ms = to_ms(local);
        match self.server_offset_min {
            Some(server) => ms - i64::from(self.local_offset_min - server) * 60_000,
            None => ms,
        }
    }

    /// The UTC wall clock of a server time (for trading sessions).
    pub fn utc(&self, server_ms: i64) -> NaiveDateTime {
        let shifted = server_ms - i64::from(self.server_offset_min.unwrap_or(0)) * 60_000;
        naive(shifted)
    }

    pub fn day(&self, server_ms: i64) -> NaiveDate {
        self.local(server_ms).date()
    }
}

/// Which clock the pages show times on (a setting of the trader's).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimeDisplay {
    /// The trader's own zone: server times are shifted when the server's offset is known.
    #[default]
    Local,
    /// The broker server's wall clock, as MT5 shows it.
    Server,
}

impl TimeDisplay {
    /// The text the setting is stored as.
    pub fn key(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Server => "server",
        }
    }

    /// The choice stored as `text`; anything else reads as the default (local).
    pub fn parse(text: &str) -> Self {
        if text.trim() == Self::Server.key() { Self::Server } else { Self::Local }
    }

    /// The clock of an account whose server is `server_offset_min` ahead of UTC.
    pub fn clock(self, server_offset_min: Option<i32>, local_offset_min: i32) -> Clock {
        match self {
            Self::Local => Clock { server_offset_min, local_offset_min },
            Self::Server => Clock { server_offset_min: None, local_offset_min },
        }
    }
}

/// "Now" on the scale stored trade times are on.
///
/// With a known server offset the stored times are the broker server's wall clock (MT5 reports no
/// zone), so "now" is moved onto it. Without one, nothing says which zone a stored time is in:
/// what the trader types in (manual entry) or imports (Notion, spreadsheets) is their own wall
/// clock, kept as it was written ([`Clock::server_ms`] and [`Clock::local`] leave such times
/// unshifted). "Now" is then the machine's wall clock too, so a trade entered now falls on today
/// and the days trades are grouped into agree with the day the trader sees.
#[must_use]
pub fn stored_now(server_offset_min: Option<i32>, local_offset_min: i32, now_utc_ms: i64) -> i64 {
    let ahead_of_utc = server_offset_min.unwrap_or(local_offset_min);
    now_utc_ms + i64::from(ahead_of_utc) * 60_000
}

pub fn naive(ms: i64) -> NaiveDateTime {
    DateTime::from_timestamp_millis(ms).map_or_default(|d| d.naive_utc())
}

/// Milliseconds of a wall clock read as UTC.
pub fn to_ms(dt: NaiveDateTime) -> i64 {
    dt.and_utc().timestamp_millis()
}

/// Parses MT5's `2026.11.20 14:05:33` (or `-` separated, seconds optional).
pub fn parse_mt5_time(s: &str) -> Option<i64> {
    let s = s.trim().replace('-', ".");
    for format in ["%Y.%m.%d %H:%M:%S%.f", "%Y.%m.%d %H:%M:%S", "%Y.%m.%d %H:%M", "%Y.%m.%d"] {
        if let Ok(dt) = NaiveDateTime::parse_from_str(&s, format) {
            return Some(to_ms(dt));
        }
        if format == "%Y.%m.%d"
            && let Ok(d) = NaiveDate::parse_from_str(&s, format)
        {
            return Some(to_ms(d.and_hms_opt(0, 0, 0)?));
        }
    }
    None
}

pub fn format_time(dt: NaiveDateTime) -> String {
    dt.format("%d/%m/%Y %H:%M").to_string()
}

pub fn format_day(d: NaiveDate) -> String {
    d.format("%d/%m/%Y").to_string()
}

/// The name of the weekday in the language of the process.
pub fn weekday_vi(d: Weekday) -> String {
    match d {
        Weekday::Mon => crate::tr!("core.time.weekday.mon"),
        Weekday::Tue => crate::tr!("core.time.weekday.tue"),
        Weekday::Wed => crate::tr!("core.time.weekday.wed"),
        Weekday::Thu => crate::tr!("core.time.weekday.thu"),
        Weekday::Fri => crate::tr!("core.time.weekday.fri"),
        Weekday::Sat => crate::tr!("core.time.weekday.sat"),
        Weekday::Sun => crate::tr!("core.time.weekday.sun"),
    }
}

/// The forex session a UTC hour opens in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Session {
    Asia,
    London,
    Overlap,
    NewYork,
    Late,
}

impl Session {
    pub fn of_utc_hour(hour: u32) -> Self {
        match hour {
            0..=6 => Self::Asia,
            7..=11 => Self::London,
            12..=15 => Self::Overlap,
            16..=20 => Self::NewYork,
            _ => Self::Late,
        }
    }

    pub fn label(self) -> String {
        match self {
            Self::Asia => crate::tr!("core.time.session.asia"),
            Self::London => crate::tr!("core.time.session.london"),
            Self::Overlap => crate::tr!("core.time.session.overlap"),
            Self::NewYork => crate::tr!("core.time.session.new_york"),
            Self::Late => crate::tr!("core.time.session.late"),
        }
    }

    pub const ALL: [Self; 5] = [Self::Asia, Self::London, Self::Overlap, Self::NewYork, Self::Late];
}

pub fn hour_of(dt: NaiveDateTime) -> u32 {
    dt.hour()
}

pub fn weekday_index(d: NaiveDate) -> u32 {
    d.weekday().num_days_from_monday()
}

pub fn format_duration(secs: i64) -> String {
    let secs = secs.max(0);
    let (d, h, m) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    if d > 0 {
        crate::tr!("core.time.duration.days_hours", d = d, h = h)
    } else if h > 0 {
        crate::tr!("core.time.duration.hours_minutes", h = h, m = m)
    } else if m > 0 {
        crate::tr!("core.time.duration.minutes", m = m)
    } else {
        crate::tr!("core.time.duration.seconds", secs = secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mt5_times() {
        let ms = parse_mt5_time("2026.11.20 14:05:33").unwrap();
        assert_eq!(format_time(naive(ms)), "20/11/2026 14:05");
        assert!(parse_mt5_time("2026-11-20 14:05").is_some());
        assert!(parse_mt5_time("hello").is_none());
    }

    #[test]
    fn a_local_time_goes_back_to_the_servers_clock_and_comes_again() {
        let local = naive(parse_mt5_time("2026.11.20 16:05:00").unwrap());
        for server_offset_min in [Some(120), Some(-300), None] {
            let clock = Clock { server_offset_min, local_offset_min: 420 };
            assert_eq!(clock.local(clock.server_ms(local)), local, "{server_offset_min:?}");
        }
        let clock = Clock { server_offset_min: Some(120), local_offset_min: 420 };
        assert_eq!(naive(clock.server_ms(local)).format("%H:%M").to_string(), "11:05", "7 hours ahead, server 2");
    }

    #[test]
    fn the_display_choice_picks_the_clock() {
        let ms = parse_mt5_time("2026.11.20 22:30:00").unwrap();
        let local = TimeDisplay::Local.clock(Some(120), 420);
        let server = TimeDisplay::Server.clock(Some(120), 420);
        assert_eq!(format_time(local.local(ms)), "21/11/2026 03:30");
        assert_eq!(format_time(server.local(ms)), "20/11/2026 22:30");
        assert_eq!(TimeDisplay::parse("server"), TimeDisplay::Server);
        assert_eq!(TimeDisplay::parse("anything"), TimeDisplay::Local);
        assert_eq!(TimeDisplay::parse(TimeDisplay::Server.key()), TimeDisplay::Server);
    }

    #[test]
    fn shifts_server_time_to_local() {
        let clock = Clock { server_offset_min: Some(120), local_offset_min: 420 };
        let ms = parse_mt5_time("2026.11.20 22:30:00").unwrap();
        // 22:30 at UTC+2 is 03:30 next day at UTC+7.
        assert_eq!(format_time(clock.local(ms)), "21/11/2026 03:30");
        assert_eq!(clock.utc(ms).hour(), 20);
    }
}
