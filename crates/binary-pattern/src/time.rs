//! Time as graph, not as a column.
//!
//! There is no `created_at` on a node and no `valid_from` on a statement.
//! When a statement is anchored in time, it grows a `ROLE_TIME` binding to
//! an ordinary node — a *moment* — and that moment is decomposed into more
//! ordinary nodes by more ordinary statements:
//!
//! ```text
//! Statement-X ──→ BT ──→ ROLE_TIME
//!                 BT ──→ Time-X
//!
//! Time-X year  2026     (a statement)
//! Time-X month 08       (a statement)
//! Time-X day   19       (a statement)
//! ```
//!
//! Ordering between moments is expressed the same way, as a statement
//! `Time-A after Time-B`, using ordinary vocabulary nodes.
//!
//! What lives in *this* module is only calendar arithmetic: turning a wall
//! clock into the component numbers the graph will hold, and back. That is
//! codec work, like [`binary_symbol`], not world structure.

use std::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

/// Optional host clock for synchronous portable engine calls. Native callers
/// continue to use the system clock; a host provides time, not graph logic.
#[derive(Clone, Copy)]
pub struct HostClock {
    pub wall_millis: fn() -> u64,
    pub monotonic_micros: fn() -> u64,
}

thread_local! {
    static HOST_CLOCK: Cell<Option<HostClock>> = Cell::new(None);
}

pub fn host_clock() -> Option<HostClock> {
    HOST_CLOCK.with(Cell::get)
}

/// Scope the host clock to a synchronous call; restore it even on unwind.
pub fn with_host_clock<T>(clock: HostClock, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<HostClock>);
    impl Drop for Reset {
        fn drop(&mut self) { HOST_CLOCK.with(|slot| slot.set(self.0)); }
    }
    let _reset = Reset(HOST_CLOCK.with(|slot| slot.replace(Some(clock))));
    f()
}

/// A moment, decomposed into the parts the graph will store as nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct TimeSpec {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl TimeSpec {
    /// Wall clock now, UTC.
    pub fn now() -> TimeSpec {
        TimeSpec::from_unix((now_millis() / 1000) as i64)
    }

    pub fn from_unix(secs: i64) -> TimeSpec {
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);
        let (year, month, day) = civil_from_days(days);
        TimeSpec {
            year,
            month,
            day,
            hour: (rem / 3600) as u32,
            minute: ((rem % 3600) / 60) as u32,
            second: (rem % 60) as u32,
        }
    }

    pub fn to_unix(self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * 86_400
            + self.hour as i64 * 3600
            + self.minute as i64 * 60
            + self.second as i64
    }

    /// `2026-08-19T10:22:33Z` — the label the moment node carries.
    pub fn to_iso(self) -> String {
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    /// `2026-08-19`, used when a moment is only accurate to a day.
    pub fn to_date(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Accepts `2026-08-19`, `2026-08-19T10:22:33Z` and `2026-08-19 10:22`.
    pub fn parse(text: &str) -> Option<TimeSpec> {
        let text = text.trim().trim_end_matches('Z');
        let (date, time) = match text.split_once(['T', ' ']) {
            Some((d, t)) => (d, Some(t)),
            None => (text, None),
        };
        let mut parts = date.split('-');
        let year: i64 = parts.next()?.parse().ok()?;
        let month: u32 = parts.next()?.parse().ok()?;
        let day: u32 = parts.next()?.parse().ok()?;
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) || parts.next().is_some() {
            return None;
        }
        let (mut hour, mut minute, mut second) = (0, 0, 0);
        if let Some(t) = time {
            let mut tp = t.split(':');
            hour = tp.next()?.parse().ok()?;
            minute = tp.next().map(|v| v.parse().unwrap_or(0)).unwrap_or(0);
            second = tp.next().map(|v| v.parse().unwrap_or(0)).unwrap_or(0);
            if hour > 23 || minute > 59 || second > 60 {
                return None;
            }
        }
        Some(TimeSpec { year, month, day, hour, minute, second })
    }

    /// The `(predicate, value)` statements that decompose this moment.
    /// The engine writes each of these as an ordinary statement.
    pub fn components(self) -> Vec<(&'static str, String)> {
        vec![
            ("year", self.year.to_string()),
            ("month", format!("{:02}", self.month)),
            ("day", format!("{:02}", self.day)),
        ]
    }
}

/// Days since 1970-01-01 (Howard Hinnant's civil calendar algorithm).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Milliseconds since the epoch — used for trace timestamps, which are run
/// metadata rather than part of the world.
pub fn now_millis() -> u64 {
    if let Some(clock) = host_clock() {
        return (clock.wall_millis)();
    }
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_calendar_round_trips() {
        for unix in [0i64, 1, 951_782_400, 1_755_600_153, -86_400] {
            assert_eq!(TimeSpec::from_unix(unix).to_unix(), unix);
        }
        assert_eq!(TimeSpec::from_unix(0).to_iso(), "1970-01-01T00:00:00Z");
        // 2000-02-29 exists; leap-year handling must be right.
        let leap = TimeSpec::parse("2000-02-29T12:00:00Z").unwrap();
        assert_eq!(TimeSpec::from_unix(leap.to_unix()), leap);
    }

    #[test]
    fn parses_the_forms_a_human_would_type() {
        assert_eq!(TimeSpec::parse("2026-08-19").unwrap().to_date(), "2026-08-19");
        assert_eq!(TimeSpec::parse("2026-08-19 10:22").unwrap().minute, 22);
        assert_eq!(TimeSpec::parse("2026-08-19T10:22:33Z").unwrap().second, 33);
        assert!(TimeSpec::parse("yesterday").is_none());
        assert!(TimeSpec::parse("2026-13-01").is_none());
    }

    #[test]
    fn moments_order_naturally() {
        let a = TimeSpec::parse("2026-08-19T09:00:00Z").unwrap();
        let b = TimeSpec::parse("2026-08-19T10:00:00Z").unwrap();
        assert!(a < b);
    }

    #[test]
    fn components_are_what_the_graph_will_hold() {
        let t = TimeSpec::parse("2026-08-19").unwrap();
        let c = t.components();
        assert_eq!(c[0], ("year", "2026".to_string()));
        assert_eq!(c[2], ("day", "19".to_string()));
    }
}
