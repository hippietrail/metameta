/// Wrap any child payload inside a minimal valid ISO BMFF MP4 (`covr` atom)
/// with `mvhd` Mac-epoch timestamp and `©xyz` ISO-6709 GPS coordinates.
pub fn build_mp4_with_covr(mac_secs: u32, iso6709_xyz: Option<&str>, child: &[u8]) -> Vec<u8> {
    let ftyp = mp4_box(b"ftyp", b"isom\0\0\x02\0isomiso2mp41");

    // mvhd v0 (108 bytes total payload)
    let mut mvhd_pay = vec![0u8; 100];
    mvhd_pay[4..8].copy_from_slice(&mac_secs.to_be_bytes());
    mvhd_pay[8..12].copy_from_slice(&mac_secs.to_be_bytes());
    mvhd_pay[12..16].copy_from_slice(&1000u32.to_be_bytes()); // timescale
    let mvhd = mp4_box(b"mvhd", &mvhd_pay);

    // data atom: [ver/flags=0][type=13/14][locale=0][child_bytes]
    let mut data_pay = vec![0, 0, 0, 13, 0, 0, 0, 0];
    data_pay.extend_from_slice(child);
    let data_box = mp4_box(b"data", &data_pay);
    let covr = mp4_box(b"covr", &data_box);
    let ilst = mp4_box(b"ilst", &covr);

    let mut meta_pay = vec![0u8; 4]; // version/flags
    meta_pay.extend_from_slice(&ilst);
    let meta = mp4_box(b"meta", &meta_pay);

    let mut udta_pay = meta;
    if let Some(xyz) = iso6709_xyz {
        let mut xyz_pay = Vec::new();
        xyz_pay.extend_from_slice(&(xyz.len() as u16).to_be_bytes());
        xyz_pay.extend_from_slice(&0x15C7u16.to_be_bytes()); // lang
        xyz_pay.extend_from_slice(xyz.as_bytes());
        udta_pay.extend_from_slice(&mp4_box(&[0xA9, b'x', b'y', b'z'], &xyz_pay));
    }
    let udta = mp4_box(b"udta", &udta_pay);

    let mut moov_pay = mvhd;
    moov_pay.extend_from_slice(&udta);
    let moov = mp4_box(b"moov", &moov_pay);

    let mut out = ftyp;
    out.extend_from_slice(&moov);
    out
}

/// Wrap any child payload inside a minimal valid Matroska MKV (`Attachments/AttachedFile/FileData`).
pub fn build_mkv_with_attachment(ebml_ns: i64, child: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1A, 0x45, 0xDF, 0xA3, 0x84, 0x42, 0x82, 0x88, b'm', b'a', b't', b'r', b'o', b's', b'k', b'a'];
    // Fix EBML header size to 11 bytes (`0x8B`)
    out[4] = 0x8B;

    let mut info = vec![0x44, 0x61, 0x88]; // DateUTC (len 8)
    info.extend_from_slice(&ebml_ns.to_be_bytes());
    let info_el = ebml_elem(&[0x15, 0x49, 0xA9, 0x66], &info);

    let file_data = ebml_elem(&[0x46, 0x5C], child);
    let attached_file = ebml_elem(&[0x61, 0xA7], &file_data);
    let attachments = ebml_elem(&[0x19, 0x41, 0xA4, 0x69], &attached_file);

    let mut seg_body = info_el;
    seg_body.extend_from_slice(&attachments);
    out.extend_from_slice(&ebml_elem(&[0x18, 0x53, 0x80, 0x67], &seg_body));
    out
}

fn mp4_box(kind: &[u8; 4], pay: &[u8]) -> Vec<u8> {
    let len = (8 + pay.len()) as u32;
    let mut b = Vec::with_capacity(len as usize);
    b.extend_from_slice(&len.to_be_bytes());
    b.extend_from_slice(kind);
    b.extend_from_slice(pay);
    b
}

fn ebml_elem(id: &[u8], pay: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    let sz = pay.len() as u64;
    if sz < 0x7F {
        out.push(0x80 | (sz as u8));
    } else if sz < 0x3FFF {
        out.push(0x40 | ((sz >> 8) as u8));
        out.push((sz & 0xFF) as u8);
    } else {
        out.push(0x10 | ((sz >> 24) as u8));
        out.extend_from_slice(&(sz as u32).to_be_bytes()[1..]);
    }
    out.extend_from_slice(pay);
    out
}
