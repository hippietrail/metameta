use std::io;

use crate::model::{Anomaly, EmbedVector, MediaFormat, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::sniff::sniff_format;
use crate::source::MediaSource;

pub fn parse(src: &mut MediaSource<'_>, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let mut hdr = [0u8; 10];
    if src.read_exact_at(0, &mut hdr).is_err() || &hdr[0..3] != b"ID3" {
        return Ok(());
    }

    node.has_attachable_meta = true;
    let ver = hdr[3];
    let flags = hdr[5];
    let tag_len = syncsafe_u32(&hdr[6..10]) as u64;
    let tag_end = 10 + tag_len;

    let mut off = 10u64;
    if (flags & 0x40) != 0 && ver >= 3 {
        let mut ext = [0u8; 4];
        src.read_exact_at(off, &mut ext)?;
        let ext_len = if ver == 4 { syncsafe_u32(&ext) } else { u32::from_be_bytes(ext) };
        off += ext_len as u64;
    }

    while off + 10 <= tag_end {
        let mut fhdr = [0u8; 10];
        src.read_exact_at(off, &mut fhdr)?;
        if fhdr[0] == 0 {
            break;
        }
        let id = &fhdr[0..4];
        let flen = if ver == 4 {
            syncsafe_u32(&fhdr[4..8]) as u64
        } else {
            u32::from_be_bytes([fhdr[4], fhdr[5], fhdr[6], fhdr[7]]) as u64
        };
        let pay_off = off + 10;
        if pay_off + flen > tag_end {
            break;
        }

        match id {
            b"TDRC" | b"TDOR" | b"TDEN" | b"TDRL" | b"TYER" if flen > 1 => {
                let pay = src.sub_payload(pay_off, flen)?;
                let txt = decode_id3_text(pay.as_ref());
                if !txt.is_empty() {
                    let tag_name = String::from_utf8_lossy(id);
                    node.timestamps.push(TimestampRecord {
                        source_tag: format!("ID3v2:{tag_name}"),
                        raw: txt,
                        normalized_utc: None,
                    });
                }
            }
            b"APIC" if flen > 4 => {
                let pay = src.sub_payload(pay_off, flen)?;
                parse_apic(pay.as_ref(), node.offset + pay_off, node, ctx)?;
            }
            b"GEOB" if flen > 4 => {
                let pay = src.sub_payload(pay_off, flen)?;
                parse_geob(pay.as_ref(), node.offset + pay_off, node, ctx)?;
            }
            b"PRIV" if flen > 2 => {
                let pay = src.sub_payload(pay_off, flen)?;
                parse_priv(pay.as_ref(), node.offset + pay_off, node, ctx)?;
            }
            _ => {}
        }

        off = pay_off + flen;
    }

    src.skip_to(tag_end)?;
    Ok(())
}

fn parse_apic(b: &[u8], abs_off: u64, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let enc = b[0];
    let Some(mime_end) = b[1..].iter().position(|&c| c == 0) else { return Ok(()) };
    let mime = String::from_utf8_lossy(&b[1..1 + mime_end]).to_string();
    let after_mime = 1 + mime_end + 1;
    if after_mime + 1 >= b.len() {
        return Ok(());
    }
    let desc_off = after_mime + 1;
    let data_rel = desc_off + skip_encoded_nul(&b[desc_off..], enc);
    let Some(blob) = b.get(data_rel..) else { return Ok(()) };
    if blob.is_empty() {
        return Ok(());
    }

    let det = sniff_format(blob);
    check_mime_mismatch(&mime, det, node);

    let mut child_src = MediaSource::Mapped(blob);
    let child = scan_source(
        &mut child_src,
        EmbedVector::Id3Apic,
        abs_off + data_rel as u64,
        node.depth + 1,
        ctx,
    )?;
    node.children.push(child);
    Ok(())
}

fn parse_geob(b: &[u8], abs_off: u64, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let enc = b[0];
    let Some(m_end) = b[1..].iter().position(|&c| c == 0) else { return Ok(()) };
    let mut pos = 1 + m_end + 1;
    pos += skip_encoded_nul(b.get(pos..).unwrap_or(&[]), enc);
    pos += skip_encoded_nul(b.get(pos..).unwrap_or(&[]), enc);
    let Some(blob) = b.get(pos..) else { return Ok(()) };
    if blob.is_empty() {
        return Ok(());
    }

    let mut child_src = MediaSource::Mapped(blob);
    let child = scan_source(
        &mut child_src,
        EmbedVector::Id3Geob,
        abs_off + pos as u64,
        node.depth + 1,
        ctx,
    )?;
    node.children.push(child);
    Ok(())
}

fn parse_priv(b: &[u8], abs_off: u64, node: &mut MetaNode, ctx: &mut ScanCtx) -> io::Result<()> {
    let Some(o_end) = b.iter().position(|&c| c == 0) else { return Ok(()) };
    let blob = &b[o_end + 1..];
    if sniff_format(blob) != MediaFormat::Unknown {
        let mut child_src = MediaSource::Mapped(blob);
        let child = scan_source(
            &mut child_src,
            EmbedVector::Id3Priv,
            abs_off + (o_end + 1) as u64,
            node.depth + 1,
            ctx,
        )?;
        node.children.push(child);
    }
    Ok(())
}

fn check_mime_mismatch(mime: &str, det: MediaFormat, node: &mut MetaNode) {
    let ok = match det {
        MediaFormat::Jpeg => mime.contains("jpeg") || mime.contains("jpg"),
        MediaFormat::Png => mime.contains("png"),
        MediaFormat::Unknown => true,
        _ => false,
    };
    if !ok && !mime.is_empty() {
        node.anomalies.push(Anomaly::MimeMismatch {
            declared: mime.to_string(),
            detected: det,
        });
    }
}

fn syncsafe_u32(b: &[u8]) -> u32 {
    ((b[0] as u32 & 0x7F) << 21)
        | ((b[1] as u32 & 0x7F) << 14)
        | ((b[2] as u32 & 0x7F) << 7)
        | (b[3] as u32 & 0x7F)
}

fn skip_encoded_nul(b: &[u8], enc: u8) -> usize {
    if enc == 1 || enc == 2 {
        let mut i = 0;
        while i + 1 < b.len() {
            if b[i] == 0 && b[i + 1] == 0 {
                return i + 2;
            }
            i += 2;
        }
        b.len()
    } else {
        b.iter().position(|&c| c == 0).map(|p| p + 1).unwrap_or(b.len())
    }
}

fn decode_id3_text(b: &[u8]) -> String {
    if b.len() <= 1 {
        return String::new();
    }
    String::from_utf8_lossy(&b[1..])
        .trim_matches('\0')
        .trim()
        .to_string()
}
