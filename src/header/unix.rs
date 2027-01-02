//! Unix file modes and permission flags.
use core::fmt;
use bitflags::bitflags;

bitflags! {
    #[derive(Default, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Clone, Copy)]
    /// Unix file mode bits representing an archive entry's file type,
    /// access permissions, and special mode bits.
    ///
    /// The bits follow the conventional Unix file mode layout:
    ///
    /// * Bits 0–8: read, write, and execute permissions.
    /// * Bits 9–11: sticky, set-group-ID, and set-user-ID bits.
    /// * Bits 12–15: file type.
    ///
    /// File type values are mutually exclusive encodings rather than
    /// independent flags. Use [`Self::is_dir`], [`Self::is_file`], and
    /// [`Self::is_link`] to determine the encoded file type.
    ///
    /// See [`LhaHeader::parse_unix_permissions`].
    ///
    /// # Security
    ///
    /// Permission and file type bits obtained from an untrusted archive
    /// should not be applied directly to the target file system without
    /// appropriate validation.
    ///
    /// In particular, consider whether set-user-ID and set-group-ID bits
    /// should be preserved when extracting archive entries.
    ///
    /// # Note
    ///
    /// Do not use [`Self::contains`] or [`Self::intersects`] to test
    /// for a particular file type. Use the dedicated file type
    /// predicate methods instead.
    ///
    /// # Examples
    ///
    /// To check specific permissions for individual permission classes,
    /// combine [`Self::user()`], [`Self::group()`], or [`Self::other()`]
    /// with [`Self::is_executable()`], [`Self::is_writable()`] or
    /// [`Self::is_readable()`]:
    ///
    /// ```
    /// use delharc::header::Permissions;
    ///
    /// let perm = Permissions::from_bits_truncate(0o100750);
    ///
    /// assert!(perm.user().is_executable());
    /// assert!(perm.user().is_writable());
    /// assert!(perm.user().is_readable());
    /// assert!(perm.group().is_executable());
    /// assert!(!perm.group().is_writable());
    /// assert!(perm.group().is_readable());
    /// assert!(!perm.other().is_executable());
    /// assert!(!perm.other().is_writable());
    /// assert!(!perm.other().is_readable());
    /// ```
    ///
    /// [`LhaHeader::parse_unix_permissions`]: super::LhaHeader::parse_unix_permissions
    pub struct Permissions: u16 {
        /// Execute/search permission for others
        const X_OTHER    = 0b00000000_00000001;
        ///  Write permission for others
        const W_OTHER    = 0b00000000_00000010;
        /// Read permission for others
        const R_OTHER    = 0b00000000_00000100;
        /// Mask of the permission bits for others
        const PERM_OTHER = 0b00000000_00000111;
        /// Execute/search permission for the owning group
        const X_GROUP    = 0b00000000_00001000;
        /// Write permission for the owning group
        const W_GROUP    = 0b00000000_00010000;
        /// Read permission for the owning group
        const R_GROUP    = 0b00000000_00100000;
        /// Mask of the owning group's permission bits
        const PERM_GROUP = 0b00000000_00111000;
        /// Execute/search permission for the owner
        const X_USER     = 0b00000000_01000000;
        /// Write permission for the owner
        const W_USER     = 0b00000000_10000000;
        /// Read permission for the owner
        const R_USER     = 0b00000001_00000000;
        /// Mask of the owner's permission bits
        const PERM_USER  = 0b00000001_11000000;
        /// Sticky bit (restricted deletion and renaming in directories)
        const STICKY     = 0b00000010_00000000;
        /// Set-group-ID (setgid) bit.
        const SET_GID    = 0b00000100_00000000;
        /// Set-user-ID (setuid) bit.
        const SET_UID    = 0b00001000_00000000;
        /// Mask of the file type bits
        const TYPE_MASK  = 0b11110000_00000000;
        /// File type value representing a directory
        const TYPE_DIR   = 0b01000000_00000000;
        /// File type value representing a regular file
        const TYPE_FILE  = 0b10000000_00000000;
        /// File type value representing a symbolic link
        const TYPE_LINK  = 0b10100000_00000000;
    }
}

impl Permissions {
    /// Returns `true` if the encoded file type is a directory
    pub fn is_dir(self) -> bool {
        self.intersection(Permissions::TYPE_MASK) == Permissions::TYPE_DIR
    }
    /// Returns `true` if the encoded file type is a regular file
    pub fn is_file(self) -> bool {
        self.intersection(Permissions::TYPE_MASK) == Permissions::TYPE_FILE
    }
    /// Returns `true` if the encoded file type is a symbolic link.
    pub fn is_link(self) -> bool {
        self.intersection(Permissions::TYPE_MASK) == Permissions::TYPE_LINK
    }
    /// Returns only the owner's read, write, and execute permission bits.
    ///
    /// The returned bits retain their original positions.
    pub fn user(self) -> Self {
        self.intersection(Permissions::PERM_USER)
    }
    /// Returns only the owning group's read, write, and execute permission bits.
    ///
    /// The returned bits retain their original positions.
    pub fn group(self) -> Self {
        self.intersection(Permissions::PERM_GROUP)
    }
    /// Returns only the read, write, and execute permission bits for others.
    ///
    /// The returned bits retain their original positions.
    pub fn other(self) -> Self {
        self.intersection(Permissions::PERM_OTHER)
    }
    /// Returns `true` if any execute/search permission bit is set
    pub fn is_executable(self) -> bool {
        self.intersects(Permissions::X_OTHER|Permissions::X_GROUP|Permissions::X_USER)
    }
    /// Returns `true` if any write permission bit is set
    pub fn is_writable(self) -> bool {
        self.intersects(Permissions::W_OTHER|Permissions::W_GROUP|Permissions::W_USER)
    }
    /// Returns `true` if any read permission bit is set
    pub fn is_readable(self) -> bool {
        self.intersects(Permissions::R_OTHER|Permissions::R_GROUP|Permissions::R_USER)
    }
    /// Returns `true` if the sticky bit is set.
    pub fn is_sticky(self) -> bool {
        self.intersects(Permissions::STICKY)
    }
    /// Returns `true` if the set-group-ID (setgid) bit is set.
    pub fn is_set_gid(self) -> bool {
        self.intersects(Permissions::SET_GID)
    }
    /// Returns `true` if the set-user-ID (setuid) bit is set.
    pub fn is_set_uid(self) -> bool {
        self.intersects(Permissions::SET_UID)
    }
}

/// Formats the file mode using Unix-style symbolic notation,
/// similar to the output of `ls -l`.
///
/// The first character represents the file type:
///
/// * `-` for a regular file.
/// * `d` for a directory.
/// * `l` for a symbolic link.
/// * `?` for an unspecified or unrecognized file type.
///
/// The remaining nine characters represent the owner's, group's,
/// and others' permissions, respectively.
///
/// The set-user-ID, set-group-ID, and sticky bits are represented
/// by `s`, `S`, `t`, or `T` in the corresponding execute
/// permission positions.
///
/// # Examples
///
/// ```
/// use delharc::header::Permissions;
///
/// let mode = Permissions::from_bits_retain(0o100644);
/// assert_eq!(mode.to_string(), "-rw-r--r--");
///
/// let mode = Permissions::from_bits_retain(0o041777);
/// assert_eq!(mode.to_string(), "drwxrwxrwt");
///
/// let mode = Permissions::from_bits_retain(0o104755);
/// assert_eq!(mode.to_string(), "-rwsr-xr-x");
/// ```
impl fmt::Display for Permissions {
    #[inline(never)]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut flags: [u8;10] = *b"-rwxrwxrwx";
        match self.intersection(Permissions::TYPE_MASK) {
            Permissions::TYPE_FILE => {}
            Permissions::TYPE_LINK => {
                flags[0] = b'l';
            }
            Permissions::TYPE_DIR => {
                flags[0] = b'd';
            }
            _ => {
                flags[0] = b'?';
            }
        }
        let mut mask = Permissions::PERM_USER;
        for i in (1..=7).step_by(3) {
            let perm = self.intersection(mask);
            if !perm.is_readable() {
                flags[i] = b'-';
            }
            if !perm.is_writable() {
                flags[i + 1] = b'-';
            }
            if !perm.is_executable() {
                flags[i + 2] = b'-';
            }
            mask = Permissions::from_bits_retain(mask.bits() >> 3);
        }
        if self.is_set_uid() {
            let f = &mut flags[3];
            *f = if *f == b'-' {
                b'S'
            }
            else {
                b's'
            };
        }
        if self.is_set_gid() {
            let f = &mut flags[6];
            *f = if *f == b'-' {
                b'S'
            }
            else {
                b's'
            };
        }
        if self.is_sticky() {
            let f = &mut flags[9];
            *f = if *f == b'-' {
                b'T'
            }
            else {
                b't'
            };            
        }
        let flags = str::from_utf8(&flags).unwrap();
        flags.fmt(f)
    }
}


#[cfg(test)]
mod tests {
    #[cfg(not(feature = "std"))]
    use alloc::string::ToString;
    use super::*;

    #[test]
    fn unix_permissions_works() {
        assert!(Permissions::X_OTHER.is_executable());
        assert!(Permissions::W_OTHER.is_writable());
        assert!(Permissions::R_OTHER.is_readable());
        assert!(Permissions::X_OTHER.other().is_executable());
        assert!(Permissions::W_OTHER.other().is_writable());
        assert!(Permissions::R_OTHER.other().is_readable());
        assert!(!Permissions::X_OTHER.group().is_executable());
        assert!(!Permissions::W_OTHER.group().is_writable());
        assert!(!Permissions::R_OTHER.group().is_readable());
        assert!(!Permissions::X_OTHER.user().is_executable());
        assert!(!Permissions::W_OTHER.user().is_writable());
        assert!(!Permissions::R_OTHER.user().is_readable());
        assert!(Permissions::PERM_OTHER.is_executable());
        assert!(Permissions::PERM_OTHER.is_writable());
        assert!(Permissions::PERM_OTHER.is_readable());
        assert!(Permissions::PERM_OTHER.other().is_executable());
        assert!(Permissions::PERM_OTHER.other().is_writable());
        assert!(Permissions::PERM_OTHER.other().is_readable());
        assert!(!Permissions::PERM_OTHER.group().is_executable());
        assert!(!Permissions::PERM_OTHER.group().is_writable());
        assert!(!Permissions::PERM_OTHER.group().is_readable());
        assert!(!Permissions::PERM_OTHER.user().is_executable());
        assert!(!Permissions::PERM_OTHER.user().is_writable());
        assert!(!Permissions::PERM_OTHER.user().is_readable());
        assert!(Permissions::X_GROUP.is_executable());
        assert!(Permissions::W_GROUP.is_writable());
        assert!(Permissions::R_GROUP.is_readable());
        assert!(Permissions::X_GROUP.group().is_executable());
        assert!(Permissions::W_GROUP.group().is_writable());
        assert!(Permissions::R_GROUP.group().is_readable());
        assert!(!Permissions::X_GROUP.other().is_executable());
        assert!(!Permissions::W_GROUP.other().is_writable());
        assert!(!Permissions::R_GROUP.other().is_readable());
        assert!(!Permissions::X_GROUP.user().is_executable());
        assert!(!Permissions::W_GROUP.user().is_writable());
        assert!(!Permissions::R_GROUP.user().is_readable());
        assert!(Permissions::PERM_GROUP.is_executable());
        assert!(Permissions::PERM_GROUP.is_writable());
        assert!(Permissions::PERM_GROUP.is_readable());
        assert!(Permissions::PERM_GROUP.group().is_executable());
        assert!(Permissions::PERM_GROUP.group().is_writable());
        assert!(Permissions::PERM_GROUP.group().is_readable());
        assert!(!Permissions::PERM_GROUP.other().is_executable());
        assert!(!Permissions::PERM_GROUP.other().is_writable());
        assert!(!Permissions::PERM_GROUP.other().is_readable());
        assert!(!Permissions::PERM_GROUP.user().is_executable());
        assert!(!Permissions::PERM_GROUP.user().is_writable());
        assert!(!Permissions::PERM_GROUP.user().is_readable());
        assert!(Permissions::X_USER.is_executable());
        assert!(Permissions::W_USER.is_writable());
        assert!(Permissions::R_USER.is_readable());
        assert!(Permissions::X_USER.user().is_executable());
        assert!(Permissions::W_USER.user().is_writable());
        assert!(Permissions::R_USER.user().is_readable());
        assert!(!Permissions::X_USER.group().is_executable());
        assert!(!Permissions::W_USER.group().is_writable());
        assert!(!Permissions::R_USER.group().is_readable());
        assert!(!Permissions::X_USER.other().is_executable());
        assert!(!Permissions::W_USER.other().is_writable());
        assert!(!Permissions::R_USER.other().is_readable());
        assert!(Permissions::PERM_USER.is_executable());
        assert!(Permissions::PERM_USER.is_writable());
        assert!(Permissions::PERM_USER.is_readable());
        assert!(Permissions::PERM_USER.user().is_executable());
        assert!(Permissions::PERM_USER.user().is_writable());
        assert!(Permissions::PERM_USER.user().is_readable());
        assert!(!Permissions::PERM_USER.group().is_executable());
        assert!(!Permissions::PERM_USER.group().is_writable());
        assert!(!Permissions::PERM_USER.group().is_readable());
        assert!(!Permissions::PERM_USER.other().is_executable());
        assert!(!Permissions::PERM_USER.other().is_writable());
        assert!(!Permissions::PERM_USER.other().is_readable());
        assert!(Permissions::STICKY.is_sticky());
        assert!(Permissions::SET_GID.is_set_gid());
        assert!(Permissions::SET_UID.is_set_uid());
        assert!(Permissions::TYPE_DIR.is_dir());
        assert!(!Permissions::TYPE_DIR.is_file());
        assert!(!Permissions::TYPE_DIR.is_link());
        assert!(Permissions::TYPE_FILE.is_file());
        assert!(!Permissions::TYPE_FILE.is_dir());
        assert!(!Permissions::TYPE_FILE.is_link());
        assert!(Permissions::TYPE_LINK.is_link());
        assert!(!Permissions::TYPE_LINK.is_dir());
        assert!(!Permissions::TYPE_LINK.is_file());
        assert!(!Permissions::TYPE_MASK.is_dir());
        assert!(!Permissions::TYPE_MASK.is_file());
        assert!(!Permissions::TYPE_MASK.is_link());
        assert!(!Permissions::empty().is_executable());
        assert!(!Permissions::empty().is_writable());
        assert!(!Permissions::empty().is_readable());
        assert!(!Permissions::empty().other().is_executable());
        assert!(!Permissions::empty().other().is_writable());
        assert!(!Permissions::empty().other().is_readable());
        assert!(!Permissions::empty().group().is_executable());
        assert!(!Permissions::empty().group().is_writable());
        assert!(!Permissions::empty().group().is_readable());
        assert!(!Permissions::empty().user().is_executable());
        assert!(!Permissions::empty().user().is_writable());
        assert!(!Permissions::empty().user().is_readable());
        assert!(!Permissions::empty().is_sticky());
        assert!(!Permissions::empty().is_set_gid());
        assert!(!Permissions::empty().is_set_uid());
        assert!(!Permissions::empty().is_dir());
        assert!(!Permissions::empty().is_file());
        assert!(!Permissions::empty().is_dir());
        assert!(!Permissions::empty().is_file());
        assert!(!Permissions::empty().is_link());
        assert_eq!(Permissions::empty().to_string(),     "?---------");
        assert_eq!(Permissions::X_OTHER.to_string(),     "?--------x");
        assert_eq!(Permissions::W_OTHER.to_string(),     "?-------w-");
        assert_eq!(Permissions::R_OTHER.to_string(),     "?------r--");
        assert_eq!(Permissions::PERM_OTHER.to_string(),  "?------rwx");
        assert_eq!(Permissions::X_GROUP.to_string(),     "?-----x---");
        assert_eq!(Permissions::W_GROUP.to_string(),     "?----w----");
        assert_eq!(Permissions::R_GROUP.to_string(),     "?---r-----");
        assert_eq!(Permissions::PERM_GROUP.to_string(),  "?---rwx---");
        assert_eq!(Permissions::X_USER.to_string(),      "?--x------");
        assert_eq!(Permissions::W_USER.to_string(),      "?-w-------");
        assert_eq!(Permissions::R_USER.to_string(),      "?r--------");
        assert_eq!(Permissions::PERM_USER.to_string(),   "?rwx------");
        assert_eq!(Permissions::STICKY.to_string(),      "?--------T");
        assert_eq!(Permissions::SET_GID.to_string(),     "?-----S---");
        assert_eq!(Permissions::SET_UID.to_string(),     "?--S------");
        assert_eq!(Permissions::TYPE_MASK.to_string(),   "?---------");
        assert_eq!(Permissions::TYPE_DIR.to_string(),    "d---------");
        assert_eq!(Permissions::TYPE_FILE.to_string(),   "----------");
        assert_eq!(Permissions::TYPE_LINK.to_string(),   "l---------");
        assert_eq!((Permissions::TYPE_LINK|
                    Permissions::PERM_OTHER|
                    Permissions::PERM_GROUP|
                    Permissions::PERM_USER).to_string(), "lrwxrwxrwx");
        assert_eq!((Permissions::TYPE_DIR|
                    Permissions::PERM_OTHER|
                    Permissions::PERM_GROUP|
                    Permissions::PERM_USER|
                    Permissions::STICKY|
                    Permissions::SET_GID|
                    Permissions::SET_UID).to_string(),   "drwsrwsrwt");
        assert_eq!((Permissions::TYPE_DIR|
                    Permissions::X_OTHER|
                    Permissions::X_GROUP|
                    Permissions::X_USER|
                    Permissions::STICKY|
                    Permissions::SET_GID|
                    Permissions::SET_UID).to_string(),   "d--s--s--t");
        assert_eq!((Permissions::TYPE_FILE|
                    Permissions::R_OTHER|
                    Permissions::R_GROUP|
                    Permissions::R_USER|
                    Permissions::STICKY|
                    Permissions::SET_GID|
                    Permissions::SET_UID).to_string(),   "-r-Sr-Sr-T");
        assert_eq!((Permissions::TYPE_FILE|
                    Permissions::W_OTHER|
                    Permissions::W_GROUP|
                    Permissions::W_USER|
                    Permissions::STICKY|
                    Permissions::SET_GID|
                    Permissions::SET_UID).to_string(),   "--wS-wS-wT");
        assert_eq!(Permissions::all().to_string(),       "?rwsrwsrwt");
    }

    #[test]
    fn unix_file_type_encoding_works() {
        let mode = Permissions::TYPE_LINK | Permissions::PERM_USER;

        // File type values are not independent flags.
        assert!(mode.contains(Permissions::TYPE_FILE));

        // The dedicated predicates compare the entire file type field.
        assert!(mode.is_link());
        assert!(!mode.is_file());
        assert!(!mode.is_dir());
    }

}
