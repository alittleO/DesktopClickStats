use crate::db::{Db, Result};
use std::{collections::BTreeMap, fs, path::Path};
use windows_sys::Win32::{Foundation::*, System::Time::*};

#[derive(Default)]
pub struct Item {
    pub name: String,
    pub hits: [i64; 4],
    pub last: String,
    pub present: bool,
    pub idle: bool,
    first: String,
}
#[derive(Default)]
pub struct Report {
    pub rows: Vec<Item>,
    pub started: String,
    pub backup: bool,
}

fn day(t: &str) -> Option<i64> {
    // 用当地自然日的零点做整数差值，无需进行时区和夏令时换算。
    if t.len() != 10 || !t.is_ascii() || &t[4..5] != "-" || &t[7..8] != "-" {
        return None;
    }
    let s = SYSTEMTIME {
        wYear: t[..4].parse().ok()?,
        wMonth: t[5..7].parse().ok()?,
        wDay: t[8..].parse().ok()?,
        ..Default::default()
    };
    let mut f = FILETIME::default();
    if unsafe { SystemTimeToFileTime(&s, &mut f) } == 0 {
        return None;
    }
    Some(((f.dwHighDateTime as i64) << 32 | f.dwLowDateTime as i64) / 864000000000)
}
fn timestamp(s: &str) -> bool {
    s.len() == 19
        && s.is_ascii()
        && day(&s[..10]).is_some()
        && &s[10..11] == " "
        && &s[13..14] == ":"
        && &s[16..17] == ":"
        && s[11..13].parse::<u32>().is_ok_and(|v| v < 24)
        && s[14..16].parse::<u32>().is_ok_and(|v| v < 60)
        && s[17..19].parse::<u32>().is_ok_and(|v| v < 60)
}
impl Item {
    fn seen(&mut self, date: &str) {
        if self.first.is_empty() || date < self.first.as_str() {
            self.first = date.to_string()
        }
    }
    fn add(&mut self, age: i64, n: i64, last: &str) {
        if age < 0 || n < 0 {
            return;
        }
        for (i, limit) in [1, 7, 30, i64::MAX].iter().enumerate() {
            if age < *limit {
                self.hits[i] = self.hits[i].saturating_add(n)
            }
        }
        if last > self.last.as_str() {
            self.last = last.to_string();
        }
    }
}

type Items = BTreeMap<String, Item>;
fn legacy(path: &Path, today: i64) -> Option<(String, Items)> {
    let bytes = fs::read(path).ok()?;
    let root: serde_json::Value =
        serde_json::from_slice(bytes.strip_prefix(&[239, 187, 191]).unwrap_or(&bytes)).ok()?;
    let start = root["Started"].as_str()?.to_string();
    if !timestamp(&start) {
        return None;
    }
    let mut items = Items::new();
    for (name, date) in root["FirstSeen"].as_object()? {
        let d = date.as_str()?;
        day(d)?;
        items.entry(name.clone()).or_default().seen(d);
    }
    for (name, icon) in root["Icons"].as_object()? {
        let last = icon["Last"].as_str()?;
        if !timestamp(last) {
            return None;
        }
        let row = items.entry(name.clone()).or_default();
        for (date, n) in icon["Daily"].as_object()? {
            let count = n.as_i64()?;
            if !(0..=i32::MAX as i64).contains(&count) {
                return None;
            }
            row.add(today - day(date)?, count, last);
        }
    }
    Some((start, items))
}

pub fn load(dir: &Path, today: &str) -> Result<Report> {
    let today = day(today).ok_or("日期无效")?;
    let file = dir.join("history.json");
    let backup = dir.join("history.json.bak");
    let mut out = Report::default();
    let mut items = Items::new();
    if file.exists() || backup.exists() {
        let (start, entries) = if let Some(data) = legacy(&file, today) {
            data
        } else {
            let data = legacy(&backup, today).ok_or("旧版历史及备份不可读，原文件已保留。")?;
            // 只在备份验证后隔离坏文件，禁止用空历史覆盖用户记录。
            if file.exists() {
                let suffix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos();
                fs::rename(&file, dir.join(format!("history.json.damaged-{suffix}")))
                    .map_err(|e| e.to_string())?;
            }
            fs::copy(&backup, &file).map_err(|e| e.to_string())?;
            out.backup = true;
            data
        };
        out.started = start;
        items = entries;
    }
    // 只读快照，按行聚合，避免将所有历史天数另存一份到内存。
    let db = Db::open(dir, true)?;
    db.transaction(false, || {
        db.query("SELECT started FROM info WHERE id=1", &[], |q| {
            let t = q.text(0);
            if out.started.is_empty() || t < out.started {
                out.started = t;
            }
        })?;
        db.query("SELECT name,firstSeen,present FROM icons", &[], |q| {
            let row = items.entry(q.text(0)).or_default();
            row.seen(&q.text(1));
            row.present = q.number(2) != 0;
        })?;
        db.query("SELECT name,day,hits,last FROM daily", &[], |q| {
            if let Some(d) = day(&q.text(1)) {
                items
                    .entry(q.text(0))
                    .or_default()
                    .add(today - d, q.number(2), &q.text(3));
            }
        })
    })?;
    for (name, mut row) in items {
        if !row.present && row.hits[3] == 0 {
            continue;
        }
        row.name = name;
        row.idle =
            row.present && row.hits[2] == 0 && day(&row.first).is_some_and(|d| today - d >= 30);
        out.rows.push(row);
    }
    Ok(out)
}

impl Report {
    pub fn select(&self, period: usize, text: &str, idle: bool) -> Vec<usize> {
        let needle = text.trim().to_lowercase();
        let mut order: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (!idle || r.idle) && (needle.is_empty() || r.name.to_lowercase().contains(&needle))
            })
            .map(|(i, _)| i)
            .collect();
        order.sort_unstable_by(|&a, &b| {
            let (a, b) = (&self.rows[a], &self.rows[b]);
            b.hits[period]
                .cmp(&a.hits[period])
                .then_with(|| b.last.cmp(&a.last))
                .then_with(|| a.name.cmp(&b.name))
        });
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn periods() {
        assert_eq!(day("2026-01-02").unwrap() - day("2025-12-03").unwrap(), 30);
        assert_eq!(day("2024-03-01").unwrap() - day("2024-02-28").unwrap(), 2);
        assert!(day("2025-02-29").is_none());
        let mut row = Item::default();
        for n in [30, 29, 7, 6, 0, 0, -1] {
            row.add(n, 1, "");
        }
        assert_eq!(row.hits, [2, 3, 5, 6]);
    }
    #[test]
    fn storage() {
        let dir = std::env::temp_dir().join(format!(
            "桌面统计测试-{}-{}",
            std::process::id(),
            crate::now().replace(':', "-")
        ));
        fs::create_dir(&dir).unwrap();
        let old = dir.join("history.json");
        let json = r#"{"Started":"2025-01-01 00:00:00","FirstSeen":{"旧":"2025-12-03","新":"2025-12-04"},"Icons":{"图标'A":{"Daily":{"2026-01-01":3},"Last":"2026-01-01 09:00:00"}}}"#;
        fs::write(&old, json).unwrap();
        let db = Db::open(&dir, false).unwrap();
        db.inventory(
            &["旧".into(), "新".into(), "图标'A".into(), "移除".into()],
            "2026-01-01 07:00:00",
        )
        .unwrap();
        db.count("移除", "2026-01-01 07:00:00").unwrap();
        db.count("图标'A", "2026-01-01 16:00:00").unwrap();
        db.count("图标'A", "2026-01-02 16:00:00").unwrap();
        db.inventory(
            &["旧".into(), "新".into(), "图标'A".into()],
            "2026-01-02 16:00:00",
        )
        .unwrap();
        for _ in 0..2 {
            let r = load(&dir, "2026-01-02").unwrap();
            assert_eq!(r.rows.len(), 4);
            let row = &r.rows[r.select(0, "a", false)[0]];
            assert_eq!(row.hits, [1, 5, 5, 5]);
            assert_eq!(row.last, "2026-01-02 16:00:00");
            assert!(!r.rows[r.select(3, "移除", false)[0]].present);
            let idle = r.select(2, "", true);
            assert_eq!(idle.len(), 1);
            assert_eq!(r.rows[idle[0]].name, "旧");
            assert_eq!(fs::read_to_string(&old).unwrap(), json);
        }
        fs::write(&old, "{}").unwrap();
        assert!(load(&dir, "2026-01-02").is_err());
        assert_eq!(fs::read_to_string(&old).unwrap(), "{}");
        fs::write(dir.join("history.json.bak"), json).unwrap();
        assert!(load(&dir, "2026-01-02").unwrap().backup);
        drop(db);
        for file in fs::read_dir(&dir).unwrap() {
            fs::remove_file(file.unwrap().path()).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }
}
