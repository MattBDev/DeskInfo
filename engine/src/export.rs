//! # The inventory export
//!
//! Like BgInfo's "database" option: each run writes the computer's values to a file, often a
//! shared file on a network drive that collects every PC in an office. CSV (opens in Excel) or
//! JSON; appended (one row per run) or overwritten.
//!
//! Only standard Rust file handling is used, so the tests run on any computer.

use crate::config::Export;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;

/// One run's values. It *borrows* its text (`&'a str`) rather than owning copies, because it
/// only lives for the moment it takes to write the file.
pub struct Record<'a> {
    pub timestamp: &'a str,
    pub computer: &'a str,
    pub fields: &'a [(String, String)],
}

/// Makes one value safe for a CSV cell: wraps it in quotes if it has a comma, quote or line
/// break (doubling any quotes inside), and puts `'` before a leading `=`, `+`, `-` or `@` so
/// Excel shows it as text instead of running it as a formula.
pub fn csv_escape(s: &str) -> String {
    // Also neutralise spreadsheet formula injection from values like "=cmd|...".
    let s = if s.starts_with(['=', '+', '-', '@']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

fn csv_line(cells: impl IntoIterator<Item = String>) -> String {
    let v: Vec<String> = cells.into_iter().map(|c| csv_escape(&c)).collect();
    v.join(",") + "\r\n"
}

/// `Timestamp,ComputerName,<label>,<label>...`
pub fn csv_header(r: &Record) -> String {
    csv_line(
        ["Timestamp".to_string(), "ComputerName".to_string()]
            .into_iter()
            .chain(r.fields.iter().map(|f| f.0.clone())),
    )
}

/// One data row. Values with several lines are joined with "; " to stay on one row.
pub fn csv_row(r: &Record) -> String {
    csv_line(
        [r.timestamp.to_string(), r.computer.to_string()]
            .into_iter()
            .chain(r.fields.iter().map(|f| f.1.replace('\n', "; "))),
    )
}

/// The record as a JSON object. Two lines with the same label get "(2)" etc. added, since a
/// JSON object can't have the same key twice.
pub fn json_object(r: &Record) -> serde_json::Value {
    let mut fields = serde_json::Map::new();
    for (k, v) in r.fields {
        let key = if fields.contains_key(k) {
            format!("{k} ({})", fields.len())
        } else {
            k.clone()
        };
        fields.insert(key, serde_json::Value::String(v.clone()));
    }
    serde_json::json!({ "timestamp": r.timestamp, "computerName": r.computer, "fields": fields })
}

/// Writes the record. Append mode: CSV gets a header when the file is new; JSON becomes JSON Lines.
/// Retries for a few seconds because the target is often a shared file on a network drive.
pub fn write(cfg: &Export, path: &Path, r: &Record) -> std::io::Result<()> {
    let json = cfg.format.eq_ignore_ascii_case("json");
    let append = !cfg.mode.eq_ignore_ascii_case("overwrite");
    if let Some(dir) = path.parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir)?;
        }
    }
    let text = if json {
        let mut s = if append {
            json_object(r).to_string()
        } else {
            serde_json::to_string_pretty(&json_object(r)).unwrap()
        };
        s.push('\n');
        s
    } else {
        let new_file = !append
            || std::fs::metadata(path)
                .map(|m| m.len() == 0)
                .unwrap_or(true);
        if new_file {
            csv_header(r) + &csv_row(r)
        } else {
            csv_row(r)
        }
    };

    let mut last = None;
    for attempt in 0..10 {
        let res = OpenOptions::new()
            .create(true)
            .write(true)
            .append(append)
            .truncate(!append)
            .open(path)
            .and_then(|mut f| f.write_all(text.as_bytes()));
        match res {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(200 + attempt * 100));
            }
        }
    }
    Err(last.unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(fields: &[(String, String)]) -> Record<'_> {
        Record {
            timestamp: "2026-12-03 10:00",
            computer: "PC1",
            fields,
        }
    }

    #[test]
    fn escaping() {
        assert_eq!(csv_escape("plain"), "plain");
        assert_eq!(csv_escape("a,b"), "\"a,b\"");
        assert_eq!(csv_escape("say \"hi\""), "\"say \"\"hi\"\"\"");
        assert_eq!(csv_escape("=SUM(A1)"), "'=SUM(A1)");
    }

    #[test]
    fn rows() {
        let f = vec![
            ("IP".to_string(), "10.0.0.1\n10.0.0.2".to_string()),
            ("OS".to_string(), "Windows 11, Pro".to_string()),
        ];
        let r = rec(&f);
        assert_eq!(csv_header(&r), "Timestamp,ComputerName,IP,OS\r\n");
        assert_eq!(
            csv_row(&r),
            "2026-12-03 10:00,PC1,10.0.0.1; 10.0.0.2,\"Windows 11, Pro\"\r\n"
        );
        let j = json_object(&r);
        assert_eq!(j["fields"]["IP"], "10.0.0.1\n10.0.0.2");
    }

    #[test]
    fn append_and_overwrite_files() {
        let dir = std::env::temp_dir().join(format!("deskinfo-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = vec![("A".to_string(), "1".to_string())];
        let csv = dir.join("inv.csv");
        let cfg = Export {
            enabled: true,
            path: String::new(),
            format: "Csv".into(),
            mode: "Append".into(),
        };
        write(&cfg, &csv, &rec(&f)).unwrap();
        write(&cfg, &csv, &rec(&f)).unwrap();
        let s = std::fs::read_to_string(&csv).unwrap();
        assert_eq!(s.matches("Timestamp").count(), 1);
        assert_eq!(s.lines().count(), 3);

        let js = dir.join("inv.json");
        let cfg = Export {
            format: "Json".into(),
            mode: "Overwrite".into(),
            ..cfg
        };
        write(&cfg, &js, &rec(&f)).unwrap();
        write(&cfg, &js, &rec(&f)).unwrap();
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&js).unwrap()).unwrap();
        assert_eq!(v["computerName"], "PC1");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
