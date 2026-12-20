//! `Read` is a safe trait: an implementation may look at the buffer it is given,
//! and it may have bugs. These readers do both, and delharc has to stay sound with
//! them. The tests matter most under Miri:
//!
//! ```text
//! cargo +nightly miri test --test misbehaving_read
//! ```
#![cfg(feature = "std")]
use std::io::{self, Read};

const ARCHIVES: [&[u8]; 2] = [
    include_bytes!("lha213/lh0.lzh"),
    include_bytes!("lha213/lh5.lzh"),
];

/// A reader that looks at the buffer before filling it.
struct Peek<R>(R);

impl<R: Read> Read for Peek<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let seen: u32 = buf.iter().map(|&b| u32::from(b)).sum();
        std::hint::black_box(seen);
        self.0.read(buf)
    }
}

/// A reader with one bug: once, past the fixed part of the first header (22 bytes),
/// it fills 7 bytes of a longer buffer and says it filled 8.
struct Overclaim<R> {
    inner: R,
    pos: usize,
    done: bool,
}

impl<R: Read> Read for Overclaim<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.done && self.pos >= 22 && buf.len() > 7 {
            self.done = true;
            let n = self.inner.read(&mut buf[..7])?;
            self.pos += n;
            return Ok(if n == 7 { 8 } else { n });
        }
        let n = self.inner.read(buf)?;
        self.pos += n;
        Ok(n)
    }
}

/// A reader with another bug: once, for a buffer longer than any header here, it
/// fills the buffer and says it filled one byte more.
struct TooMany<R> {
    inner: R,
    done: bool,
}

impl<R: Read> Read for TooMany<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if !self.done && buf.len() > 1000 && n == buf.len() {
            self.done = true;
            return Ok(n + 1);
        }
        Ok(n)
    }
}

/// The archive's paths, skipping each file's data with `next_file`.
fn list<R: Read>(rd: R) -> io::Result<Vec<String>> {
    let mut lha_reader = delharc::LhaDecodeReader::new(rd)?;
    let mut paths = Vec::new();
    loop {
        paths.push(lha_reader.header().parse_pathname_to_str());
        if !lha_reader.next_file()? {
            return Ok(paths);
        }
    }
}

#[test]
fn reader_that_looks_at_the_buffer() -> io::Result<()> {
    for data in ARCHIVES {
        assert_eq!(list(Peek(data))?, list(data)?);
    }
    Ok(())
}

#[test]
fn reader_that_claims_a_byte_it_did_not_write() {
    for data in ARCHIVES {
        let rd = Overclaim { inner: data, pos: 0, done: false };
        assert!(list(rd).is_err());
    }
}

#[test]
#[should_panic(expected = "more bytes than the buffer holds")]
fn reader_that_claims_more_than_the_buffer() {
    let _ = list(TooMany { inner: ARCHIVES[0], done: false });
}
