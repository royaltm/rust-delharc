//! # **LHA** header and related types.
#[cfg(feature = "std")]
use std::path::{PathBuf, MAIN_SEPARATOR};
#[cfg(feature = "std")]
use std::borrow::Cow;
#[cfg(not(feature = "std"))]
use alloc::{boxed::Box, string::String, borrow::Cow};
use chrono::{LocalResult, prelude::*};

mod compression;
mod ostype;
mod msdos;
mod parser;
mod timestamp;

use parser::ext::*;

pub use msdos::*;
pub use compression::*;
pub use ostype::*;
pub use parser::*;
pub use timestamp::*;

/// Semi-parsed LHA header.
#[derive(Debug, Clone)]
pub struct LhaHeader {
    /// Header level: 0, 1, 2 or 3.
    pub level: u8,
    /// Raw compression identifier.
    pub compression: [u8;5],
    /// Compressed file size.
    pub compressed_size: u64,
    /// Original file size.
    pub original_size: u64,
    /// A raw filename for level 1 or 0 headers, might be empty. Always being empty for levels 2 or 3.
    ///
    /// In this instance the filename is stored in extra headers.
    pub filename: Box<[u8]>,
    /// MS-DOS attributes.
    pub msdos_attrs: MsDosAttrs,
    /// File's last modified date, format depends on the header level.
    ///
    /// * Level 0 and 1 - MS-DOS format (no time zone).
    /// * Level 2 and 3 - Unix timestamp (UTC).
    ///
    /// The "last modified" timestamp can also be found in the extended area and extra headers, as well as
    /// other kinds of timestamps (- last access, created).
    pub last_modified: u32,
    /// A raw OS-TYPE.
    pub os_type: u8,
    /// Uncompressed file's CRC-16.
    pub file_crc: u16,
    /// An extended area as raw bytes.
    pub extended_area: Box<[u8]>,
    /// The size of the first extra header.
    pub first_header_len: u32,
    /// The extra headers' data.
    pub extra_headers: Box<[u8]>,
}

impl Default for LhaHeader {
    fn default() -> Self {
        LhaHeader {
            level: 0,
            compression: [0;5],
            compressed_size: 0,
            original_size: 0,
            filename: Box::new([]),
            msdos_attrs: MsDosAttrs::ARCHIVE,
            last_modified: 0,
            os_type: 0,
            file_crc: 0,
            extended_area: Box::new([]),
            first_header_len: 0,
            extra_headers: Box::new([]),
        }
    }
}

impl LhaHeader {
    /// Return whether the archive is an empty directory or a symbolic link.
    pub fn is_directory(&self) -> bool {
        self.compression_method().ok()
            .filter(CompressionMethod::is_directory)
            .is_some()
    }
    /// Attempt to parse the `os_type` field and return the `OsType` enum on success.
    pub fn parse_os_type(&self) -> Result<OsType, UnrecognizedOsType> {
        OsType::try_from(self.os_type)
    }
    /// Attempt to parse the extended area, extra headers and as a last resort the `last_modified` field
    /// taking into account the header level, and on success return an instance of [`DateTime<Utc>`][DateTime]
    /// or a [NaiveDateTime] wrapped in an `TimestampResult` enum.
    pub fn parse_last_modified(&self) -> TimestampResult {
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_UNIX_TIME, data @ ..] => {
                    if let Some(ts) = data.get(0..4).and_then(read_u32) {
                        return Utc.timestamp_opt(ts as i64, 0).into()
                    }
                }
                [EXT_HEADER_MSDOS_TIME, data @ ..] if data.len() == 24 => {
                    if let Some(mtime) = read_u64(&data[8..16]) {
                        return parse_win_filetime(mtime).into()
                    }
                }
                _ => {}
            }
        }
        if self.level < 2 {
            match self.parse_os_type() {
                Ok(OsType::Unix)|Ok(OsType::Osk) => {
                    if let Some(ts) = self.extended_area.get(1..5).and_then(read_u32) {
                        return Utc.timestamp_opt(ts as i64, 0).into()
                    }
                }
                _ => {}
            }
            parse_msdos_datetime(self.last_modified).into()
        }
        else {
            Utc.timestamp_opt(self.last_modified as i64, 0).into()
        }
    }
    /// Attempt to parse the `compression` method field and return the `CompressionMethod` enum on success.
    pub fn compression_method(&self) -> Result<CompressionMethod, UnrecognizedCompressionMethod> {
        CompressionMethod::try_from(&self.compression)
    }
    /// Attempt to parse the `filename` field and search extended data for the directory and an
    /// alternative file name and return a `PathBuf`.
    ///
    /// The method converts all non-ASCII or control characters to `%xx` sequences and all system
    /// specific directory separator characters to `_` in file names.
    ///
    /// Malicious path components, like `..`, `.` or `//` are stripped from the path names.
    ///
    /// # Notes
    /// * If the path name could not be found the returned `PathBuf` will be empty.
    /// * Some filesystems may still reject the file or path names if path names include some forbidden
    ///   characters, e.g. `?` or `*` in `Windows`.
    /// * This method makes its best effort to return a non-absolute path name, however it is not guaranteed,
    ///   so make sure the path is not absolute before creating a file or a directory.
    /// * If the archive OS is [OsType::Amiga] the file name parsing terminates before the `nul` character.
    ///
    /// # `no_std`
    ///
    /// This method is only available with `std` feature enabled.
    #[cfg(feature = "std")]
    pub fn parse_pathname(&self) -> PathBuf {
        parse_pathname_with_sep(self, MAIN_SEPARATOR).into()
    }
    /// Attempt to parse the `filename` field and search extended data for the directory and an
    /// alternative file name and return a `String` with a possible path to a `filename`,
    /// separated by '`/`' characters.
    /// 
    /// This method is like [`LhaHeader::parse_pathname`] but will return a `String` instead of
    /// `PathBuf` and can be used without `std` feature enabled.
    pub fn parse_pathname_to_str(&self) -> String {
        parse_pathname_with_sep(self, '/')
    }
    /// Attempts to find and return the file comment field in extended header data.
    ///
    /// The routine converts all non-ASCII or control characters to `%xx` sequences.
    ///
    /// # Notes
    /// Some archives made on [OsType::Amiga] can have a comment embedded in the filename field
    /// after the `nul` character. If the comment could not be found in extended data, an attempt
    /// is made to extract the comment from the filename if the archive OS supports it.
    pub fn parse_comment(&self) -> Option<Cow<'_, str>> {
        let mut raw_filename = &self.filename[..];
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_FILENAME, data @ ..] => {
                    raw_filename = data;
                },
                [EXT_HEADER_COMMENT, data @ ..] => {
                    let comment = parse_str_nilterm(data, false, true);
                    if !comment.is_empty() {
                        return Some(comment)
                    }
                }
                _ => {}
            }
        }
        if self.parse_os_type() == Ok(OsType::Amiga) {
            split_data_at_nil_or_end(raw_filename)
            .1
            .map(|data| parse_str_nilterm(data, false, true))
        }
        else {
            None
        }
    }
}

fn parse_pathname_with_sep(lha_head: &LhaHeader, separator: char) -> String {
    let mut path = String::new();
    let mut filename = Cow::Borrowed(""); /* extra header filename */
    let nilterm = lha_head.parse_os_type() == Ok(OsType::Amiga);
    for header in lha_head.iter_extra() {
        match header {
            [EXT_HEADER_FILENAME, data @ ..] => {
                filename = parse_str_nilterm(data, nilterm, false);
            },
            [EXT_HEADER_PATH, data @ ..] => {
                parse_pathname_append(separator, data, &mut path);
            }
            _ => {}
        }
    }
    if filename.is_empty() {
        let data = if nilterm {
            split_data_at_nil_or_end(&lha_head.filename).0
        }
        else {
            &lha_head.filename
        };

        parse_pathname_append(separator, data, &mut path);
    }
    else {
        match filename.as_ref() {
            "."|".." => {} /* ignore malicious file name */
            fname => {
                if !path.is_empty() {
                    path.push(separator);
                }
                path.push_str(fname);
            }
        }
    }
    path
}

/// Returns a `NaiveDateTime` on success from MS-DOS timestamp format.
///
/// ```text
/// bit   24       16        8        0
/// 76543210 76543210 76543210 76543210
/// YYYYYYYM MMMDDDDD hhhhhmmm mmmsssss
/// ```
///
/// | Sym. | Description                                 |
/// |------|---------------------------------------------|
/// | Y    | The year from 1980 (0 = 1980)               |
/// | M    | Month. [1, 12]                              |
/// | D    | Day. [1, 31]                                |
/// | h    | Hour. [0, 23].                              |
/// | m    | Minute. [0, 59].                            |
/// | s    | 2 seconds. [0, 29] (in units of 2 seconds). |
pub fn parse_msdos_datetime(ts: u32) -> Option<NaiveDateTime> {
    let sec = ts << 1 & 0x3e;
    let min = ts >> 5 & 0x3f;
    let hour = ts >> 11 & 0x1f;
    let day = ts >> 16 & 0x1f;
    let mon = ts >> 21 & 0xf;
    let year = 1980 + (ts >> 25 & 0x7f) as i32;
    NaiveDate::from_ymd_opt(year, mon, day).and_then(|d| d.and_hms_opt(hour, min, sec))
}

/// Returns a `DateTime<Utc>` on success from Windows [FILETIME] format.
///
/// [FILETIME]: https://docs.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
pub fn parse_win_filetime(filetime: u64) -> LocalResult<DateTime<Utc>> {
    if let Some(ft) = i64::try_from(filetime).ok().and_then(|ft|
                        ft.checked_sub(116_444_736_000_000_000))
    {
        let secs = ft / 10_000_000;
        let nanos = (ft % 10_000_000) as u32 * 100;
        return Utc.timestamp_opt(secs, nanos)
    }
    LocalResult::None
}

#[cfg(feature = "std")]
#[cfg(test)]
mod tests {
    use super::*;

    fn set_extra_headers(header: &mut LhaHeader, ext_headers: &[(u8, &[u8])]) {
        let mut ext = Vec::new();
        let mut first_header_len = 0;
        for &(id, data) in ext_headers {
            let header_len = u16::try_from(data.len().checked_add(3).unwrap()).unwrap();
            if first_header_len == 0 {
                first_header_len = header_len;
            }
            else {
                ext.extend(header_len.to_le_bytes());
            }
            ext.push(id);
            ext.extend(data);
        }
        if !ext_headers.is_empty() {
            ext.extend([0, 0]);
        }
        header.extra_headers = ext.into_boxed_slice();
        header.first_header_len = first_header_len.into();
    }

    #[test]
    fn header_pathname_is_consistent() {
        let mut header = LhaHeader {
            level: 1,
            compression: *b"-lh0-",
            compressed_size: 0,
            original_size: 0,
            .. Default::default()
        };
        let mut expected = String::new();
        expected.push_str("prefix");
        expected.push(std::path::MAIN_SEPARATOR);
        expected.push_str("E:evil.txt");
        let expected = expected;
        const TEST1_FILENAMES: &[&[u8]] = &[br"prefix\E:evil.txt", br"\prefix\E:evil.txt"];
        for &filename in TEST1_FILENAMES {
            header.filename = Box::from(filename);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_str(), r"prefix/E:evil.txt".to_string());
        }
        const TEST1_HEADERS: &[[(u8, &[u8]);2]] = &[
            [(EXT_HEADER_FILENAME, b"E:evil.txt"), (EXT_HEADER_PATH, b"prefix")],
            [(EXT_HEADER_FILENAME, b"E:evil.txt"), (EXT_HEADER_PATH, b"prefix\xFF")],
            [(EXT_HEADER_FILENAME, b"E:evil.txt"), (EXT_HEADER_PATH, b"\xFFprefix")],
            [(EXT_HEADER_FILENAME, b"E:evil.txt"), (EXT_HEADER_PATH, b"\xFFprefix\xFF")],
        ];
        header.filename = Box::new([]);
        for &[a, b] in TEST1_HEADERS {
            set_extra_headers(&mut header, &[a, b]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil.txt");
            set_extra_headers(&mut header, &[b, a]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil.txt");
        }

        let expected = "prefix";
        set_extra_headers(&mut header, &[]);
        const TEST2_FILENAMES: &[&[u8]] = &[br"\prefix\", br"prefix\", br"/prefix/", br"prefix/",
                                            br"\prefix", br"/prefix", br"prefix",
                                            br"\prefix\.", br"prefix\.", br"\prefix\..", br"prefix\..",
                                            br"/prefix/.", br"prefix/.", br"/prefix/..", br"prefix/.."];
        for &filename in TEST2_FILENAMES {
            header.filename = Box::from(filename);
            assert_eq!(header.parse_pathname().to_str().unwrap(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
        }
        const TEST2_HEADERS: &[[(u8, &[u8]);2]] = &[
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"prefix")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"\xFFprefix")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"prefix\xFF")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"\xFFprefix\xFF")],
            [(EXT_HEADER_FILENAME, b".."), (EXT_HEADER_PATH, b"prefix")],
            [(EXT_HEADER_FILENAME, b"."), (EXT_HEADER_PATH, b"prefix")],
            [(EXT_HEADER_FILENAME, b".."), (EXT_HEADER_PATH, b"\xFFprefix\xFF")],
            [(EXT_HEADER_FILENAME, b"."), (EXT_HEADER_PATH, b"\xFFprefix\xFF")],
            [(EXT_HEADER_FILENAME, b".."), (EXT_HEADER_PATH, b"prefix\xFF")],
            [(EXT_HEADER_FILENAME, b"."), (EXT_HEADER_PATH, b"prefix\xFF")],
            [(EXT_HEADER_FILENAME, b".."), (EXT_HEADER_PATH, b"\xFFprefix")],
            [(EXT_HEADER_FILENAME, b"."), (EXT_HEADER_PATH, b"\xFFprefix")],
        ];
        header.filename = Box::new([]);
        for &[a, b] in TEST2_HEADERS {
            set_extra_headers(&mut header, &[a, b]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
            set_extra_headers(&mut header, &[b, a]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
        }
    }
}
