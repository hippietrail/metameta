use std::io;

use crate::model::{EmbedVector, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::source::MediaSource;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let mut hdr = [0u8; 12];
    if src.read_exact_at(0, &mut hdr).is_err() || &hdr[0..4] != b"RIFF" {
        return Ok(());
    }
    let riff_len = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as u64;
    let riff_end = 8 + riff_len;
    walk_chunks(src, 12, riff_end, node, ctx)?;
    node.length = Some(riff_end);
    Ok(())
}

fn walk_chunks(
    src: &mut MediaSource<'_>,
    mut off: u64,
    end: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    while off + 8 <= end {
        let mut ch = [0u8; 8];
        if src.read_exact_at(off, &mut ch).is_err() {
            break;
        }
        let id = &ch[0..4];
        let sz = u32::from_le_bytes([ch[4], ch[5], ch[6], ch[7]]) as u64;
        let pay_off = off + 8;
        let padded_sz = sz + (sz & 1); // RIFF chunks are 2-byte aligned

        match id {
            b"LIST" if sz >= 4 => {
                let mut ltype = [0u8; 4];
                src.read_exact_at(pay_off, &mut ltype)?;
                if &ltype == b"INFO" {
                    node.has_attachable_meta = true;
                    walk_chunks(src, pay_off + 4, pay_off + sz, node, ctx)?;
                }
            }
            b"ICRD" | b"IDIT" if sz > 0 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, sz)?;
                let raw = String::from_utf8_lossy(pay.as_ref())
                    .trim_matches('\0')
                    .trim()
                    .to_string();
                if !raw.is_empty() {
                    let tag = String::from_utf8_lossy(id);
                    node.timestamps.push(TimestampRecord {
                        source_tag: format!("RIFF:{tag}"),
                        raw,
                        normalized_utc: None,
                    });
                }
            }
            // Embedded ID3v2 tag inside WAV/AVI (`id3 ` or `ID3 `)
            b"id3 " | b"ID3 " if sz >= 10 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, sz)?;
                let mut child_src = MediaSource::Mapped(pay.as_ref());
                let child = scan_source(
                    &mut child_src,
                    EmbedVector::RiffChunk("id3".into()),
                    node.offset + pay_off,
                    node.depth + 1,
                    ctx,
                )?;
                node.children.push(child);
            }
            _ => {}
        }

        off = pay_off + padded_sz;
        src.skip_to(off)?;
    }
    Ok(())
}

