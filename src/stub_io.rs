//! I/O abstractions for `std` and `no_std` environments.
//!
//! This module provides a minimal subset of the functionality of
//! `std::io`, allowing the library to operate independently of the
//! Rust standard library.
//!
//! With the `std` feature enabled, types implementing
//! `std::io::Read` are automatically supported.
//!
//! Without the `std` feature, the [`Read`] trait provides the
//! interface for reading archive data and decompressed contents.
use core::cmp;
#[cfg(not(feature = "std"))]
use core::fmt;
#[cfg(feature = "std")]
use std::io;

/// A trait for reading byte streams in `std` and `no_std` environments.
///
/// This trait provides a common I/O abstraction used throughout the library,
/// independently of whether the Rust standard library is available.
///
/// # With the `std` feature
///
/// This trait is automatically implemented for all types implementing
/// `std::io::Read`. Consumers should generally use the standard
/// library's `Read` trait instead of importing this trait directly.
///
/// # Without the `std` feature
///
/// This trait is implemented for byte slices (`&[u8]`) and can be
/// implemented for custom data sources.
///
/// It also provides the interface for reading decompressed data
/// from [`crate::LhaDecodeReader`].
///
/// Implementations are provided for mutable references and boxed
/// values of types implementing this trait.
pub trait Read {
    /// The error type returned by read operations.
    type Error;

    /// This method shall produce the "Unexpected EOF" error.
    /// Constructs an error indicating that the end of the stream was
    /// reached before the requested number of bytes could be read.
    ///
    /// Used by [`Self::read_exact()`] when the supplied buffer cannot
    /// be filled completely.
    fn unexpected_eof() -> Self::Error;
    /// Reads bytes into `buf` until the buffer is full or the end of
    /// the stream is reached.
    ///
    /// Returns the number of bytes read.
    ///
    /// A successful return value smaller than `buf.len()` indicates that 
    /// the end of the stream was encountered before the buffer could be
    /// filled completely.
    ///
    /// Unlike [`std::io::Read::read()`], this method must continue reading
    /// after a successful partial read until the buffer is full or the end 
    /// of the stream is reached.
    ///
    /// # Implementation requirements
    ///
    /// On success, the returned number of bytes must not exceed `buf.len()`.
    ///
    /// Only the first `n` bytes of `buf`, where `n` is the returned number
    /// of bytes, contain data read from the stream.
    ///
    /// Reading into an empty buffer should return `Ok(0)` without consuming
    /// any data.
    ///
    /// # Errors
    ///
    /// If an error occurs, some bytes may already have been read from the
    /// stream and written into the buffer.
    ///
    /// Implementations backed by [`std::io::Read`] automatically retry
    /// operations interrupted by [`std::io::ErrorKind::Interrupted`].
    fn read_all(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error>;
    /// Reads exactly `buf.len()` bytes into `buf`.
    ///
    /// # Errors
    ///
    /// If the end of the stream is reached before the buffer is filled,
    /// returns the error produced by [`Self::unexpected_eof()`].
    ///
    /// Other errors encountered while reading are propagated.
    ///
    /// If an error is returned, the number of bytes consumed from
    /// the stream and the contents of the buffer are unspecified.
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), Self::Error> {
        if buf.len() != self.read_all(buf)? {
            Err(Self::unexpected_eof())
        }
        else {
            Ok(())
        }
    }
    /// Creates an adaptor that reads at most `limit` bytes from
    /// this reader.
    ///
    /// The returned [`Take`] adaptor reports the end of the stream
    /// once the limit has been reached.
    ///
    /// The underlying reader may reach the end of its stream before
    /// the specified limit is exhausted.
    fn take(self, limit: u64) -> Take<Self>
        where Self: Sized
    {
        Take { inner: self, limit }
    }
    /// Borrows this reader mutably.
    ///
    /// This allows reader adaptors that take ownership of their input
    /// to operate on a mutable reference instead, leaving ownership
    /// of the original reader with the caller.
    ///
    /// # Examples
    ///
    /// ```
    /// use delharc::stub_io::Read;
    ///
    /// let mut reader = &b"abcdef"[..];
    /// let mut buf = [0; 3];
    ///
    /// reader.by_ref().take(3).read_exact(&mut buf).unwrap();
    ///
    /// assert_eq!(&buf, b"abc");
    /// assert_eq!(reader, b"def");
    /// ```
    #[inline]
    fn by_ref(&mut self) -> &mut Self {
       self
    }
}

pub(crate) fn discard_to_end<R: Read, const BUF: usize>(rd: &mut R) -> Result<(), R::Error> {
    // use core::mem::MaybeUninit;
    assert!(BUF != 0);
    // SAFETY: The previous implementation might cause UB in some Read implementations:
    // https://www.ralfj.de/blog/2019/07/14/uninit.html
    // let mut data = MaybeUninit::<[u8; BUF]>::uninit();
    // let buf: &mut [u8; BUF] = unsafe {
    //     // SAFETY: data has not been initialized but is never read,
    //     // assuming Read implementation never reads from the buf
    //     data.assume_init_mut()
    // };

    // FIXME: use BorrowedBuf once it stablizes
    let buf = &mut [0; BUF];
    while rd.read_all(buf)? == BUF {}
    Ok(())
}

/// A reader adaptor that limits the number of bytes read from
/// an underlying reader.
///
/// Once the limit is exhausted, subsequent read operations report
/// the end of the stream without accessing the underlying reader.
///
/// The underlying reader may reach the end of its stream before
/// the limit is exhausted.
///
/// This adaptor is created by [`Read::take()`] and provides
/// functionality similar to `std::io::Take`.
#[derive(Debug)]
pub struct Take<R: ?Sized> {
    limit: u64,
    inner: R,
}

impl<R> Take<R> {
    /// Returns the remaining byte limit.
    ///
    /// The underlying reader may reach the end of its stream before
    /// this number of bytes has been read.
    #[inline]
    pub fn limit(&self) -> u64 {
        self.limit
    }
    /// Consumes the adaptor and returns the underlying reader.
    pub fn into_inner(self) -> R {
        self.inner
    }
    /// Returns a shared reference to the underlying reader.
    ///
    /// Modifying the underlying reader's I/O state through interior
    /// mutability may cause the remaining byte limit to become
    /// inconsistent with the reader's position.
    pub fn get_ref(&self) -> &R {
        &self.inner
    }
    /// Returns a mutable reference to the underlying reader.
    ///
    /// Reading from or otherwise changing the position of the
    /// underlying reader directly does not update the remaining
    /// byte limit.
    pub fn get_mut(&mut self) -> &mut R {
        &mut self.inner
    }
}

impl<R: Read + ?Sized> Read for Take<R> {
    type Error = R::Error;

    #[inline]
    fn unexpected_eof() -> Self::Error {
        R::unexpected_eof()
    }

    #[inline]
    fn read_all(&mut self, buf: &mut [u8]) -> Result<usize, Self::Error> {
        // Don't call into inner reader at all at EOF because it may still block
        if self.limit == 0 {
            return Ok(0);
        }

        let max = cmp::min(buf.len() as u64, self.limit) as usize;
        let n = self.inner.read_all(&mut buf[..max])?;
        self.limit = self.limit.checked_sub(n as u64).expect("number of read bytes exceeds limit");
        Ok(n)
    }

    #[inline]
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), Self::Error> {
        let len = buf.len();
        if len as u64 > self.limit {
            return Err(Self::unexpected_eof());
        }
        self.inner.read_exact(buf)?;
        self.limit -= len as u64;
        Ok(())        
    }
}

#[cfg(feature = "std")]
impl<R: io::Read + ?Sized> Read for R {
    type Error = io::Error;

    fn unexpected_eof() -> Self::Error {
        io::Error::new(io::ErrorKind::UnexpectedEof, "failed to fill whole buffer")
    }

    fn read_all(&mut self, mut buf: &mut[u8]) -> Result<usize, Self::Error> {
        let orig_len = buf.len();
        loop {
            match self.read(buf) {
                Ok(0) => break,
                Ok(n) if n < buf.len() => {
                    buf = &mut buf[n..];
                },
                Ok(..) => return Ok(orig_len),
                Err(ref e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e)
            }
        }
        Ok(orig_len - buf.len())
    }

    #[inline]
    fn read_exact(&mut self, buf: &mut [u8]) -> Result<(), Self::Error> {
        io::Read::read_exact(self, buf)
    }
}

/// An error indicating that the end of the stream was reached
/// before the requested number of bytes could be read.
///
/// Used by the [`Read`] implementation for byte slices when the
/// `std` feature is disabled.
#[cfg(not(feature = "std"))]
#[cfg_attr(docsrs, doc(cfg(not(feature = "std"))))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnexpectedEofError;

#[cfg(not(feature = "std"))]
impl core::error::Error for UnexpectedEofError {}

#[cfg(not(feature = "std"))]
impl<R: Read + ?Sized> Read for &mut R {
    type Error = R::Error;

    fn unexpected_eof() -> Self::Error {
        R::unexpected_eof()
    }

    fn read_all(&mut self, buf: &mut[u8]) -> Result<usize, Self::Error> {
        R::read_all(*self, buf)
    }

    fn read_exact(&mut self, buf: &mut[u8]) -> Result<(), Self::Error> {
        R::read_exact(*self, buf)
    }
}

#[cfg(not(feature = "std"))]
impl<R: Read + ?Sized> Read for alloc::boxed::Box<R> {
    type Error = R::Error;

    fn unexpected_eof() -> Self::Error {
        R::unexpected_eof()
    }

    fn read_all(&mut self, buf: &mut[u8]) -> Result<usize, Self::Error> {
        R::read_all(self, buf)
    }

    fn read_exact(&mut self, buf: &mut[u8]) -> Result<(), Self::Error> {
        R::read_exact(self, buf)
    }
}

#[cfg(not(feature = "std"))]
impl fmt::Display for UnexpectedEofError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("failed to fill whole buffer")
    }
}

#[cfg(not(feature = "std"))]
impl Read for &'_[u8] {
    type Error = UnexpectedEofError;

    #[inline]
    fn unexpected_eof() -> Self::Error {
        UnexpectedEofError
    }

    #[inline]
    fn read_all(&mut self, buf: &mut[u8]) -> Result<usize, Self::Error> {
        let amt = cmp::min(buf.len(), self.len());
        let (a, b) = self.split_at(amt);

        // First check if the amount of bytes we want to read is small:
        // `copy_from_slice` will generally expand to a call to `memcpy`, and
        // for a single byte the overhead is significant.
        if amt == 1 {
            buf[0] = a[0];
        } else {
            buf[..amt].copy_from_slice(a);
        }

        *self = b;
        Ok(amt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(feature = "std"))]
    #[test]
    fn stub_io_no_std_works() {
        use alloc::{boxed::Box, string::ToString};
        assert_eq!((&[][..]).read_all(&mut[]).unwrap(), 0);
        assert_eq!((&[][..]).read_all(&mut[0]).unwrap(), 0);
        assert_eq!((&[][..]).read_exact(&mut[0]).unwrap_err(), UnexpectedEofError);
        assert_eq!((&[][..]).take(0).read_exact(&mut[0]).unwrap_err(), UnexpectedEofError);
        let mut data: Box<&[u8]> = Box::new(&[]);
        assert_eq!(data.read_all(&mut[]).unwrap(), 0);
        assert_eq!(data.read_all(&mut[0]).unwrap(), 0);
        assert_eq!(data.read_exact(&mut[0]).unwrap_err(), UnexpectedEofError);
        assert_eq!(<Box<&[u8]> as Read>::unexpected_eof(), UnexpectedEofError);
        let data: &mut &mut _ = &mut &mut data;
        assert_eq!(data.read_all(&mut[]).unwrap(), 0);
        assert_eq!(data.read_all(&mut[0]).unwrap(), 0);
        assert_eq!(data.read_exact(&mut[0]).unwrap_err(), UnexpectedEofError);
        assert_eq!(<&mut &[u8] as Read>::unexpected_eof(), UnexpectedEofError);
        assert_eq!(UnexpectedEofError.to_string(), "failed to fill whole buffer");
    }

    #[cfg(feature = "std")]
    #[test]
    fn stub_io_std_works() {
        use std::io;
        #[derive(Debug, Eq, PartialEq)]
        struct Interrupted(bool);
        impl io::Read for Interrupted {
            fn read(&mut self, _buf: &mut[u8]) -> io::Result<usize> {
                if !self.0 {
                    self.0 = true;
                    Err(io::ErrorKind::Interrupted.into())
                }
                else {
                    Err(io::ErrorKind::UnexpectedEof.into())
                }
            }
        }
        assert_eq!((&[][..]).read_all(&mut[]).unwrap(), 0);
        assert_eq!((&[][..]).read_all(&mut[0]).unwrap(), 0);
        assert_eq!(Interrupted(false).read_all(&mut[0]).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(Interrupted(true).take(0).get_ref(), &Interrupted(true));
        assert_eq!(Interrupted(true).take(0).get_mut(), &mut Interrupted(true));
    }

    #[test]
    fn take_read_all_limit() {
        let mut reader = (&b"abcdef"[..]).take(3);
        let mut buf = [0; 5];

        assert_eq!(reader.limit(), 3);

        assert_eq!(reader.read_all(&mut buf).ok(), Some(3));
        assert_eq!(&buf, b"abc\0\0");

        assert_eq!(reader.limit(), 0);
        assert_eq!(reader.read_all(&mut buf).ok(), Some(0));

        assert_eq!(reader.into_inner(), b"def");
    }

    #[test]
    fn take_underlying_eof() {
        let mut reader = (&b"abc"[..]).take(10);
        let mut buf = [0; 5];

        assert_eq!(reader.read_all(&mut buf).ok(), Some(3));
        assert_eq!(&buf[..3], b"abc");

        assert_eq!(reader.limit(), 7);

        assert_eq!(reader.read_all(&mut buf).ok(), Some(0));
        assert_eq!(reader.limit(), 7);
    }

    #[test]
    fn take_read_exact_exceeds_limit() {
        let mut reader = (&b"abcdef"[..]).take(3);
        let mut buf = [0; 4];

        assert!(reader.read_exact(&mut buf).is_err());

        assert_eq!(reader.limit(), 3);
        assert_eq!(*reader.get_ref(), b"abcdef");
    }

    #[test]
    fn take_read_exact_partial_eof() {
        let mut reader = (&b"abc"[..]).take(10);
        let mut buf = [0; 5];

        assert!(reader.read_exact(&mut buf).is_err());

        assert_eq!(reader.limit(), 7);
        assert!(reader.get_ref().is_empty());
    }

    struct NeverRead;

    impl Read for NeverRead {
        type Error = ();

        fn unexpected_eof() -> Self::Error {}

        fn read_all(
            &mut self,
            _: &mut [u8],
        ) -> Result<usize, Self::Error> {
            panic!("underlying reader must not be accessed");
        }
    }

    #[test]
    fn take_empty_read() {

        let mut reader = NeverRead.take(10);

        assert_eq!(reader.read_all(&mut []), Ok(0));
        assert_eq!(reader.read_exact(&mut []), Ok(()));
        assert_eq!(reader.limit(), 10);
    }

    #[test]
    fn take_zero_limit() {
        let mut reader = NeverRead.take(0);

        assert_eq!(reader.read_all(&mut [0; 8]), Ok(0));
        assert!(reader.read_exact(&mut [0; 8]).is_err());

        assert_eq!(reader.limit(), 0);
    }

    struct ZeroReader {
        remaining: usize,
    }

    impl std::io::Read for ZeroReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = buf.len().min(self.remaining);

            for byte in &mut buf[..n] {
                if *byte != 0 {
                    *byte = 0;
                }
            }

            self.remaining -= n;

            Ok(n)
        }
    }

    #[cfg(feature = "std")]
    #[test]
    fn discard_to_end_with_inspecting_reader() {
        let mut reader = ZeroReader {
            remaining: 1024,
        };

        discard_to_end::<_, 128>(&mut reader).unwrap();

        assert_eq!(reader.remaining, 0);
    }
}
