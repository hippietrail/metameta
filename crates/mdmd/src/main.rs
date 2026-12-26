mod forensic;
mod mmap;
mod stats;
mod walk;

use std::env;
use std::io::{self, BufReader};
use std::process;

use metameta_core::{
    EmbedVector, GpsData, MediaFormat, MediaSource, MetaNode, ScanCtx, Spream, scan_source,
};
use stats::ScanStats;

fn main() {
    let mut verbose = false;
    let mut hits_only = false;
    let mut forensic_only = false;
    let mut paths = Vec::new();

    for arg in env::args().skip(1) {
        match arg.as_str() {
            "-v" | "--verbose" => verbose = true,
            "-H" | "--hits-only" => hits_only = true,
            "-F" | "--forensic" => forensic_only = true,
            _ => paths.push(arg),
        }
    }

    if paths.is_empty() {
        eprintln!("usage: mdmd [-v|--verbose] [-H|--hits-only] <file-or-dir-or-dash>...");
        process::exit(2);
    }

    let mut stats = ScanStats::new();

    for path in &paths {
        if path == "-" {
            if let Err(err) = run_stdin(&mut stats, verbose, hits_only) {
                stats.clear_status();
                eprintln!("mdmd: <stdin>: {err}");
            }
            continue;
        }

        let res = walk::walk_target(path, &mut stats, &mut |display, tree, st| {
            let findings = if forensic_only {
                forensic::audit_tree(tree)
            } else {
                Vec::new()
            };
            let show = if forensic_only {
                !findings.is_empty()
            } else {
                !hits_only || has_hits(tree)
            };
            if show {
                st.clear_status();
                println!("== {display} ==");
                print_tree(tree, 0, verbose);
                for f in &findings {
                    println!("  find  {f}");
                }
            }
        });
        if let Err(err) = res {
            stats.clear_status();
            eprintln!("mdmd: {path}: {err}");
        }
    }

    stats.print_summary();
}

fn run_stdin(stats: &mut ScanStats, verbose: bool, hits_only: bool) -> io::Result<()> {
    let mut ctx = ScanCtx::default();
    let stdin = io::stdin();
    let sp = Spream::new(BufReader::new(stdin.lock()));
    let mut src = MediaSource::Spream(sp);
    stats.tick_file();
    let tree = scan_source(&mut src, EmbedVector::Root, 0, 0, &mut ctx)?;
    if tree.format != MediaFormat::Unknown { stats.tick_media("<stdin>"); }
    stats.record_tree(&tree);
    if !hits_only || has_hits(&tree) {
        stats.clear_status();
        println!("== <stdin> ==");
        print_tree(&tree, 0, verbose);
    }
    Ok(())
}

fn has_hits(node: &MetaNode) -> bool {
    !node.timestamps.is_empty()
        || !node.gps.is_empty()
        || !node.children.is_empty()
        || !node.anomalies.is_empty()
}

fn print_tree(node: &MetaNode, indent: usize, verbose: bool) {
    let pad = "  ".repeat(indent);
    let len_str = node
        .length
        .map(|l| format!("..{}", node.offset + l))
        .unwrap_or_default();

    println!(
        "{pad}[{}] via {:?} @ {}{len_str}",
        node.format.label(),
        node.vector,
        node.offset
    );

    for ts in &node.timestamps {
        println!("{pad}  time  {} = {}", ts.source_tag, ts.raw);
    }

    for gps in &node.gps {
        match gps {
            GpsData::Point(p) => println!("{pad}  gps   {:.6}, {:.6}", p.lat, p.lon),
            GpsData::Track(pts) => println!("{pad}  track {} fixes", pts.len()),
        }
    }

    for anom in &node.anomalies {
        println!("{pad}  warn  {anom:?}");
    }

    if verbose && !has_hits(node) {
        if node.has_attachable_meta {
            println!("{pad}  info  attachable metadata present, but no timestamps/GPS/embeds");
        } else {
            println!("{pad}  info  no attachable metadata");
        }
    }

    for child in &node.children {
        print_tree(child, indent + 1, verbose);
    }
}
