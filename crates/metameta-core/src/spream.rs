use std::collections::BTreeMap;
use std::io::{self, Read};

#[derive(Debug, Clone, Copy)]
pub struct SpreamLimits {
    /// Maximum total bytes retained across all cached spans
    pub max_cached_bytes: usize,
    /// Maximum size of a single materialized sub-slice
    pub max_slice_bytes: usize,
}

impl Default for SpreamLimits {
    fn default() -> Self {
        Self {
            max_cached_bytes: 64 * 1024 * 1024, // 64 MiB
            max_slice_bytes: 32 * 1024 * 1024,  // 32 MiB
        }
    }
}

/// Sparse Stream: wraps a forward-only `Read` source (pipe, HTTP, tar/gz stream)
/// and caches only inspected byte ranges so backward seeks within metadata blocks
/// work without buffering multi-gigabyte media payloads.
pub struct Spream<'a> {
    inner: Box<dyn Read + 'a>,
    cursor: u64,
    eof: bool,
    /// Map of `start_offset -> contiguous_bytes` (non-overlapping, coalesced)
    spans: BTreeMap<u64, Vec<u8>>,
    cached_bytes: usize,
    limits: SpreamLimits,
}

impl<'a> Spream<'a> {
    pub fn new<R: Read + 'a>(reader: R) -> Self {
        Self::with_limits(reader, SpreamLimits::default())
    }

    pub fn with_limits<R: Read + 'a>(reader: R, limits: SpreamLimits) -> Self {
        Self {
            inner: Box::new(reader),
            cursor: 0,
            eof: false,
            spans: BTreeMap::new(),
            cached_bytes: 0,
            limits,
        }
    }

    pub fn cursor(&self) -> u64 {
        self.cursor
    }

    pub fn cached_bytes(&self) -> usize {
        self.cached_bytes
    }

    /// Advance forward without retaining bytes in the sparse cache.
    pub fn skip_to(&mut self, target: u64) -> io::Result<()> {
        if target <= self.cursor {
            return Ok(());
        }
        let mut remaining = target - self.cursor;
        let mut discard = [0u8; 64 * 1024];
        while remaining > 0 {
            let to_read = (remaining as usize).min(discard.len());
            let n = self.inner.read(&mut discard[..to_read])?;
            if n == 0 {
                self.eof = true;
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "unexpected EOF while skipping stream",
                ));
            }
            self.cursor += n as u64;
            remaining -= n as u64;
        }
        Ok(())
    }

    /// Read exact bytes at `offset`, caching newly read regions and serving
    /// previously cached regions from memory.
    pub fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let end = offset
            .checked_add(buf.len() as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;

        // 1. Fast path: check if an existing cached span covers [offset .. end]
        if let Some((&span_start, data)) = self.spans.range(..=offset).next_back() {
            let span_end = span_start + data.len() as u64;
            if span_end >= end {
                let rel_start = (offset - span_start) as usize;
                buf.copy_from_slice(&data[rel_start..rel_start + buf.len()]);
                return Ok(());
            }
            // Partial overlap with the tail of an existing span
            if span_end > offset {
                let rel_start = (offset - span_start) as usize;
                let avail = (span_end - offset) as usize;
                buf[..avail].copy_from_slice(&data[rel_start..]);
                return self.read_exact_at(span_end, &mut buf[avail..]);
            }
        }

        // 2. If target is behind the stream cursor and wasn't cached, we can't rewind
        if offset < self.cursor {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "cannot seek backward to uncached offset {offset} (cursor at {})",
                    self.cursor
                ),
            ));
        }

        // 3. Skip any unrequested gap up to `offset`
        if offset > self.cursor {
            self.skip_to(offset)?;
        }

        // 4. Read the new bytes from the underlying stream
        let new_bytes = buf.len();
        if self.cached_bytes + new_bytes > self.limits.max_cached_bytes {
            return Err(io::Error::new(
                io::ErrorKind::OutOfMemory,
                "spream cache limit exceeded (potential metadata/nesting bomb)",
            ));
        }

        self.inner.read_exact(buf)?;
        self.cursor += new_bytes as u64;
        self.insert_span(offset, buf);
        Ok(())
    }

    /// Materialize a bounded byte slice (e.g., an embedded thumbnail or APIC frame)
    /// for zero-copy recursive inspection.
    pub fn materialize(&mut self, offset: u64, len: u64) -> io::Result<Vec<u8>> {
        if len > self.limits.max_slice_bytes as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("embedded payload size {len} exceeds limit"),
            ));
        }
        let mut out = vec![0u8; len as usize];
        self.read_exact_at(offset, &mut out)?;
        Ok(out)
    }

    /// Drop cached spans strictly ending at or before `offset` to free RAM.
    pub fn release_before(&mut self, offset: u64) {
        let keys_to_drop: Vec<u64> = self
            .spans
            .range(..offset)
            .filter_map(|(&start, data)| {
                if start + data.len() as u64 <= offset {
                    Some(start)
                } else {
                    None
                }
            })
            .collect();

        for key in keys_to_drop {
            if let Some(removed) = self.spans.remove(&key) {
                self.cached_bytes -= removed.len();
            }
        }
    }

    fn insert_span(&mut self, offset: u64, bytes: &[u8]) {
        // Coalesce with immediately preceding span if contiguous
        if let Some((&prev_start, prev_data)) = self.spans.range(..=offset).next_back()
            && prev_start + prev_data.len() as u64 == offset
        {
            let prev_mut = self.spans.get_mut(&prev_start).unwrap();
            prev_mut.extend_from_slice(bytes);
            self.cached_bytes += bytes.len();
            return;
        }
        self.spans.insert(offset, bytes.to_vec());
        self.cached_bytes += bytes.len();
    }
}
