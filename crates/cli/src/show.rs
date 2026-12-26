//! Plain text output: tables, sizes and times.

use serde_json::Value as Json;

/// Stored text is shown, never obeyed: control characters could move the cursor or fake output.
fn cell(v: Option<&Json>) -> String {
    let text = match v {
        None => String::new(),
        Some(Json::Null) => "null".into(),
        Some(Json::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    };
    let mut out: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(41)
        .collect();
    if out.chars().count() > 40 {
        out = out.chars().take(37).collect::<String>() + "...";
    }
    out
}

fn table(columns: &[String], rows: &[Vec<String>]) {
    let width = |i: usize| {
        rows.iter()
            .map(|r| r[i].chars().count())
            .chain([columns[i].chars().count()])
            .max()
            .unwrap_or(0)
    };
    let widths: Vec<_> = (0..columns.len()).map(width).collect();
    let print = |r: &[String]| {
        let line: Vec<_> = r
            .iter()
            .zip(&widths)
            .map(|(c, w)| format!("{c}{}", " ".repeat(w - c.chars().count())))
            .collect();
        println!("{}", line.join("  ").trim_end());
    };
    print(columns);
    print(&widths.iter().map(|w| "-".repeat(*w)).collect::<Vec<_>>());
    rows.iter().for_each(|r| print(r));
}

fn plural(n: u64, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

pub fn result(r: &Json) {
    let count = r["count"].as_u64().unwrap_or(0);
    if let Some(list) = r["records"].as_array().filter(|l| !l.is_empty()) {
        let mut columns: Vec<String> = vec![];
        for rec in list.iter().filter_map(Json::as_object) {
            rec.keys().for_each(|k| {
                if !columns.contains(k) {
                    columns.push(k.clone())
                }
            });
        }
        let rows: Vec<_> = list
            .iter()
            .map(|rec| columns.iter().map(|c| cell(rec.get(c))).collect())
            .collect();
        table(
            &columns
                .iter()
                .map(|c| cell(Some(&Json::from(c.as_str()))))
                .collect::<Vec<_>>(),
            &rows,
        );
        println!();
    }
    let ms = &r["ms"];
    match r["kind"].as_str() {
        Some("records") => {
            let n = r["records"].as_array().map_or(0, Vec::len) as u64;
            let more = if r["hasMore"] == true {
                ", more available"
            } else {
                ""
            };
            println!(
                "{}{more} ({ms} ms. {})",
                plural(n, "record"),
                r["plan"].as_str().unwrap_or("")
            );
        }
        Some("count") => println!("{count}"),
        Some("added") => println!("Added {} ({ms} ms)", plural(count, "record")),
        Some("updated") => println!("Updated {} ({ms} ms)", plural(count, "record")),
        Some("deleted") => println!("Deleted {} ({ms} ms)", plural(count, "record")),
        _ => println!("{r}"),
    }
}

pub fn collections(j: &Json) {
    let list = j["collections"].as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return println!(
            "No collections yet. Create one with: easydb query 'add customer with name \"Rahul\"'"
        );
    }
    let rows: Vec<_> = list
        .iter()
        .map(|c| {
            let fields = c["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| format!("{}:{}", cell(f.get("name")), cell(f.get("type"))));
            vec![
                cell(c.get("name")),
                cell(c.get("records")),
                fields.collect::<Vec<_>>().join(" "),
            ]
        })
        .collect();
    table(
        &["collection".into(), "records".into(), "schema".into()],
        &rows,
    );
}

pub fn keys(j: &Json) {
    let rows: Vec<_> = j["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|k| {
            let list = k["permissions"].as_object().into_iter().flatten();
            let access = list.map(|(c, a)| {
                format!(
                    "{c}:{}",
                    a.as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Json::as_str)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            });
            let access = if k["admin"] == true {
                "admin".into()
            } else {
                access.collect::<Vec<_>>().join(" ")
            };
            vec![
                cell(k.get("id")),
                cell(k.get("name")),
                access,
                cell(k.get("createdAt")),
            ]
        })
        .collect();
    table(
        &[
            "id".into(),
            "name".into(),
            "access".into(),
            "created".into(),
        ],
        &rows,
    );
}

pub fn bytes(n: u64) -> String {
    let (mut v, mut unit) = (n as f64, "bytes");
    for u in ["KB", "MB", "GB", "TB"] {
        if v < 1024.0 {
            break;
        }
        (v, unit) = (v / 1024.0, u);
    }
    if unit == "bytes" {
        format!("{n} bytes")
    } else {
        format!("{v:.1} {unit}")
    }
}

pub fn duration(s: u64) -> String {
    match s {
        0..60 => format!("{s} seconds"),
        60..3600 => format!("{} minutes", s / 60),
        3600..86_400 => format!("{} hours {} minutes", s / 3600, s / 60 % 60),
        _ => format!("{} days {} hours", s / 86_400, s / 3600 % 24),
    }
}
