/// Generate a minimal valid 8x8 24-bit RGB PNG with an optional `tIME` chunk
/// and optional raw TIFF/EXIF payload (`eXIf` chunk).
pub fn make_png_8x8(
    rgb: [u8; 3],
    time: Option<(u16, u8, u8, u8, u8, u8)>,
    exif_tiff: Option<&[u8]>,
) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

    // IHDR: 8x8, 8-bit RGB (color type 2)
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&8u32.to_be_bytes());
    ihdr.extend_from_slice(&8u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    push_png_chunk(&mut out, b"IHDR", &ihdr);

    if let Some((yr, mo, dy, hr, mi, sc)) = time {
        let mut t = Vec::with_capacity(7);
        t.extend_from_slice(&yr.to_be_bytes());
        t.extend_from_slice(&[mo, dy, hr, mi, sc]);
        push_png_chunk(&mut out, b"tIME", &t);
    }

    if let Some(exif) = exif_tiff {
        push_png_chunk(&mut out, b"eXIf", exif);
    }

    // Raw scanlines: 8 rows * (1 filter byte + 8 * 3 RGB bytes) = 200 bytes
    let mut raw = Vec::with_capacity(200);
    for _ in 0..8 {
        raw.push(0); // filter: None
        for _ in 0..8 {
            raw.extend_from_slice(&rgb);
        }
    }

    // Uncompressed zlib wrapper (RFC 1950 + RFC 1951 stored block)
    let mut zlib = Vec::with_capacity(raw.len() + 11);
    zlib.extend_from_slice(&[0x78, 0x01]); // CMF/FLG (no compression)
    zlib.push(0x01); // BFINAL=1, BTYPE=00 (stored)
    let len = raw.len() as u16;
    zlib.extend_from_slice(&len.to_le_bytes());
    zlib.extend_from_slice(&(!len).to_le_bytes());
    zlib.extend_from_slice(&raw);
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_png_chunk(&mut out, b"IDAT", &zlib);

    push_png_chunk(&mut out, b"IEND", &[]);
    out
}

/// Generate a 0.5s 8kHz 16-bit mono PCM WAV beep with an `INFO/ICRD` creation date.
pub fn make_wav_beep(freq_hz: f32, icrd: Option<&str>) -> Vec<u8> {
    let sample_rate = 8000u32;
    let num_samples = 4000usize; // 0.5s
    let mut pcm = Vec::with_capacity(num_samples * 2);
    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let s = (2.0 * std::f32::consts::PI * freq_hz * t).sin();
        let v = (s * 12000.0) as i16;
        pcm.extend_from_slice(&v.to_le_bytes());
    }

    let mut body = Vec::new();
    body.extend_from_slice(b"WAVE");

    // fmt chunk
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&16u32.to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes()); // PCM
    body.extend_from_slice(&1u16.to_le_bytes()); // mono
    body.extend_from_slice(&sample_rate.to_le_bytes());
    body.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    body.extend_from_slice(&2u16.to_le_bytes()); // block align
    body.extend_from_slice(&16u16.to_le_bytes()); // bits per sample

    // data chunk
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    body.extend_from_slice(&pcm);

    if let Some(date) = icrd {
        let mut info = Vec::new();
        info.extend_from_slice(b"INFO");
        info.extend_from_slice(b"ICRD");
        let mut dbytes = date.as_bytes().to_vec();
        dbytes.push(0);
        if dbytes.len() % 2 == 1 {
            dbytes.push(0);
        }
        info.extend_from_slice(&(dbytes.len() as u32).to_le_bytes());
        info.extend_from_slice(&dbytes);

        body.extend_from_slice(b"LIST");
        body.extend_from_slice(&(info.len() as u32).to_le_bytes());
        body.extend_from_slice(&info);
    }

    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

fn push_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_buf = Vec::with_capacity(4 + data.len());
    crc_buf.extend_from_slice(kind);
    crc_buf.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_buf).to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let (mut s1, mut s2) = (1u32, 0u32);
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}
