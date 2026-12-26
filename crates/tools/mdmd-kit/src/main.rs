mod atoms;
mod embed;
mod embed2;

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("usage:");
        eprintln!("  mdmd-kit demo <out_dir>");
        eprintln!("  mdmd-kit pack <src_dir> <out_dir>");
        process::exit(2);
    }

    let res = match args[0].as_str() {
        "demo" => build_demo(Path::new(&args[1])),
        "pack" if args.len() >= 3 => build_pack(Path::new(&args[1]), Path::new(&args[2])),
        _ => {
            eprintln!("unknown subcommand: {}", args[0]);
            process::exit(2);
        }
    };

    if let Err(e) = res {
        eprintln!("mdmd-kit: {e}");
        process::exit(1);
    }
}

fn build_demo(out_dir: &Path) -> io::Result<()> {
    let steps = out_dir.join("steps");
    fs::create_dir_all(&steps)?;

    // Layer 3 (innermost): 8x8 cyan PNG with tIME = 2020-01-01
    let inner_png = atoms::make_png_8x8([0, 220, 255], Some((2020, 1, 1, 0, 0, 0)), None);
    fs::write(steps.join("01_inner_cyan.png"), &inner_png)?;

    // Layer 2: 8x8 PNG wrapping inner PNG inside eXIf/IFD1 + Vientiane GPS + 2023 timestamp
    let tiff = embed::build_exif_tiff(
        Some("2023:06:15 12:30:00"),
        Some((17.9757, 102.6331)),
        Some(&inner_png),
    );
    let mid_png = atoms::make_png_8x8([255, 80, 0], Some((2023, 6, 15, 12, 30, 0)), Some(&tiff));
    fs::write(steps.join("02_mid_orange_with_ifd1.png"), &mid_png)?;

    // Layer 1 (outer): MP3 wrapping mid_png inside ID3v2 APIC + TDRC = 2026-12-27
    let outer_mp3 = embed::build_mp3_with_apic("2026-12-27", "image/png", &mid_png);
    fs::write(steps.join("03_outer_final.mp3"), &outer_mp3)?;
    fs::write(out_dir.join("matryoshka_demo.mp3"), &outer_mp3)?;

    // Layer 0 (4-deep outer): MP4 wrapping outer_mp3 inside `covr` + QuickTime GPS
    let outer_mp4 = embed2::build_mp4_with_covr(
        3_881_174_400,
        Some("+17.9757+102.6331/"),
        &outer_mp3,
    );
    fs::write(steps.join("04_outer_mp4.mp4"), &outer_mp4)?;
    fs::write(out_dir.join("matryoshka_4deep.mp4"), &outer_mp4)?;

    // Bonus atom: 0.5s 440Hz WAV beep with RIFF:ICRD
    let wav = atoms::make_wav_beep(440.0, Some("2026-12-27"));
    fs::write(steps.join("05_beep_440hz.wav"), &wav)?;

    // Forensic trap: outer MP3 (no GPS, 2018) hiding inner PNG (with GPS, 2023)
    let trap_mp3 = embed::build_mp3_with_apic("2018-01-01", "image/png", &mid_png);
    fs::write(out_dir.join("forensic_trap.mp3"), &trap_mp3)?;

    println!("wrote demo kit to {}", out_dir.display());
    Ok(())
}

fn build_pack(src_dir: &Path, out_dir: &Path) -> io::Result<()> {
    let steps = out_dir.join("steps");
    fs::create_dir_all(&steps)?;
    let mut step_num = 1usize;
    let (ext, bytes) = pack_dir(src_dir, &steps, &mut step_num)?;
    let final_path = out_dir.join(format!("final_parcel.{ext}"));
    fs::write(&final_path, &bytes)?;
    println!("packed parcel -> {}", final_path.display());
    Ok(())
}

fn pack_dir(dir: &Path, steps: &Path, step_num: &mut usize) -> io::Result<(String, Vec<u8>)> {
    let mut media_file: Option<PathBuf> = None;
    let mut embed_dir: Option<(String, PathBuf)> = None;

    for ent in fs::read_dir(dir)? {
        let ent = ent?;
        let p = ent.path();
        let name = ent.file_name().to_string_lossy().to_string();
        if p.is_dir() && name.starts_with("embed@") {
            let vec = name.trim_start_matches("embed@").to_string();
            embed_dir = Some((vec, p));
        } else if p.is_file() && !name.starts_with('.') {
            media_file = Some(p);
        }
    }

    let parent_path = media_file.ok_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, format!("no media file in {}", dir.display()))
    })?;
    let ext = parent_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin")
        .to_string();
    let mut parent_bytes = fs::read(&parent_path)?;

    if let Some((vec, sub_dir)) = embed_dir {
        let (_child_ext, child_bytes) = pack_dir(&sub_dir, steps, step_num)?;
        parent_bytes = apply_embed(&vec, &ext, &parent_bytes, &child_bytes)?;
        let snap = steps.join(format!("step_{:02}_{vec}.{ext}", *step_num));
        fs::write(snap, &parent_bytes)?;
        *step_num += 1;
    }

    Ok((ext, parent_bytes))
}

fn apply_embed(vec: &str, parent_ext: &str, parent: &[u8], child: &[u8]) -> io::Result<Vec<u8>> {
    match vec {
        "eof" => {
            let mut out = parent.to_vec();
            out.extend_from_slice(child);
            Ok(out)
        }
        "ifd1" if parent_ext.eq_ignore_ascii_case("jpg") || parent_ext.eq_ignore_ascii_case("jpeg") => {
            let tiff = embed::build_exif_tiff(None, None, Some(child));
            Ok(embed::inject_jpeg_exif(parent, &tiff))
        }
        "apic" if parent_ext.eq_ignore_ascii_case("mp3") => {
            Ok(embed::build_mp3_with_apic("2026-12-27", "application/octet-stream", child))
        }
        "covr" if parent_ext.eq_ignore_ascii_case("mp4") || parent_ext.eq_ignore_ascii_case("mov") => {
            Ok(embed2::build_mp4_with_covr(3_881_174_400, Some("+17.9757+102.6331/"), child))
        }
        "mkv" => Ok(embed2::build_mkv_with_attachment(820_000_000_000_000_000, child)),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported embed vector '{vec}' for '.{parent_ext}'"),
        )),
    }
}
