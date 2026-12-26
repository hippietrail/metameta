use crate::model::MediaFormat;

/// Minimum prefix length sufficient to identify all supported media headers.
pub const SNIFF_PREFIX_LEN: usize = 32;

/// Identify a media container from its leading bytes without reading the full stream.
pub fn sniff_format(head: &[u8]) -> MediaFormat {
    if head.len() >= 3 && head[0..3] == [0xFF, 0xD8, 0xFF] {
        return MediaFormat::Jpeg;
    }

    if head.len() >= 8 && head[0..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return MediaFormat::Png;
    }

    // ID3v2 header
    if head.len() >= 3 && &head[0..3] == b"ID3" {
        return MediaFormat::Mp3;
    }
    // Raw MPEG-1/2 Layer 3 frame sync (validate version, layer, bitrate, sample rate)
    if head.len() >= 4 && is_valid_mp3_frame_hdr(&head[0..4]) {
        return MediaFormat::Mp3;
    }

    // TIFF (little-endian II*\0 or big-endian MM\0*)
    if head.len() >= 4
        && (&head[0..4] == b"II*\0" || &head[0..4] == b"MM\0*")
    {
        return MediaFormat::Tiff;
    }

    // RIFF containers (AVI / WAVE)
    if head.len() >= 12 && &head[0..4] == b"RIFF" {
        return match &head[8..12] {
            b"AVI " => MediaFormat::RiffAvi,
            b"WAVE" => MediaFormat::RiffWav,
            _ => MediaFormat::Unknown,
        };
    }

    // ISO Base Media File Format (`ftyp` box at byte 4)
    if head.len() >= 12 && &head[4..8] == b"ftyp" {
        return match &head[8..12] {
            b"qt  " => MediaFormat::Mov,
            _ => MediaFormat::Mp4,
        };
    }

    // EBML header (Matroska / WebM)
    if head.len() >= 4 && head[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        if head.windows(4).any(|w| w == b"webm") {
            return MediaFormat::WebM;
        }
        return MediaFormat::Mkv;
    }

    MediaFormat::Unknown
}

fn is_valid_mp3_frame_hdr(h: &[u8]) -> bool {
    if h[0] != 0xFF || (h[1] & 0xE0) != 0xE0 {
        return false;
    }
    let ver = (h[1] >> 3) & 0x03; // 01 is reserved
    let layer = (h[1] >> 1) & 0x03; // 01 is Layer III
    let bitrate_idx = (h[2] >> 4) & 0x0F; // 0000 free, 1111 bad
    let srate_idx = (h[2] >> 2) & 0x03; // 11 is reserved
    ver != 1 && layer == 1 && bitrate_idx != 0 && bitrate_idx != 15 && srate_idx != 3
}
