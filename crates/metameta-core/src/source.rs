use std::io;

use crate::spream::Spream;

pub enum MediaSource<'a> {
    Mapped(&'a [u8]),
    Spream(Spream<'a>),
}

pub enum SubPayload<'a> {
    Borrowed(&'a [u8]),
    Owned(Vec<u8>),
}

impl AsRef<[u8]> for SubPayload<'_> {
    fn as_ref(&self) -> &[u8] {
        match self {
            SubPayload::Borrowed(s) => s,
            SubPayload::Owned(v) => v,
        }
    }
}

impl<'a> MediaSource<'a> {
    pub fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        match self {
            MediaSource::Mapped(slice) => {
                let start = usize::try_from(offset)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;
                let end = start.checked_add(buf.len()).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "offset overflow")
                })?;
                let sub = slice.get(start..end).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "slice out of bounds")
                })?;
                buf.copy_from_slice(sub);
                Ok(())
            }
            MediaSource::Spream(sp) => sp.read_exact_at(offset, buf),
        }
    }

    pub fn skip_to(&mut self, offset: u64) -> io::Result<()> {
        match self {
            MediaSource::Mapped(slice) => {
                if offset > slice.len() as u64 {
                    Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF"))
                } else {
                    Ok(())
                }
            }
            MediaSource::Spream(sp) => sp.skip_to(offset),
        }
    }

    /// Extract a child payload for recursive inspection:
    /// zero-copy if mapped, bounded allocation if streaming.
    pub fn sub_payload(&mut self, offset: u64, len: u64) -> io::Result<SubPayload<'a>> {
        match self {
            MediaSource::Mapped(slice) => {
                let start = usize::try_from(offset)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;
                let end = start.checked_add(len as usize).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidInput, "offset overflow")
                })?;
                let sub = slice.get(start..end).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "slice out of bounds")
                })?;
                Ok(SubPayload::Borrowed(sub))
            }
            MediaSource::Spream(sp) => Ok(SubPayload::Owned(sp.materialize(offset, len)?)),
        }
    }

    pub fn read_prefix(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            MediaSource::Mapped(s) => {
                let n = s.len().min(buf.len());
                buf[..n].copy_from_slice(&s[..n]);
                Ok(n)
            }
            MediaSource::Spream(sp) => {
                let mut got = 0;
                while got < buf.len() {
                    match sp.read_exact_at(got as u64, &mut buf[got..got + 1]) {
                        Ok(()) => got += 1,
                        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
                        Err(e) => return Err(e),
                    }
                }
                Ok(got)
            }
        }
    }
}

