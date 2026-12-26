/// Build a minimal valid little-endian TIFF/EXIF block containing an ASCII
/// `DateTimeOriginal`, optional GPS lat/lon, and an optional `IFD1` thumbnail.
pub fn build_exif_tiff(
    datetime: Option<&str>,
    gps: Option<(f64, f64)>,
    ifd1_thumb: Option<&[u8]>,
) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II*\0");
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 at offset 8

    let mut ifd0_entries: Vec<(u16, u16, u32, Vec<u8>)> = Vec::new();
    if let Some(dt) = datetime {
        let mut s = dt.as_bytes().to_vec();
        s.push(0);
        ifd0_entries.push((0x9003, 2, s.len() as u32, s));
    }

    // Reserve space for IFD0 + next_ifd_ptr + optional GPS IFD + optional IFD1
    let mut gps_ifd_bytes = Vec::new();
    if let Some((lat, lon)) = gps {
        gps_ifd_bytes = build_gps_ifd(lat, lon);
        ifd0_entries.push((0x8825, 4, 1, vec![0; 4])); // placeholder offset
    }

    let ifd0_size = 2 + ifd0_entries.len() * 12 + 4;
    let mut data_cursor = 8 + ifd0_size;

    // Place GPS IFD right after IFD0
    let gps_ifd_off = if !gps_ifd_bytes.is_empty() {
        let off = data_cursor as u32;
        data_cursor += gps_ifd_bytes.len();
        Some(off)
    } else {
        None
    };

    // Place IFD1 right after GPS IFD if a thumbnail is present
    let (ifd1_off, thumb_data_off) = if let Some(th) = ifd1_thumb {
        let i1_off = data_cursor as u32;
        let i1_size = 2 + 2 * 12 + 4; // 2 entries: 0x0201 (offset), 0x0202 (len)
        let t_off = i1_off + i1_size as u32;
        data_cursor = (t_off as usize) + th.len();
        (Some(i1_off), Some(t_off))
    } else {
        (None, None)
    };

    // Write IFD0 header
    tiff.extend_from_slice(&(ifd0_entries.len() as u16).to_le_bytes());
    let mut heap = Vec::new();
    for (tag, typ, cnt, val) in ifd0_entries {
        tiff.extend_from_slice(&tag.to_le_bytes());
        tiff.extend_from_slice(&typ.to_le_bytes());
        tiff.extend_from_slice(&cnt.to_le_bytes());
        if tag == 0x8825 {
            tiff.extend_from_slice(&gps_ifd_off.unwrap().to_le_bytes());
        } else if val.len() <= 4 {
            let mut pad = [0u8; 4];
            pad[..val.len()].copy_from_slice(&val);
            tiff.extend_from_slice(&pad);
        } else {
            let off = (data_cursor + heap.len()) as u32;
            tiff.extend_from_slice(&off.to_le_bytes());
            heap.extend_from_slice(&val);
        }
    }
    tiff.extend_from_slice(&ifd1_off.unwrap_or(0).to_le_bytes());

    if !gps_ifd_bytes.is_empty() {
        let base = tiff.len() as u32;
        rebase_gps_ifd(&mut gps_ifd_bytes, base);
        tiff.extend_from_slice(&gps_ifd_bytes);
    }

    if let (Some(th), Some(t_off)) = (ifd1_thumb, thumb_data_off) {
        tiff.extend_from_slice(&2u16.to_le_bytes());
        write_ifd_u32(&mut tiff, 0x0201, t_off);
        write_ifd_u32(&mut tiff, 0x0202, th.len() as u32);
        tiff.extend_from_slice(&0u32.to_le_bytes());
        tiff.extend_from_slice(th);
    }

    tiff.extend_from_slice(&heap);
    tiff
}

fn write_ifd_u32(out: &mut Vec<u8>, tag: u16, val: u32) {
    out.extend_from_slice(&tag.to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes()); // LONG
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&val.to_le_bytes());
}

fn build_gps_ifd(lat: f64, lon: f64) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&4u16.to_le_bytes()); // 4 entries
    let lat_ref = if lat < 0.0 { b"S\0\0\0" } else { b"N\0\0\0" };
    let lon_ref = if lon < 0.0 { b"W\0\0\0" } else { b"E\0\0\0" };

    // 0x0001 LatRef, 0x0002 Lat (rel offset 54), 0x0003 LonRef, 0x0004 Lon (rel offset 78)
    b.extend_from_slice(&0x0001u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(lat_ref);

    b.extend_from_slice(&0x0002u16.to_le_bytes());
    b.extend_from_slice(&5u16.to_le_bytes());
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&54u32.to_le_bytes());

    b.extend_from_slice(&0x0003u16.to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(lon_ref);

    b.extend_from_slice(&0x0004u16.to_le_bytes());
    b.extend_from_slice(&5u16.to_le_bytes());
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&78u32.to_le_bytes());

    b.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0 (total header = 54 bytes)
    push_dms(&mut b, lat.abs());
    push_dms(&mut b, lon.abs());
    b
}

fn rebase_gps_ifd(b: &mut [u8], base: u32) {
    for idx in [1, 3] {
        let off = 2 + idx * 12 + 8;
        let rel = u32::from_le_bytes(b[off..off + 4].try_into().unwrap());
        b[off..off + 4].copy_from_slice(&(base + rel).to_le_bytes());
    }
}

fn push_dms(out: &mut Vec<u8>, deg_f: f64) {
    let d = deg_f.floor() as u32;
    let m_f = (deg_f - d as f64) * 60.0;
    let m = m_f.floor() as u32;
    let s_num = ((m_f - m as f64) * 60.0 * 10_000.0).round() as u32;
    for (n, den) in [(d, 1u32), (m, 1u32), (s_num, 10_000u32)] {
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&den.to_le_bytes());
    }
}

/// Inject an EXIF `APP1` segment immediately after JPEG SOI (`0xFFD8`).
pub fn inject_jpeg_exif(jpeg: &[u8], tiff: &[u8]) -> Vec<u8> {
    let mut app1 = Vec::with_capacity(10 + tiff.len());
    app1.extend_from_slice(&[0xFF, 0xE1]);
    let seg_len = (2 + 6 + tiff.len()) as u16;
    app1.extend_from_slice(&seg_len.to_be_bytes());
    app1.extend_from_slice(b"Exif\0\0");
    app1.extend_from_slice(tiff);

    let mut out = Vec::with_capacity(jpeg.len() + app1.len());
    out.extend_from_slice(&jpeg[..2]);
    out.extend_from_slice(&app1);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// Wrap any payload in an ID3v2.3 `APIC` frame + `TDRC` timestamp + dummy MP3 frame.
pub fn build_mp3_with_apic(tdrc: &str, mime: &str, child: &[u8]) -> Vec<u8> {
    let mut frames = Vec::new();

    // TDRC frame
    let mut tdrc_pay = vec![0u8]; // ISO-8859-1
    tdrc_pay.extend_from_slice(tdrc.as_bytes());
    push_id3_frame(&mut frames, b"TDRC", &tdrc_pay);

    // APIC frame
    let mut apic_pay = vec![0u8]; // encoding
    apic_pay.extend_from_slice(mime.as_bytes());
    apic_pay.push(0); // NUL
    apic_pay.push(3); // Cover (front)
    apic_pay.push(0); // empty description NUL
    apic_pay.extend_from_slice(child);
    push_id3_frame(&mut frames, b"APIC", &apic_pay);

    let sz = frames.len() as u32;
    let syncsafe = [
        ((sz >> 21) & 0x7F) as u8,
        ((sz >> 14) & 0x7F) as u8,
        ((sz >> 7) & 0x7F) as u8,
        (sz & 0x7F) as u8,
    ];

    let mut out = Vec::with_capacity(10 + frames.len() + 4);
    out.extend_from_slice(b"ID3\x03\x00\x00");
    out.extend_from_slice(&syncsafe);
    out.extend_from_slice(&frames);
    out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]); // valid MPEG-1 Layer III sync
    out
}

fn push_id3_frame(out: &mut Vec<u8>, id: &[u8; 4], pay: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(pay.len() as u32).to_be_bytes());
    out.extend_from_slice(&[0, 0]);
    out.extend_from_slice(pay);
}
