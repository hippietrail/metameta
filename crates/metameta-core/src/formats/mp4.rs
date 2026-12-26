use std::io;

use crate::formats::xmp;
use crate::model::{EmbedVector, GpsData, GpsFix, MediaFormat, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::sniff::sniff_format;
use crate::source::MediaSource;

const MAC_TO_UNIX_EPOCH_SECS: u64 = 2_082_844_800;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    walk_boxes(src, 0, None, node, ctx)
}

fn walk_boxes(
    src: &mut MediaSource<'_>,
    mut off: u64,
    end: Option<u64>,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    while end.is_none_or(|e| off + 8 <= e) {
        let mut hdr = [0u8; 8];
        if src.read_exact_at(off, &mut hdr).is_err() {
            break;
        }
        let sz32 = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let kind = &hdr[4..8];

        let (box_len, hdr_len) = if sz32 == 1 {
            let mut ext = [0u8; 8];
            if src.read_exact_at(off + 8, &mut ext).is_err() {
                break;
            }
            (u64::from_be_bytes(ext), 16u64)
        } else if sz32 == 0 {
            break; // extends to EOF
        } else {
            (sz32, 8u64)
        };

        if box_len < hdr_len {
            break;
        }
        let pay_off = off + hdr_len;
        let pay_len = box_len - hdr_len;
        let box_end = off + box_len;

        match kind {
            // Container boxes: recurse into children
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"udta" | b"ilst" => {
                walk_boxes(src, pay_off, Some(box_end), node, ctx)?;
            }
            // `meta` has a 4-byte version/flags header before child boxes
            b"meta" if pay_len > 4 => {
                node.has_attachable_meta = true;
                walk_boxes(src, pay_off + 4, Some(box_end), node, ctx)?;
            }
            // Movie / Track / Media header timestamps (seconds since 1904-01-01)
            b"mvhd" | b"tkhd" | b"mdhd" if pay_len >= 12 => {
                let pay = src.sub_payload(pay_off, pay_len.min(32))?;
                parse_header_times(kind, pay.as_ref(), node);
            }
            // iTunes-style cover art (`covr` -> `data` atom with 8-byte type/locale hdr)
            b"covr" if pay_len > 16 => {
                node.has_attachable_meta = true;
                extract_ilst_data(src, pay_off, box_end, EmbedVector::Mp4Covr, node, ctx)?;
            }
            // Thumbnail box (`thmb`)
            b"thmb" if pay_len > 8 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, pay_len)?;
                let mut child_src = MediaSource::Mapped(pay.as_ref());
                let child = scan_source(
                    &mut child_src,
                    EmbedVector::Mp4Thmb,
                    node.offset + pay_off,
                    node.depth + 1,
                    ctx,
                )?;
                node.children.push(child);
            }
            // QuickTime GPS string (`©xyz`, tag bytes [0xA9, b'x', b'y', b'z'])
            [0xA9, b'x', b'y', b'z'] if pay_len > 4 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, pay_len)?;
                if let Some(fix) = parse_iso6709(pay.as_ref()) {
                    node.gps.push(GpsData::Point(fix));
                }
            }
            // UUID box (often Adobe XMP)
            b"uuid" if pay_len > 16 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, pay_len)?;
                let b = pay.as_ref();
                if b[16..].starts_with(b"<?xpacket") || b[16..].starts_with(b"<x:xmpmeta") {
                    xmp::parse_xmp_bytes(&b[16..], node.offset + pay_off + 16, node, ctx)?;
                }
            }
            // Sample description table: detect GoPro/DJI/dashcam GPS & subtitle tracks
            b"stsd" if pay_len >= 16 => {
                let pay = src.sub_payload(pay_off, pay_len.min(256))?;
                let b = pay.as_ref();
                if b.len() >= 16 {
                    let fourcc = &b[12..16];
                    if matches!(fourcc, b"gpmd" | b"camm" | b"djmd" | b"tx3g" | b"subp") {
                        node.has_attachable_meta = true;
                        let tag = String::from_utf8_lossy(fourcc);
                        node.timestamps.push(TimestampRecord {
                            source_tag: format!("ISOBMFF:timed_track:{tag}"),
                            raw: format!("track:{tag}"),
                            normalized_utc: None,
                        });
                    }
                }
            }
            _ => {}
        }

        off = box_end;
        src.skip_to(off)?;
    }

    if end.is_none() {
        node.length = Some(off);
    }
    Ok(())
}

fn extract_ilst_data(
    src: &mut MediaSource<'_>,
    mut off: u64,
    end: u64,
    vec: EmbedVector,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    while off + 8 <= end {
        let mut hdr = [0u8; 8];
        src.read_exact_at(off, &mut hdr)?;
        let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        if len < 8 || off + len > end {
            break;
        }
        if &hdr[4..8] == b"data" && len > 8 {
            let raw_pay = src.sub_payload(off + 8, len - 8)?;
            let b = raw_pay.as_ref();
            let (skip, slice) = if b.len() > 8 && sniff_format(b) == MediaFormat::Unknown && sniff_format(&b[8..]) != MediaFormat::Unknown {
                (16u64, &b[8..])
            } else {
                (8u64, b)
            };
            let mut child_src = MediaSource::Mapped(slice);
            let child = scan_source(
                &mut child_src,
                vec.clone(),
                node.offset + off + skip,
                node.depth + 1,
                ctx,
            )?;
            node.children.push(child);
        }
        off += len;
    }
    Ok(())
}

fn parse_header_times(kind: &[u8], b: &[u8], node: &mut MetaNode) {
    let ver = b[0];
    let (ctime, mtime) = if ver == 1 && b.len() >= 20 {
        (
            u64::from_be_bytes(b[4..12].try_into().unwrap()),
            u64::from_be_bytes(b[12..20].try_into().unwrap()),
        )
    } else if ver == 0 && b.len() >= 12 {
        (
            u32::from_be_bytes(b[4..8].try_into().unwrap()) as u64,
            u32::from_be_bytes(b[8..12].try_into().unwrap()) as u64,
        )
    } else {
        return;
    };

    let tag_prefix = String::from_utf8_lossy(kind);
    for (label, secs) in [("CreateDate", ctime), ("ModifyDate", mtime)] {
        if secs > MAC_TO_UNIX_EPOCH_SECS {
            let unix = secs - MAC_TO_UNIX_EPOCH_SECS;
            node.timestamps.push(TimestampRecord {
                source_tag: format!("ISOBMFF:{tag_prefix}:{label}"),
                raw: format!("mac_epoch:{secs}"),
                normalized_utc: Some(format!("unix:{unix}")),
            });
        }
    }
}

fn parse_iso6709(b: &[u8]) -> Option<GpsFix> {
    // QuickTime `©xyz` starts with a 2-byte string length + 2-byte lang code
    let text_bytes = if b.len() > 4 { &b[4..] } else { b };
    let s = std::str::from_utf8(text_bytes).ok()?.trim_end_matches('/');
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, c) in s.char_indices().skip(1) {
        if c == '+' || c == '-' {
            parts.push(&s[start..i]);
            start = i;
        }
    }
    parts.push(&s[start..]);
    if parts.len() < 2 {
        return None;
    }
    let lat: f64 = parts[0].parse().ok()?;
    let lon: f64 = parts[1].parse().ok()?;
    let alt_m = parts.get(2).and_then(|a| a.parse().ok());
    Some(GpsFix { lat, lon, alt_m, speed_mps: None, timestamp: None })
}
