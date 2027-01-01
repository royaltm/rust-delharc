//! LHA compression method identifiers and related conversions.
use core::fmt;
#[cfg(feature = "std")]
use std::io;

/// Compression methods recognized by the library.
///
/// Each variant corresponds to a five-byte compression method
/// identifier used in LHA or related archive formats.
///
/// Some variants represent uncompressed data or special archive
/// entries rather than actual compression algorithms.
///
/// Recognition of a compression method does not imply that
/// decompression is supported by the library.
///
/// Use [`Self::try_from()`] to interpret a raw identifier and
/// [`Self::as_identifier()`] to obtain its byte representation.
///
/// See also [`LhaHeader::compression_method()`](super::LhaHeader::compression_method).
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompressionMethod {
    /// Special method identifier `-lhd-` for directories and symbolic links.
    ///
    /// Does not represent a data compression algorithm.
    Lhd,
    /// Compression method `-lzs-` 
    Lzs,
    /// Storage method `-lz4-` (uncompressed data).
    ///
    /// Unrelated to the modern LZ4 compression algorithm.
    Lz4,
    /// Compression method `-lz5-` 
    Lz5,
    /// Storage method `-lh0-` (uncompressed data)
    Lh0,
    /// Compression method `-lh1-` 
    Lh1,
    /// Compression method `-lh4-` 
    Lh4,
    /// Compression method `-lh5-` 
    Lh5,
    /// Compression method `-lh6-` 
    Lh6,
    /// Compression method `-lh7-` 
    Lh7,
    /// Compression method `-lhx-` 
    Lhx,
    /// Storage method `-pm0-` (uncompressed data)
    Pm0,
    /// Compression method `-pm1-` 
    Pm1,
    /// Compression method `-pm2-` 
    Pm2,
}

/// An error indicating an unrecognized compression method identifier.
///
/// Contains the original five-byte identifier.
///
/// Returned by [`CompressionMethod::try_from()`] and
/// [`LhaHeader::compression_method()`](super::LhaHeader::compression_method).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnrecognizedCompressionMethod(pub [u8;5]);

/// Interprets a raw five-byte compression method identifier.
///
/// Identifiers are case-sensitive.
///
/// # Errors
///
/// Returns [`UnrecognizedCompressionMethod`] if the identifier
/// is not recognized.
impl TryFrom<&[u8;5]> for CompressionMethod {
    type Error = UnrecognizedCompressionMethod;
    fn try_from(s: &[u8;5]) -> Result<Self, Self::Error> {
        Ok(match s {
            b"-lhd-" => CompressionMethod::Lhd,
            b"-lzs-" => CompressionMethod::Lzs,
            b"-lz4-" => CompressionMethod::Lz4,
            b"-lz5-" => CompressionMethod::Lz5,
            b"-lh0-" => CompressionMethod::Lh0,
            b"-lh1-" => CompressionMethod::Lh1,
            b"-lh4-" => CompressionMethod::Lh4,
            b"-lh5-" => CompressionMethod::Lh5,
            b"-lh6-" => CompressionMethod::Lh6,
            b"-lh7-" => CompressionMethod::Lh7,
            b"-lhx-" => CompressionMethod::Lhx,
            b"-pm0-" => CompressionMethod::Pm0,
            b"-pm1-" => CompressionMethod::Pm1,
            b"-pm2-" => CompressionMethod::Pm2,
            _ => return Err(UnrecognizedCompressionMethod(*s))
        })
    }
}

impl CompressionMethod {
    /// Returns `true` if the method is [`Self::Lhd`].
    ///
    /// This method identifier is used for directories and symbolic links.
    ///
    /// See [`LhaHeader::is_directory()`](super::LhaHeader::is_directory)
    /// for determining whether an archive entry represents a directory
    /// or a symbolic link.
    #[inline]
    pub const fn is_directory(self) -> bool {
        matches!(self, CompressionMethod::Lhd)
    }

    /// Returns `true` if the method represents a data compression
    /// algorithm.
    ///
    /// Returns `false` for storage methods ([`Self::Lz4`],
    /// [`Self::Lh0`], and [`Self::Pm0`]) and the special method
    /// identifier [`Self::Lhd`].
    ///
    /// This does not indicate whether decompression of the method
    /// is supported by the library.
    #[inline]
    pub const fn is_compressed(self) -> bool {
        !matches!(self, CompressionMethod::Lhd|
                        CompressionMethod::Lz4|
                        CompressionMethod::Lh0|
                        CompressionMethod::Pm0)
    }

    /// Returns the five-byte identifier corresponding to this method.
    ///
    /// The returned identifier consists entirely of ASCII characters
    /// and is suitable for use in an archive entry header.
    ///
    /// The returned identifier can be converted back into the original
    /// variant using [`Self::try_from()`].
    pub const fn as_identifier(self) -> &'static [u8;5] {
        match self {
            CompressionMethod::Lhd => b"-lhd-",
            CompressionMethod::Lzs => b"-lzs-",
            CompressionMethod::Lz4 => b"-lz4-",
            CompressionMethod::Lz5 => b"-lz5-",
            CompressionMethod::Lh0 => b"-lh0-",
            CompressionMethod::Lh1 => b"-lh1-",
            CompressionMethod::Lh4 => b"-lh4-",
            CompressionMethod::Lh5 => b"-lh5-",
            CompressionMethod::Lh6 => b"-lh6-",
            CompressionMethod::Lh7 => b"-lh7-",
            CompressionMethod::Lhx => b"-lhx-",
            CompressionMethod::Pm0 => b"-pm0-",
            CompressionMethod::Pm1 => b"-pm1-",
            CompressionMethod::Pm2 => b"-pm2-",
        }
    }

    /// Returns the compression method identifier as an ASCII string.
    pub fn as_str(self) -> &'static str {
        let strid = self.as_identifier();
        assert!(strid.is_ascii(), "compression method identifiers must be ASCII");
        unsafe {
            // SAFETY: compression identifiers are ASCII-only,
            // validated with assert above
            core::str::from_utf8_unchecked(strid)
        }
    }
}

impl core::error::Error for UnrecognizedCompressionMethod {}

/// Formats the error message, including the unrecognized identifier
/// as an array of hexadecimal byte values.
impl fmt::Display for UnrecognizedCompressionMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unrecognized compression method: {:02x?}", self.0)
    }
}

/// Formats the compression method as its five-character ASCII
/// identifier.
///
/// See [`CompressionMethod::as_identifier()`] for the corresponding
/// byte representation.
impl fmt::Display for CompressionMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_str().fmt(f)
    }

}
/// Converts an unrecognized compression method error into an I/O
/// error of kind [`io::ErrorKind::InvalidData`].
///
/// The original error is retained as the underlying error.
#[cfg(feature = "std")]
impl From<UnrecognizedCompressionMethod> for io::Error {
    fn from(e: UnrecognizedCompressionMethod) -> Self {
        io::Error::new(io::ErrorKind::InvalidData, e)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(feature = "std"))]
    use alloc::string::ToString;
    use super::*;

    #[test]
    fn header_compression_works() {
        let methods = [
            (b"-lhd-", true,  false),
            (b"-lzs-", false, true),
            (b"-lz4-", false, false),
            (b"-lz5-", false, true),
            (b"-lh0-", false, false),
            (b"-lh1-", false, true),
            (b"-lh4-", false, true),
            (b"-lh5-", false, true),
            (b"-lh6-", false, true),
            (b"-lh7-", false, true),
            (b"-lhx-", false, true),
            (b"-pm0-", false, false),
            (b"-pm1-", false, true),
            (b"-pm2-", false, true),
        ];
        for (m, is_dir, is_comp) in methods {
            let cm = CompressionMethod::try_from(m).unwrap();
            assert_eq!(cm.as_identifier(), m);
            assert!(cm.as_identifier().is_ascii());
            assert_eq!(cm.is_directory(), is_dir);
            assert_eq!(cm.is_compressed(), is_comp);
            assert_eq!(cm.as_str(), <str>::from_utf8(m).unwrap());
            assert_eq!(cm.to_string().as_str(), <str>::from_utf8(m).unwrap());
        }
        let err = CompressionMethod::try_from(b"-xxx-").unwrap_err();
        assert!(err.to_string().starts_with("Unrecognized compression method: "));
        #[cfg(feature = "std")]
        assert!(std::io::Error::from(err).to_string().starts_with("Unrecognized compression method: "));
    }

    #[test]
    fn unrecognized_compression_method() {
        for identifier in [
            *b"-xxx-",
            *b"-LH5-",
            [0x00, 0x01, 0x0f, 0x80, 0xff],
        ] {
            assert_eq!(
                CompressionMethod::try_from(&identifier),
                Err(UnrecognizedCompressionMethod(identifier))
            );
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn compression_method_io_error() {
        let original = UnrecognizedCompressionMethod(*b"-xxx-");
        let err = io::Error::from(original);

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        assert_eq!(
            err.get_ref()
                .unwrap()
                .downcast_ref::<UnrecognizedCompressionMethod>(),
            Some(&original)
        );
    }
}
