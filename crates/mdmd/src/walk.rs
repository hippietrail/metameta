use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;

use metameta_core::{
    EmbedVector, MediaFormat, MediaSource, MetaNode, ScanCtx, Spream, scan_source,
};
use nakla::{Action, ScanOptions, scan_path};

use crate::mmap::MmapFile;
use crate::stats::ScanStats;

pub fn walk_target(
    target: &str,
    stats: &mut ScanStats,
    cb: &mut dyn FnMut(&str, &MetaNode, &ScanStats),
) -> io::Result<()> {
    let p = Path::new(target);
    if p.is_dir() {
        walk_dir(p, stats, cb)
    } else {
        inspect_path(p, stats, cb)
    }
}

#[cfg(target_os = "macos")]
fn walk_dir(
    dir: &Path,
    stats: &mut ScanStats,
    cb: &mut dyn FnMut(&str, &MetaNode, &ScanStats),
) -> io::Result<()> {
    mcwalk::walk(dir, |entry_path| {
        if entry_path.is_dir() {
            stats.tick_dir(&entry_path.display().to_string());
        } else if entry_path.is_file()
            && let Err(e) = inspect_path(&entry_path, stats, cb)
        {
            stats.clear_status();
            eprintln!("mdmd: {}: {e}", entry_path.display());
        }
    })
    .map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(not(target_os = "macos"))]
fn walk_dir(
    dir: &Path,
    stats: &mut ScanStats,
    cb: &mut dyn FnMut(&str, &MetaNode, &ScanStats),
) -> io::Result<()> {
    stats.tick_dir(&dir.display().to_string());
    for ent in std::fs::read_dir(dir)? {
        let ent = ent?;
        let p = ent.path();
        if p.is_dir() {
            let _ = walk_dir(&p, stats, cb);
        } else if p.is_file()
            && let Err(e) = inspect_path(&p, stats, cb)
        {
            stats.clear_status();
            eprintln!("mdmd: {}: {e}", p.display());
        }
    }
    Ok(())
}

fn inspect_path(
    path: &Path,
    stats: &mut ScanStats,
    cb: &mut dyn FnMut(&str, &MetaNode, &ScanStats),
) -> io::Result<()> {
    let opts = ScanOptions::default();

    scan_path(path, &opts, |mut entry| {
        let display = entry.joined_path();
        stats.tick_file();
        if entry.trail.len() > 1
            && let Some((vdir, _)) = display.rsplit_once('/')
        {
            stats.tick_dir(vdir);
        }
        let mut ctx = ScanCtx::default();

        if entry.trail.len() <= 1
            && let Ok(file) = File::open(path)
            && let Ok(Some(map)) = MmapFile::open(&file)
        {
            let mut src = MediaSource::Mapped(map.as_slice());
            if let Ok(tree) = scan_source(&mut src, EmbedVector::Root, 0, 0, &mut ctx)
                && tree.format != MediaFormat::Unknown
            {
                stats.tick_media(&display);
                stats.record_tree(&tree);
                cb(&display, &tree, stats);
            }
            return Ok(Action::Continue);
        }

        let vec = EmbedVector::ArchiveMember(display.clone());
        let sp = Spream::new(BufReader::new(&mut entry.reader));
        let mut src = MediaSource::Spream(sp);
        if let Ok(tree) = scan_source(&mut src, vec, 0, 0, &mut ctx)
            && tree.format != MediaFormat::Unknown
        {
            stats.tick_media(&display);
            stats.record_tree(&tree);
            cb(&display, &tree, stats);
        }
        Ok(Action::Continue)
    })
}
