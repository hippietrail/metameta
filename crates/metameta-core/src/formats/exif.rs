use std::io;

use crate::model::{Anomaly, EmbedVector, GpsData, GpsFix, MediaFormat, MetaNode, TimestampRecord};
use crate::scan::{ScanCtx, scan_source};
use crate::source::MediaSource;

#[derive(Clone, Copy)]
enum Endian {
    Le,
    Be,
}

impl Endian {
    fn u16(self, b: &[u8]) -> u16 {
        match self {
            Self::Le => u16::from_le_bytes([b[0], b[1]]),
            Self::Be => u16::from_be_bytes([b[0], b[1]]),
        }
    }
    fn u32(self, b: &[u8]) -> u32 {
        match self {
            Self::Le => u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            Self::Be => u32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        }
    }
}

pub fn parse_tiff_bytes(
    buf: &[u8],
    parent_off: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    if buf.len() < 8 {
        return Ok(());
    }
    let end = match &buf[0..4] {
        b"II*\0" => Endian::Le,
        b"MM\0*" => Endian::Be,
        _ => return Ok(()),
    };

    let mut ifd_off = end.u32(&buf[4..8]) as usize;
    let mut ifd_idx = 0usize;

    while ifd_off != 0 {
        let span_key = (parent_off + ifd_off as u64, 2);
        if !ctx.seen_spans.insert(span_key) {
            node.anomalies.push(Anomaly::OffsetLoop {
                offset: span_key.0,
                length: 2,
            });
            break;
        }
        ifd_off = walk_ifd(buf, ifd_off, end, ifd_idx, parent_off, node, ctx)?;
        ifd_idx += 1;
    }
    Ok(())
}

pub fn parse_tiff_slice(
    src: &mut MediaSource<'_>,
    off: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<()> {
    if let MediaSource::Mapped(s) = src
        && let Some(sub) = s.get(off as usize..)
    {
        return parse_tiff_bytes(sub, off, node, ctx);
    }
    Ok(())
}

fn walk_ifd(
    buf: &[u8],
    off: usize,
    end: Endian,
    ifd_idx: usize,
    parent_off: u64,
    node: &mut MetaNode,
    ctx: &mut ScanCtx,
) -> io::Result<usize> {
    let Some(hdr) = buf.get(off..off + 2) else { return Ok(0) };
    let cnt = end.u16(hdr) as usize;
    let entries_end = off + 2 + cnt * 12;
    let Some(next_bytes) = buf.get(entries_end..entries_end + 4) else { return Ok(0) };

    let mut thumb_off: Option<usize> = None;
    let mut thumb_len: Option<usize> = None;
    let mut comp: Option<u16> = None;
    let mut gps_vals = GpsAcc::default();

    for i in 0..cnt {
        let e = &buf[off + 2 + i * 12..off + 2 + (i + 1) * 12];
        let tag = end.u16(&e[0..2]);
        let typ = end.u16(&e[2..4]);
        let num = end.u32(&e[4..8]) as usize;
        let val_raw = &e[8..12];

        match tag {
            // Compression (1 = uncompressed raw RGB/YCbCr, 6 = JPEG)
            0x0103 if typ == 3 => comp = Some(end.u16(val_raw)),
            // DateTime, DateTimeOriginal, DateTimeDigitized
            0x0132 | 0x9003 | 0x9004 if typ == 2 => {
                if let Some(s) = read_ascii(buf, num, val_raw, end) {
                    let name = match tag {
                        0x0132 => "EXIF:DateTime",
                        0x9003 => "EXIF:DateTimeOriginal",
                        _ => "EXIF:DateTimeDigitized",
                    };
                    node.timestamps.push(TimestampRecord {
                        source_tag: name.into(),
                        raw: s,
                        normalized_utc: None,
                    });
                }
            }
            // ExifIFD / SubIFDs pointers
            0x8769 | 0x014A if typ == 4 => {
                let sub = end.u32(val_raw) as usize;
                let key = (parent_off + sub as u64, 2);
                if ctx.seen_spans.insert(key) {
                    let _ = walk_ifd(buf, sub, end, ifd_idx, parent_off, node, ctx)?;
                } else {
                    node.anomalies.push(Anomaly::OffsetLoop { offset: key.0, length: 2 });
                }
            }
            // GPSInfoIFD pointer
            0x8825 if typ == 4 => {
                let sub = end.u32(val_raw) as usize;
                let key = (parent_off + sub as u64, 2);
                if ctx.seen_spans.insert(key) {
                    let _ = walk_ifd(buf, sub, end, ifd_idx, parent_off, node, ctx)?;
                }
            }
            // IFD1 JPEG thumbnail offset & byte count
            0x0201 if typ == 4 => thumb_off = Some(end.u32(val_raw) as usize),
            0x0202 if typ == 4 => thumb_len = Some(end.u32(val_raw) as usize),
            // GPS tags
            0x0001 => gps_vals.lat_ref = val_raw[0] as char,
            0x0002 if typ == 5 && num == 3 => gps_vals.lat = read_dms(buf, val_raw, end),
            0x0003 => gps_vals.lon_ref = val_raw[0] as char,
            0x0004 if typ == 5 && num == 3 => gps_vals.lon = read_dms(buf, val_raw, end),
            _ => {}
        }
    }

    if let (Some(lat), Some(lon)) = (gps_vals.lat, gps_vals.lon) {
        let lat_s = if gps_vals.lat_ref == 'S' { -lat } else { lat };
        let lon_s = if gps_vals.lon_ref == 'W' { -lon } else { lon };
        node.gps.push(GpsData::Point(GpsFix {
            lat: lat_s,
            lon: lon_s,
            alt_m: None,
            speed_mps: None,
            timestamp: None,
        }));
    }

    if let (Some(toff), Some(tlen)) = (thumb_off, thumb_len)
        && let Some(sub) = buf.get(toff..toff + tlen)
    {
        if comp == Some(1) {
            let mut child = MetaNode::new(
                MediaFormat::RawBitmap,
                EmbedVector::ExifIfd1,
                parent_off + toff as u64,
                node.depth + 1,
            );
            child.length = Some(tlen as u64);
            node.children.push(child);
        } else {
            let mut child_src = MediaSource::Mapped(sub);
            let child = scan_source(
                &mut child_src,
                EmbedVector::ExifIfd1,
                parent_off + toff as u64,
                node.depth + 1,
                ctx,
            )?;
            node.children.push(child);
        }
    }

    Ok(end.u32(next_bytes) as usize)
}

#[derive(Default)]
struct GpsAcc {
    lat_ref: char,
    lon_ref: char,
    lat: Option<f64>,
    lon: Option<f64>,
}

fn read_ascii(buf: &[u8], num: usize, val_raw: &[u8], end: Endian) -> Option<String> {
    let bytes = if num <= 4 {
        val_raw.get(..num)?
    } else {
        let off = end.u32(val_raw) as usize;
        buf.get(off..off + num)?
    };
    let trimmed = bytes.split(|&b| b == 0).next().unwrap_or(bytes);
    Some(String::from_utf8_lossy(trimmed).trim().to_string())
}

fn read_dms(buf: &[u8], val_raw: &[u8], end: Endian) -> Option<f64> {
    let off = end.u32(val_raw) as usize;
    let b = buf.get(off..off + 24)?;
    let r = |i: usize| -> Option<f64> {
        let num = end.u32(&b[i..i + 4]) as f64;
        let den = end.u32(&b[i + 4..i + 8]) as f64;
        if den == 0.0 { None } else { Some(num / den) }
    };
    Some(r(0)? + r(8)? / 60.0 + r(16)? / 3600.0)
}

