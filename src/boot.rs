//! How long Windows took to start, from its own log, and whether our changes helped.
use crate::win::Res;
use std::os::windows::process::CommandExt;
use std::process::Command;
use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};

const NO_WINDOW: u32 = 0x0800_0000;
/// Boots compared on each side; the median hides a single odd one.
const SAMPLE: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boot {
    /// Unix seconds, UTC.
    pub time: u64,
    /// Until the desktop appears.
    pub desktop_ms: u32,
    /// From the desktop until programs have settled.
    pub settle_ms: u32,
}

impl Boot {
    pub fn total(&self) -> u32 {
        self.desktop_ms + self.settle_ms
    }
}

#[derive(Clone, Default)]
pub struct Boots {
    /// Newest first.
    pub list: Vec<Boot>,
    /// Firmware time of the last boot, before Windows.
    pub bios_ms: Option<u32>,
    pub problem: Option<String>,
    /// Programs Windows called slow.
    pub hits: Vec<crate::slow::Hit>,
}

#[derive(Debug, PartialEq)]
pub struct Compare {
    pub before: Option<Boot>,
    pub after: Option<Boot>,
    pub before_n: usize,
    pub after_n: usize,
}

fn median(mut v: Vec<u32>) -> u32 {
    v.sort_unstable();
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2 }
}

fn typical(b: &[Boot]) -> Option<Boot> {
    let first = b.first()?;
    Some(Boot { time: first.time, desktop_ms: median(b.iter().map(|x| x.desktop_ms).collect()), settle_ms: median(b.iter().map(|x| x.settle_ms).collect()) })
}

/// Boots before the first change against boots after the last one. `changes`: unix times.
pub fn compare(list: &[Boot], changes: &[u64]) -> Option<Compare> {
    let (first, last) = (*changes.iter().min()?, *changes.iter().max()?);
    let before: Vec<Boot> = list.iter().filter(|b| b.time < first).take(SAMPLE).copied().collect();
    let after: Vec<Boot> = list.iter().filter(|b| b.time > last).take(SAMPLE).copied().collect();
    Some(Compare { before: typical(&before), after: typical(&after), before_n: before.len(), after_n: after.len() })
}

pub fn read() -> Boots {
    let bios_ms = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Power")
        .and_then(|k| k.get_value::<u32, _>("FwPOSTTime"))
        .ok()
        .filter(|&t| t > 0);
    let (list, problem) = match log("EventID=100", 30) {
        Ok(xml) => (parse(&xml), None),
        Err(e) => (vec![], Some(e)),
    };
    // 101 program, 102 driver, 103 service, 109 device
    let hits = if problem.is_none() { log("EventID=101 or EventID=102 or EventID=103 or EventID=109", 500).map(|x| crate::slow::parse(&x)).unwrap_or_default() } else { vec![] };
    Boots { list, bios_ms, problem, hits }
}

fn log(events: &str, count: u32) -> Res<String> {
    let out = Command::new("wevtutil")
        .args(["qe", "Microsoft-Windows-Diagnostics-Performance/Operational", &format!("/q:*[System[({events})]]"), &format!("/c:{count}"), "/rd:true", "/f:xml", "/uni:true"])
        .creation_flags(NO_WINDOW)
        .output()
        .map_err(|e| format!("Журнал загрузок не читается: {e}"))?;
    if !out.status.success() {
        return Err(if crate::win::is_admin() { "Windows не дала прочитать журнал загрузок." } else { "Журнал загрузок виден только с правами администратора." }.into());
    }
    // UTF-16, because the default is the console code page and would spoil names and paths.
    let units: Vec<u16> = out.stdout.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    Ok(String::from_utf16_lossy(&units))
}

fn parse(xml: &str) -> Vec<Boot> {
    xml.split("</Event>").filter_map(|e| {
        let num = |n: &str| field(e, n)?.parse::<u32>().ok();
        let (total, desktop) = (num("BootTime")?, num("MainPathBootTime")?);
        Some(Boot { time: unix(field(e, "BootStartTime")?)?, desktop_ms: desktop, settle_ms: total.checked_sub(desktop)? })
    }).collect()
}

pub fn field<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    ['\'', '"'].iter().find_map(|q| {
        let tag = format!("Name={q}{name}{q}>");
        let a = xml.find(&tag)? + tag.len();
        Some(&xml[a..a + xml[a..].find('<')?])
    })
}

/// "2026-12-27T07:17:41.79Z" -> unix seconds
pub fn unix(s: &str) -> Option<u64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(5, 7)?, n(8, 10)?);
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + d - 1 - 719_468;
    u64::try_from(days * 86400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?).ok()
}

/// Ordinary restart: programs with unsaved work may still stop it.
pub fn restart() -> Res<()> {
    let ok = Command::new("shutdown").args(["/r", "/t", "0"]).creation_flags(NO_WINDOW).status().map_err(crate::win::err)?.success();
    if ok { Ok(()) } else { Err("Windows не начала перезагрузку.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(time: u64, d: u32, s: u32) -> Boot {
        Boot { time, desktop_ms: d, settle_ms: s }
    }

    #[test]
    fn log_text() {
        let x = "<Event><EventData><Data Name='BootStartTime'>2026-12-27T07:17:41.7935282Z</Data><Data Name='BootTime'>20540</Data><Data Name='MainPathBootTime'>7740</Data></EventData></Event><Event>broken</Event>";
        assert_eq!(parse(x), [b(1_798_355_861, 7740, 12800)]);
        assert_eq!(unix("1970-01-02T00:00:01Z"), Some(86401));
        assert_eq!(unix("2024-02-29T00:00:00Z"), Some(1_709_164_800));
        assert_eq!(unix("junk"), None);
    }

    #[test]
    fn before_and_after() {
        let list = [b(900, 6000, 9000), b(500, 1, 1), b(300, 8000, 13000), b(200, 7000, 12000), b(100, 9000, 40000)];
        let c = compare(&list, &[600, 400]).unwrap();
        assert_eq!((c.before_n, c.after_n), (3, 1));
        assert_eq!(c.before.unwrap().total(), 21000);
        assert_eq!(c.after.unwrap().total(), 15000);
        assert!(compare(&list, &[]).is_none());
        assert!(compare(&list, &[1000]).unwrap().after.is_none());
        assert_eq!(median(vec![4, 1, 3, 2]), 2);
    }
}
