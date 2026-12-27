//! Which programs Windows itself blamed for a slow start, matched with the startup entries.
use crate::boot::{Boot, field, unix};
use crate::model::*;
use crate::text::xml_unescape;
use std::collections::BTreeMap;

/// One complaint from the Windows log.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// Start time of the boot it belongs to.
    pub boot: u64,
    pub name: String,
    pub path: String,
    /// How long it took, and how much of that was more than usual.
    pub total_ms: u32,
    pub extra_ms: u32,
}

#[derive(Clone, Debug)]
pub struct Slow {
    pub name: String,
    pub path: String,
    /// The startup entry behind it, if there is one.
    pub source: Option<Source>,
    /// A part of Windows: nothing to do about it here.
    pub windows: bool,
    pub boots: usize,
    pub total_ms: u32,
    pub extra_ms: u32,
    pub last: u64,
}

pub fn parse(xml: &str) -> Vec<Hit> {
    xml.split("</Event>")
        .filter_map(|e| {
            let text = |n: &str| field(e, n).map(|t| xml_unescape(t).trim().to_string()).filter(|t| !t.is_empty());
            let num = |n: &str| field(e, n)?.parse::<u32>().ok();
            Some(Hit {
                boot: unix(field(e, "StartTime")?)?,
                name: text("FriendlyName").or(text("Name"))?,
                path: text("Path").or(text("Name"))?,
                total_ms: num("TotalTime")?,
                extra_ms: num("DegradationTime")?,
            })
        })
        .collect()
}

fn folder(path: &str) -> &str {
    path.rfind('\\').map_or("", |i| &path[..=i])
}

fn in_windows(path: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
    path.starts_with(&root)
}

/// How surely the slow file belongs to the entry; 0 = not at all.
fn kinship(path: &str, item: &Item) -> usize {
    let (path, exe) = (path.to_lowercase(), item.exe.to_lowercase());
    if let Source::Service { name } = &item.source && name.to_lowercase() == path {
        return usize::MAX;
    }
    if exe.is_empty() || !exe.contains('\\') {
        return 0;
    }
    // Updaters keep their version in the folder name.
    let plain = |s: &str| s.chars().filter(|c| !c.is_ascii_digit() && *c != '.').collect::<String>();
    if path == exe || plain(&path) == plain(&exe) {
        return usize::MAX;
    }
    // Helpers live in the program's own folder. A shared folder such as "C:\Program Files\" proves nothing.
    let dir = folder(&exe);
    let own = dir.matches('\\').count() >= 3 && !in_windows(&exe);
    if own && path.starts_with(dir) { dir.len() } else { 0 }
}

fn median(mut v: Vec<u32>) -> u32 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Groups complaints by program. Only boots from `boots` count, so old history doesn't linger.
pub fn group(hits: &[Hit], items: &[Item], boots: &[Boot]) -> Vec<Slow> {
    let Some(oldest) = boots.iter().map(|b| b.time).min() else { return vec![] };
    // key -> boot -> worst complaint of that boot
    let mut groups: BTreeMap<String, (Option<&Item>, BTreeMap<u64, &Hit>)> = BTreeMap::new();
    for h in hits.iter().filter(|h| h.boot >= oldest) {
        // A Windows file behind several entries, like svchost.exe, says nothing about which one was slow.
        let shared = in_windows(&h.path.to_lowercase()) && items.iter().filter(|i| i.exe.eq_ignore_ascii_case(&h.path)).count() > 1;
        // Among equals an entry that still starts with Windows wins.
        let item = items.iter().map(|i| (kinship(&h.path, i), i.state != State::Off, i)).filter(|k| k.0 > 0).max_by_key(|k| (k.0, k.1)).map(|k| k.2).filter(|_| !shared);
        let key = item.map_or_else(|| h.path.to_lowercase(), |i| format!("{:?}", i.source));
        let g = groups.entry(key).or_insert((item, BTreeMap::new()));
        let worst = g.1.entry(h.boot).or_insert(h);
        if h.total_ms > worst.total_ms {
            *worst = h;
        }
    }
    let mut out: Vec<Slow> = groups
        .into_values()
        .filter_map(|(item, by_boot)| {
            let (last, newest) = by_boot.last_key_value()?;
            Some(Slow {
                name: item.map_or(&newest.name, |i| &i.name).clone(),
                path: newest.path.clone(),
                source: item.map(|i| i.source.clone()),
                windows: item.map_or(in_windows(&newest.path.to_lowercase()), |i| i.system),
                boots: by_boot.len(),
                total_ms: median(by_boot.values().map(|h| h.total_ms).collect()),
                extra_ms: median(by_boot.values().map(|h| h.extra_ms).collect()),
                last: *last,
            })
        })
        .collect();
    out.sort_by_key(|s| (s.windows, s.source.is_none(), std::cmp::Reverse(s.total_ms)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, exe: &str, state: State) -> Item {
        Item {
            source: Source::Run { machine: false, wow: false, name: name.into() }, name: name.into(), command: String::new(), exe: exe.into(),
            publisher: String::new(), about: String::new(), warning: None, state, running: None, missing: false, system: false, locked: None,
        }
    }
    fn hit(boot: u64, path: &str, total_ms: u32) -> Hit {
        Hit { boot, name: "n".into(), path: path.into(), total_ms, extra_ms: total_ms / 2 }
    }

    #[test]
    fn log_text() {
        let x = "<Event><Data Name='StartTime'>1970-01-01T00:01:40.5Z</Data><Data Name='Name'>a.exe</Data><Data Name='FriendlyName'>Tom &amp; Co</Data><Data Name='TotalTime'>610</Data><Data Name='DegradationTime'>384</Data><Data Name='Path'>C:\\x\\a.exe</Data></Event><Event><Data Name='StartTime'>1970-01-01T00:01:40Z</Data><Data Name='Name'>svc</Data><Data Name='FriendlyName'></Data><Data Name='TotalTime'>5</Data><Data Name='DegradationTime'>1</Data></Event><Event/>";
        let h = parse(x);
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].boot, h[0].name.as_str(), h[0].path.as_str(), h[0].total_ms), (100, "Tom & Co", r"C:\x\a.exe", 610));
        assert_eq!((h[1].name.as_str(), h[1].path.as_str()), ("svc", "svc"));
    }

    #[test]
    fn matches_entries() {
        let steam = item("Steam", r"C:\Games\Steam\steam.exe", State::On);
        assert_eq!(kinship(r"c:\games\steam\STEAM.exe", &steam), usize::MAX);
        assert!(kinship(r"C:\Games\Steam\bin\cef\steamwebhelper.exe", &steam) > 0);
        assert_eq!(kinship(r"C:\Games\Other\x.exe", &steam), 0);
        assert_eq!(kinship(r"C:\Program Files\Other\x.exe", &item("T", r"C:\Program Files\t.exe", State::On)), 0);
        assert_eq!(kinship(r"C:\G\161.0.1.0\updater.exe", &item("G", r"C:\G\160.0.8193.0\updater.exe", State::On)), usize::MAX);
        let w = std::env::var("SystemRoot").unwrap();
        assert_eq!(kinship(&format!(r"{w}\System32\dwm.exe"), &item("C", &format!(r"{w}\System32\cmd.exe"), State::On)), 0);
    }

    #[test]
    fn groups_by_program() {
        let boots = [Boot { time: 300, desktop_ms: 1, settle_ms: 1 }, Boot { time: 100, desktop_ms: 1, settle_ms: 1 }];
        let w = std::env::var("SystemRoot").unwrap();
        let hits = [
            hit(50, r"C:\Games\Steam\steam.exe", 90000), // older than the boots we look at
            hit(100, r"C:\Games\Steam\steam.exe", 11000), hit(100, r"C:\Games\Steam\bin\web.exe", 4000), hit(300, r"C:\Games\Steam\bin\web.exe", 5000),
            hit(300, r"C:\Apps\Cad\cad.exe", 39000), hit(300, &format!(r"{w}\System32\dwm.exe"), 600),
        ];
        let s = group(&hits, &[item("Steam", r"C:\Games\Steam\steam.exe", State::On)], &boots);
        assert_eq!(s.iter().map(|x| (x.name.as_str(), x.boots, x.total_ms, x.windows, x.source.is_some())).collect::<Vec<_>>(),
            [("Steam", 2, 11000, false, true), ("n", 1, 39000, false, false), ("n", 1, 600, true, false)]);
        assert_eq!(s[0].last, 300);
        assert!(group(&hits, &[], &[]).is_empty());
        let svchost = format!(r"{w}\System32\svchost.exe");
        let s = group(&[hit(300, &svchost, 900)], &[item("S1", &svchost, State::On), item("S2", &svchost, State::On)], &boots);
        assert!(s[0].source.is_none() && s[0].windows);
    }
}
