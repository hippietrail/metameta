use std::collections::BTreeMap;
use std::io::{self, IsTerminal, Write};

use metameta_core::{GpsData, MetaNode};

#[derive(Default)]
pub struct ScanStats {
    pub files_seen: u64,
    pub media_seen: u64,
    pub max_depth: usize,
    pub by_format: BTreeMap<&'static str, u64>,
    pub by_combo: BTreeMap<String, u64>,
    pub ts_with_tz: u64,
    pub ts_without_tz: u64,
    pub timed_tracks: u64,
    pub gps_points: u64,
    pub gps_track_fixes: u64,
    pub anomalies: u64,
    last_dir: String,
    is_tty: bool,
    cols: usize,
}

impl ScanStats {
    pub fn new() -> Self {
        Self {
            is_tty: io::stderr().is_terminal(),
            cols: term_width().unwrap_or(80),
            ..Self::default()
        }
    }

    pub fn tick_file(&mut self) {
        self.files_seen += 1;
    }

    pub fn tick_dir(&mut self, dir: &str) {
        if self.is_tty && self.last_dir != dir {
            self.last_dir.clear();
            self.last_dir.push_str(dir);
            self.draw_status(dir);
        }
    }

    pub fn tick_media(&mut self, path: &str) {
        self.media_seen += 1;
        if self.is_tty && self.media_seen.is_multiple_of(256) {
            self.draw_status(path);
        }
    }

    pub fn clear_status(&self) {
        if self.is_tty {
            let mut err = io::stderr().lock();
            let _ = write!(err, "\r\x1b[2K");
            let _ = err.flush();
        }
    }

    fn draw_status(&self, label: &str) {
        let prefix = format!("[{} media] ", self.media_seen);
        let budget = self.cols.saturating_sub(prefix.len() + 1);
        let shown: String = if label.chars().count() > budget && budget > 3 {
            let skip = label.chars().count() - (budget - 3);
            format!("...{}", label.chars().skip(skip).collect::<String>())
        } else {
            label.chars().take(budget).collect()
        };
        let mut err = io::stderr().lock();
        let _ = write!(err, "\r\x1b[2K{prefix}{shown}");
        let _ = err.flush();
    }

    pub fn record_tree(&mut self, root: &MetaNode) {
        self.walk_node(root);
    }

    fn walk_node(&mut self, n: &MetaNode) {
        self.max_depth = self.max_depth.max(n.depth);
        *self.by_format.entry(n.format.label()).or_insert(0) += 1;

        let has_track = n
            .timestamps
            .iter()
            .any(|t| t.source_tag.starts_with("ISOBMFF:timed_track:"));

        let mut tags = Vec::new();
        if !n.timestamps.is_empty() {
            tags.push("time");
        }
        if has_track {
            tags.push("track");
        }
        if !n.gps.is_empty() {
            tags.push("gps");
        }
        if !n.children.is_empty() {
            tags.push("embed");
        }
        if !n.anomalies.is_empty() {
            tags.push("warn");
        }
        let combo = if tags.is_empty() {
            format!("{} (none)", n.format.label())
        } else {
            format!("{} [{}]", n.format.label(), tags.join("+"))
        };
        *self.by_combo.entry(combo).or_insert(0) += 1;

        for ts in &n.timestamps {
            if ts.source_tag.starts_with("ISOBMFF:timed_track:") {
                self.timed_tracks += 1;
            } else if has_timezone(&ts.raw) || ts.normalized_utc.is_some() {
                self.ts_with_tz += 1;
            } else {
                self.ts_without_tz += 1;
            }
        }
        for g in &n.gps {
            match g {
                GpsData::Point(_) => self.gps_points += 1,
                GpsData::Track(v) => self.gps_track_fixes += v.len() as u64,
            }
        }
        self.anomalies += n.anomalies.len() as u64;

        for c in &n.children {
            self.walk_node(c);
        }
    }

    pub fn print_summary(&self) {
        self.clear_status();
        println!("\n=== Summary ===");
        println!("Entries scanned : {} ({} media)", self.files_seen, self.media_seen);
        println!("Max embed depth : {}", self.max_depth);
        println!(
            "Timestamps      : {} with TZ, {} floating (no TZ)",
            self.ts_with_tz, self.ts_without_tz
        );
        println!("Timed tracks    : {}", self.timed_tracks);
        println!("GPS             : {} points, {} track fixes", self.gps_points, self.gps_track_fixes);
        println!("Anomalies       : {}", self.anomalies);
        println!("By format       : {:?}", self.by_format);
        println!("By format+meta  :");
        for (k, v) in &self.by_combo {
            println!("  {v:>6}  {k}");
        }
    }
}

fn has_timezone(raw: &str) -> bool {
    raw.ends_with('Z')
        || raw.ends_with('z')
        || (raw.len() >= 6 && matches!(raw.as_bytes()[raw.len() - 6], b'+' | b'-'))
}

#[cfg(unix)]
fn term_width() -> Option<usize> {
    #[repr(C)]
    struct WinSize {
        ws_row: u16,
        ws_col: u16,
        ws_xpixel: u16,
        ws_ypixel: u16,
    }
    unsafe extern "C" {
        fn ioctl(fd: i32, req: u64, ...) -> i32;
    }
    #[cfg(target_os = "macos")]
    const TIOCGWINSZ: u64 = 0x4008_7468;
    #[cfg(target_os = "linux")]
    const TIOCGWINSZ: u64 = 0x5413;

    let mut ws = WinSize { ws_row: 0, ws_col: 0, ws_xpixel: 0, ws_ypixel: 0 };
    if unsafe { ioctl(2, TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 {
        Some(ws.ws_col as usize)
    } else {
        None
    }
}

#[cfg(not(unix))]
fn term_width() -> Option<usize> {
    None
}
