use core::fmt;
use jiff::{Timestamp, civil, tz::TimeZone};

/// The type returned when parsing last modified timestamp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TimestampResult {
    /// The timestamp could not be parsed
    None,
    /// The timestamp value lacks the information about the time zone
    Naive(civil::DateTime),
    /// The timestamp value in the UTC time zone
    Utc(Timestamp),
}

impl TimestampResult {
    /// Return whether the timestamp could not be parsed due to invalid data
    pub fn is_none(&self) -> bool {
        if let TimestampResult::None = self {
            return true;
        }
        false
    }
    /// Return whether the parsed timestamp lacks the information about the
    /// time zone
    pub fn is_naive(&self) -> bool {
        if let TimestampResult::Naive(..) = self {
            return true;
        }
        false
    }
    /// Return whether the parsed timestamp has the information about the
    /// time zone
    pub fn is_utc(&self) -> bool {
        if let TimestampResult::Utc(..) = self {
            return true;
        }
        false
    }

    /// Return a content of the [`Self::Naive`] date and time variant or
    /// [`Self::Utc`] variant converted to naive date time object in the UTC
    /// time zone
    pub fn to_naive_utc(&self) -> Option<civil::DateTime> {
        match self {
            TimestampResult::Naive(dt) => Some(*dt),
            TimestampResult::Utc(dt) => Some(dt.to_zoned_datetime(TimeZone::UTC).datetime()),
            _ => None,
        }
    }

    /// Return a content of the [`Self::Naive`] date and time variant or
    /// [`Self::Utc`] variant converted to naive date time object in the local
    /// time zone
    pub fn to_naive_local(&self) -> Option<civil::DateTime> {
        match self {
            TimestampResult::Naive(dt) => Some(*dt),
            TimestampResult::Utc(dt) => Some(dt.to_zoned_datetime(TimeZone::UTC).datetime()),
            _ => None,
        }
    }

    /// Return a content of the [`Self::Utc`] date and time variant or
    /// [`Self::Naive`] variant converted to the date time object in the UTC
    /// time zone
    pub fn to_utc(&self) -> Option<Timestamp> {
        match self {
            TimestampResult::Naive(dt) => dt
                .to_zoned_datetime(TimeZone::UTC)
                .ok()
                .map(|dt| dt.timestamp()),
            TimestampResult::Utc(dt) => Some(*dt),
            _ => None,
        }
    }

    #[cfg(feature = "std")]
    #[cfg_attr(docsrs, doc(cfg(feature = "std")))]
    /// Return a content of the [`Self::Utc`] date and time variant or
    /// [`Self::Naive`] variant converted to the date time object in the local
    /// time zone
    pub fn to_local(&self) -> Option<jiff::ZonedDateTime> {
        match self {
            TimestampResult::Naive(dt) => dt.to_zoned_datetime(TimeZone::system()).ok(),
            TimestampResult::Utc(dt) => Some(dt.to_zoned_datetime(TimeZone::system())),
            _ => None,
        }
    }

    #[cfg(feature = "chrono-compat")]
    #[cfg_attr(docsrs, doc(cfg(feature = "chrono-compat")))]
    /// Convert a chrono naive date time, returning `None` when it is outside
    /// jiff's representable range.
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
    /// Convert a chrono date time to a UTC timestamp, returning `None` when
    /// it is outside jiff's representable range.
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
    /// Convert to a chrono naive date time in the UTC time zone.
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
    /// Convert to a chrono date time in the UTC time zone.
    pub fn to_chrono_utc(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        use chrono::TimeZone;

        let ts = self.to_utc()?;
        chrono::Utc
            .timestamp_opt(ts.as_second(), u32::try_from(ts.subsec_nanosecond()).ok()?)
            .single()
    }
}

impl fmt::Display for TimestampResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimestampResult::None => "-".fmt(f),
            TimestampResult::Naive(dt) => fmt_civil(f, *dt, false),
            TimestampResult::Utc(dt) => {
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

impl From<civil::DateTime> for TimestampResult {
    fn from(dt: civil::DateTime) -> Self {
        TimestampResult::Naive(dt)
    }
}

impl From<Timestamp> for TimestampResult {
    fn from(dt: Timestamp) -> Self {
        TimestampResult::Utc(dt)
    }
}

impl From<jiff::ZonedDateTime> for TimestampResult {
    fn from(dt: jiff::ZonedDateTime) -> Self {
        TimestampResult::Utc(dt.timestamp())
    }
}

impl From<Option<civil::DateTime>> for TimestampResult {
    fn from(dt: Option<civil::DateTime>) -> Self {
        match dt {
            Some(dt) => TimestampResult::Naive(dt),
            None => TimestampResult::None,
        }
    }
}

impl From<Option<Timestamp>> for TimestampResult {
    fn from(dt: Option<Timestamp>) -> Self {
        match dt {
            Some(dt) => TimestampResult::Utc(dt),
            None => TimestampResult::None,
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

        let result: TimestampResult = parse_msdos_datetime(0).into();
        assert!(result.is_none());
        assert!(!result.is_naive());
        assert!(!result.is_utc());
        assert!(result.to_utc().is_none());
        assert!(result.to_naive_utc().is_none());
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
    }
}
