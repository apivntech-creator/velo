use std::fmt::Write;

use crate::tracking::{TrackPoint, TravelProfile};

fn format_utc_iso8601(utc_ms: i64) -> String {
    // Civil-from-days (Howard Hinnant algorithm) — zero chrono dependency bloat
    let total_secs = utc_ms.div_euclid(1000);
    let days = total_secs.div_euclid(86_400) + 719_468;
    let rem = total_secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;

    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Generates GPX 1.1 XML preserving discrete `<trkseg>` segments (never merging gaps/pauses).
pub fn export_gpx(trip_name: &str, profile: TravelProfile, points: &[TrackPoint]) -> String {
    let mut out = String::with_capacity(points.len() * 96 + 512);
    let _ = writeln!(
        out,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx version="1.1" creator="Velo Android/Rust" xmlns="http://www.topografix.com/GPX/1/1">
  <trk>
    <name>{}</name>
    <type>{}</type>"#,
        xml_escape(trip_name),
        profile.as_str()
    );

    let mut open_seg: Option<u32> = None;
    for pt in points {
        if open_seg != Some(pt.segment_idx) {
            if open_seg.is_some() {
                let _ = writeln!(out, "    </trkseg>");
            }
            let _ = writeln!(out, "    <trkseg>");
            open_seg = Some(pt.segment_idx);
        }
        let _ = writeln!(
            out,
            r#"      <trkpt lat="{:.7}" lon="{:.7}"><time>{}</time></trkpt>"#,
            pt.lat,
            pt.lon,
            format_utc_iso8601(pt.utc_ms)
        );
    }
    if open_seg.is_some() {
        let _ = writeln!(out, "    </trkseg>");
    }
    let _ = writeln!(out, "  </trk>\n</gpx>");
    out
}
