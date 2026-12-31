//! # **LHA** header and related types.
#[cfg(feature = "std")]
use std::path::{PathBuf, MAIN_SEPARATOR};
#[cfg(feature = "std")]
use std::borrow::Cow;
#[cfg(not(feature = "std"))]
use alloc::{boxed::Box, string::String, borrow::Cow};
use jiff::{civil, Timestamp};

mod compression;
mod msdos;
mod os_9;
mod ostype;
mod parser;
mod timestamp;
mod unix;

use parser::ext::*;

pub use compression::*;
pub use msdos::*;
pub use os_9::*;
pub use ostype::*;
pub use parser::*;
pub use timestamp::*;
pub use unix::*;

/// An object representing a partially parsed LHA header.
///
/// This object can be obtained from the [`LhaHeader::read`] function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LhaHeader {
    /// Header level: 0, 1, 2 or 3.
    pub level: u8,
    /// Raw compression identifier.
    pub compression: [u8;5],
    /// Compressed file size.
    pub compressed_size: u64,
    /// Original file size.
    pub original_size: u64,
    /// A raw filename for level 1 or 0 headers, might be empty. Always
    /// empty in header levels 2 or 3.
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
    /// The "last modified" timestamp can also be found in the extended area and
    /// extra headers, as well as other kinds of timestamps (last access, created).
    pub last_modified: u32,
    /// A raw OS ID value.
    pub os_type: u8,
    /// Uncompressed file's CRC-16.
    pub file_crc: u16,
    /// An extended area as raw bytes.
    ///
    /// Extended area is only present on header levels 0 and 1.
    ///
    /// The first byte of this area could be the OS ID in level 0 headers.
    ///
    /// It is unknown if this area is used on any level 1 header,
    /// although the header structure allows for this area to exist.
    pub extended_area: Box<[u8]>,
    /// The size of the first extra header.
    ///
    /// The extra headers are only present on header levels 1 and above.
    pub first_header_len: u32,
    /// The extra headers' data.
    ///
    /// The extra headers are only present on header levels 1 and above.
    pub extra_headers: Box<[u8]>,
}

/// This trait is used by [`LhaHeader::append_pathname()`] to determine how to
/// convert file paths.
///
/// # Note
/// For this trait to be implemented soundly `Self::is_separator(Self::SEPARATOR)`
/// must return `true`.
pub trait PathOptions {
    /// The destination separator of path components.
    ///
    /// # Note
    /// `Self::is_separator(Self::SEPARATOR)` must return `true`.
    const SEPARATOR: char = '/';
    /// The character used to replace separator characters found in the
    /// original file name. See [`Self::is_separator()`].
    const REPLACEMENT: char = '_';
    /// The character preceding the forbidden ASCII character encoded
    /// as a hexadecimal code. See [`Self::is_forbidden()`].
    const CODE_PREFIX: char = '%';
    /// Determines whether the character is one of the permitted path
    /// separators for the destination platform.
    ///
    /// When converting path components, including a file name, any character
    /// for which this function returns `true` will be replaced with a
    /// [`Self::REPLACEMENT`] character.
    ///
    /// # Note
    /// `Self::is_separator(Self::SEPARATOR)` must return `true`.
    fn is_separator(c: char) -> bool {
        c == Self::SEPARATOR
    }
    /// Determines whether the ASCII character is forbidden in a path component
    /// on the destination platform.
    ///
    /// When converting path components, including a file name, any character
    /// for which this function returns `true` will be replaced with a
    /// [`Self::CODE_PREFIX`] character followed by the hexadecimal code of the
    /// original character.
    ///
    /// # Note
    /// This function should only check for ASCII codes between `0x20` and not
    /// including `0x7F`. Codes outside of this range are converted by default.
    fn is_forbidden(_c: &u8) -> bool {
        false
    }
}

/// This object implements [`PathOptions`] with '/' as the only path separator,
/// '_' as the separator replacement and '%' as the code prefix. Otherwise, all
/// printable ASCII characters are allowed in path components.
#[derive(Clone, Copy)]
pub struct DefaultPathOptions;

#[cfg(any(unix, windows))]
#[cfg_attr(docsrs, doc(cfg(any(unix, windows))))]
/// This object implements [`PathOptions`] for the current platform.
#[derive(Clone, Copy)]
pub struct PlatformPathOptions;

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
    ///
    /// This function returns `true` if either:
    /// * The compression method is `-lhd-`,
    /// * The compression method is `-lh0-` and the length of file data is `0`
    ///   and either the filename is missing, but the directory is present, or
    ///   a level `0|1` filename ends with a directory separator.
    ///
    /// Otherwise this function returns `false`.
    pub fn is_directory(&self) -> bool {
        self.compression_method().ok()
            .map(|cmp| match cmp {
                CompressionMethod::Lhd => true,
                CompressionMethod::Lh0 if self.original_size == 0 => {
                    let mut has_dir = false;
                    for header in self.iter_extra() {
                        match header {
                            [EXT_HEADER_FILENAME, data @ ..] if !data.is_empty() => {
                                return false
                            }
                            [EXT_HEADER_PATH, data @ ..] if !data.is_empty() => {
                                has_dir = true;
                            }
                            _ => {}
                        }
                    }
                    if let Some(&last) = self.filename.last() {
                        is_dir_separator(last.into())
                    }
                    else {
                        has_dir
                    }
                }
                _ => false
            })
            .unwrap_or(false)
    }
    /// Attempt to parse the `os_type` field and return the `OsType` enum on success.
    ///
    /// Header level 0 doesn't have an OS ID field, but in this instance a first byte of
    /// the extended area, if present, will be parsed as an `os_type` field.
    /// Only UNIX, OS-9 and OS-9/68k will be recognized in this way.
    pub fn parse_os_type(&self) -> Result<OsType, UnrecognizedOsType> {
        if self.level > 0 {
            OsType::try_from(self.os_type)
        }
        else if let Some(&byte) = self.extended_area.first()
            // PMarc stores comment in the extended area
            && !self.compression.starts_with(b"-pm")
        {
            OsType::try_from(byte).map(|os| if matches!(os, OsType::Unix|OsType::Os9|OsType::Osk) {
                os
            }
            else {
                OsType::Generic
            })
        }
        else {
            Ok(OsType::Generic)
        }
    }
    /// Attempt to parse the extra headers, extended area and as a last resort
    /// the `last_modified` field taking into account the header level, and on
    /// success return an instance of [`Timestamp`] or a
    /// [`civil::DateTime`] wrapped in an `TimestampResult` enum.
    pub fn parse_last_modified(&self) -> TimestampResult {
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_UNIX_TIME, data @ ..]
                if let Some(ts) = data.get(0..4).and_then(read_u32) => {
                    return Timestamp::from_second(i64::from(ts)).ok().into()
                }
                [EXT_HEADER_WINDOWS_TIME, data @ ..]
                if data.len() == 24 && let Some(mtime) = read_u64(&data[8..16]) => {
                    return parse_win_filetime(mtime).into()
                }
                _ => {}
            }
        }
        if self.level < 2 {
            // parse leve 0 timestamp from extended area for UNIX and OS-9/68k
            if self.level == 0 &&
               let Ok(OsType::Unix)|Ok(OsType::Osk) = self.parse_os_type() &&
               self.extended_area.len() >= 12 &&
               self.extended_area[1] == 0
            {
                let ts = read_u32(&self.extended_area[2..6]).unwrap();
                return Timestamp::from_second(i64::from(ts)).ok().into()
            }
            parse_msdos_datetime(self.last_modified).into()
        }
        else {
            Timestamp::from_second(i64::from(self.last_modified)).ok().into()
        }
    }
    /// Attempt to parse the `compression` method field and return the `CompressionMethod` enum on success.
    pub fn compression_method(&self) -> Result<CompressionMethod, UnrecognizedCompressionMethod> {
        CompressionMethod::try_from(&self.compression)
    }
    /// Search for the "directory" and a "file name" extra headers or parse the
    /// [`LhaHeader::filename`] field and return a complete path to the file or
    /// a directory, using separators depending on the current platform.
    ///
    /// This function converts all non-ASCII or control characters to "`%xx`"
    /// sequences and all system specific directory separator characters to "`_`"
    /// in file names.
    ///
    /// Malicious path components, like `..`, `.` or repeated separators (`//`)
    /// are stripped from the path names.
    ///
    /// The returned path will end with the directory separator if either:
    /// * the [`LhaHeader::filename`] field is empty, and the "file name" extra
    ///   header is missing or empty, but there exists a non-empty "directory"
    ///   header,
    /// * the [`LhaHeader::filename`] field is non-empty and ends with a
    ///   separator and the "file name" extra header is missing or empty.
    ///
    /// This may indicate that the entry was intended as a directory, but other
    /// fields, like the size and compression field should also be consulted
    /// before making decision on the type of this entry.
    ///
    /// # Notes
    ///
    /// * If the path name could not be found the returned `PathBuf` will be empty.
    /// * This method makes its best effort to return non-absolute path names,
    ///   however it is not guaranteed. See [Security](#security) before using
    ///   the path to create a file or a directory.
    /// * If the archive OS is [`OsType::Amiga`] or is level 0 header the file
    ///   name parsing terminates before the first `nul` character.
    /// * On `Windows` each `:` character is converted to `_` and any illegal
    ///   (`?*<>"|`) character is converted to a "`%xx`" sequence.
    ///
    /// To check if the [`Path`] ends with a directory separator, call
    /// [`Path::has_trailing_sep()`] or you can polyfill the function until
    /// it's going to be stabilized with:
    ///
    /// ```
    /// use std::path::{Path, PathBuf, MAIN_SEPARATOR_STR};
    /// fn has_trailing_sep(path: &Path) -> bool {
    ///     path.as_os_str().as_encoded_bytes().last()
    ///         .is_some_and(|&s| s == std::path::MAIN_SEPARATOR_STR.as_bytes()[0])
    /// }
    /// let mut path = PathBuf::new();
    /// assert!(!has_trailing_sep(&path));
    /// path.push("foo");
    /// assert!(!has_trailing_sep(&path));
    /// path.push("");
    /// assert!(has_trailing_sep(&path));
    /// ```
    ///
    /// # Security
    ///
    /// The returned path comes from the archive and should not be trusted. This
    /// method does not guarantee that the path is safe to use on the file system
    /// of the target OS. It is up to the program that creates files to verify it.
    ///
    /// Checking [`Path::is_absolute()`] is not enough. On `Windows` a path like
    /// `C:file.txt` is not absolute, but joining it to an output directory
    /// discards that directory. The same happens with `/file.txt`, except that
    /// the drive of the output directory is kept.
    ///
    /// While this method strips root directory separators and on **Windows**
    /// converts `:` characters to `_`, users still should only accept paths
    /// which consist solely of [`Component::Normal`] components:
    ///
    /// ```
    /// use std::path::{Component, Path};
    ///
    /// fn is_path_safe(output_path: &Path) -> bool {
    ///     !output_path.as_os_str().is_empty() &&
    //          !output_path.is_absolute() &&
    ///             output_path.components().all(|c|
    ///                 matches!(c, Component::Normal(_)))
    /// }
    ///
    /// assert!(is_path_safe(Path::new("docs/readme.txt")));
    /// assert!(!is_path_safe(Path::new("../file.txt")));
    /// assert!(!is_path_safe(Path::new("/file.txt")));
    /// #[cfg(windows)]
    /// assert!(!is_path_safe(Path::new("C:file.txt")));
    /// ```
    ///
    /// None of this detects symbolic links already present in the output
    /// directory, existing files, or reserved names, e.g. `NUL` on `Windows`.
    ///
    /// # `no_std`
    ///
    /// This method is only available with `std` feature enabled and only on
    /// `unix` and `windows` platforms.
    ///
    /// Otherwise, [`LhaHeader::parse_pathname_to_string()`] can be used instead.
    ///
    /// [`Path`]: std::path::Path
    /// [`Path::has_trailing_sep()`]: std::path::Path::has_trailing_sep()
    /// [`Path::is_absolute()`]: std::path::Path::is_absolute()
    /// [`Component::Normal`]: std::path::Component::Normal
    #[cfg(all(feature = "std", any(unix, windows)))]
    #[cfg_attr(docsrs, doc(cfg(all(feature = "std", any(unix, windows)))))]
    pub fn parse_pathname(&self) -> PathBuf {
        self.parse_pathname_to_string().into()
    }
    /// New code should use [`LhaHeader::parse_pathname_display()`] instead.
    ///
    /// Search for the "directory" and a "file name" extra headers or parse the
    /// [`LhaHeader::filename`] field and return a complete path to the file or
    /// a directory, separated by '`/`' characters.
    ///
    /// [`LhaHeader::parse_pathname_to_string()`] is a similar method but returns
    /// the same results as [`LhaHeader::parse_pathname()`] and is platform
    /// dependent.
    #[deprecated(
        since = "0.9.0",
        note = "Use `parse_pathname_display` instead"
    )]
    #[inline(always)]
    pub fn parse_pathname_to_str(&self) -> String {
        self.parse_pathname_display()
    }
    /// Search for the "directory" and a "file name" extra headers or parse the
    /// [`LhaHeader::filename`] field and return a complete path to the file or
    /// a directory, using separators depending on the current platform.
    ///
    /// The returned path contents matches exactly the result returned from
    /// [`LhaHeader::parse_pathname()`] with a different result type.
    ///
    /// This function is only available on `unix` or `windows` platforms,
    /// however `std` feature is not required.
    ///
    /// # Security
    ///
    /// Please consult [`LhaHeader::parse_pathname()`] for the details on `unix`
    /// and `windows` platforms.
    ///
    /// For other platforms, please see [`LhaHeader::append_pathname()`].
    #[cfg(any(unix, windows))]
    #[cfg_attr(docsrs, doc(cfg(any(unix, windows))))]
    pub fn parse_pathname_to_string(&self) -> String {
        let mut path = String::new();
        self.append_pathname::<PlatformPathOptions>(&mut path);
        path
    }
    /// Search for the "directory" and a "file name" extra headers or parse the
    /// [`LhaHeader::filename`] field and return a complete path to the file or
    /// a directory, separated by '`/`' characters.
    ///
    /// The returned path contents is independent from the current platform and
    /// **can be incompatible** with the current platform.
    ///
    /// This method should be used primarily to present the archive content
    /// rather than extracting it.
    ///
    /// For the platform compatible path, users should call [`LhaHeader::parse_pathname`]
    /// or [`LhaHeader::parse_pathname_to_string`] instead on `unix` and `windows`
    /// platforms.
    ///
    /// For other platforms, please see [`LhaHeader::append_pathname()`].
    pub fn parse_pathname_display(&self) -> String {
        let mut path = String::new();
        self.append_pathname::<DefaultPathOptions>(&mut path);
        path
    }
    /// Search for the "directory" and a "file name" extra headers or parse the
    /// [`LhaHeader::filename`] field, build a complete path to the file or
    /// a directory using provided configuration and append the result to `out`.
    ///
    /// The existing content of `out` is not cleared.
    ///
    /// The path components will be separated using [`PathOptions::SEPARATOR`]
    /// characters.
    ///
    /// Use [`DefaultPathOptions`] as `P` for compatibility with
    /// [`LhaHeader::parse_pathname_display()`].
    ///
    /// On `unix` or `windows` `std` platform callers can use
    /// [`PlatformPathOptions`] for compatibility with [`LhaHeader::parse_pathname`]
    /// and [`LhaHeader::parse_pathname_to_string`].
    ///
    /// Otherwise, users can implement their own [`PathOptions`] object
    /// to customize the file path conversion.
    ///
    /// This function converts all non-ASCII, control or forbidden characters
    /// to [`PathOptions::CODE_PREFIX`] + "`xx`" sequences and all system
    /// specific directory separator characters to [`PathOptions::REPLACEMENT`]
    /// in file names.
    ///
    /// Malicious path components, like `..`, `.` or repeated separators are
    /// stripped from the path names.
    ///
    /// The returned path will end with the directory separator if either:
    /// * the [`LhaHeader::filename`] field is empty, and the "file name" extra
    ///   header is missing or empty, but there exists a non-empty "directory"
    ///   header,
    /// * the [`LhaHeader::filename`] field is non-empty and ends with a
    ///   separator and the "file name" extra header is missing or empty.
    ///
    /// This may indicate that the entry was intended as a directory, but other
    /// fields, like the size and compression field should also be consulted
    /// before making decision on the type of this entry.
    ///
    /// # Notes
    ///
    /// * If the path name could not be found nothing will be appended to `out`.
    /// * This method makes its best effort to append non-absolute path names,
    ///   however it is not guaranteed. See [Security](#security) before using
    ///   the path to create a file or a directory.
    /// * If the archive OS is [`OsType::Amiga`] or is level 0 header the file
    ///   name parsing terminates before the first `nul` character.
    ///
    /// # Security
    ///
    /// The returned path comes from the archive and should not be trusted. This
    /// method does not guarantee that the path is safe to use on the file system
    /// of the target OS. It is up to the program that creates files to verify it.
    ///
    /// See also "Security" section of [`LhaHeader::parse_pathname`] for more
    /// information.
    pub fn append_pathname<P: PathOptions>(&self, out: &mut String) {
        let mut raw_filename: &[u8] = b""; /* extra header filename */
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_FILENAME, data @ ..] => {
                    raw_filename = if self.parse_os_type() == Ok(OsType::Amiga) {
                        split_data_at_nil_or_end(data).0
                    }
                    else {
                        data
                    };
                },
                [EXT_HEADER_PATH, data @ ..] => {
                    parse_pathname_append::<P>(data, out)
                }
                _ => {}
            }
        }
        if raw_filename.is_empty() {
            let data = if self.filename.is_empty() {
                if !out.is_empty() {
                    out.push(P::SEPARATOR); /* end the path with a separator */
                }
                return
            }
            else if let Ok(os_type) = self.parse_os_type() &&
                (os_type == OsType::Amiga ||
                    (self.level == 0 && os_type == OsType::Generic))
            {
                split_data_at_nil_or_end(&self.filename).0
            }
            else {
                &self.filename
            };

            parse_pathname_append::<P>(data, out);

            // level 0|1 filename field ends with / ?
            if !out.is_empty() &&
               let Some(&last) = data.last() && is_dir_separator(last.into())
            {
                out.push(P::SEPARATOR); /* end the path with a separator */
            }
        }
        else {
            match raw_filename {
                b"."|b".." => {} /* ignore malicious file name */
                comp => {
                    if !out.is_empty() {
                        out.push(P::SEPARATOR);
                    }
                    raw_field_path_component_push::<P>(comp, out);
                }
            }
        }
    }
    /// Attempts to find and return the file comment field in extended header data.
    ///
    /// The extra headers are searched for [`EXT_HEADER_COMMENT`] or [`EXT_HEADER_METADATA`]
    /// header types and the content of the first found header is returned.
    ///
    /// The routine converts all non-ASCII or control characters to `%xx` sequences.
    ///
    /// # Notes
    /// Some archives made on [`OsType::Amiga`] can have a comment embedded in the filename field
    /// after the `nul` character. If the comment could not be found in extra headers, an attempt
    /// is made to extract the comment from the filename field if the archive OS supports it.
    ///
    /// If the compression type is `-pm?-` the whole extended area is returned as a comment.
    pub fn parse_comment(&self) -> Option<Cow<'_, str>> {
        let mut raw_filename = &self.filename[..];
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_FILENAME, data @ ..] => {
                    raw_filename = data;
                },
                [EXT_HEADER_COMMENT|EXT_HEADER_METADATA, data @ ..] => {
                    let comment = raw_field_to_string(data);
                    if !comment.is_empty() {
                        return Some(comment)
                    }
                }
                _ => {}
            }
        }
        if self.compression.starts_with(b"-pm") && !self.extended_area.is_empty() {
            let comment = raw_field_to_string(&self.extended_area);
            (!comment.is_empty()).then_some(comment)
        }
        else if let Ok(os_type) = self.parse_os_type() &&
           (os_type == OsType::Amiga ||
                (self.level == 0 && os_type == OsType::Generic))
        {
            split_data_at_nil_or_end(raw_filename)
            .1
            .map(raw_field_to_string)
        }
        else {
            None
        }
    }
    /// Attempt to parse the extra headers, the extended area of header level 0,
    /// to find the UNIX User-ID and Group-ID fields, and on success return a
    /// tuple of `(UID, GID)`.
    ///
    /// # Note
    /// The UID and GID values should be considered with a reservation, especially
    /// if an archive was not created on a UNIX operating system.
    pub fn parse_unix_uid_gid(&self) -> Option<(u16, u16)> {
        for header in self.iter_extra() {
            if let [EXT_HEADER_UNIX_UIDGID, data @ ..] = header &&
               data.len() >= 4
            {
                let (gid, uid) = data[0..4].split_at(2);
                let gid = read_u16(gid).unwrap();
                let uid = read_u16(uid).unwrap();
                return Some((uid, gid))
            }
        }
        if self.level == 0 &&
           self.extended_area.len() >= 12 &&
           let Ok(OsType::Unix|OsType::Osk) = self.parse_os_type()
        {
            let len = self.extended_area.len();
            let (uid, gid) = self.extended_area[len - 4..len].split_at(2);
            let uid = read_u16(uid).unwrap();
            let gid = read_u16(gid).unwrap();
            return Some((uid, gid))
        }
        None
    }
    /// Attempt to parse the extra headers, the extended area of header level 0,
    /// to find the UNIX permissions, and on success return an instance of
    /// [`Permissions`] flags.
    ///
    /// # Note
    /// The [`Permissions`] object properly identifies permission flags only
    /// if the file was created on UNIX, OS-9 or OS-9/68k operating systems.
    ///
    /// The permissions are converted from OS-9 attributes on non UNIX
    /// originating file.
    pub fn parse_unix_permissions(&self) -> Option<Permissions> {
        match self.parse_extended_attrs()? {
            Ok(perm) => Some(perm),
            Err(os9_attr) => Some(os9_attr.into())
        }
    }
    /// Attempt to parse the extra headers, the extended area of header level 0,
    /// to find the OS-9 permissions, and on success return an instance of
    /// [`Os9Attrs`] flags.
    ///
    /// # Note
    /// The [`Os9Attrs`] object properly identifies attributes flags only
    /// if the file was created on OS-9 or OS-9/68k operating systems.
    pub fn parse_os_9_attrs(&self) -> Option<Os9Attrs> {
        self.parse_extended_attrs()?.err()
    }

    fn parse_extended_attrs(&self) -> Option<Result<Permissions, Os9Attrs>> {
        let mut perm_raw = None;
        let mut is_os9 = false;
        for header in self.iter_extra() {
            match header {
                [EXT_HEADER_UNIX_PERM, data @ ..] if data.len() >= 2 => {
                    perm_raw = Some(read_u16(&data[0..2]).unwrap());
                    is_os9 = matches!(self.parse_os_type(), Ok(OsType::Osk|OsType::Os9));
                    break
                }
                [EXT_HEADER_OS9, data @ ..] if data.len() >= 12 => {
                    perm_raw = Some(data[7].into());
                    is_os9 = true;
                    break
                }
                _ => {}
            }
        }

        if perm_raw.is_none() &&
           self.level == 0 &&
           let Ok(os_type) = self.parse_os_type()
        {
            let data = &*self.extended_area;
            let len = data.len();
            // smell the header type
            match os_type {
                OsType::Unix|OsType::Osk if matches!(len, 12|16) && data[1] == 0 => {
                    let offs = len - 6;
                    perm_raw = read_u16(&data[offs..offs + 2]);
                    is_os9 = os_type == OsType::Osk;
                }
                OsType::Os9 if len >= 22 &&
                               data[9] == EXT_HEADER_OS9 &&
                               data[1] == data[17] &&
                               data[2] == data[18] =>
                {
                    perm_raw = Some(data[1].into());
                    is_os9 = true;
                }
                _ => {}
            }
        }

        if is_os9 {
            perm_raw.map(|p| p as u8) // truncate unused bits
                    .map(Os9Attrs::from_bits_truncate)
                    .map(Err)
        }
        else {
            perm_raw.map(Permissions::from_bits_truncate)
                    .map(Ok)
        }
    }
}

#[inline(always)]
fn is_dir_separator(c: char) -> bool {
    matches!(c, '/'|'\\')
}

/// Returns a `jiff::civil::DateTime` on success from MS-DOS timestamp format.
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
pub fn parse_msdos_datetime(ts: u32) -> Option<civil::DateTime> {
    let sec = ts << 1 & 0x3e;
    let min = ts >> 5 & 0x3f;
    let hour = ts >> 11 & 0x1f;
    let day = ts >> 16 & 0x1f;
    let mon = ts >> 21 & 0xf;
    let year = 1980 + (ts >> 25 & 0x7f) as i32;
    civil::DateTime::new(
        year as i16,
        mon as i8,
        day as i8,
        hour as i8,
        min as i8,
        sec as i8,
        0,
    )
    .ok()
}

/// Returns a `jiff::Timestamp` on success from Windows [FILETIME] format.
///
/// [FILETIME]: https://docs.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
pub fn parse_win_filetime(filetime: u64) -> Option<Timestamp> {
    let ft = i64::try_from(filetime)
        .ok()?
        .checked_sub(116_444_736_000_000_000)?;
    let secs = ft / 10_000_000;
    let nanos = (ft % 10_000_000) as i32 * 100;
    Timestamp::new(secs, nanos).ok()
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_works() {
        let mut header = LhaHeader {
            level: 0,
            compression: *b"-lh0-",
            compressed_size: 0,
            original_size: 0,
            first_header_len: 7,
            extra_headers: Box::new(*b"\x01name\0\0"),
            .. Default::default()
        };
        assert!(!header.is_directory());

        header.extra_headers = Box::new(*b"\x02dir\xff\0\0");
        assert!(header.is_directory());

        header.first_header_len = 3;
        header.extra_headers = Box::new(*b"\x01\x07\0\x02dir\xff\0\0");
        assert!(header.is_directory());

        header.first_header_len = 0;
        header.extra_headers = Default::default();
        assert!(!header.is_directory());

        header.filename = Box::new(*b"name/");
        assert!(header.is_directory());

        header.filename = Box::new(*b"name\\");
        assert!(header.is_directory());

        header.filename = Box::new(*b"name");
        assert!(!header.is_directory());

        header.first_header_len = 3;
        header.extra_headers = Box::new(*b"\x3f\x03\0\x71\0\0");
        assert!(header.parse_comment().is_none());

        header.extended_area = Box::new(*b"T");
        assert_eq!(header.parse_os_type().unwrap(), OsType::Generic);
    }

    #[cfg(all(feature = "std", any(unix, windows)))]
    #[cfg(feature = "std")]
    fn set_extra_headers(header: &mut LhaHeader, ext_headers: &[(u8, &[u8])]) {
        let mut ext = Vec::new();
        let mut first_header_len = 0;
        for &(id, data) in ext_headers {
            let header_len = u16::try_from(data.len().strict_add(3)).unwrap();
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
    fn path_options_works() {
        assert_eq!(DefaultPathOptions::SEPARATOR, '/');
        assert_eq!(DefaultPathOptions::REPLACEMENT, '_');
        assert_eq!(DefaultPathOptions::CODE_PREFIX, '%');
        assert!(DefaultPathOptions::is_separator('/'));
        assert!(!DefaultPathOptions::is_separator('\\'));
        assert!(!DefaultPathOptions::is_separator(':'));
        for c in 0x20..0x7f {
            if c == b'/' {
                continue
            }
            assert!(!DefaultPathOptions::is_separator(c.into()));
        }
        for c in 0x20..0x7f {
            assert!(!DefaultPathOptions::is_forbidden(&c));
        }
        #[cfg(unix)]
        {
            assert_eq!(PlatformPathOptions::SEPARATOR, '/');
            assert_eq!(PlatformPathOptions::REPLACEMENT, '_');
            assert_eq!(PlatformPathOptions::CODE_PREFIX, '%');
            assert!(PlatformPathOptions::is_separator('/'));
            assert!(!PlatformPathOptions::is_separator('\\'));
            assert!(!PlatformPathOptions::is_separator(':'));
            for c in 0x20..0x7f {
                if c == b'/' {
                    continue
                }
                assert!(!PlatformPathOptions::is_separator(c.into()));
            }
            for c in 0x20..0x7f {
                assert!(!PlatformPathOptions::is_forbidden(&c));
            }
        }
        #[cfg(windows)]
        {
            assert_eq!(PlatformPathOptions::SEPARATOR, '\\');
            assert_eq!(PlatformPathOptions::REPLACEMENT, '_');
            assert_eq!(PlatformPathOptions::CODE_PREFIX, '%');
            assert!(PlatformPathOptions::is_separator('/'));
            assert!(PlatformPathOptions::is_separator('\\'));
            assert!(PlatformPathOptions::is_separator(':'));
            for c in 0x20..0x7f {
                if br"/\:".contains(&c) {
                    continue
                }
                assert!(!PlatformPathOptions::is_separator(c.into()));
            }
            for c in 0x20..0x7f {
                if br#""*<|>?"#.contains(&c) {
                    continue
                }
                assert!(!PlatformPathOptions::is_forbidden(&c));
            }
        }
    }

    #[cfg(all(feature = "std", any(unix, windows)))]
    #[expect(deprecated, reason = "Verifying the legacy API")]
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
        #[cfg(unix)]
        expected.push_str("E:evil.txt");
        #[cfg(windows)]
        expected.push_str("E_evil.txt");
        let expected = expected;
        const TEST1_FILENAMES: &[&[u8]] = &[br"prefix\E:evil.txt", br"\prefix\E:evil.txt"];
        for &filename in TEST1_FILENAMES {
            header.filename = Box::from(filename);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/E:evil.txt");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil.txt");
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
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/E:evil.txt");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil.txt");
            set_extra_headers(&mut header, &[b, a]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/E:evil.txt");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil.txt");
        }

        set_extra_headers(&mut header, &[(EXT_HEADER_FILENAME, b"E:evil\\twin.txt"), (EXT_HEADER_PATH, b"prefix")]);
        let mut expected = String::new();
        expected.push_str("prefix");
        expected.push(std::path::MAIN_SEPARATOR);
        #[cfg(unix)]
        expected.push_str("E:evil\\twin.txt");
        #[cfg(windows)]
        expected.push_str("E_evil_twin.txt");
        let expected = expected;
        assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
        assert_eq!(header.parse_pathname_to_string(), expected);
        assert_eq!(&header.parse_pathname_display(), r"prefix/E:evil\twin.txt");
        assert_eq!(&header.parse_pathname_to_str(), r"prefix/E:evil\twin.txt");

        let expected = "prefix";
        set_extra_headers(&mut header, &[]);
        const TEST2_FILENAMES: &[&[u8]] = &[br"\prefix", br"/prefix", br"prefix",
                                            br"\prefix\.", br"prefix\.", br"\prefix\..", br"prefix\..",
                                            br"/prefix/.", br"prefix/.", br"/prefix/..", br"prefix/.."];
        for &filename in TEST2_FILENAMES {
            header.filename = Box::from(filename);
            assert_eq!(header.parse_pathname().to_str().unwrap(), expected);
            assert_eq!(&header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
        }
        const TEST2_HEADERS: &[[(u8, &[u8]);2]] = &[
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
            assert_eq!(&header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
            set_extra_headers(&mut header, &[b, a]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), expected);
            assert_eq!(&header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), expected);
            assert_eq!(&header.parse_pathname_to_str(), expected);
        }

        let mut expected = String::new();
        expected.push_str("prefix");
        expected.push(MAIN_SEPARATOR);
        let expected = expected;
        set_extra_headers(&mut header, &[]);
        const TEST3_FILENAMES: &[&[u8]] = &[br"\prefix\", br"prefix\", br"/prefix/", br"prefix/"];
        for &filename in TEST3_FILENAMES {
            header.filename = Box::from(filename);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/");
        }
        const TEST3_HEADERS: &[[(u8, &[u8]);2]] = &[
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"prefix")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"\xFFprefix")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"prefix\xFF")],
            [(EXT_HEADER_FILENAME, b""), (EXT_HEADER_PATH, b"\xFFprefix\xFF")],
        ];
        header.filename = Box::new([]);
        for &[a, b] in TEST3_HEADERS {
            set_extra_headers(&mut header, &[a, b]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/");
            set_extra_headers(&mut header, &[b, a]);
            assert_eq!(header.parse_pathname().to_str().unwrap(), &expected);
            assert_eq!(header.parse_pathname_to_string(), expected);
            assert_eq!(&header.parse_pathname_display(), r"prefix/");
            assert_eq!(&header.parse_pathname_to_str(), r"prefix/");
        }
    }
}
