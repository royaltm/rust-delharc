use core::fmt;
use jiff::{Timestamp, civil, tz::TimeZone};

/// The result of parsing an archive entry's timestamp.
///
/// Depending on the timestamp format used in the archive, the parsed
/// value may represent either a civil date and time without time zone
/// information or an absolute instant.
///
/// This type preserves that distinction, allowing the caller to decide
/// how to interpret timestamps that lack time zone information.
///
/// See [`LhaHeader::parse_last_modified`](super::LhaHeader::parse_last_modified).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum TimestampResult {
    /// No valid timestamp is available.
    #[default]
    None,
    /// A civil date and time without time zone information.
    Naive(civil::DateTime),
    /// An absolute instant represented by a UTC timestamp.
    Utc(Timestamp),
}

impl TimestampResult {
    /// Returns `true` if the value is [`Self::None`].
    pub const fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    /// Returns `true` if the value is [`Self::Naive`].
    pub const fn is_naive(&self) -> bool {
        matches!(self, Self::Naive(..))
    }

    /// Returns `true` if the value is [`Self::Utc`].
    pub const fn is_utc(&self) -> bool {
        matches!(self, Self::Utc(..))
    }

    /// Returns the timestamp as a civil date and time.
    ///
    /// A [`Self::Naive`] value is returned unchanged, whereas a
    /// [`Self::Utc`] value is converted to a civil date and time in UTC.
    ///
    /// Returns `None` if the value is [`Self::None`].
    pub fn to_naive_utc(&self) -> Option<civil::DateTime> {
        self.to_naive_zoned(TimeZone::UTC)
    }

    /// Returns the timestamp as a civil date and time.
    ///
    /// A [`Self::Naive`] value is returned unchanged, whereas a
    /// [`Self::Utc`] value is converted to a civil date and time in
    /// the system time zone.
    ///
    /// Returns `None` if the value is [`Self::None`].
    #[cfg(feature = "std")]
    #[cfg_attr(docsrs, doc(cfg(feature = "std")))]
    pub fn to_naive_local(&self) -> Option<civil::DateTime> {
        match self {
            Self::Naive(dt) => Some(*dt),
            Self::Utc(ts) => {
                Some(ts.to_zoned_datetime(TimeZone::system()).datetime())
            }
            Self::None => None,
        }
    }

    /// Returns the timestamp as a civil date and time.
    ///
    /// A [`Self::Naive`] value is returned unchanged, whereas a
    /// [`Self::Utc`] value is converted to a civil date and time
    /// in the specified time zone.
    ///
    /// Returns `None` if the value is [`Self::None`].
    ///
    /// Unlike [`Self::to_zoned`], this method does not interpret
    /// a civil date and time in the specified time zone.
    pub fn to_naive_zoned(&self, tz: TimeZone) -> Option<civil::DateTime> {
        match self {
            Self::Naive(dt) => Some(*dt),
            Self::Utc(ts) => Some(ts.to_zoned_datetime(tz).datetime()),
            Self::None => None,
        }
    }

    /// Returns the timestamp as an absolute instant.
    ///
    /// A [`Self::Utc`] value is returned unchanged, whereas a
    /// [`Self::Naive`] value is interpreted as a civil date and time
    /// in UTC.
    ///
    /// Returns `None` if the value is [`Self::None`] or the civil
    /// date and time cannot be represented as a [`Timestamp`].
    pub fn to_utc(&self) -> Option<Timestamp> {
        match self {
            Self::Naive(dt) => dt
                .to_zoned_datetime(TimeZone::UTC)
                .ok()
                .map(|dt| dt.timestamp()),
            Self::Utc(dt) => Some(*dt),
            _ => None,
        }
    }

    /// Returns the timestamp as a zoned date and time in the system
    /// time zone.
    ///
    /// A [`Self::Naive`] value is interpreted as a civil date and time
    /// in the system time zone, whereas a [`Self::Utc`] value is
    /// converted to that time zone while preserving the absolute instant.
    ///
    /// Ambiguous civil dates and times are resolved using Jiff's
    /// [`Disambiguation::Compatible`](jiff::tz::Disambiguation::Compatible)
    /// strategy.
    ///
    /// When resolving a civil date and time in the system time zone,
    /// the earlier instant is selected during a backward clock
    /// transition, and the civil date and time is shifted forward
    /// by the duration of the gap during a forward clock transition.
    ///
    /// Returns `None` if the value is [`Self::None`] or the civil
    /// date and time cannot be represented as a zoned date and time.
    #[cfg(feature = "std")]
    #[cfg_attr(docsrs, doc(cfg(feature = "std")))]
    pub fn to_local(&self) -> Option<jiff::ZonedDateTime> {
        self.to_zoned(TimeZone::system())
    }

    /// Returns the timestamp as a zoned date and time in the
    /// specified time zone.
    ///
    /// A [`Self::Naive`] value is interpreted in the specified
    /// time zone, whereas a [`Self::Utc`] value is converted to
    /// that time zone while preserving the absolute instant.
    ///
    /// Ambiguous civil dates and times are resolved using Jiff's
    /// default disambiguation strategy.
    ///
    /// Returns `None` if no timestamp is available or the
    /// conversion fails.
    pub fn to_zoned(&self, tz: TimeZone) -> Option<jiff::ZonedDateTime> {
        match self {
            Self::Naive(dt) => dt.to_zoned_datetime(tz).ok(),
            Self::Utc(ts) => Some(ts.to_zoned_datetime(tz)),
            Self::None => None,
        }
    }

    #[cfg(feature = "chrono-compat")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chrono-compat")))]
    /// Converts a [`chrono::NaiveDateTime`] into a [`Self::Naive`] value.
    ///
    /// Returns `None` if the date and time cannot be represented
    /// as a [`civil::DateTime`].
    pub fn from_chrono_naive(dt: chrono::NaiveDateTime) -> Option<Self> {
        use chrono::{Datelike, Timelike};

        let dt = civil::DateTime::new(
            i16::try_from(dt.year()).ok()?,
            i8::try_from(dt.month()).ok()?,
            i8::try_from(dt.day()).ok()?,
            i8::try_from(dt.hour()).ok()?,
            i8::try_from(dt.minute()).ok()?,
            i8::try_from(dt.second()).ok()?,
            i32::try_from(dt.nanosecond()).ok()?,
        )
        .ok()?;
        Some(Self::Naive(dt))
    }

    #[cfg(feature = "chrono-compat")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chrono-compat")))]
    /// Converts a [`chrono::DateTime`] into a [`Self::Utc`] value.
    ///
    /// The original time zone is discarded, but the absolute instant
    /// is preserved.
    ///
    /// Leap second representations are not supported.
    ///
    /// Returns `None` if the date and time cannot be represented
    /// as a [`Timestamp`].
    pub fn from_chrono<Tz: chrono::TimeZone>(dt: chrono::DateTime<Tz>) -> Option<Self> {
        let ts = Timestamp::new(
            dt.timestamp(),
            i32::try_from(dt.timestamp_subsec_nanos()).ok()?,
        )
        .ok()?;
        Some(Self::Utc(ts))
    }

    #[cfg(feature = "chrono-compat")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chrono-compat")))]
    /// Returns the timestamp as a [`chrono::NaiveDateTime`].
    ///
    /// A [`Self::Naive`] value is converted directly, whereas a
    /// [`Self::Utc`] value is first converted to a civil date and
    /// time in UTC.
    ///
    /// Returns `None` if the value is [`Self::None`] or the
    /// conversion fails.
    ///
    /// See also [`Self::to_naive_utc`].
    pub fn to_chrono_naive_utc(&self) -> Option<chrono::NaiveDateTime> {
        let dt = self.to_naive_utc()?;
        let year = i32::from(dt.year());
        let month = u32::try_from(dt.month()).ok()?;
        let day = u32::try_from(dt.day()).ok()?;
        let hour = u32::try_from(dt.hour()).ok()?;
        let minute = u32::try_from(dt.minute()).ok()?;
        let second = u32::try_from(dt.second()).ok()?;
        let nanos = u32::try_from(dt.subsec_nanosecond()).ok()?;
        chrono::NaiveDate::from_ymd_opt(year, month, day)?
            .and_hms_nano_opt(hour, minute, second, nanos)
    }

    #[cfg(feature = "chrono-compat")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chrono-compat")))]
    /// Returns the timestamp as a [`chrono::DateTime`] in UTC.
    ///
    /// A [`Self::Naive`] value is interpreted as a civil date and
    /// time in UTC, whereas a [`Self::Utc`] value is converted
    /// directly, preserving the absolute instant.
    ///
    /// Returns `None` if the value is [`Self::None`] or the
    /// conversion fails.
    ///
    /// See also [`Self::to_utc`].
    pub fn to_chrono_utc(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        use chrono::TimeZone;

        let ts = self.to_utc()?;
        let mut secs = ts.as_second();
        let mut nanos = ts.subsec_nanosecond();

        if nanos < 0 {
            secs -= 1;
            nanos += 1_000_000_000;
        }

        chrono::Utc.timestamp_opt(secs, nanos as u32).single()
    }
}

/// Formats the timestamp as a human-readable date and time.
///
/// The date and time are formatted as `YYYY-MM-DD HH:MM:SS`.
///
/// Fractional seconds, when nonzero, are appended using three,
/// six, or nine decimal digits, depending on the precision
/// required to represent the value without loss.
///
/// A [`Self::Utc`] value is formatted in UTC with a trailing
/// ` UTC` suffix. A [`Self::Naive`] value is formatted without
/// a time zone suffix.
///
/// A [`Self::None`] value is formatted as `-`.
///
/// # Note
///
/// This representation is intended for display rather than
/// serialization.
impl fmt::Display for TimestampResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => "-".fmt(f),
            Self::Naive(dt) => fmt_civil(f, *dt, false),
            Self::Utc(dt) => {
                fmt_civil(f, dt.to_zoned_datetime(TimeZone::UTC).datetime(), true)
            }
        }
    }
}

fn fmt_civil(f: &mut fmt::Formatter<'_>, dt: civil::DateTime, utc: bool) -> fmt::Result {
    write!(
        f,
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        dt.second()
    )?;
    let nanos = dt.subsec_nanosecond();
    if nanos != 0 {
        if nanos % 1_000_000 == 0 {
            write!(f, ".{:03}", nanos / 1_000_000)?;
        } else if nanos % 1_000 == 0 {
            write!(f, ".{:06}", nanos / 1_000)?;
        } else {
            write!(f, ".{:09}", nanos)?;
        }
    }
    if utc {
        write!(f, " UTC")?;
    }
    Ok(())
}

/// Converts a civil date and time into a [`Self::Naive`] value.
impl From<civil::DateTime> for TimestampResult {
    fn from(dt: civil::DateTime) -> Self {
        Self::Naive(dt)
    }
}

/// Converts an absolute timestamp into a [`Self::Utc`] value.
impl From<Timestamp> for TimestampResult {
    fn from(dt: Timestamp) -> Self {
        Self::Utc(dt)
    }
}

/// Converts a zoned date and time into a [`Self::Utc`] value.
///
/// The time zone is discarded, but the absolute instant is
/// preserved.
impl From<jiff::ZonedDateTime> for TimestampResult {
    fn from(dt: jiff::ZonedDateTime) -> Self {
        Self::Utc(dt.timestamp())
    }
}

/// Converts an optional civil date and time into a
/// [`Self::Naive`] or [`Self::None`] value.
impl From<Option<civil::DateTime>> for TimestampResult {
    fn from(dt: Option<civil::DateTime>) -> Self {
        match dt {
            Some(dt) => Self::Naive(dt),
            None => Self::None,
        }
    }
}

/// Converts an optional absolute timestamp into a
/// [`Self::Utc`] or [`Self::None`] value.
impl From<Option<Timestamp>> for TimestampResult {
    fn from(dt: Option<Timestamp>) -> Self {
        match dt {
            Some(dt) => Self::Utc(dt),
            None => Self::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::{parse_msdos_datetime, parse_win_filetime};
    #[cfg(not(feature = "std"))]
    use alloc::string::ToString;

    fn civil_datetime(
        year: i16,
        month: i8,
        day: i8,
        hour: i8,
        minute: i8,
        second: i8,
        nanos: i32,
    ) -> civil::DateTime {
        civil::DateTime::new(year, month, day, hour, minute, second, nanos).unwrap()
    }

    fn utc_timestamp(
        year: i16,
        month: i8,
        day: i8,
        hour: i8,
        minute: i8,
        second: i8,
        nanos: i32,
    ) -> Timestamp {
        civil_datetime(year, month, day, hour, minute, second, nanos)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
    }

    #[test]
    fn timestamp_works() {
        assert!(parse_msdos_datetime(0).is_none());
        assert!(parse_msdos_datetime(u32::MAX).is_none());
        assert_eq!(
            parse_msdos_datetime(0b00000000_00100001_00000000_00000000),
            Some(civil_datetime(1980, 1, 1, 0, 0, 0, 0))
        );
        assert_eq!(
            parse_msdos_datetime(0b11111111_10011111_10111111_01111101),
            Some(civil_datetime(2107, 12, 31, 23, 59, 58, 0))
        );
        assert_eq!(
            parse_win_filetime(0),
            Some(utc_timestamp(1601, 1, 1, 0, 0, 0, 0))
        );
        assert_eq!(
            parse_win_filetime(116_444_736_012_345_678),
            Some(Timestamp::new(1, 234_567_800).unwrap())
        );
        assert!(parse_win_filetime(u64::MAX / 2).is_none());
        assert!(parse_win_filetime(u64::MAX).is_none());

        const UNIX_EPOCH: u64 = 116_444_736_000_000_000;

        // Exactly at the Unix epoch.
        assert_eq!(
            parse_win_filetime(UNIX_EPOCH),
            Some(Timestamp::new(0, 0).unwrap())
        );

        // 100 nanoseconds before the Unix epoch.
        // Regression test for negative fractional seconds.
        assert_eq!(
            parse_win_filetime(UNIX_EPOCH - 1),
            Some(Timestamp::new(0, -100).unwrap())
        );

        // 100 nanoseconds after the Unix epoch.
        assert_eq!(
            parse_win_filetime(UNIX_EPOCH + 1),
            Some(Timestamp::new(0, 100).unwrap())
        );

        // One and a half seconds before the Unix epoch.
        assert_eq!(
            parse_win_filetime(UNIX_EPOCH - 15_000_000),
            Some(Timestamp::new(-1, -500_000_000).unwrap())
        );

        // The FILETIME epoch.
        assert_eq!(
            parse_win_filetime(0),
            Some(Timestamp::new(-11_644_473_600, 0).unwrap())
        );

        let result: TimestampResult = parse_msdos_datetime(0).into();
        assert!(result.is_none());
        assert!(!result.is_naive());
        assert!(!result.is_utc());
        assert!(result.to_utc().is_none());
        assert!(result.to_naive_utc().is_none());
        #[cfg(feature = "std")]
        assert!(result.to_naive_local().is_none());
        #[cfg(feature = "std")]
        assert!(result.to_local().is_none());
        assert_eq!(result.to_string().as_str(), "-");
        let result: TimestampResult = parse_win_filetime(u64::MAX).into();
        assert!(result.is_none());
        assert!(!result.is_naive());
        assert!(!result.is_utc());
        assert!(result.to_utc().is_none());
        assert!(result.to_naive_utc().is_none());
        #[cfg(feature = "std")]
        assert!(result.to_naive_local().is_none());
        #[cfg(feature = "std")]
        assert!(result.to_local().is_none());
        assert_eq!(result.to_string().as_str(), "-");
        let result: TimestampResult =
            parse_msdos_datetime(0b00000000_00100001_00000000_00000000).into();
        assert!(!result.is_none());
        assert!(result.is_naive());
        assert!(!result.is_utc());
        assert!(result.to_utc().is_some());
        assert!(result.to_naive_utc().is_some());
        #[cfg(feature = "std")]
        assert!(result.to_naive_local().is_some());
        #[cfg(feature = "std")]
        assert!(result.to_local().is_some());
        assert_eq!(
            result.to_utc().unwrap(),
            utc_timestamp(1980, 1, 1, 0, 0, 0, 0)
        );
        assert_eq!(result.to_string().as_str(), "1980-01-01 00:00:00");
        let result: TimestampResult = parse_msdos_datetime(0b11111111_10011111_10111111_01111101)
            .unwrap()
            .into();
        assert!(!result.is_none());
        assert!(result.is_naive());
        assert!(!result.is_utc());
        assert_eq!(
            result.to_utc().unwrap(),
            utc_timestamp(2107, 12, 31, 23, 59, 58, 0)
        );
        assert_eq!(result.to_string().as_str(), "2107-12-31 23:59:58");
        let result: TimestampResult = parse_win_filetime(116_444_736_000_000_000).into();
        assert!(!result.is_none());
        assert!(!result.is_naive());
        assert!(result.is_utc());
        assert!(result.to_utc().is_some());
        assert!(result.to_naive_utc().is_some());
        #[cfg(feature = "std")]
        assert!(result.to_naive_local().is_some());
        #[cfg(feature = "std")]
        assert!(result.to_local().is_some());
        assert_eq!(
            result.to_utc().unwrap(),
            utc_timestamp(1970, 1, 1, 0, 0, 0, 0)
        );
        assert_eq!(result.to_string().as_str(), "1970-01-01 00:00:00 UTC");
    }

    #[test]
    fn timestamp_from_works() {
        let dt = civil_datetime(2024, 1, 2, 3, 4, 5, 0);
        let ts = utc_timestamp(2024, 1, 2, 3, 4, 5, 0);

        let result = TimestampResult::from(ts);
        assert_eq!(result.to_utc(), Some(ts));

        let zoned = dt.to_zoned_datetime(TimeZone::UTC).unwrap();
        let result = TimestampResult::from(zoned);
        assert_eq!(result.to_utc(), Some(ts));
    }

    #[test]
    fn timestamp_fractional_display_works() {
        for (nanos, expected) in [
            (120_000_000, "2024-01-02 03:04:05.120"),
            (123_400_000, "2024-01-02 03:04:05.123400"),
            (123_456_789, "2024-01-02 03:04:05.123456789"),
        ] {
            let result = TimestampResult::Naive(civil_datetime(2024, 1, 2, 3, 4, 5, nanos));
            assert_eq!(result.to_string(), expected);
        }
    }

    #[test]
    fn timestamp_fmt_error_works() {
        use core::fmt::Write as _;

        struct FailingWriter;
        impl fmt::Write for FailingWriter {
            fn write_str(&mut self, _s: &str) -> fmt::Result {
                Err(fmt::Error)
            }
        }

        let result = TimestampResult::Naive(civil_datetime(2024, 1, 2, 3, 4, 5, 0));
        let mut writer = FailingWriter;
        assert!(write!(&mut writer, "{}", result).is_err());
    }

    #[cfg(feature = "chrono-compat")]
    #[test]
    fn chrono_compat_works() {
        use chrono::TimeZone;

        let naive = chrono::NaiveDate::from_ymd_opt(1980, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        let result = TimestampResult::from_chrono_naive(naive).unwrap();
        assert_eq!(result.to_chrono_naive_utc(), Some(naive));

        let utc = chrono::Utc.with_ymd_and_hms(1970, 1, 1, 0, 0, 0).unwrap();
        let result = TimestampResult::from_chrono(utc).unwrap();
        assert_eq!(result.to_chrono_utc(), Some(utc));

        let out_of_range = chrono::NaiveDate::from_ymd_opt(10_000, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        assert!(TimestampResult::from_chrono_naive(out_of_range).is_none());

        let out_of_range = chrono::Utc.with_ymd_and_hms(10_000, 1, 1, 0, 0, 0).unwrap();
        assert!(TimestampResult::from_chrono(out_of_range).is_none());

        let ts = Timestamp::new(0, -100).unwrap();
        let dt = chrono::Utc
            .timestamp_opt(-1, 999_999_900)
            .single()
            .unwrap();

        let result = TimestampResult::from(ts);

        assert_eq!(result.to_chrono_utc(), Some(dt));
        assert_eq!(TimestampResult::from_chrono(dt), Some(result));
    }

    #[test]
    fn to_naive_zoned_works() {
        use jiff::tz::offset;

        let tz = offset(2).to_time_zone();
        let dt = civil::datetime(2024, 1, 2, 12, 30, 45, 0);

        // A civil date and time must remain unchanged.
        let naive = TimestampResult::Naive(dt);
        assert_eq!(naive.to_naive_zoned(tz.clone()), Some(dt));

        // An absolute instant must be converted to the specified time zone.
        let ts = dt.to_zoned_datetime(TimeZone::UTC).unwrap().timestamp();
        let utc = TimestampResult::Utc(ts);

        assert_eq!(
            utc.to_naive_zoned(tz.clone()),
            Some(civil::datetime(2024, 1, 2, 14, 30, 45, 0))
        );

        // A missing timestamp must remain missing.
        assert_eq!(TimestampResult::None.to_naive_zoned(tz), None);
    }

    #[test]
    fn to_zoned_works() {
        use jiff::tz::offset;

        let tz = offset(2).to_time_zone();
        let dt = civil::datetime(2024, 1, 2, 12, 30, 45, 0);

        // A civil date and time must be interpreted in the specified zone.
        let naive = TimestampResult::Naive(dt);
        let zoned = naive.to_zoned(tz.clone()).unwrap();

        assert_eq!(zoned.datetime(), dt);
        assert_eq!(
            zoned.timestamp(),
            Timestamp::new(1_704_191_445, 0).unwrap()
        );

        // Converting an absolute instant must preserve that instant.
        let ts = dt.to_zoned_datetime(TimeZone::UTC).unwrap().timestamp();
        let utc = TimestampResult::Utc(ts);
        let zoned = utc.to_zoned(tz.clone()).unwrap();

        assert_eq!(zoned.timestamp(), ts);
        assert_eq!(
            zoned.datetime(),
            civil::datetime(2024, 1, 2, 14, 30, 45, 0)
        );

        assert!(TimestampResult::None.to_zoned(tz).is_none());
    }

    #[test]
    fn to_naive_zoned_date_boundary_works() {
        use jiff::tz::offset;

        let ts: Timestamp = "2024-01-01T23:30:00.123456789Z"
            .parse()
            .unwrap();

        let result = TimestampResult::Utc(ts);

        assert_eq!(
            result.to_naive_zoned(offset(2).to_time_zone()),
            Some(civil::datetime(
                2024, 1, 2, 1, 30, 0, 123_456_789
            ))
        );

        assert_eq!(
            result.to_naive_zoned(offset(-5).to_time_zone()),
            Some(civil::datetime(
                2024, 1, 1, 18, 30, 0, 123_456_789
            ))
        );
    }

    #[test]
    fn zoned_dst_gap_works() {
        let tz = TimeZone::posix(
            "CET-1CEST,M3.5.0/2,M10.5.0/3"
        ).unwrap();

        let dt = civil::datetime(2024, 3, 31, 2, 30, 0, 0);
        let result = TimestampResult::Naive(dt);

        assert_eq!(result.to_naive_zoned(tz.clone()), Some(dt));

        let zoned = result.to_zoned(tz).unwrap();

        assert_eq!(
            zoned.datetime(),
            civil::datetime(2024, 3, 31, 3, 30, 0, 0)
        );

        assert_eq!(
            zoned.timestamp(),
            "2024-03-31T01:30:00Z".parse::<Timestamp>().unwrap()
        );
    }

    #[test]
    fn zoned_dst_fold_works() {
        let tz = TimeZone::posix(
            "CET-1CEST,M3.5.0/2,M10.5.0/3"
        ).unwrap();

        let dt = civil::datetime(2024, 10, 27, 2, 30, 0, 0);
        let result = TimestampResult::Naive(dt);

        assert_eq!(result.to_naive_zoned(tz.clone()), Some(dt));

        let zoned = result.to_zoned(tz).unwrap();

        assert_eq!(zoned.datetime(), dt);

        assert_eq!(
            zoned.timestamp(),
            "2024-10-27T00:30:00Z".parse::<Timestamp>().unwrap()
        );
    }

    #[cfg(feature = "std")]
    #[test]
    fn to_naive_local_works() {
        let dt = civil::datetime(2024, 1, 2, 12, 30, 45, 0);

        let naive = TimestampResult::Naive(dt);
        assert_eq!(naive.to_naive_local(), Some(dt));

        let ts: Timestamp = "2024-01-02T12:30:45Z".parse().unwrap();
        let utc = TimestampResult::Utc(ts);

        let expected = ts
            .to_zoned_datetime(TimeZone::system())
            .datetime();

        assert_eq!(utc.to_naive_local(), Some(expected));

        assert_eq!(TimestampResult::None.to_naive_local(), None);
    }
}
