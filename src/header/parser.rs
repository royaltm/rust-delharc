#[cfg(not(feature = "std"))]
use alloc::vec::Vec;
use core::{fmt::Write, num::Wrapping, slice};
use bytemuck::{NoUninit, AnyBitPattern, bytes_of_mut};
use crate::{
    error::{LhaError, LhaResult, LhaHeaderError},
    stub_io::Read,
    crc::Crc16,
};
use super::*;

/// LHA extra header type identifiers.
///
/// Used to identify extra headers yielded by
/// [`LhaHeader::iter_extra()`](super::LhaHeader::iter_extra).
///
/// Not all extra header types listed here are interpreted by the library.
pub mod ext {
    /// The "Common" header's CRC-16 field will always be reset to 0 in the parsed header data.
    /// This is the necessary condition to verify header's checksum.
    pub const EXT_HEADER_COMMON:       u8 = 0x00;
    /// The "File name" header may contain the entry's file name.
    pub const EXT_HEADER_FILENAME:     u8 = 0x01;
    /// The "Directory name" header may contain the directory of the entry.
    pub const EXT_HEADER_PATH:         u8 = 0x02;
    /// The "Multi-disc" header
    pub const EXT_HEADER_MULTI_DISC:   u8 = 0x39;
    /// The "Comment" header
    pub const EXT_HEADER_COMMENT:      u8 = 0x3F;
    /// The MS-DOS ["Attributes"](super::MsDosAttrs) header
    pub const EXT_HEADER_MSDOS_ATTRS:  u8 = 0x40;
    /// The "Windows time stamp" header
    pub const EXT_HEADER_WINDOWS_TIME: u8 = 0x41;
    /// An alias of [`EXT_HEADER_WINDOWS_TIME`]
    #[deprecated(note="please use `EXT_HEADER_WINDOWS_TIME` instead")]
    pub const EXT_HEADER_MSDOS_TIME:   u8 = EXT_HEADER_WINDOWS_TIME;
    /// The "File size" header with 64-bit file size information
    pub const EXT_HEADER_FILE_SIZES:   u8 = 0x42;
    /// An alias of [`EXT_HEADER_FILE_SIZES`]
    #[deprecated(note="please use `EXT_HEADER_FILE_SIZES` instead")]
    pub const EXT_HEADER_MSDOS_SIZE:   u8 = EXT_HEADER_FILE_SIZES;
    /// The UNIX ["Permission"](super::Permissions) header
    pub const EXT_HEADER_UNIX_PERM:    u8 = 0x50;
    /// The UNIX "GID UID" header
    pub const EXT_HEADER_UNIX_UIDGID:  u8 = 0x51;
    /// The UNIX "Group name" header
    pub const EXT_HEADER_UNIX_GROUP:   u8 = 0x52;
    /// The UNIX "User name" header
    pub const EXT_HEADER_UNIX_OWNER:   u8 = 0x53;
    /// The UNIX "Time stamp" header
    pub const EXT_HEADER_UNIX_TIME:    u8 = 0x54;
    /// The Mac "Capsule" header
    pub const EXT_HEADER_MAC_CAPSULE:  u8 = 0x7D;
    /// The OS/2 extended attributes header
    pub const EXT_HEADER_OS2_ATTR1:    u8 = 0x7E;
    /// Level 3 extended attributes header
    pub const EXT_HEADER_EXT_ATTRS:    u8 = 0x7F;
    /// The OS/9 extended attributes header
    pub const EXT_HEADER_OS9:          u8 = 0xCC;
    /// The metadata header, currently used by MorphOS to store file comments
    pub const EXT_HEADER_METADATA:     u8 = 0x71;
}

use ext::*;

/// An iterator over the extra headers of an LHA archive entry.
///
/// Each yielded byte slice consists of the extra header type identifier
/// (the first byte) followed by the header's data, excluding the
/// trailing length field of the next extra header.
///
/// Extra headers are yielded in archive order without allocating or
/// copying their contents.
///
/// See the [`ext`] module for known extra header type identifiers.
///
/// This iterator is created by [`LhaHeader::iter_extra()`].
///
/// # Notes
///
/// For headers successfully parsed by [`LhaHeader::read()`], each
/// yielded slice contains at least one byte.
///
/// If an [`LhaHeader`] is constructed or modified manually, the caller
/// must ensure that its `level`, `first_header_len`, and `extra_headers`
/// fields are mutually consistent. Otherwise, iteration may panic
/// or yield invalid extra header data.
///
/// # Examples
///
/// ```
/// use delharc::header::{LhaHeader, ext::EXT_HEADER_FILENAME};
///
/// fn raw_filename(header: &LhaHeader) -> Option<&[u8]> {
///     header.iter_extra().find_map(|extra| match extra {
///         [EXT_HEADER_FILENAME, data @ ..] => Some(data),
///         _ => None,
///     })
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ExtraHeaderIter<'a> {
    data: &'a [u8],
    header_length: u32,
    header_len32: bool
}

impl core::iter::FusedIterator for ExtraHeaderIter<'_> {}

impl<'a> Iterator for ExtraHeaderIter<'a> {
    /// A borrowed byte slice containing the extra header type
    /// identifier followed by the header's data.
    type Item = &'a [u8];
    /// Returns the next extra header, or `None` if the end of the
    /// extra header chain has been reached.
    ///
    /// # Panics
    ///
    /// Panics if the length of the current extra header exceeds
    /// the remaining data or is insufficient to contain the next
    /// header length field.
    fn next(&mut self) -> Option<Self::Item> {
        let header_length = self.header_length as usize;
        if header_length == 0 {
            return None
        }
        let (res, data) = self.data.split_at(header_length);
        let (res, len) = if self.header_len32 {
            res.split_last_chunk::<4>().map(|(dat, &len)|
                (dat, u32::from_le_bytes(len)))
        }
        else {
            res.split_last_chunk::<2>().map(|(dat, &len)|
                (dat, u16::from_le_bytes(len).into()))
        }.unwrap();
        self.header_length = len;
        self.data = data;
        Some(res)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.header_length == 0 {
            return (0, Some(0));
        }

        let min_header_len = if self.header_len32 { 4 } else { 2 };
        let upper = self.data.len() / min_header_len;

        (usize::from(upper != 0), Some(upper))
    }
}

/// Allocate at once this number of bytes maximum when reading variable size fields
const ALLOCATE_LIMIT_MAX: usize = 8*1024;

/// The raw LHA header fragment with a rigid structure
#[derive(Clone, Copy, Debug, Default, NoUninit, AnyBitPattern)]
#[repr(C)]
#[repr(packed)]
struct LhaRawBaseHeader {
    compression: [u8;5],
    compressed_size: [u8;4],
    original_size: [u8;4],
    last_modified: [u8;4],
    msdos_attrs: u8,
    lha_level: u8
}

/// The internal header parser object
struct Parser<'a, R> {
    rd: &'a mut R,
    /// A collected header's CRC-16 checksum
    crc: Crc16,
    /// A collected header's wrapping sum checksum
    csum: Wrapping<u8>,
    /// The number of bytes parsed so far
    len: usize
}

impl<R: Read> Parser<'_, R> {
    /// Read a next byte if there is one more in the stream increasing
    /// the parsed counter and updating the header CRC-16 checksum.
    ///
    /// NOTE: this function does not update the wrapping sum.
    fn read_u8_or_none(&mut self) -> LhaResult<Option<u8>, R> {
        let mut byte = 0u8;
        if 0 == self.rd.read_all(slice::from_mut(&mut byte)).map_err(LhaError::Io)? {
            return Ok(None)
        }
        self.update_checksums_no_wrapping_sum(slice::from_ref(&byte));
        Ok(Some(byte))
    }
    /// Read the next byte, increase the parsed counter and update all checksums
    fn read_u8(&mut self) -> LhaResult<u8, R> {
        let mut byte: u8 = 0;
        self.read_exact(slice::from_mut(&mut byte))?;
        Ok(byte)
    }
    /// Read the next 2 bytes, increase the parsed counter and update all checksums.
    /// Return an LE 16-bit value.
    fn read_u16(&mut self) -> LhaResult<u16, R> {
        let mut buf = [0u8;2];
        self.read_exact(&mut buf)?;
        Ok(u16::from_le_bytes(buf))
    }
    /// Read the next 4 bytes, increase the parsed counter and update all checksums.
    /// Return an LE 32-bit value.
    fn read_u32(&mut self) -> LhaResult<u32, R> {
        let mut buf = [0u8;4];
        self.read_exact(&mut buf)?;
        Ok(u32::from_le_bytes(buf))
    }
    /// Read the exact number of bytes, increase the parsed counter and update all
    /// checksums.
    fn read_exact(&mut self, buf: &mut [u8]) -> LhaResult<(), R> {
        self.rd.read_exact(buf).map_err(LhaError::Io)?;
        self.update_checksums(buf);
        Ok(())
    }
    /// Read the `limit` bytes into an newly allocated boxed slice, increase the
    /// parsed counter and update all checksums.
    fn read_limit(&mut self, limit: usize) -> LhaResult<Box<[u8]>, R> {
        let mut buf = Vec::new();
        self.read_limit_no_checksums(limit, &mut buf)?;
        self.update_checksums(&buf);
        Ok(buf.into_boxed_slice())
    }
    /// Increase the parser counter and update all header checksums from data
    fn update_checksums(&mut self, data: &[u8]) {
        self.update_checksums_no_wrapping_sum(data);
        self.csum = wrapping_csum(self.csum, data);
    }
    /// Increase the parser counter and update only the CRC-16 header checksum
    fn update_checksums_no_wrapping_sum(&mut self, data: &[u8]) {
        self.len += data.len();
        self.crc.digest(data);
    }
    /// Read the `limit` bytes into a vector.
    ///
    /// This function does not increase the parsed counter, nor updates any checksums.
    ///
    /// Take care not to allocate too much memory when doing so, until more data
    /// is read from the stream.
    fn read_limit_no_checksums(&mut self, mut limit: usize, buf: &mut Vec<u8>) -> LhaResult<(), R> {
        while limit != 0 {
            let chunk_size = limit.min(ALLOCATE_LIMIT_MAX);
            buf.try_reserve_exact(chunk_size).map_err(|err| LhaError::HeaderParse(err.into()))?;
            // FIXME: use BorrowedBuf once stabilized
            let spare_uninit = &mut buf.spare_capacity_mut()[..chunk_size];
            // SAFETY: assume read_exact is write-only
            let spare = unsafe { spare_uninit.assume_init_mut() };
            self.rd.read_exact(spare).map_err(LhaError::Io)?;
            // SAFETY: assume chunk_size was read into buf
            // this can't overflow because buf.len() + chunk_size <= buf.capacity()
            unsafe { buf.set_len(buf.len() + chunk_size); }
            limit -= chunk_size;
        }
        Ok(())
    }
}

impl LhaHeader {
    /// Reads and partially parses an LHA archive entry header from `rd`.
    ///
    /// Returns `Ok(Some(header))` on success, or `Ok(None)` if the
    /// end-of-archive marker (a zero byte) or the end of the input
    /// stream is encountered before reading a header.
    ///
    /// On successfully reading a header, `rd` is positioned immediately
    /// after the header, at the beginning of the archived entry's data,
    /// if any.
    ///
    /// This function validates header lengths and applicable header
    /// checksums. Only the following extra header types are interpreted
    /// during parsing:
    ///
    /// * ["Common"][EXT_HEADER_COMMON] — header CRC-16 validation.
    /// * ["MS-DOS Attributes"][EXT_HEADER_MSDOS_ATTRS] and
    ///   ["Extended Attributes"][EXT_HEADER_EXT_ATTRS] — MS-DOS file
    ///   attributes.
    /// * ["File size"][EXT_HEADER_FILE_SIZES] — 64-bit file sizes
    ///   in level 2 and 3 headers.
    ///
    /// The raw contents of the extra headers are available through
    /// [`LhaHeader::extra_headers`] and can be iterated over using
    /// [`LhaHeader::iter_extra()`].
    ///
    /// Additional archive entry properties can be obtained using the
    /// parsing methods provided by [`LhaHeader`].
    ///
    /// # Notes
    ///
    /// * The CRC-16 field of the ["Common"][EXT_HEADER_COMMON] extra
    ///   header is cleared during checksum validation and remains zero
    ///   in the returned extra header data.
    /// * For level 1 headers, the stored skip size is adjusted to exclude
    ///   the extra headers, yielding the actual compressed data size.
    /// * This function neither decompresses the archived entry's data
    ///   nor validates its data checksum.
    ///
    /// # Errors
    ///
    /// Returns an error if an underlying read operation fails, an
    /// unsupported header level is encountered, the header is malformed,
    /// or header checksum validation fails.
    pub fn read<R: Read>(rd: &mut R) -> LhaResult<Option<LhaHeader>, R> {
        let mut parser = Parser {
            rd, 
            crc: Crc16::default(),
            csum: Wrapping(0),
            len: 0
        };
        let header_len = match parser.read_u8_or_none()? {
            Some(0)|None => return Ok(None),
            Some(len) => len
        };
        let csum = parser.read_u8()?;
        // reset wrapping checksum which should not include the first 2 bytes
        parser.csum = Wrapping(0);

        // read base header
        let mut raw_header = LhaRawBaseHeader::default();
        parser.read_exact(bytes_of_mut(&mut raw_header))?;
        if raw_header.lha_level > 3 {
            return Err(LhaError::HeaderParse(LhaHeaderError::UnknownLevel))
        }

        // read filename if level 0 or 1
        let filename = if raw_header.lha_level < 2 {
            let filename_len = parser.read_u8()? as usize;
            if (header_len as usize) < parser.len + filename_len {
                return Err(LhaError::HeaderParse(LhaHeaderError::SizeMismatch))
            }
            parser.read_limit(filename_len)?
        }
        else {
            Box::new([])
        };

        // file CRC-16
        let file_crc = parser.read_u16()?;

        // OS-TYPE
        let mut os_type = 0;
        if raw_header.lha_level > 0 {
            os_type = parser.read_u8()?;
        }

        // extended area, only 0 and 1 level
        let mut extended_area: Box<[u8]> = Box::new([]);
        if raw_header.lha_level < 2 {
            let mut min_len = parser.len;
            if raw_header.lha_level == 0 {
                min_len -= 2; // no extra headers
            }
            let extended_len = (header_len as usize).checked_sub(min_len)
                              .ok_or(LhaHeaderError::SizeMismatch)?;
            if extended_len != 0 {
                extended_area = parser.read_limit(extended_len)?;
            }
        };

        // extra headers
        let mut long_header_len: u32 = 0; // a long header length found in level >= 2
        let mut first_header_len: u32 = 0;
        // establish the first extra header length and the long header length
        match raw_header.lha_level {
            1 => {
                first_header_len = parser.read_u16()? as u32;
            }
            2 => {
                long_header_len = u16::from_le_bytes([header_len, csum]) as u32;
                first_header_len = parser.read_u16()? as u32;
            }
            3 => {
                long_header_len = parser.read_u32()?;
                first_header_len = parser.read_u32()?;
                if header_len != 4 || csum != 0 {
                    return Err(LhaError::HeaderParse(LhaHeaderError::Level3Signature))
                }
            }
            _ => {}
        }

        // validate level 0 and 1 header checksum
        if raw_header.lha_level < 2 {
            if csum != parser.csum.0 {
                return Err(LhaError::HeaderParse(LhaHeaderError::WrappingSumMismatch))
            }
        }
        else if (long_header_len.saturating_sub(first_header_len) as usize) < parser.len {
            return Err(LhaError::HeaderParse(LhaHeaderError::LongSizeMismatch))
        }

        let mut extra_headers = Vec::new();
        let mut msdos_attrs = MsDosAttrs::from_bits_retain(raw_header.msdos_attrs as u16);
        let mut original_size = u32::from_le_bytes(raw_header.original_size) as u64;
        let mut compressed_size = u32::from_le_bytes(raw_header.compressed_size) as u64;
        let mut header_crc: Option<u16> = None;
        // read extra headers
        let mut extra_header_len = first_header_len as usize;
        while extra_header_len != 0 {
            // check long header length (level 2, 3)
            if long_header_len != 0 {
                if (long_header_len as usize).saturating_sub(extra_header_len) < parser.len - 2 {
                    return Err(LhaError::HeaderParse(LhaHeaderError::LongSizeMismatch))
                }
            }
            else if compressed_size < (extra_headers.len() as u64) + extra_header_len as u64  {
                // otherwise check skip size (level 1)
                return Err(LhaError::HeaderParse(LhaHeaderError::SkipSizeMismatch))
            }
            // append a single header
            parser.read_limit_no_checksums(extra_header_len, &mut extra_headers)?;
            assert!(extra_header_len <= extra_headers.len());
            let start = extra_headers.len() - extra_header_len;
            // slice off the last header with the length of the next header
            let header_with_len = &mut extra_headers[start..];
            {
                // split off the next header's length from the header body
                let (header, next_header_len) = if raw_header.lha_level == 3 {
                    header_with_len.split_last_chunk_mut::<4>().map(|(h, chunk)|
                        (h, u32::from_le_bytes(*chunk) as usize))
                }
                else {
                    header_with_len.split_last_chunk_mut::<2>().map(|(h, chunk)|
                        (h, u16::from_le_bytes(*chunk) as usize))
                }
                // header body must not be empty
                .filter(|(h, _)| !h.is_empty())
                .ok_or(LhaHeaderError::ExtendedHeaderSize)?;
                // check the header's content
                match header {
                    // we need to extract the CRC-16 from header and clear it in order to calculate checksum
                    [EXT_HEADER_COMMON, data @ ..] => {
                        if header_crc.is_some() {
                            return Err(LhaError::HeaderParse(LhaHeaderError::CommonHeader))
                        }
                        if let Some(crc) = data.get_mut(0..2) {
                            header_crc = read_u16(crc);
                            for p in crc.iter_mut() {
                                *p = 0;
                            }
                        }
                    }
                    [EXT_HEADER_MSDOS_ATTRS, data @ ..]|
                    [EXT_HEADER_EXT_ATTRS,   data @ ..] if data.len() >= 2 => {
                        let attrs = read_u16(&data[0..2]).unwrap();
                        msdos_attrs = MsDosAttrs::from_bits_retain(attrs);
                    }
                    [EXT_HEADER_FILE_SIZES, data @ ..] if raw_header.lha_level >= 2 && data.len() >= 16 => {
                        compressed_size = read_u64(&data[0..8]).unwrap();
                        original_size   = read_u64(&data[8..16]).unwrap();
                    }
                    _ => {}
                }
                // next header
                extra_header_len = next_header_len;
            }
            // update parser length and checksum from the last chunk
            parser.update_checksums_no_wrapping_sum(header_with_len);
        }

        // validate long header length
        if long_header_len != 0 &&
           long_header_len as usize != parser.len
        {
            if raw_header.lha_level == 2 && (long_header_len as usize) - 1 == parser.len
            {
                // read padding byte
                parser.read_u8()?;
            }
            else if raw_header.lha_level != 2 || long_header_len as usize != parser.len - 2
            {
                // some packers (Osk) don't include self in the header length
                return Err(LhaError::HeaderParse(LhaHeaderError::LongSizeMismatch))
            }
        }

        // validate headers CRC
        if let Some(crc) = header_crc && crc != parser.crc.sum16() {
            return Err(LhaError::HeaderParse(LhaHeaderError::Crc16Mismatch))
        }

        // adjust compressed size for level 1
        if raw_header.lha_level == 1 {
            compressed_size = compressed_size.checked_sub(extra_headers.len() as u64)
                .ok_or(LhaError::HeaderParse(LhaHeaderError::SkipSizeMismatch))?
        }

        let compression = raw_header.compression;
        let last_modified = u32::from_le_bytes(raw_header.last_modified);
        let extra_headers = extra_headers.into_boxed_slice();

        Ok(Some(LhaHeader {
            level: raw_header.lha_level,
            compression,
            compressed_size,
            original_size,
            filename,
            os_type,
            msdos_attrs,
            last_modified,
            file_crc,
            extended_area,
            first_header_len,
            extra_headers
        }))
    }

    /// Returns an iterator over the extra headers of this archive entry.
    ///
    /// Extra headers are yielded in the order in which they appear in
    /// the archive.
    ///
    /// See [`ExtraHeaderIter`] for the structure of the yielded byte slices.
    pub fn iter_extra(&self) -> ExtraHeaderIter<'_> {
        ExtraHeaderIter {
            data: &self.extra_headers,
            header_length: self.first_header_len,
            header_len32: self.level == 3
        }
    }
}

#[inline]
pub(super) fn read_u16(slice: &[u8]) -> Option<u16> {
    slice.as_array::<{size_of::<u16>()}>().copied().map(u16::from_le_bytes)
}

#[inline]
pub(super) fn read_u32(slice: &[u8]) -> Option<u32> {
    slice.as_array::<{size_of::<u32>()}>().copied().map(u32::from_le_bytes)
}

#[inline]
pub(super) fn read_u64(slice: &[u8]) -> Option<u64> {
    slice.as_array::<{size_of::<u64>()}>().copied().map(u64::from_le_bytes)
}

fn wrapping_csum(init: Wrapping<u8>, data: &[u8]) -> Wrapping<u8> {
    let sum: Wrapping<u8> = data.iter().copied().map(Wrapping).sum();
    sum + init
}

pub(super) fn split_data_at_nil_or_end(data: &[u8]) -> (&[u8], Option<&[u8]>) {
    match memchr::memchr(0, data) {
        Some(index) => {
            #[cfg(all(not(feature = "no-unsafe-assertions"), not(debug_assertions)))]
            unsafe {
                // SAFETY: memchr guarantee asserted condition
                core::hint::assert_unchecked(index < data.len());
            }
            (&data[0..index], Some(&data[index + 1..]))
        }
        None => (data, None)
    }
}

impl PathOptions for DefaultPathOptions {}

#[cfg(all(feature = "std", unix))]
impl PathOptions for PlatformPathOptions {
    const SEPARATOR: char = MAIN_SEPARATOR;
    #[inline(always)]
    fn is_separator(c: char) -> bool {
        std::path::is_separator(c)
    }
}

#[cfg(all(not(feature = "std"), unix))]
impl PathOptions for PlatformPathOptions {
    const SEPARATOR: char = '/';
    #[inline(always)]
    fn is_separator(c: char) -> bool {
        c == '/'
    }
}

#[cfg(windows)]
const WINDOWS_FORBIDDEN: &[u8] = br#"?*<>"|"#;

#[cfg(all(feature = "std", windows))]
impl PathOptions for PlatformPathOptions {
    const SEPARATOR: char = MAIN_SEPARATOR;
    #[inline(always)]
    fn is_separator(c: char) -> bool {
        std::path::is_separator(c) || c == ':'
    }

    #[inline(always)]
    fn is_forbidden(c: &u8) -> bool {
        WINDOWS_FORBIDDEN.contains(c)
    }
}

#[cfg(all(not(feature = "std"), windows))]
impl PathOptions for PlatformPathOptions {
    const SEPARATOR: char = '\\';
    #[inline(always)]
    fn is_separator(c: char) -> bool {
        c.is_ascii() && br#"/\:"#.contains(&(c as u8))
    }

    #[inline(always)]
    fn is_forbidden(c: &u8) -> bool {
        WINDOWS_FORBIDDEN.contains(c)
    }
}

pub(super) fn parse_pathname_append<P: PathOptions>(data: &[u8], path: &mut String) {
    path.reserve(data.len());
    // split by all possible path separators
    for part in data.split(|&c| matches!(c, 0xFF|b'/'|b'\\')) {
        match part {
            b"."|b".."|[] => {} // ignore malicious and empty paths
            comp => {
                if !path.is_empty() {
                    path.push(P::SEPARATOR);
                }
                raw_field_path_component_push::<P>(comp, path);
            }
        }
    }
}

/// Ensures field contains only allowed characters and converts to string according to PathOptions
/// and push to `out`.
pub(super) fn raw_field_path_component_push<P: PathOptions>(data: &[u8], out: &mut String) {
    let index = data.iter().position(|c|
            !(0x20..0x7f).contains(c)
            || P::is_forbidden(c)
            || P::is_separator(*c as char)
        ).unwrap_or(data.len());

    let (head, rest) = data.split_at(index);
    out.reserve(head.len().saturating_add(rest.len().saturating_mul(3)));
    // SAFETY: head was validated to contain ASCII-only characters
    out.push_str(unsafe {
        core::str::from_utf8_unchecked(head)
    });
    for byte in rest.iter() {
        if !(0x20..0x7f).contains(byte) || P::is_forbidden(byte) {
            write!(out, "{}{byte:02x}", P::CODE_PREFIX).unwrap();
        }
        else {
            let c = *byte as char;
            if P::is_separator(c) {
                out.push(P::REPLACEMENT);
            }
            else {
                out.push(c);
            }
        }
    }
}

/// Ensures field contains only ASCII characters and replaces non-ASCII with %HH.
pub(super) fn raw_field_to_string(data: &[u8]) -> Cow<'_, str> {
    if let Some(index) = data.iter().position(|c| !(0x20..0x7f).contains(c))
    {
        let (head, rest) = data.split_at(index);
        let mut out = String::with_capacity(head.len().saturating_add(rest.len().saturating_mul(3)));
        // SAFETY: head was validated to contain ASCII-only characters
        out.push_str(unsafe {
            core::str::from_utf8_unchecked(head)
        });
        for byte in rest.iter() {
            match byte {
                0x00..=0x1f|
                0x7f..=0xff => {
                    write!(out, "%{byte:02x}").unwrap();
                }
                &ch => out.push(ch as char),
            }
        }
        Cow::Owned(out)
    }
    else {
        // SAFETY: data was validated to contain ASCII-only characters
        unsafe {
            Cow::Borrowed(core::str::from_utf8_unchecked(data))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filename_parser_works() {
        fn parse_filename<P: PathOptions>(data: &[u8]) -> String {
            let mut out = String::new();
            raw_field_path_component_push::<P>(data, &mut out);
            out
        }
        assert_eq!("", parse_filename::<DefaultPathOptions>(b""));
        assert_eq!("Hello World!", parse_filename::<DefaultPathOptions>(b"Hello World!"));
        assert_eq!("_Hello_World_", parse_filename::<DefaultPathOptions>(b"/Hello/World/"));
        assert_eq!(r"\Hello_\World\", parse_filename::<DefaultPathOptions>(br"\Hello/\World\"));
        #[cfg(windows)]
        {
            assert_eq!("_Hello_World_", parse_filename::<PlatformPathOptions>(br"/Hello/World/"));
            assert_eq!("_Hello_World_", parse_filename::<PlatformPathOptions>(br"\Hello\World\"));
            assert_eq!("_Hello__World_", parse_filename::<PlatformPathOptions>(br"\Hello/\World\"));
            assert_eq!("_%22%3cHello%3f%7c%2aWorld%2a%3e%22_", parse_filename::<PlatformPathOptions>(br#"/"<Hello?|*World*>"\"#));
        }
        #[cfg(unix)]
        {
            assert_eq!("_Hello_World_", parse_filename::<PlatformPathOptions>(br"/Hello/World/"));
            assert_eq!(r"\Hello\World\", parse_filename::<PlatformPathOptions>(br"\Hello\World\"));
            assert_eq!(r"\Hello_\World\", parse_filename::<PlatformPathOptions>(br"\Hello/\World\"));
            assert_eq!(r#"_"<Hello?|*World*>"\"#, parse_filename::<PlatformPathOptions>(br#"/"<Hello?|*World*>"\"#));
        }
        assert_eq!("Hello%00World%7f", parse_filename::<DefaultPathOptions>(b"Hello\x00World\x7f"));
        assert_eq!("Hello%01World%ff", parse_filename::<DefaultPathOptions>(b"Hello\x01World\xff"));
        assert_eq!("He_llo%00World%ff", parse_filename::<DefaultPathOptions>(b"He/llo\x00World\xff"));
        assert_eq!("_Hello%1fWorld%80", parse_filename::<DefaultPathOptions>(b"/Hello\x1fWorld\x80"));
    }

    #[test]
    fn raw_field_parser_works() {
        assert_eq!(Cow::Borrowed(""), raw_field_to_string(b""));
        assert_eq!(Cow::Borrowed("Constant Comment"), raw_field_to_string(b"Constant Comment"));
        let res = raw_field_to_string(b"Constant\x00Comment");
        assert_eq!("Constant%00Comment", res);
        assert!(matches!(res, Cow::Owned(..)));
        let res = raw_field_to_string(b"\x7fConstant\x1f\x20Comment\xff\x80");
        assert_eq!("%7fConstant%1f Comment%ff%80", res);
        assert!(matches!(res, Cow::Owned(..)));
    }

   #[test]
    fn split_data_at_nil_or_end_works() {
        assert_eq!((&b"Foo"[..], None), split_data_at_nil_or_end(b"Foo"));
        assert_eq!((&b"Foo"[..], Some(&b"Bar"[..])), split_data_at_nil_or_end(b"Foo\x00Bar"));
        assert_eq!((&[][..], Some(&b"Bar"[..])), split_data_at_nil_or_end(b"\x00Bar"));
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn path_parser_works() {
        #[cfg(feature = "std")]
        assert!(std::path::is_separator('/'));
        path_parser_works_impl::<PlatformPathOptions>();
    }

    #[test]
    fn path_parser_display_works() {
        assert_eq!(DefaultPathOptions::SEPARATOR, '/');
        path_parser_works_impl::<DefaultPathOptions>();
    }

    fn path_parser_works_impl<P: PathOptions>() {
        #[cfg(not(feature = "std"))]
        use crate::alloc::format;

        let parse_pathname = |data: &[u8]| -> String {
            let mut path = String::new();
            parse_pathname_append::<P>(data, &mut path);
            assert!(!path.starts_with(P::SEPARATOR));
            #[cfg(feature = "std")]
            {
                assert!(std::path::Path::new(&path).is_relative());
            }
            path
        };

        assert!(P::is_separator('/'));
        let path = parse_pathname(b"");
        assert_eq!("", path);
        let path = parse_pathname(b"/");
        assert_eq!("", path);
        let path = parse_pathname(br"\");
        assert_eq!("", path);
        let path = parse_pathname(b"\xFF");
        assert_eq!("", path);
        let path = parse_pathname(b"//");
        assert_eq!("", path);
        let path = parse_pathname(br"\\");
        assert_eq!("", path);
        let path = parse_pathname(b"\xFF\xFF");
        assert_eq!("", path);
        let path = parse_pathname(br".");
        assert_eq!("", path);
        let path = parse_pathname(br"..");
        assert_eq!("", path);
        let path = parse_pathname(br"./..");
        assert_eq!("", path);
        let path = parse_pathname(br".\..");
        assert_eq!("", path);
        let path = parse_pathname(br"/..\./");
        assert_eq!("", path);
        let path = parse_pathname(br"\../.\");
        assert_eq!("", path);
        let path = parse_pathname(br"foo/bar\baz");
        let expect = format!("foo{}bar{}baz", P::SEPARATOR, P::SEPARATOR);
        assert_eq!(expect, path);
        let path = parse_pathname(br"\foo/bar\baz/");
        let expect = format!("foo{}bar{}baz", P::SEPARATOR, P::SEPARATOR);
        assert_eq!(expect, path);
        let path = parse_pathname(br"/foo\bar/baz\");
        let expect = format!("foo{}bar{}baz", P::SEPARATOR, P::SEPARATOR);
        assert_eq!(expect, path);
        let path = parse_pathname(b"foo\xffbar\xff\xffbaz");
        let expect = format!("foo{}bar{}baz", P::SEPARATOR, P::SEPARATOR);
        assert_eq!(expect, path);
        let path = parse_pathname(b"\xfffoo\xffb\x91ar\xff\xffbaz\xff");
        let expect = format!("foo{}b%91ar{}baz", P::SEPARATOR, P::SEPARATOR);
        assert_eq!(expect, path);
    }

    #[test]
    fn header_parse_errors() {
        #[cfg(not(feature = "std"))]
        use crate::alloc::string::ToString;
        let mut data: &[u8];
        data = &[]; assert!(LhaHeader::read(&mut data).unwrap().is_none());
        data = &[0]; assert!(LhaHeader::read(&mut data).unwrap().is_none());
        data = &[0, 0xff]; assert!(LhaHeader::read(&mut data).unwrap().is_none());
        let test_error = |mut data: &[u8], expect| {
            let err = LhaHeader::read(&mut data).unwrap_err();
            assert!(matches!(err, LhaError::HeaderParse(ref e) if e == &expect),
                        "{:?} != {:?}", err, expect);
            assert!(err.to_string().starts_with("while parsing LHA header: "));
        };
        let test_error_eof = |mut data: &[u8]| {
            let _err = LhaHeader::read(&mut data).unwrap_err();
            #[cfg(feature = "std")]
            assert!(matches!(_err, LhaError::Io(ref e) if e.kind() == std::io::ErrorKind::UnexpectedEof),
                    "{:?} != EOF", _err);
        };
        test_error(b"\x01\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x04", LhaHeaderError::UnknownLevel);
        test_error(b"\x08\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x03\0\0M\0\0\0\0\0\0\0\0",
                                            LhaHeaderError::Level3Signature);
        test_error(b"\xff\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x01\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\xff\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x02\0\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\x04\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x03\0\0M\xff\0\0\0\x01\0\0\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\x04\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x03\0\0M\xff\0\0\0\x02\0\0\0\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\x04\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x03\0\0M\xff\0\0\0\x03\0\0\0\0\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\x04\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x03\0\0M\xff\0\0\0\x04\0\0\0\0\0\0\0",
                                            LhaHeaderError::ExtendedHeaderSize);
        test_error(b"\x15\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x00\0\0\0",
                                            LhaHeaderError::SizeMismatch);
        test_error(b"\x18\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x01\0\0\0M\0\0",
                                            LhaHeaderError::SizeMismatch);
        test_error(b"\x19\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\0\0",
                                            LhaHeaderError::LongSizeMismatch);
        test_error(b"\x1C\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\0\0",
                                            LhaHeaderError::LongSizeMismatch);
        test_error(b"\x22\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0",
                                            LhaHeaderError::LongSizeMismatch);
        test_error_eof(b"\x21\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0");
        data = b"\x20\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0";
        LhaHeader::read(&mut data).unwrap();
        test_error(b"\x1F\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0",
                                            LhaHeaderError::LongSizeMismatch);
        data = b"\x1E\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0";
        LhaHeader::read(&mut data).unwrap();
        test_error(b"\x1D\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x03\0\0\x03\0\0\0\0",
                                            LhaHeaderError::LongSizeMismatch);
        test_error(b"\x16\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x00\0\0\0",
                                            LhaHeaderError::WrappingSumMismatch);
        test_error(b"\x19\xCF-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x01\0\0\0M\x03\0",
                                            LhaHeaderError::SkipSizeMismatch);
        test_error(b"\x24\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x05\0\0\0\0\x05\0\0\0\0\0\0",
                                            LhaHeaderError::CommonHeader);
        test_error(b"\x1F\0-lh0-\0\0\0\0\0\0\0\0\0\0\0\0\x20\x02\0\0M\x05\0\0\0\0\0\0",
                                            LhaHeaderError::Crc16Mismatch);
    }

    fn assert_iterator_contract<I>(mut iter: I, expected_len: usize)
        where I: Iterator + core::iter::FusedIterator,
    {
        for remaining in (0..=expected_len).rev() {
            let (lower, upper) = iter.size_hint();

            assert!(
                lower <= remaining,
                "lower bound {lower} exceeds remaining count {remaining}"
            );

            if let Some(upper) = upper {
                assert!(
                    upper >= remaining,
                    "upper bound {upper} is below remaining count {remaining}"
                );
            }

            if remaining != 0 {
                assert!(iter.next().is_some());
            }
        }

        assert_eq!(iter.size_hint(), (0, Some(0)));

        for _ in 0..3 {
            assert!(iter.next().is_none());
            assert_eq!(iter.size_hint(), (0, Some(0)));
        }
    }

    fn assert_size_hint(mut iter: ExtraHeaderIter<'_>) {
        loop {
            let remaining = iter.clone().count();
            let (lower, upper) = iter.size_hint();

            assert!(lower <= remaining);

            if let Some(upper) = upper {
                assert!(remaining <= upper);
            }

            if iter.next().is_none() {
                assert_eq!(remaining, 0);
                assert_eq!(iter.size_hint(), (0, Some(0)));
                break;
            }
        }
    }

    #[test]
    fn extra_header_iter_empty_works() {
        for header_len32 in [false, true] {
            let iter_templ = ExtraHeaderIter {
                header_length: 0,
                header_len32,
                data: &[],
            };
            let mut iter = iter_templ.clone();

            assert_eq!(iter.size_hint(), (0, Some(0)));

            for _ in 0..3 {
                assert_eq!(iter.next(), None);
                assert_eq!(iter.size_hint(), (0, Some(0)));
            }
            assert_iterator_contract(iter_templ.clone(), 0);
            assert_size_hint(iter_templ);
        }
    }

    #[test]
    fn extra_header_iter_size_hint16_works() {
        let data = [
            0x01,             5, 0,
            0x02, b'a', b'b', 4, 0,
            0x03, b'c',       0, 0,
        ];

        let iter_templ = ExtraHeaderIter {
            header_length: 3,
            header_len32: false,
            data: &data,
        };

        let mut iter = iter_templ.clone();

        assert_eq!(iter.size_hint(), (1, Some(6)));

        assert_eq!(iter.next(), Some(&[0x01][..]));
        assert_eq!(iter.size_hint(), (1, Some(4)));

        assert_eq!(iter.next(), Some(&[0x02, b'a', b'b'][..]));
        assert_eq!(iter.size_hint(), (1, Some(2)));

        assert_eq!(iter.next(), Some(&[0x03, b'c'][..]));
        assert_eq!(iter.size_hint(), (0, Some(0)));

        for _ in 0..3 {
            assert_eq!(iter.next(), None);
            assert_eq!(iter.size_hint(), (0, Some(0)));
        }

        assert_iterator_contract(iter_templ.clone(), 3);
        assert_size_hint(iter_templ);

    }

    #[test]
    fn extra_header_iter_size_hint32_works() {
        let data = [
            0x01,             7, 0, 0, 0,
            0x02, b'a', b'b',  6, 0, 0, 0,
            0x03, b'c',        0, 0, 0, 0,
        ];

        let iter_templ = ExtraHeaderIter {
            header_length: 5,
            header_len32: true,
            data: &data,
        };

        let mut iter = iter_templ.clone();

        assert_eq!(iter.size_hint(), (1, Some(4)));

        assert_eq!(iter.next(), Some(&[0x01][..]));
        assert_eq!(iter.size_hint(), (1, Some(3)));

        assert_eq!(iter.next(), Some(&[0x02, b'a', b'b'][..]));
        assert_eq!(iter.size_hint(), (1, Some(1)));

        assert_eq!(iter.next(), Some(&[0x03, b'c'][..]));
        assert_eq!(iter.size_hint(), (0, Some(0)));

        for _ in 0..3 {
            assert_eq!(iter.next(), None);
            assert_eq!(iter.size_hint(), (0, Some(0)));
        }

        assert_iterator_contract(iter_templ.clone(), 3);
        assert_size_hint(iter_templ);
    }

    #[test]
    fn extra_header_iter_trailing_data_works() {
        let data = [
            0x01, 0, 0,
            0xff, 0xff, 0xff,
        ];

        let mut iter = ExtraHeaderIter {
            header_length: 3,
            header_len32: false,
            data: &data,
        };

        assert_eq!(iter.size_hint(), (1, Some(3)));
        assert_eq!(iter.next(), Some(&[0x01][..]));

        assert_eq!(iter.size_hint(), (0, Some(0)));

        for _ in 0..3 {
            assert_eq!(iter.next(), None);
            assert_eq!(iter.size_hint(), (0, Some(0)));
        }
    }

    #[test]
    fn extra_header_iter_is_fused() {
        fn assert_fused<T: core::iter::FusedIterator>() {}

        assert_fused::<ExtraHeaderIter<'static>>();
    }
}
