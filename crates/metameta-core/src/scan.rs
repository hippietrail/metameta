use std::collections::HashSet;
use std::io;

use crate::formats::{exif, jpeg, mkv, mp3, mp4, png, riff};
use crate::model::{Anomaly, EmbedVector, MediaFormat, MetaNode};
use crate::sniff::{SNIFF_PREFIX_LEN, sniff_format};
use crate::source::MediaSource;

pub const MAX_NEST_DEPTH: usize = 16;

pub struct ScanCtx {
    pub max_depth: usize,
    /// Tracks visited `(abs_offset, len)` spans to catch pointer loops
    pub seen_spans: HashSet<(u64, u64)>,
}

impl Default for ScanCtx {
    fn default() -> Self {
        Self {
            max_depth: MAX_NEST_DEPTH,
            seen_spans: HashSet::new(),
        }
    }
}

pub fn scan_source(
    src: &mut MediaSource<'_>,
    vec: EmbedVector,
    abs_off: u64,
    depth: usize,
    ctx: &mut ScanCtx,
) -> io::Result<MetaNode> {
    if depth > ctx.max_depth {
        let mut node = MetaNode::new(MediaFormat::Unknown, vec, abs_off, depth);
        node.anomalies.push(Anomaly::ExcessiveDepth {
            max_depth: ctx.max_depth,
        });
        return Ok(node);
    }

    let mut head = [0u8; SNIFF_PREFIX_LEN];
    let n = src.read_prefix(&mut head)?;
    let fmt = sniff_format(&head[..n]);
    let mut node = MetaNode::new(fmt, vec, abs_off, depth);

    match fmt {
        MediaFormat::Jpeg => jpeg::parse(src, &mut node, ctx)?,
        MediaFormat::Png => png::parse(src, &mut node, ctx)?,
        MediaFormat::Mp3 => mp3::parse(src, &mut node, ctx)?,
        MediaFormat::Mp4 | MediaFormat::Mov => mp4::parse(src, &mut node, ctx)?,
        MediaFormat::Mkv | MediaFormat::WebM => mkv::parse(src, &mut node, ctx)?,
        MediaFormat::RiffAvi | MediaFormat::RiffWav => riff::parse(src, &mut node, ctx)?,
        MediaFormat::Tiff => exif::parse_tiff_slice(src, 0, &mut node, ctx)?,
        _ => {}
    }

    Ok(node)
}

