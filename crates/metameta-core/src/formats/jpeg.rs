use std::io;

use crate::formats::exif;
use crate::model::{Anomaly, EmbedVector, MetaNode};
use crate::scan::{ScanCtx, scan_source};
use crate::source::MediaSource;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let mut off = 2u64; // skip SOI (0xFFD8)

    loop {
        let mut hdr = [0u8; 2];
        if src.read_exact_at(off, &mut hdr).is_err() {
            break;
        }
        if hdr[0] != 0xFF {
            break;
        }
        let mk = hdr[1];
        off += 2;

        // Standalone markers (TEM, RST0..7)
        if mk == 0x01 || (0xD0..=0xD7).contains(&mk) {
            continue;
        }
        // EOI (End of Image) — check for trailing Motion Photo / stego payloads
        if mk == 0xD9 {
            check_trailing(src, off, node, ctx)?;
            break;
        }
        // SOS (Start of Scan): scan forward until next non-stuffed 0xFFxx marker
        if mk == 0xDA {
            off = skip_entropy_scan(src, off)?;
            continue;
        }

        let mut len_buf = [0u8; 2];
        src.read_exact_at(off, &mut len_buf)?;
        let seg_len = u16::from_be_bytes(len_buf) as u64;
        if seg_len < 2 {
            break;
        }
        let pay_off = off + 2;
        let pay_len = seg_len - 2;

        // Track any attachable metadata markers (APP1..APP15, COM); ignore APP0 (JFIF)
        if (0xE1..=0xEF).contains(&mk) || mk == 0xFE {
            node.has_attachable_meta = true;
        }

        // APP1: EXIF or XMP
        if mk == 0xE1 && pay_len >= 6 {
            let pay = src.sub_payload(pay_off, pay_len)?;
            let b = pay.as_ref();
            let parts: [&[u8]; 5] = [b"http", b"://", b"ns.adobe", b".com/xap/1.0/", b"\0"];
            let xmp_sig = parts.concat();
            if b.starts_with(b"Exif\0\0") {
                exif::parse_tiff_bytes(&b[6..], node.offset + pay_off + 6, node, ctx)?;
            } else if b.starts_with(&xmp_sig) {
                let n = xmp_sig.len();
                crate::formats::xmp::parse_xmp_bytes(
                    &b[n..],
                    node.offset + pay_off + n as u64,
                    node,
                    ctx,
                )?;
            }
        }

        // APP2: embedded audio / MPF / FlashPix streams
        if mk == 0xE2 && pay_len > 8 {
            let pay = src.sub_payload(pay_off, pay_len)?;
            let mut child_src = MediaSource::Mapped(pay.as_ref());
            let child = scan_source(
                &mut child_src,
                EmbedVector::App2Audio,
                node.offset + pay_off,
                node.depth + 1,
                ctx,
            )?;
            if child.format != crate::model::MediaFormat::Unknown {
                node.children.push(child);
            }
        }

        off += seg_len;
        src.skip_to(off)?;
    }

    node.length = Some(off);
    Ok(())
}

fn skip_entropy_scan(src: &mut MediaSource<'_>, mut off: u64) -> io::Result<u64> {
    let mut b = [0u8; 1];
    loop {
        if src.read_exact_at(off, &mut b).is_err() {
            return Ok(off);
        }
        off += 1;
        if b[0] == 0xFF {
            if src.read_exact_at(off, &mut b).is_err() {
                return Ok(off);
            }
            if b[0] != 0x00 && !(0xD0..=0xD7).contains(&b[0]) {
                return Ok(off - 1); // rewind to 0xFF of next marker
            }
            off += 1;
        }
    }
}

fn check_trailing(
    src: &mut MediaSource<'_>,
    eoi_off: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    let MediaSource::Mapped(slice) = src else { return Ok(()) };
    let tail_off = eoi_off as usize;
    if tail_off < slice.len() {
        let tail = &slice[tail_off..];
        node.anomalies.push(Anomaly::TrailingData {
            offset: node.offset + eoi_off,
            length: tail.len() as u64,
        });
        let mut child_src = MediaSource::Mapped(tail);
        let child = scan_source(
            &mut child_src,
            EmbedVector::TrailingEof,
            node.offset + eoi_off,
            node.depth + 1,
            ctx,
        )?;
        node.children.push(child);
    }
    Ok(())
}

