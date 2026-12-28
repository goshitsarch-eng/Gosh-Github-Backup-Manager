//! Stage-by-stage resident-memory probe for fontdb system-font enumeration.
//! Prints one JSON line per stage to stdout (flushed). If
//! FONTDB_PROBE_PAUSE=1, blocks reading a line from stdin after each stage
//! so an external driver can sample /proc/<pid> between stages.

use std::collections::HashMap;
use std::io::{BufRead, Write};

fn read_kv(path: &str) -> HashMap<String, u64> {
    let mut m = HashMap::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            // "VmRSS:   1234 kB" / "Rss: 1234 kB"
            let mut parts = line.split_whitespace();
            if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
                if let Ok(n) = v.parse::<u64>() {
                    m.insert(k.trim_end_matches(':').to_string(), n);
                }
            }
        }
    }
    m
}

fn stage(name: &str, extra: &str, pause: bool) {
    let st = read_kv("/proc/self/status");
    let sm = read_kv("/proc/self/smaps_rollup");
    let get = |m: &HashMap<String, u64>, k: &str| m.get(k).copied().unwrap_or(0);
    let priv_clean = get(&sm, "Private_Clean");
    let priv_dirty = get(&sm, "Private_Dirty");
    println!(
        "{{\"stage\":\"{name}\",{extra}\"VmRSS_kB\":{},\"VmHWM_kB\":{},\"Rss_kB\":{},\"Pss_kB\":{},\"Private_Clean_kB\":{},\"Private_Dirty_kB\":{},\"Private_kB\":{},\"Shared_Clean_kB\":{},\"Shared_Dirty_kB\":{},\"Anonymous_kB\":{},\"Swap_kB\":{}}}",
        get(&st, "VmRSS"),
        get(&st, "VmHWM"),
        get(&sm, "Rss"),
        get(&sm, "Pss"),
        priv_clean,
        priv_dirty,
        priv_clean + priv_dirty,
        get(&sm, "Shared_Clean"),
        get(&sm, "Shared_Dirty"),
        get(&sm, "Anonymous"),
        get(&sm, "Swap"),
    );
    let _ = std::io::stdout().flush();
    if pause {
        let mut line = String::new();
        let _ = std::io::stdin().lock().read_line(&mut line);
    }
}

fn main() {
    let pause = std::env::var_os("FONTDB_PROBE_PAUSE").is_some();
    stage("0-start", "", pause);

    // Stage 1: fontdb Database::new() + load_system_fonts()
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let faces1 = db.len();
    // Retained-metadata accounting: sum of family strings + postscript names + source paths.
    let (mut fam_bytes, mut ps_bytes, mut path_count, mut path_bytes) = (0u64, 0u64, 0u64, 0u64);
    let mut uniq_paths = std::collections::HashSet::new();
    for f in db.faces() {
        for (n, _) in &f.families {
            fam_bytes += n.len() as u64;
        }
        ps_bytes += f.post_script_name.len() as u64;
        if let fontdb::Source::File(p) = &f.source {
            if uniq_paths.insert(p.clone()) {
                path_count += 1;
                path_bytes += p.as_os_str().len() as u64;
            }
        }
    }
    stage(
        "1-after-load_system_fonts",
        &format!(
            "\"faces\":{faces1},\"unique_file_sources\":{path_count},\"family_string_bytes\":{fam_bytes},\"postscript_string_bytes\":{ps_bytes},\"unique_path_bytes\":{path_bytes},"
        ),
        pause,
    );

    // Stage 2: query Inter fallback chain a few times (mirrors GPUI font_id path at DB level).
    let mut hits = 0u64;
    for i in 0..5u32 {
        let fam = [fontdb::Family::Name("Inter"), fontdb::Family::SansSerif];
        let q = fontdb::Query {
            families: &fam,
            weight: if i % 2 == 0 { fontdb::Weight::NORMAL } else { fontdb::Weight::MEDIUM },
            ..Default::default()
        };
        if db.query(&q).is_some() {
            hits += 1;
        }
        let fam2 = [fontdb::Family::Name("IBM Plex Sans"), fontdb::Family::SansSerif];
        let q2 = fontdb::Query { families: &fam2, ..Default::default() };
        if db.query(&q2).is_some() {
            hits += 1;
        }
    }
    stage(
        "2-after-query-x10",
        &format!("\"faces\":{faces1},\"query_hits\":{hits},"),
        pause,
    );

    // Stage 3: after drop(db) — allocator retention only.
    drop(db);
    stage("3-after-drop-db", "", pause);

    // Stage 4: cosmic-text FontSystem::new() (what GPUI CosmicTextSystem::new does).
    let fs = cosmic_text::FontSystem::new();
    let faces4 = fs.db().len();
    stage(
        "4-after-cosmic-FontSystem-new",
        &format!("\"faces\":{faces4},"),
        pause,
    );

    // Stage 5: after drop(FontSystem).
    drop(fs);
    stage("5-after-drop-FontSystem", "", pause);
}
