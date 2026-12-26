use metameta_core::{GpsData, MetaNode};

pub fn audit_tree(root: &MetaNode) -> Vec<String> {
    let mut findings = Vec::new();
    let mut layer_times: Vec<(usize, String, String, String)> = Vec::new();
    let mut layer_gps: Vec<(usize, f64, f64)> = Vec::new();

    collect_signals(root, &mut layer_times, &mut layer_gps, &mut findings);

    // 1. Cross-layer time inversion: inner embedded node newer than outer container
    for i in 0..layer_times.len() {
        for j in (i + 1)..layer_times.len() {
            let (d_out, tag_out, raw_out, norm_out) = &layer_times[i];
            let (d_in, tag_in, raw_in, norm_in) = &layer_times[j];
            if d_in > d_out && !norm_in.is_empty() && !norm_out.is_empty() && norm_in > norm_out {
                findings.push(format!(
                    "time-inversion: inner depth {d_in} ({tag_in}={raw_in}) newer than outer depth {d_out} ({tag_out}={raw_out})"
                ));
            }
        }
    }

    // 2. Stripped outer GPS leaking inside inner thumbnail/cover, or coordinate drift
    if let Some(&(d_first, lat1, lon1)) = layer_gps.first() {
        if d_first > 0 {
            findings.push(format!(
                "gps-leak: outer container has no GPS, inner depth {d_first} leaked ({lat1:.6}, {lon1:.6})"
            ));
        }
        for &(d_other, lat2, lon2) in layer_gps.iter().skip(1) {
            let dist_deg = ((lat1 - lat2).powi(2) + (lon1 - lon2).powi(2)).sqrt();
            if dist_deg > 0.001 {
                findings.push(format!(
                    "gps-mismatch: depth {d_first} ({lat1:.6}, {lon1:.6}) != depth {d_other} ({lat2:.6}, {lon2:.6})"
                ));
            }
        }
    }

    findings
}

fn collect_signals(
    n: &MetaNode,
    times: &mut Vec<(usize, String, String, String)>,
    gps: &mut Vec<(usize, f64, f64)>,
    findings: &mut Vec<String>,
) {
    for anom in &n.anomalies {
        findings.push(format!("anomaly @ depth {}: {anom:?}", n.depth));
    }

    for ts in &n.timestamps {
        if !ts.source_tag.starts_with("ISOBMFF:timed_track:") {
            let norm = normalize_comparable(&ts.raw);
            times.push((n.depth, ts.source_tag.clone(), ts.raw.clone(), norm));
        }
    }

    for g in &n.gps {
        match g {
            GpsData::Point(p) => gps.push((n.depth, p.lat, p.lon)),
            GpsData::Track(v) => {
                if let Some(first) = v.first() {
                    gps.push((n.depth, first.lat, first.lon));
                }
            }
        }
    }

    for c in &n.children {
        collect_signals(c, times, gps, findings);
    }
}

fn normalize_comparable(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("mac_epoch:")
        && let Ok(mac) = rest.parse::<u64>()
        && mac >= 2_082_844_800
    {
        return unix_to_ymd_hms(mac - 2_082_844_800);
    }
    raw.chars().filter(|c| c.is_ascii_digit()).take(14).collect()
}

fn unix_to_ymd_hms(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant civil-from-days algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if mo <= 2 { y + 1 } else { y };
    format!("{yr:04}{mo:02}{d:02}{h:02}{m:02}{s:02}")
}
