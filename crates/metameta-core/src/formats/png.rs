use std::io;

use crate::formats::{exif, xmp};
use crate::model::{MetaNode, TimestampRecord};
use crate::scan::ScanCtx;
use crate::source::MediaSource;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let mut off = 8u64;

    loop {
        let mut hdr = [0u8; 8];
        if src.read_exact_at(off, &mut hdr).is_err() {
            break;
        }
        let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as u64;
        let kind = &hdr[4..8];
        let pay_off = off + 8;

        match kind {
            b"tIME" if len == 7 => {
                node.has_attachable_meta = true;
                let mut t = [0u8; 7];
                src.read_exact_at(pay_off, &mut t)?;
                let yr = u16::from_be_bytes([t[0], t[1]]);
                let raw = format!(
                    "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                    yr, t[2], t[3], t[4], t[5], t[6]
                );
                node.timestamps.push(TimestampRecord {
                    source_tag: "PNG:tIME".into(),
                    raw,
                    normalized_utc: None,
                });
            }
            b"eXIf" if len >= 8 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, len)?;
                exif::parse_tiff_bytes(pay.as_ref(), node.offset + pay_off, node, ctx)?;
            }
            b"iTXt" if len > 22 => {
                node.has_attachable_meta = true;
                let pay = src.sub_payload(pay_off, len)?;
                let b = pay.as_ref();
                if b.starts_with(b"XML:com.adobe.xmp\0")
                    && let Some(xml_start) = find_xmp_xml_start(&b[18..])
                {
                    let start = 18 + xml_start;
                    xmp::parse_xmp_bytes(
                        &b[start..],
                        node.offset + pay_off + start as u64,
                        node,
                        ctx,
                    )?;
                }
            }
            b"tEXt" | b"zTXt" => {
                node.has_attachable_meta = true;
            }
            b"IEND" => {
                off = pay_off + len + 4;
                break;
            }
            _ => {}
        }

        off = pay_off + len + 4;
        src.skip_to(off)?;
    }

    node.length = Some(off);
    Ok(())
}

fn find_xmp_xml_start(tail: &[u8]) -> Option<usize> {
    if tail.len() < 4 || tail[0] != 0 {
        return None;
    }
    let after_flags = &tail[2..];
    let p1 = after_flags.iter().position(|&b| b == 0)?;
    let after_lang = &after_flags[p1 + 1..];
    let p2 = after_lang.iter().position(|&b| b == 0)?;
    Some(2 + p1 + 1 + p2 + 1)
}
