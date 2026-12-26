use std::io;

use crate::model::{EmbedVector, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::source::MediaSource;

const TIME_TAGS: &[&str] = &[
    "xmp:CreateDate",
    "xmp:ModifyDate",
    "xmp:MetadataDate",
    "photoshop:DateCreated",
    "exif:DateTimeOriginal",
];

const B64_MEDIA_TAGS: &[&str] = &["xmpGImg:image", "photoshop:Thumbnail"];

pub fn parse_xmp_bytes(
    xml: &[u8],
    abs_off: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    let text = String::from_utf8_lossy(xml);

    for tag in TIME_TAGS {
        if let Some(val) = extract_xml_val(&text, tag) {
            node.timestamps.push(TimestampRecord {
                source_tag: format!("XMP:{tag}"),
                raw: val,
                normalized_utc: None,
            });
        }
    }

    for tag in B64_MEDIA_TAGS {
        if let Some(b64) = extract_xml_val(&text, tag)
            && let Some(raw_bytes) = decode_b64(&b64)
            && !raw_bytes.is_empty()
        {
            let mut child_src = MediaSource::Mapped(&raw_bytes);
            let child = scan_source(
                &mut child_src,
                EmbedVector::XmpBase64,
                abs_off,
                node.depth + 1,
                ctx,
            )?;
            node.children.push(child);
        }
    }

    Ok(())
}

fn extract_xml_val(text: &str, tag: &str) -> Option<String> {
    // 1. Element form: <tag>value</tag>
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    if let Some(s) = text.find(&open) {
        let rest = &text[s + open.len()..];
        if let Some(e) = rest.find(&close) {
            return Some(rest[..e].trim().to_string());
        }
    }
    // 2. Attribute form: tag="value"
    let attr = format!("{tag}=\"");
    if let Some(s) = text.find(&attr) {
        let rest = &text[s + attr.len()..];
        if let Some(e) = rest.find('"') {
            return Some(rest[..e].trim().to_string());
        }
    }
    None
}

fn decode_b64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let mut acc = 0u32;
    let mut bits = 0u8;

    for b in s.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}
