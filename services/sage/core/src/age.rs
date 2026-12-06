//! How long ago a conversation was last used, in the groups the sidebar lists them under.
//!
//! Days are counted in UTC: the dates in the conversation list are UTC, and the app has no time zone to shift them by.

/// The group of the sidebar a conversation is listed under, newest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Age {
    Today,
    Yesterday,
    /// Two to seven days ago.
    Week,
    /// Eight to thirty days ago.
    Month,
    Older,
}

impl Age {
    /// The translation key of the group's heading.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Today => "ui_sidebar_age_today",
            Self::Yesterday => "ui_sidebar_age_yesterday",
            Self::Week => "ui_sidebar_age_week",
            Self::Month => "ui_sidebar_age_month",
            Self::Older => "ui_sidebar_age_older",
        }
    }
}

/// Days since 1970-01-01 of a calendar date (proleptic Gregorian).
const fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day number of the date an RFC 3339 timestamp starts with (`2026-12-06T10:00:00Z`).
fn day_of(timestamp: &str) -> Option<i64> {
    let date = timestamp.get(..10)?;
    let mut parts = date.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: i64 = parts.next()?.parse().ok()?;
    let day: i64 = parts.next()?.parse().ok()?;
    ((1..=12).contains(&month) && (1..=31).contains(&day))
        .then(|| days_from_civil(year, month, day))
}

/// The group of a conversation last updated at `updated_at`, when it is `now_ms` (milliseconds since 1970). A time
/// that cannot be read, or lies in the future, is listed as today.
#[must_use]
pub fn age_of(updated_at: &str, now_ms: i64) -> Age {
    let Some(then) = day_of(updated_at) else {
        return Age::Older;
    };
    let today = now_ms.div_euclid(86_400_000);
    match today - then {
        i64::MIN..=0 => Age::Today,
        1 => Age::Yesterday,
        2..=7 => Age::Week,
        8..=30 => Age::Month,
        _ => Age::Older,
    }
}

/// The calendar date (`2026-12-06`, UTC) of a time in milliseconds since 1970.
#[must_use]
pub fn date_of(now_ms: i64) -> String {
    let z = now_ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
