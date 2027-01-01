//! MS-DOS file attributes.
use core::fmt;
use bitflags::bitflags;

bitflags! {
    #[derive(Default, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Clone, Copy)]
    /// MS-DOS file attributes associated with an archive entry.
    ///
    /// The lower six bits represent standard MS-DOS file attributes.
    /// Bit 6 is used by some LHA implementations to indicate a symbolic
    /// link. The remaining bits are reserved.
    ///
    /// These attributes describe the metadata stored in the archive
    /// and do not necessarily reflect the properties of a corresponding
    /// file on the target file system.
    ///
    /// Reserved bits are preserved. All 16 bits of the underlying
    /// representation are recognized by the bitflags API, although
    /// not all of them have a defined meaning.
    ///
    /// See also [`LhaHeader::msdos_attrs`](super::LhaHeader::msdos_attrs).
    pub struct MsDosAttrs: u16 {
        /// Read-only attribute.
        ///
        /// Indicates that the file is intended to be protected against
        /// modification.
        const READ_ONLY = 0b00000000_00000001;
        /// Hidden file attribute
        const HIDDEN    = 0b00000000_00000010;
        /// System file attribute
        const SYSTEM    = 0b00000000_00000100;
        /// Volume label attribute.
        ///
        /// Indicates a volume label rather than an ordinary file.
        const VOLUME    = 0b00000000_00001000;
        /// Directory attribute
        const SUBDIR    = 0b00000000_00010000;
        /// Archive attribute.
        ///
        /// Traditionally indicates that the file has been created or
        /// modified since it was last backed up.
        const ARCHIVE   = 0b00000000_00100000;
        /// Symbolic link attribute (LHA extension).
        ///
        /// This is not a standard MS-DOS file attribute. It is reportedly
        /// used by LHA implementations for the Sharp X68000 platform
        /// to indicate a symbolic link.
        const SYMLINK   = 0b00000000_01000000;
        /// Mask of the reserved attribute bits.
        ///
        /// These bits have no defined meaning in this representation.
        const RESERVED  = 0b11111111_10000000;
    }
}

impl MsDosAttrs {
    /// Returns `true` if the read-only attribute is set
    pub fn is_read_only(self) -> bool {
        self.intersects(MsDosAttrs::READ_ONLY)
    }
    /// Returns `true` if the hidden attribute is set
    pub fn is_hidden(self) -> bool {
        self.intersects(MsDosAttrs::HIDDEN)
    }
    /// Returns `true` if the system attribute is set
    pub fn is_system(self) -> bool {
        self.intersects(MsDosAttrs::SYSTEM)
    }
    /// Returns `true` if the volume label attribute is set
    pub fn is_volume(self) -> bool {
        self.intersects(MsDosAttrs::VOLUME)
    }
    /// Returns `true` if the directory attribute is set.
    ///
    /// See [`LhaHeader::is_directory()`](super::LhaHeader::is_directory)
    /// for determining whether an archive entry represents a directory
    /// or a symbolic link.
    pub fn is_subdir(self) -> bool {
        self.intersects(MsDosAttrs::SUBDIR)
    }
    /// Returns `true` if the archive attribute is set
    pub fn is_archive(self) -> bool {
        self.intersects(MsDosAttrs::ARCHIVE)
    }
    /// Returns `true` if the symbolic link attribute is set
    pub fn is_symlink(self) -> bool {
        self.intersects(MsDosAttrs::SYMLINK)
    }
}

/// Formats selected MS-DOS file attributes using symbolic notation.
///
/// The representation consists of five characters in the
/// following order:
///
/// * `A` — archive.
/// * `D` — directory.
/// * `S` — system.
/// * `H` — hidden.
/// * `R` — read-only.
///
/// A hyphen (`-`) represents an unset attribute.
///
/// The volume label, symbolic link, and reserved bits are not
/// represented in the output.
///
/// This representation is intended for display rather than
/// serialization.
impl fmt::Display for MsDosAttrs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut flags: [u8;5] = *b"ADSHR";
        let mask: usize = const {
                    MsDosAttrs::READ_ONLY.
            r#union(MsDosAttrs::HIDDEN).
            r#union(MsDosAttrs::SYSTEM).
            r#union(MsDosAttrs::SUBDIR).
            r#union(MsDosAttrs::ARCHIVE)
            .bits()
        }.into();
        let mut bit: usize = MsDosAttrs::ARCHIVE.bits().into();
        let perm: usize = self.bits().into();
        for ch in flags.iter_mut() {
            if (mask & bit) == 0 {
                bit >>= 1;
            }
            if (perm & bit) == 0 {
                *ch = b'-';
            }
            bit >>= 1;
        }
        str::from_utf8(&flags).unwrap().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    #[cfg(not(feature = "std"))]
    use alloc::string::ToString;
    use super::*;

    #[test]
    fn msdos_attributes_works() {
        assert!(MsDosAttrs::READ_ONLY.is_read_only());
        assert!(MsDosAttrs::HIDDEN.is_hidden());
        assert!(MsDosAttrs::SYSTEM.is_system());
        assert!(MsDosAttrs::VOLUME.is_volume());
        assert!(MsDosAttrs::SUBDIR.is_subdir());
        assert!(MsDosAttrs::ARCHIVE.is_archive());
        assert!(MsDosAttrs::SYMLINK.is_symlink());
        assert!(!MsDosAttrs::empty().is_read_only());
        assert!(!MsDosAttrs::empty().is_hidden());
        assert!(!MsDosAttrs::empty().is_system());
        assert!(!MsDosAttrs::empty().is_volume());
        assert!(!MsDosAttrs::empty().is_subdir());
        assert!(!MsDosAttrs::empty().is_archive());
        assert!(!MsDosAttrs::empty().is_symlink());
        assert_eq!(MsDosAttrs::READ_ONLY.to_string(), "----R");
        assert_eq!(MsDosAttrs::HIDDEN.to_string(),    "---H-");
        assert_eq!(MsDosAttrs::SYSTEM.to_string(),    "--S--");
        assert_eq!(MsDosAttrs::VOLUME.to_string(),    "-----");
        assert_eq!(MsDosAttrs::SUBDIR.to_string(),    "-D---");
        assert_eq!(MsDosAttrs::ARCHIVE.to_string(),   "A----");
        assert_eq!(MsDosAttrs::SYMLINK.to_string(),   "-----");
        assert_eq!(MsDosAttrs::RESERVED.to_string(),  "-----");
        assert_eq!(MsDosAttrs::empty().to_string(),   "-----");
        assert_eq!(MsDosAttrs::all().to_string(),     "ADSHR");
        assert_eq!((MsDosAttrs::READ_ONLY|
                    MsDosAttrs::HIDDEN|
                    MsDosAttrs::SYSTEM|
                    MsDosAttrs::SUBDIR|
                    MsDosAttrs::ARCHIVE).to_string(),   "ADSHR");
        assert_eq!((MsDosAttrs::READ_ONLY|
                    MsDosAttrs::ARCHIVE).to_string(),   "A---R");
        assert_eq!((MsDosAttrs::HIDDEN|
                    MsDosAttrs::SYSTEM|
                    MsDosAttrs::SUBDIR).to_string(),    "-DSH-");
    }

    #[test]
    fn msdos_reserved_bits_are_preserved() {
        assert_eq!(
            MsDosAttrs::from_bits(u16::MAX),
            Some(MsDosAttrs::all())
        );

        assert_eq!(
            MsDosAttrs::from_bits_truncate(u16::MAX).bits(),
            u16::MAX
        );

        assert_eq!(MsDosAttrs::RESERVED.to_string(), "-----");
    }
}
