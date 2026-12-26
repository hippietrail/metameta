use std::io;

use crate::model::{EmbedVector, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::source::MediaSource;

// EBML element IDs (raw VINT bytes including marker bit)
const ID_SEGMENT: u32 = 0x1853_8067;
const ID_INFO: u32 = 0x1549_A966;
const ID_DATE_UTC: u32 = 0x4461;
const ID_ATTACHMENTS: u32 = 0x1941_A469;
const ID_ATTACHED_FILE: u32 = 0x61A7;
const ID_FILE_DATA: u32 = 0x465C;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    walk_ebml(src, 0, None, node, ctx)
}

fn walk_ebml(
    src: &mut MediaSource<'_>,
    mut off: u64,
    end: Option<u64>,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    while end.is_none_or(|e| off < e) {
        let Some((id, id_len)) = read_vint_id(src, off) else { break };
        let Some((sz, sz_len, unknown_sz)) = read_vint_size(src, off + id_len) else { break };
        let pay_off = off + id_len + sz_len;
        let elem_end = if unknown_sz { None } else { Some(pay_off + sz) };

        match id {
            ID_SEGMENT => {
                walk_ebml(src, pay_off, elem_end, node, ctx)?;
            }
            ID_INFO | ID_ATTACHMENTS | ID_ATTACHED_FILE => {
                node.has_attachable_meta = true;
                walk_ebml(src, pay_off, elem_end, node, ctx)?;
            }
            ID_DATE_UTC if sz == 8 => {
                node.has_attachable_meta = true;
                let mut b = [0u8; 8];
                src.read_exact_at(pay_off, &mut b)?;
                let ns = i64::from_be_bytes(b);
                node.timestamps.push(TimestampRecord {
                    source_tag: "EBML:DateUTC".into(),
                    raw: format!("ebml_ns:{ns}"),
                    normalized_utc: None,
                });
            }
            ID_FILE_DATA if sz > 0 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, sz)?;
                let mut child_src = MediaSource::Mapped(pay.as_ref());
                let child = scan_source(
                    &mut child_src,
                    EmbedVector::MkvAttachment,
                    node.offset + pay_off,
                    node.depth + 1,
                    ctx,
                )?;
                node.children.push(child);
            }
            _ => {}
        }

        let Some(next_off) = elem_end else { break };
        off = next_off;
        src.skip_to(off)?;
    }

    if end.is_none() {
        node.length = Some(off);
    }
    Ok(())
}

fn read_vint_id(src: &mut MediaSource<'_>, off: u64) -> Option<(u32, u64)> {
    let mut b0 = [0u8; 1];
    src.read_exact_at(off, &mut b0).ok()?;
    if b0[0] == 0 {
        return None;
    }
    let width = b0[0].leading_zeros() as usize + 1;
    if width > 4 {
        return None;
    }
    let mut buf = [0u8; 4];
    src.read_exact_at(off, &mut buf[..width]).ok()?;
    let mut val = 0u32;
    for &b in &buf[..width] {
        val = (val << 8) | (b as u32);
    }
    Some((val, width as u64))
}

fn read_vint_size(src: &mut MediaSource<'_>, off: u64) -> Option<(u64, u64, bool)> {
    let mut b0 = [0u8; 1];
    src.read_exact_at(off, &mut b0).ok()?;
    if b0[0] == 0 {
        return None;
    }
    let width = b0[0].leading_zeros() as usize + 1;
    if width > 8 {
        return None;
    }
    let mut buf = [0u8; 8];
    src.read_exact_at(off, &mut buf[..width]).ok()?;
    let mask = if width == 8 { 0 } else { 0xFFu8 >> width };
    let mut val = (buf[0] & mask) as u64;
    for &b in &buf[1..width] {
        val = (val << 8) | (b as u64);
    }
    let all_ones = if width == 8 {
        0x00FF_FFFF_FFFF_FFFF
    } else {
        (1u64 << (7 * width)) - 1
    };
    Some((val, width as u64, val == all_ones))
}
