//! LHA operating system identifiers and related conversions.
use core::fmt;
#[cfg(feature = "std")]
use std::io;

/// An error indicating an unrecognized operating system identifier.
///
/// Contains the original identifier byte.
///
/// Returned by [`OsType::try_from()`] and
/// [`LhaHeader::parse_os_type()`](super::LhaHeader::parse_os_type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnrecognizedOsType(pub u8);

/// Operating system identifiers used in LHA archive entry headers.
///
/// These identifiers indicate the originating operating system,
/// platform, or archiving tool and may affect the interpretation
/// of other header fields.
///
/// Each variant's discriminant corresponds to its encoded
/// identifier byte.
///
/// Use [`TryFrom<u8>`] to interpret a raw identifier and
/// [`From<OsType>`] to obtain its byte representation.
///
/// An unspecified operating system is represented by
/// [`Self::Generic`]. Unrecognized identifier bytes are reported
/// as [`UnrecognizedOsType`] rather than mapped to this variant.
///
/// See [`LhaHeader::parse_os_type()`](super::LhaHeader::parse_os_type).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[repr(u8)]
#[derive(Default)]
pub enum OsType {
    /// Unspecified operating system.
    ///
    /// Commonly encountered in level 0 headers, which do not
    /// contain a dedicated operating system identifier field.
    #[default]
    Generic =            0x00,
    /// Microsoft MS-DOS
    MsDos =              b'M',
    /// Microsoft Windows 95 and related Windows 9x systems
    Win95 =              b'w',
    /// Microsoft Windows NT
    WinNt =              b'W',
    /// Unix and Unix-like operating systems
    Unix =               b'U',
    /// IBM OS/2
    Os2 =                b'2',
    /// Classic Macintosh operating system (Mac OS).
    MacOs =              b'm',
    /// Amiga OS
    Amiga =              b'A',
    /// Atari TOS
    Atari =              b'a',
    /// Java Virtual Machine (JVM)
    Java =               b'J',
    /// Digital Research CP/M
    Cpm =                b'C',
    /// Digital Research FlexOS
    FlexOs =             b'F',
    /// Fujitsu Runser for the FM-7 platform
    Runser =             b'R',
    /// Fujitsu Towns OS for the FM Towns platform
    TownsOs =            b'T',
    /// Microware OS-9
    Os9 =                b'9',
    /// Microware OS-9/68k
    Osk =                b'K',
    /// Presumed OS/386 identifier.
    ///
    /// The exact originating operating system is uncertain.
    Os386 =              b'3',
    /// Human68k for the Sharp X68000 platform
    Human68k =           b'H',
    /// OS-9 for the Sharp X68000 platform
    Xosk =               b'X',
    /// Identifier used by the LHARK archiving tool for DOS.
    ///
    /// Encoded as an ASCII space (`0x20`).
    Lhark =              b' '
}

/// Converts an operating system identifier into its encoded byte
/// representation.
impl From<OsType> for u8 {
    fn from(ostype: OsType) -> u8 {
        ostype as u8
    }
}

/// Interprets a raw operating system identifier byte.
///
/// # Errors
///
/// Returns [`UnrecognizedOsType`] if the identifier is not
/// recognized.
impl TryFrom<u8> for OsType {
    type Error = UnrecognizedOsType;
    fn try_from(ostype: u8) -> Result<Self, Self::Error> {
        Ok(match ostype {
            0x00 => OsType::Generic,
            b'M' => OsType::MsDos,
            b'w' => OsType::Win95,
            b'W' => OsType::WinNt,
            b'U' => OsType::Unix,
            b'2' => OsType::Os2,
            b'm' => OsType::MacOs,
            b'A' => OsType::Amiga,
            b'a' => OsType::Atari,
            b'J' => OsType::Java,
            b'C' => OsType::Cpm,
            b'F' => OsType::FlexOs,
            b'R' => OsType::Runser,
            b'T' => OsType::TownsOs,
            b'9' => OsType::Os9,
            b'K' => OsType::Osk,
            b'3' => OsType::Os386,
            b'H' => OsType::Human68k,
            b'X' => OsType::Xosk,
            b' ' => OsType::Lhark,
            _ => return Err(UnrecognizedOsType(ostype))
        })
    }
}

/// Converts an operating system identifier into a human-readable
/// static string.
///
/// An unspecified operating system ([`OsType::Generic`]) is
/// represented by a hyphen (`-`).
///
/// The returned string is intended for display rather than
/// serialization.
impl From<OsType> for &'static str {
    fn from(ostype: OsType) -> &'static str {
        match ostype {
            OsType::Generic => "-",
            OsType::MsDos => "MS-DOS",
            OsType::Win95 => "Win9x",
            OsType::WinNt => "WinNT",
            OsType::Unix => "UNIX",
            OsType::Os2 => "OS/2",
            OsType::MacOs => "MacOS",
            OsType::Amiga => "Amiga",
            OsType::Atari => "Atari",
            OsType::Java => "Java",
            OsType::Cpm => "CP/M",
            OsType::FlexOs => "FLEX",
            OsType::Runser => "Runser",
            OsType::TownsOs => "TownsOS",
            OsType::Os9 => "OS-9",
            OsType::Osk => "OS-9/68K",
            OsType::Os386 => "OS-386",
            OsType::Human68k => "Human68K",
            OsType::Xosk => "OS-9/X68",
            OsType::Lhark => "LHARK",
        }
    }
}

/// Formats the operating system identifier using its human-readable
/// string representation.
///
/// An unspecified operating system is displayed as `-`.
impl fmt::Display for OsType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        <&str>::from(*self).fmt(f)
    }
}

impl core::error::Error for UnrecognizedOsType {}

/// Formats the error message, including the unrecognized identifier
/// byte as a decimal integer.
impl fmt::Display for UnrecognizedOsType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Unrecognized OS type: {:#04x}", self.0)
 
    }
}

/// Converts an unrecognized operating system identifier error into
/// an I/O error of kind [`io::ErrorKind::InvalidData`].
///
/// The original error is retained as the underlying error.
#[cfg(feature = "std")]
impl From<UnrecognizedOsType> for io::Error {
    fn from(e: UnrecognizedOsType) -> Self {
        io::Error::new(io::ErrorKind::InvalidData, e)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(feature = "std"))]
    use alloc::string::ToString;
    use super::*;

    #[test]
    fn ostype_works() {
        let oses = [
            0x00,
            b'M',
            b'w',
            b'W',
            b'U',
            b'2',
            b'm',
            b'A',
            b'a',
            b'J',
            b'C',
            b'F',
            b'R',
            b'T',
            b'9',
            b'K',
            b'3',
            b'H',
            b'X',
            b' ',
        ];
        for osbyte in oses {
            let os = OsType::try_from(osbyte).unwrap();
            assert_eq!(u8::from(os), osbyte);
            assert!(!os.to_string().is_empty());
        }
        let err = OsType::try_from(0xff).unwrap_err();
        assert!(err.to_string().starts_with("Unrecognized OS type: "));
        #[cfg(feature = "std")]
        assert!(std::io::Error::from(err).to_string().starts_with("Unrecognized OS type: "));
    }

    #[test]
    fn ostype_default() {
        assert_eq!(OsType::default(), OsType::Generic);
        assert_eq!(u8::from(OsType::default()), 0);
        assert_eq!(OsType::default().to_string(), "-");
    }

    #[cfg(feature = "std")]
    #[test]
    fn ostype_io_error() {
        let err = io::Error::from(UnrecognizedOsType(0xff));

        assert_eq!(err.kind(), io::ErrorKind::InvalidData);

        let original = err
            .get_ref()
            .unwrap()
            .downcast_ref::<UnrecognizedOsType>();

        assert_eq!(original, Some(&UnrecognizedOsType(0xff)));
    }

}
