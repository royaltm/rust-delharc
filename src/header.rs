//! **LHA** header parsing and associated types.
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

/// A partially parsed representation of an LHA archive entry header.
///
/// Some fields retain their original binary representation and require
/// further interpretation depending on the header level or archive OS.
///
/// An instance of this type can be obtained by calling [`LhaHeader::read()`].
///
/// Methods on this type provide higher-level access to header information,
/// including pathname conversion, timestamp interpretation, and extra
/// header processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LhaHeader {
    /// Header format level: 0, 1, 2, or 3.
    pub level: u8,
    /// Raw compression method identifier.
    pub compression: [u8; 5],
    /// Compressed file size in bytes.
    ///
    /// For level 1 headers, the stored skip size is adjusted during
    /// parsing to exclude the extra headers, yielding the actual
    /// compressed data size.
    pub compressed_size: u64,
    /// Original (uncompressed) file size in bytes.
    pub original_size: u64,
    /// Raw file name stored in the base header.
    ///
    /// This field may be empty in level 0 and 1 headers and is always
    /// empty in level 2 and 3 headers, where the file name is stored
    /// in extra headers instead.
    pub filename: Box<[u8]>,
    /// MS-DOS file attributes.
    pub msdos_attrs: MsDosAttrs,
    /// Raw last modification timestamp, whose format depends on the
    /// header level:
    ///
    /// * Levels 0 and 1: MS-DOS date and time (no time zone information).
    /// * Levels 2 and 3: Unix timestamp (UTC).
    ///
    /// The last modification timestamp may also be stored in the
    /// extended area or extra headers, along with other timestamps,
    /// such as the last access and creation times.
    pub last_modified: u32,
    /// Raw archive OS identifier.
    pub os_type: u8,
    /// CRC-16 checksum of the uncompressed file data.
    pub file_crc: u16,
    /// Raw contents of the extended area.
    ///
    /// The extended area may be present only in level 0 and 1 headers.
    ///
    /// In level 0 headers, the first byte of this area may contain
    /// the OS identifier.
    ///
    /// Although the level 1 header format allows for an extended area,
    /// its use in practice is not known.
    pub extended_area: Box<[u8]>,
    /// Length of the first extra header in bytes, including the
    /// type identifier and the next-header length field.
    ///
    /// A value of zero indicates that no extra headers are present.
    ///
    /// Extra headers are supported only in header levels 1 and above.
    pub first_header_len: u32,
    /// Raw contents of the extra header chain.
    ///
    /// Includes the type identifiers, header data, and next-header
    /// length fields. The latter are 16-bit little-endian values
    /// in level 1 and 2 headers, and 32-bit little-endian values
    /// in level 3 headers.
    ///
    /// Use [`LhaHeader::iter_extra()`] to iterate over individual
    /// extra headers without their trailing length fields.
    ///
    /// Extra headers are supported only in header levels 1 and above.
    pub extra_headers: Box<[u8]>,
}

/// Configures pathname conversion performed by [`LhaHeader::append_pathname()`].
///
/// Implementations of this trait define the path separator, character
/// replacement rules, and encoding of forbidden ASCII bytes.
///
/// Hexadecimal encoding takes precedence over character replacement,
/// even when both [`Self::should_encode()`] and
/// [`Self::should_replace()`] return `true` for the same character.
///
/// # Implementation requirements
///
/// `Self::should_replace(Self::SEPARATOR)` must return `true`.
pub trait PathOptions {
    /// The character used to separate path components in the resulting
    /// pathname.
    ///
    /// `Self::should_replace(Self::SEPARATOR)` must return `true`.
    const SEPARATOR: char = '/';
    /// The character used to replace path separators and other characters
    /// identified by [`Self::should_replace()`] within individual path
    /// components.
    const REPLACEMENT: char = '_';
    /// The prefix character used in hexadecimal escape sequences
    /// representing encoded bytes.
    ///
    /// See [`Self::should_encode()`].
    const CODE_PREFIX: char = '%';
    /// Determines whether `c` should be replaced with
    /// [`Self::REPLACEMENT`] within individual path components,
    /// including file names.
    ///
    /// This method is primarily intended to identify path separators
    /// and other characters that could interfere with pathname
    /// interpretation on the destination platform.
    ///
    /// For example, on Windows, [`PlatformPathOptions`] also recognizes
    /// the colon (`:`) character in addition to all path separators.
    ///
    /// Hexadecimal encoding takes precedence over character replacement.
    /// See [`Self::should_encode()`].
    ///
    /// # Implementation requirements
    ///
    /// `Self::should_replace(Self::SEPARATOR)` must return `true`.
    fn should_replace(c: char) -> bool {
        c == Self::SEPARATOR
    }
    /// Determines whether a printable ASCII byte `b` should be
    /// hexadecimally encoded within individual path components,
    /// including file names.
    ///
    /// This method is primarily intended to identify characters
    /// that are not permitted within path components on the
    /// destination platform.
    ///
    /// When converting individual path components, including file names,
    /// bytes for which this method returns `true` are encoded as escape
    /// sequences consisting of [`Self::CODE_PREFIX`] followed by two
    /// hexadecimal digits representing the original byte.
    ///
    /// Bytes outside the printable ASCII range (`0x20..=0x7e`)
    /// are encoded unconditionally, regardless of this method.
    ///
    /// Hexadecimal encoding takes precedence over character replacement,
    /// even if [`Self::should_replace()`] also returns `true` for the
    /// corresponding character.
    fn should_encode(_b: u8) -> bool {
        false
    }
}

/// A platform-independent implementation of [`PathOptions`].
///
/// Uses `/` as the sole path separator, `_` as the separator
/// replacement character, and `%` as the hexadecimal escape prefix.
/// All other printable ASCII characters are permitted within
/// path components.
#[derive(Clone, Copy)]
pub struct DefaultPathOptions;

#[cfg(any(unix, windows))]
#[cfg_attr(docsrs, doc(cfg(any(unix, windows))))]
/// A platform-specific implementation of [`PathOptions`].
///
/// Uses the path separator and character conversion rules appropriate
/// for the current target platform.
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
    /// Determines whether the archive entry represents a directory or
    /// a symbolic link.
    ///
    /// Returns `true` if either of the following conditions is met:
    ///
    /// * The compression method is `-lh0-`,
    ///   [`LhaHeader::original_size`] is zero, no non-empty "file name"
    ///   extra header is present, and either:
    ///   * [`LhaHeader::filename`] is empty and a non-empty "directory"
    ///     extra header is present, or
    ///   * [`LhaHeader::filename`] ends with a directory separator.
    ///
    /// Returns `false` otherwise.
    ///
    /// # Note
    ///
    /// Some early Amiga archivers used the `-lh0-` compression method
    /// instead of `-lhd-` to represent directory entries.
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
    /// Interprets the archive OS identifier as an [`OsType`].
    ///
    /// Level 0 headers do not contain a dedicated OS identifier field.
    /// For these headers, the first byte of [`LhaHeader::extended_area`],
    /// if present, is interpreted as the OS identifier.
    ///
    /// Only Unix, OS-9, and OS-9/68k identifiers are recognized in this way.
    ///
    /// For level 0 headers, [`OsType::Generic`] is returned if the extended 
    /// area is absent, the archive uses a PMarc compression method, or the
    /// identifier corresponds to a recognized OS other than Unix, OS-9, or
    /// OS-9/68k.
    ///
    /// # Errors
    ///
    /// Returns [`UnrecognizedOsType`] if the OS identifier is not recognized.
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
    /// Parses the last modification timestamp of the archived entry.
    ///
    /// Timestamp information is obtained from the following sources,
    /// in order of precedence:
    ///
    /// * Unix or Windows timestamp extra headers.
    /// * The extended area of level 0 headers, where applicable.
    /// * The [`LhaHeader::last_modified`] field, interpreted according
    ///   to the header level.
    ///
    /// See [`TimestampResult`] for the possible results of timestamp
    /// conversion.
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
    /// Interprets the [`LhaHeader::compression`] field as a
    /// [`CompressionMethod`].
    ///
    /// # Errors
    ///
    /// Returns [`UnrecognizedCompressionMethod`] if the compression
    /// method identifier is not recognized.
    pub fn compression_method(&self) -> Result<CompressionMethod, UnrecognizedCompressionMethod> {
        CompressionMethod::try_from(&self.compression)
    }
    /// Constructs and returns a complete path to the archived file or directory
    /// from the "directory" and "file name" extra headers, falling back to the
    /// [`LhaHeader::filename`] field when necessary.
    /// 
    /// Path components are separated using the platform-specific directory
    /// separator.
    /// 
    /// This method encodes non-ASCII bytes and control characters as `%xx`
    /// escape sequences, where `xx` represents two hexadecimal digits.
    /// Platform-specific directory separator characters occurring within
    /// file names are replaced with `_`.
    /// 
    /// Potentially unsafe path components, such as `..` and `.`, as well as
    /// redundant path separators, are stripped from the parsed pathname.
    /// 
    /// The returned path ends with a directory separator if either of the
    /// following conditions is met:
    /// 
    /// * The [`LhaHeader::filename`] field is empty and the "file name" extra
    /// header is absent or empty, but a non-empty "directory" extra header
    /// is present.
    /// * The [`LhaHeader::filename`] field is non-empty and ends with a path
    /// separator, and the "file name" extra header is absent or empty.
    /// 
    /// A trailing directory separator may indicate that the archive entry was
    /// intended to represent a directory. However, other header fields, such as
    /// the file size and compression method, should also be consulted when
    /// determining the entry type.
    /// 
    /// # Notes
    /// 
    /// * If no pathname can be derived from the header, an empty [`PathBuf`]
    /// is returned.
    /// * This method makes a best-effort attempt to produce relative pathnames
    /// but does not guarantee that the resulting pathname is relative.
    /// See [Security](#security) before using the pathname to create a file
    /// or directory.
    /// * If the archive OS is [`OsType::Amiga`] or the header is a level 0
    /// header, file name parsing stops at the first NUL character.
    /// * On Windows, each `:` character is replaced with `_`, and characters
    /// prohibited in file names (`?*<>"|`) are encoded as `%xx` escape
    /// sequences.
    /// 
    /// To determine whether a [`Path`] ends with a directory separator, use
    /// [`Path::has_trailing_sep()`]. Until this method is stabilized, the
    /// following compatibility helper can be used to detect a trailing
    /// platform-specific directory separator:
    /// 
    /// ```rust
    /// use std::path::{Path, PathBuf, MAIN_SEPARATOR};
    /// 
    /// fn has_trailing_sep(path: &Path) -> bool {
    ///     path.as_os_str().as_encoded_bytes().last()
    ///     .is_some_and(|&b| b == MAIN_SEPARATOR as u8)
    /// }
    /// 
    /// let mut path = PathBuf::new();
    /// assert!(!has_trailing_sep(&path));
    /// 
    /// path.push("foo");
    /// assert!(!has_trailing_sep(&path));
    /// 
    /// path.push("");
    /// assert!(has_trailing_sep(&path));
    /// ```
    /// 
    /// # Availability
    /// 
    /// This method is available only on Unix and Windows platforms when the
    /// `std` feature is enabled.
    /// 
    /// Alternatively, [`LhaHeader::parse_pathname_to_string()`] can also be used
    /// in `no_std` builds.
    ///
    /// # Security
    /// 
    /// The returned pathname originates from the archive and must not be trusted.
    /// This method does not guarantee that the pathname is safe to use on the
    /// filesystem of the target OS. It is the responsibility of the calling
    /// application to validate the pathname and ensure that subsequent filesystem
    /// operations are performed safely.
    /// 
    /// ## Pathname validation
    /// 
    /// Checking [`Path::is_absolute()`] alone is insufficient. On Windows, a
    /// drive-relative path such as `C:file.txt` is not absolute, yet joining it
    /// to an output directory replaces that directory entirely. Similarly, a
    /// rooted path such as `/file.txt` replaces the directory portion of the
    /// output path while retaining its drive prefix, if present.
    /// 
    /// Although this method strips root directory separators and, on Windows,
    /// replaces `:` characters with `_`, callers should only accept non-empty
    /// pathnames consisting exclusively of [`Component::Normal`] components:
    /// 
    /// ```rust
    /// use std::path::{Component, Path};
    /// 
    /// fn is_relative_normal_path(path: &Path) -> bool {
    ///     !path.as_os_str().is_empty() &&
    ///     path.components().all(|c|
    ///         matches!(c, Component::Normal(_)))
    /// }
    /// 
    /// assert!(is_relative_normal_path(Path::new("docs/readme.txt")));
    /// assert!(!is_relative_normal_path(Path::new("../file.txt")));
    /// assert!(!is_relative_normal_path(Path::new("/file.txt")));
    /// #[cfg(windows)]
    /// {
    ///     assert!(!is_relative_normal_path(Path::new("C:file.txt")));
    ///     assert!(!is_relative_normal_path(Path::new(r"\file.txt")));
    ///     assert!(!is_relative_normal_path(Path::new(r"\\server\share\file.txt")));
    /// }
    /// ```
    /// 
    /// This check provides lexical validation only and does not establish that
    /// the pathname is safe for filesystem operations.
    /// 
    /// ## Windows-specific considerations
    /// 
    /// Windows pathname semantics introduce additional concerns that cannot
    /// necessarily be detected by inspecting path components alone:
    /// 
    /// * Reserved device names, such as `CON`, `PRN`, `AUX`, `NUL`, `COM1`
    /// and `LPT1`, may refer to devices rather than ordinary files, even
    /// when followed by a file extension.
    /// * Trailing spaces and periods in path components may be ignored or
    /// otherwise interpreted differently by certain Windows filesystem APIs.
    /// * Case-insensitive pathname resolution may cause distinct archive entries
    /// to refer to the same filesystem object.
    /// * Alternate data streams can be addressed using the `:` character.
    /// Although this method replaces that character with `_` on Windows,
    /// callers using other pathname conversion configurations should be
    /// aware of this behaviour.
    /// * UNC paths, device namespace paths and verbatim paths have special
    /// interpretation rules.
    /// * Directory junctions and other reparse points may redirect filesystem
    /// operations outside the intended output directory.
    /// 
    /// Furthermore, pathname conversion is not necessarily one-to-one.
    /// Different archive pathnames may be converted to the same pathname,
    /// potentially causing files to be overwritten.
    /// 
    /// ## Filesystem-level validation
    /// 
    /// Callers should ensure that the destination path remains within the
    /// intended extraction directory.
    /// 
    /// [`std::path::absolute()`] can be used to obtain an absolute pathname
    /// without requiring the target to exist. However, it does not resolve
    /// symbolic links and does not necessarily eliminate parent-directory
    /// components. An absolute pathname is not necessarily a safe pathname.
    /// 
    /// [`std::fs::canonicalize()`] can be used to resolve an existing pathname
    /// to its canonical absolute form, resolving symbolic links and
    /// normalizing path components in the process.
    /// 
    /// For existing destinations, callers may canonicalize both the extraction
    /// directory and the destination path and use [`Path::starts_with()`] to
    /// check whether the latter is contained within the former.
    /// 
    /// When creating a file that does not yet exist, canonicalization can
    /// instead be performed on its existing parent directory. If the parent
    /// directory does not exist either, additional care must be taken when
    /// creating the intermediate directories.
    /// 
    /// Neither lexical validation nor canonicalization alone protects against
    /// filesystem changes occurring between validation and subsequent
    /// filesystem operations (TOCTOU race conditions).
    /// 
    /// Callers should also account for existing files, symbolic links,
    /// directory junctions, reserved names and pathname collisions. When
    /// extracting untrusted archives into directories that may be modified
    /// concurrently, platform-specific filesystem APIs may be necessary to
    /// enforce extraction directory boundaries reliably.
    ///
    /// [`Path`]: std::path::Path
    /// [`Path::has_trailing_sep()`]: std::path::Path::has_trailing_sep()
    /// [`Path::is_absolute()`]: std::path::Path::is_absolute()
    /// [`Path::starts_with()`]: std::path::Path::starts_with
    /// [`Component::Normal`]: std::path::Component::Normal
    #[cfg(all(feature = "std", any(unix, windows)))]
    #[cfg_attr(docsrs, doc(cfg(all(feature = "std", any(unix, windows)))))]
    pub fn parse_pathname(&self) -> PathBuf {
        self.parse_pathname_to_string().into()
    }
    /// Deprecated alias for [`LhaHeader::parse_pathname_display()`].
    ///
    /// Unlike [`LhaHeader::parse_pathname_to_string()`], this method
    /// performs platform-independent pathname conversion.
    #[deprecated(
        since = "0.9.0",
        note = "Use `parse_pathname_display` instead"
    )]
    #[inline(always)]
    pub fn parse_pathname_to_str(&self) -> String {
        self.parse_pathname_display()
    }
    /// Constructs and returns a complete path to the archived file or directory
    /// from the "directory" and "file name" extra headers, falling back to the
    /// [`LhaHeader::filename`] field when necessary.
    /// 
    /// Path components are separated using the platform-specific directory
    /// separator.
    /// 
    /// This method performs exactly the same pathname conversion as
    /// [`LhaHeader::parse_pathname()`], but returns a [`String`] instead of
    /// a [`PathBuf`].
    /// 
    /// # Availability
    /// 
    /// This method is available only on Unix and Windows platforms and does
    /// not require the `std` feature.
    /// 
    /// For other platforms or customizable pathname conversion, see
    /// [`LhaHeader::append_pathname()`].
    /// 
    /// # Security
    /// 
    /// See the `Security` section of [`LhaHeader::parse_pathname()`].
    /// 
    /// [`PathBuf`]: std::path::PathBuf
    /// [Security]: LhaHeader::parse_pathname
    #[cfg(any(unix, windows))]
    #[cfg_attr(docsrs, doc(cfg(any(unix, windows))))]
    pub fn parse_pathname_to_string(&self) -> String {
        let mut path = String::new();
        self.append_pathname::<PlatformPathOptions>(&mut path);
        path
    }
    /// Constructs and returns a complete path to the archived file or directory
    /// from the "directory" and "file name" extra headers, falling back to the
    /// [`LhaHeader::filename`] field when necessary.
    /// 
    /// Path components are separated by `/` characters.
    /// 
    /// The resulting pathname is platform-independent and **may be incompatible**
    /// with the filesystem conventions of the current platform.
    /// 
    /// This method is intended primarily for displaying archive contents and should
    /// not be relied upon to produce pathnames suitable for filesystem operations.
    /// 
    /// On Unix and Windows platforms, use [`LhaHeader::parse_pathname`] or
    /// [`LhaHeader::parse_pathname_to_string`] instead to obtain a pathname
    /// compatible with the current platform.
    /// 
    /// For other platforms, see [`LhaHeader::append_pathname()`] for customizable
    /// pathname conversion.
    pub fn parse_pathname_display(&self) -> String {
        let mut path = String::new();
        self.append_pathname::<DefaultPathOptions>(&mut path);
        path
    }
    /// Constructs a complete path to the archived file or directory from the
    /// "directory" and "file name" extra headers, falling back to the
    /// [`LhaHeader::filename`] field when necessary, according to the specified
    /// configuration, and appends the result to `out`.
    /// 
    /// The existing contents of `out` are preserved. If both `out` and the parsed
    /// path are non-empty, a path separator is appended before the parsed path.
    /// 
    /// Path components are separated by [`PathOptions::SEPARATOR`] characters.
    /// 
    /// Use [`DefaultPathOptions`] as `P` to reproduce the pathname conversion
    /// performed by [`LhaHeader::parse_pathname_display()`].
    /// 
    /// On Unix and Windows platforms callers can use [`PlatformPathOptions`]
    /// to reproduce the pathname conversion performed by
    /// [`LhaHeader::parse_pathname`] and [`LhaHeader::parse_pathname_to_string`].
    /// 
    /// Alternatively, callers can provide their own implementation of
    /// [`PathOptions`] to customize pathname conversion.
    /// 
    /// This method encodes non-ASCII bytes, control characters, and forbidden
    /// characters as escape sequences consisting of [`PathOptions::CODE_PREFIX`]
    /// followed by two hexadecimal digits. Platform-specific directory separator
    /// characters occurring within file names are replaced with
    /// [`PathOptions::REPLACEMENT`].
    ///
    /// Potentially unsafe path components, such as `..` and `.`, as well as
    /// redundant path separators, are stripped from the parsed pathname.
    /// 
    /// The parsed pathname ends with a directory separator if either of the
    /// following conditions is met:
    /// 
    /// * The [`LhaHeader::filename`] field is empty and the "file name" extra
    /// header is absent or empty, but a non-empty "directory" extra header
    /// is present.
    /// * The [`LhaHeader::filename`] field is non-empty and ends with a path
    /// separator, and the "file name" extra header is absent or empty.
    /// 
    /// A trailing directory separator may indicate that the archive entry was
    /// intended to represent a directory. However, other header fields, such as
    /// the file size and compression method, should also be consulted when
    /// determining the entry type.
    /// 
    /// # Notes
    /// 
    /// * If no pathname can be derived from the header, nothing is appended
    /// to `out`.
    /// * This method makes a best-effort attempt to produce relative pathnames
    /// but does not guarantee that the resulting pathname is relative. See 
    /// `Security` section below before using the pathname to create a file or
    /// directory.
    /// * If the archive OS is [`OsType::Amiga`] or the header is a level 0
    /// header, file name parsing stops at the first NUL character.
    ///
    /// # Security
    ///
    /// The parsed path comes from the archive and should not be trusted. This
    /// method does not guarantee that the path is safe to use on the file system
    /// of the target OS. It is up to the program that creates files to verify it.
    ///
    /// See also `Security` section of [`LhaHeader::parse_pathname`] for more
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
    /// Extracts and returns the comment associated with the archived entry.
    ///
    /// Searches for the first non-empty comment in extra headers of type
    /// [`EXT_HEADER_COMMENT`] or [`EXT_HEADER_METADATA`].
    ///
    /// Non-ASCII bytes and control characters are encoded as `%xx` escape
    /// sequences, where `xx` represents two hexadecimal digits.
    ///
    /// # Notes
    ///
    /// If no comment is found in the extra headers, additional sources
    /// are examined depending on the archive format:
    ///
    /// * For PMarc archives (compression identifiers beginning with `-pm`),
    ///   the extended area is interpreted as a comment.
    /// * For Amiga archives and level 0 archives with a generic OS
    ///   identifier, a comment may follow the first NUL character in
    ///   the raw file name.
    ///
    /// Returns `None` if no comment can be obtained.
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
    /// Extracts the Unix user and group identifiers associated with the
    /// archived entry.
    ///
    /// Searches the extra headers and, where applicable, the extended
    /// area of level 0 headers.
    ///
    /// Returns a tuple of `(UID, GID)`, or `None` if the identifiers
    /// cannot be obtained.
    ///
    /// # Note
    ///
    /// The returned identifiers may not be meaningful on the target
    /// system, particularly if the archive originated from a different
    /// operating system.
    ///
    /// # Security
    ///
    /// The returned identifiers originate from the archive and must not
    /// be trusted. Callers should not restore file ownership without
    /// applying an appropriate ownership policy.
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
    /// Extracts the Unix permission flags associated with the archived
    /// entry.
    ///
    /// Searches the extra headers and, where applicable, the extended
    /// area of level 0 headers.
    ///
    /// Returns [`Permissions`] flags, or `None` if permission information
    /// cannot be obtained.
    ///
    /// OS-9 attributes are converted to their Unix equivalents.
    /// See [`From<Os9Attrs> for Permissions`](Permissions#impl-From%3COs9Attrs%3E-for-Permissions).
    ///
    /// # Note
    ///
    /// The returned flags are meaningful primarily for archives
    /// originating from Unix, OS-9, or OS-9/68k systems.
    ///
    /// # Security
    ///
    /// The returned permissions originate from the archive and must not
    /// be trusted. Callers should apply an appropriate permission policy
    /// before restoring them on the target filesystem.
    pub fn parse_unix_permissions(&self) -> Option<Permissions> {
        match self.parse_extended_attrs()? {
            Ok(perm) => Some(perm),
            Err(os9_attr) => Some(os9_attr.into())
        }
    }
    /// Extracts the OS-9 attributes associated with the archived entry.
    ///
    /// Searches the extra headers and, where applicable, the extended
    /// area of level 0 headers.
    ///
    /// Returns [`Os9Attrs`] flags, or `None` if attribute information
    /// cannot be obtained.
    ///
    /// # Note
    ///
    /// The returned attributes are meaningful primarily for archives
    /// originating from OS-9 or OS-9/68k systems.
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

/// Parses a packed 32-bit MS-DOS date and time value.
///
/// The upper 16 bits encode the date, and the lower 16 bits
/// encode the time with a resolution of two seconds.
///
/// The representable year range is 1980–2107.
///
/// The MS-DOS date and time format does not contain time zone
/// information and therefore represents a civil date and time
/// rather than an absolute instant.
///
/// Returns `None` if the encoded date or time is invalid.
///
/// # Examples
///
/// ```
/// use delharc::header::parse_msdos_datetime;
///
/// let dt = parse_msdos_datetime(0x0021_0000).unwrap();
/// assert_eq!(dt.year(), 1980);
/// assert_eq!(dt.month(), 1);
/// assert_eq!(dt.day(), 1);
///
/// assert!(parse_msdos_datetime(0).is_none());
/// ```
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

/// Parses a 64-bit Windows [FILETIME] timestamp.
///
/// The value represents the number of 100-nanosecond intervals
/// elapsed since January 1, 1601, at 00:00:00 UTC.
///
/// The returned timestamp represents an absolute instant and
/// preserves the full precision of the encoded value.
///
/// Returns `None` if the resulting timestamp is outside the
/// representable range of [`Timestamp`].
///
/// [FILETIME]: https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
pub fn parse_win_filetime(filetime: u64) -> Option<Timestamp> {
    let ft = i64::try_from(filetime)
        .ok()?
        - 116_444_736_000_000_000;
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
        assert!(DefaultPathOptions::should_replace(DefaultPathOptions::SEPARATOR));
        #[cfg(any(unix, windows))]
        assert!(PlatformPathOptions::should_replace(PlatformPathOptions::SEPARATOR));
        #[cfg(all(feature = "std", any(unix, windows)))]
        assert!(std::path::is_separator(PlatformPathOptions::SEPARATOR));
        assert_eq!(DefaultPathOptions::SEPARATOR, '/');
        assert_eq!(DefaultPathOptions::REPLACEMENT, '_');
        assert_eq!(DefaultPathOptions::CODE_PREFIX, '%');
        assert!(DefaultPathOptions::should_replace('/'));
        assert!(!DefaultPathOptions::should_replace('\\'));
        assert!(!DefaultPathOptions::should_replace(':'));
        for c in 0x20..0x7f {
            if c == b'/' {
                continue
            }
            assert!(!DefaultPathOptions::should_replace(c.into()));
        }
        for c in 0x20..0x7f {
            assert!(!DefaultPathOptions::should_encode(c));
        }
        #[cfg(unix)]
        {
            assert_eq!(PlatformPathOptions::SEPARATOR, '/');
            assert_eq!(PlatformPathOptions::REPLACEMENT, '_');
            assert_eq!(PlatformPathOptions::CODE_PREFIX, '%');
            assert!(PlatformPathOptions::should_replace('/'));
            assert!(!PlatformPathOptions::should_replace('\\'));
            assert!(!PlatformPathOptions::should_replace(':'));
            for c in 0x20..0x7f {
                if c == b'/' {
                    continue
                }
                assert!(!PlatformPathOptions::should_replace(c.into()));
            }
            for c in 0x20..0x7f {
                assert!(!PlatformPathOptions::should_encode(c));
            }
        }
        #[cfg(windows)]
        {
            assert_eq!(PlatformPathOptions::SEPARATOR, '\\');
            assert_eq!(PlatformPathOptions::REPLACEMENT, '_');
            assert_eq!(PlatformPathOptions::CODE_PREFIX, '%');
            assert!(PlatformPathOptions::should_replace('/'));
            assert!(PlatformPathOptions::should_replace('\\'));
            assert!(PlatformPathOptions::should_replace(':'));
            for c in 0x20..0x7f {
                if br"/\:".contains(&c) {
                    continue
                }
                assert!(!PlatformPathOptions::should_replace(c.into()));
            }
            for c in 0x20..0x7f {
                if br#""*<|>?"#.contains(&c) {
                    continue
                }
                assert!(!PlatformPathOptions::should_encode(c));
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
