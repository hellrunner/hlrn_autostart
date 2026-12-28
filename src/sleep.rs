//! Who woke the computer, who keeps it awake, and which devices and tasks may wake it.
use crate::boot::{field, unix};
use crate::model::*;
use crate::text::xml_text;
use crate::win::{self, Res, Tasks};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::os::windows::process::CommandExt;
use std::process::Command;

#[derive(Clone, Debug, PartialEq)]
pub struct Wake {
    /// Unix seconds, UTC.
    pub time: u64,
    /// Seconds asleep.
    pub slept: u64,
    pub why: String,
    /// The device's name exactly as Windows wrote it.
    pub device: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Blocker {
    pub who: String,
    pub what: &'static str,
    /// In the words of the program itself; may be empty.
    pub reason: String,
}

#[derive(Clone, Default, Debug)]
pub struct Sleep {
    /// Newest first.
    pub wakes: Vec<Wake>,
    pub problem: Option<String>,
    /// None: Windows tells this only to administrators.
    pub blockers: Option<Vec<Blocker>>,
    /// Timers set right now, as Windows words them.
    pub timers: Vec<String>,
    /// Seconds without activity before sleep, 0 = never: plugged in and on battery.
    pub idle: Option<u32>,
    pub idle_battery: Option<u32>,
    /// "Modern Standby" computers log wakes differently.
    pub modern: bool,
    /// Names Windows may use in its log for the devices in the list.
    pub names: HashMap<Source, Vec<String>>,
}

impl Sleep {
    /// How many wakes this entry caused. A name shared by several devices proves nothing.
    pub fn woke(&self, source: &Source) -> usize {
        let Some(mine) = self.names.get(source) else { return 0 };
        let only_mine = |n: &String| mine.contains(n) && self.names.values().filter(|v| v.contains(n)).count() == 1;
        self.wakes.iter().filter(|w| w.device.as_ref().is_some_and(only_mine)).count()
    }

    /// Only for a device that keeps waking the computer. A mouse or a keyboard does it because someone touched it.
    pub fn advise(&self, i: &Item) -> Option<(State, String)> {
        let n = self.woke(&i.source);
        if i.state != State::Wakes || i.locked.is_some() || i.about != NETWORK || n < 2 {
            return None;
        }
        Some((State::NoWake, format!("Будит компьютер чаще, чем нужно: {n} из {} последних пробуждений.", self.wakes.len())))
    }
}

pub const NETWORK: &str = "Сетевая карта: будит компьютер по сигналу из сети.";
const INPUT: &str = "Мышь, клавиатура или их приёмник.";

pub fn read() -> Sleep {
    let (wakes, problem) = match win::events("System", "Provider[@Name='Microsoft-Windows-Power-Troubleshooter'] and EventID=1", 30) {
        Some(xml) => (parse_wakes(&xml), None),
        None => (vec![], Some("Windows не дала прочитать журнал пробуждений.".to_string())),
    };
    let (idle, idle_battery) = win::sleep_after();
    let modern = win::modern_standby();
    let admin = win::is_admin();
    let blockers = admin.then(|| powercfg("/requests")).flatten().map(|t| parse_requests(&t, modern));
    let timers = admin.then(|| powercfg("/waketimers")).flatten().map(|t| parse_timers(&t)).unwrap_or_default();
    Sleep { wakes, problem, blockers, timers, idle, idle_battery, modern, names: HashMap::new() }
}

fn powercfg(arg: &str) -> Option<String> {
    let out = Command::new("powercfg").arg(arg).creation_flags(0x0800_0000).output().ok()?;
    out.status.success().then(|| win::from_oem(&out.stdout))
}

fn parse_wakes(xml: &str) -> Vec<Wake> {
    xml.split("</Event>").filter_map(|e| {
        let text = |n: &str| field(e, n).map(|t| crate::text::xml_unescape(t).trim().to_string()).unwrap_or_default();
        let (down, up) = (unix(field(e, "SleepTime")?)?, unix(field(e, "WakeTime")?)?);
        let (kind, name, owner) = (text("WakeSourceType"), text("WakeSourceText"), text("WakeTimerOwner"));
        let device = (kind == "5" && !name.is_empty()).then(|| name.clone());
        Some(Wake { time: up, slept: up.saturating_sub(down), why: reason(&kind, &name, &owner, &text("WakeTimerContext")), device })
    }).collect()
}

/// The numbers are from the value map of the log's own provider (pots.dll).
fn reason(kind: &str, name: &str, owner: &str, context: &str) -> String {
    let timer = || {
        let who = [short(owner), context.to_string(), short(name)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>();
        if who.is_empty() { "таймер, чей - Windows не записала".to_string() } else { format!("таймер: {}", who[..who.len().min(2)].join(", ")) }
    };
    match kind {
        "1" => "кнопка питания".into(),
        "2" => "кнопка сна".into(),
        "3" => "сама Windows, чтобы перейти в гибернацию".into(),
        "4" => "Windows решила, что ты скоро вернёшься".into(),
        "5" if name.is_empty() => "устройство, какое - Windows не записала".into(),
        "5" => format!("устройство: {name}"),
        "6" => timer(),
        "7" => "таймер, который поставил старый драйвер".into(),
        "8" => format!("точно не известно, возможно {}", timer()),
        _ => "Windows не записала причину".into(),
    }
}

/// Last part of a path: `\Device\HarddiskVolume7\x\a.exe` -> `a.exe`.
fn short(s: &str) -> String {
    s.trim().rsplit('\\').next().unwrap_or_default().to_string()
}

/// Headings are translated, but their order is fixed.
fn parse_requests(text: &str, modern: bool) -> Vec<Blocker> {
    const DISPLAY: &str = "не даёт погаснуть экрану";
    const SYSTEM: &str = "не даёт уснуть";
    // Execution requests only matter on Modern Standby; the last two never stop sleep.
    let sections = [Some(DISPLAY), Some(SYSTEM), Some(SYSTEM), modern.then_some("работает и во сне"), None, None];
    let mut section = None::<usize>;
    let mut fresh = true;
    let mut out: Vec<Blocker> = vec![];
    // Lines after an entry belong to it until an empty line or the next entry.
    let mut open = false;
    for line in text.lines().map(str::trim) {
        if line.is_empty() {
            (fresh, open) = (true, false);
            continue;
        }
        if fresh && line.ends_with(':') && !line.starts_with('[') {
            section = Some(section.map_or(0, |s| s + 1));
            (fresh, open) = (false, false);
            continue;
        }
        fresh = false;
        let what = section.and_then(|s| sections.get(s).copied().flatten());
        if let Some((kind, name)) = line.strip_prefix('[').and_then(|l| l.split_once(']')) {
            open = false;
            if let Some(what) = what {
                out.push(Blocker { who: who(kind, name.trim()), what, reason: String::new() });
                open = true;
            }
        } else if open && let Some(b) = out.last_mut() {
            b.reason = if b.reason.is_empty() { line.into() } else { format!("{} {line}", b.reason) };
        }
    }
    let mut seen = HashSet::new();
    out.retain(|b| seen.insert((b.who.clone(), b.what)));
    out
}

fn who(kind: &str, name: &str) -> String {
    match kind {
        "PROCESS" => format!("программа {}", short(name)),
        // "Realtek Audio (HDAUDIO\FUNC_01...)": the id in brackets says nothing to people.
        "DRIVER" => format!("драйвер {}", name.rsplit_once(" (").filter(|(_, id)| id.contains('\\')).map_or(name, |(n, _)| n)),
        // "\Device\...\svchost.exe (wuauserv)"
        "SERVICE" => format!("служба {}", name.rsplit_once('(').map_or_else(|| short(name), |(_, n)| n.trim_end_matches(')').to_string())),
        _ => short(name),
    }
}

fn parse_timers(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| l.contains('[')).map(|l| {
        // Shorten the path, keep Windows' own words around it.
        l.split(' ').map(|w| if w.starts_with('\\') { short(w) } else { w.to_string() }).collect::<Vec<_>>().join(" ")
    }).collect()
}

/// One physical thing: a keyboard shows up in Windows as several devices.
struct Group {
    ids: Vec<String>,
    root: String,
    armed: bool,
}

fn group(armed: &BTreeMap<String, bool>, touched: &[Source], root: impl Fn(&str) -> String) -> Vec<Group> {
    // Entries from the history keep their exact ids, otherwise a change could not be undone.
    let mut out: Vec<Group> = vec![];
    let mut used = HashSet::new();
    for ids in touched.iter().filter_map(|s| if let Source::Wake { ids } = s { Some(ids) } else { None }) {
        if ids.iter().all(|i| armed.contains_key(i) && !used.contains(i)) && !ids.is_empty() {
            used.extend(ids.iter().cloned());
            out.push(Group { ids: ids.clone(), root: root(&ids[0]), armed: ids.iter().any(|i| armed[i]) });
        }
    }
    for id in armed.iter().filter(|(id, on)| **on && !used.contains(*id)).map(|(id, _)| id) {
        let r = root(id);
        match out.iter_mut().find(|g| g.root == r && !used.contains(&g.ids[0])) {
            Some(g) => g.ids.push(id.clone()),
            None => out.push(Group { ids: vec![id.clone()], root: r, armed: true }),
        }
    }
    out
}

/// Parts of one USB device lead to the device itself.
fn root_of(id: &str) -> String {
    let mut id = id.to_string();
    while id.to_uppercase().starts_with("HID\\") || id.to_uppercase().contains("&MI_") {
        let Some(p) = win::parent_device(&id) else { break };
        id = p;
    }
    id
}

/// Devices and tasks that may wake the computer, plus those switched off through this program.
pub fn entries(touched: &[Source]) -> (Vec<Item>, HashMap<Source, Vec<String>>, Vec<String>) {
    let (mut items, mut names, mut problems) = (vec![], HashMap::new(), vec![]);
    match win::wake_devices() {
        Err(e) => problems.push(format!("Список устройств, которые могут будить, не прочитан: {e}")),
        Ok(armed) => {
            for g in group(&armed, touched, root_of) {
                let class: Vec<String> = g.ids.iter().filter_map(|i| win::device_text(i, win::DeviceText::Class)).collect();
                let known = |i: &str| [win::device_text(i, win::DeviceText::Friendly), win::device_text(i, win::DeviceText::Description)].into_iter().flatten();
                let (name, about, warning) = describe(&class, known(&g.ids[0]).next(), win::device_text(&g.root, win::DeviceText::Product));
                let source = Source::Wake { ids: g.ids.clone() };
                names.insert(source.clone(), g.ids.iter().chain([&g.root]).flat_map(|i| known(i)).collect());
                items.push(entry(source, name, about, warning, if g.armed { State::Wakes } else { State::NoWake }, None));
            }
        }
    }
    match Tasks::connect().and_then(|t| t.all()) {
        Err(e) => problems.push(format!("Планировщик задач не прочитан: {e}")),
        Ok(tasks) => {
            for t in tasks {
                let source = Source::WakeTask { path: t.path.clone() };
                let wakes = may_wake(&t.xml);
                if (wakes && t.enabled) || touched.contains(&source) {
                    let locked = t.path.starts_with(r"\Microsoft\").then(|| "часть Windows, только просмотр".to_string());
                    let about = "Задача Планировщика: будит компьютер, чтобы выполниться вовремя.";
                    let warning = "После запрета задача выполнится, только если компьютер в это время не спит.";
                    items.push(entry(source, t.name, about, warning, if wakes { State::Wakes } else { State::NoWake }, locked));
                }
            }
        }
    }
    (items, names, problems)
}

pub fn may_wake(xml: &str) -> bool {
    xml_text(xml, "WakeToRun").is_some_and(|v| v.trim() == "true")
}

pub fn entry(source: Source, name: String, about: &str, warning: &str, state: State, locked: Option<String>) -> Item {
    Item {
        source, name, command: String::new(), exe: String::new(), publisher: String::new(), about: about.into(), warning: Some(warning.into()),
        state, running: None, missing: false, system: locked.is_some(), locked,
    }
}

fn describe(class: &[String], own: Option<String>, product: Option<String>) -> (String, &'static str, &'static str) {
    let has = |c: &str| class.iter().any(|x| x.eq_ignore_ascii_case(c));
    let own = own.unwrap_or_else(|| "Устройство без имени".into());
    if has("Net") {
        return (own, NETWORK, "После запрета компьютер нельзя будет разбудить по сети.");
    }
    let kind = match (has("Keyboard"), has("Mouse")) {
        (true, true) => "Клавиатура и мышь",
        (true, false) => "Клавиатура",
        (false, true) => "Мышь",
        _ => return (own, "Устройство, которому Windows разрешила будить компьютер.", "После запрета это устройство не разбудит компьютер."),
    };
    let name = product.map_or(kind.to_string(), |p| format!("{kind}: {p}"));
    (name, INPUT, "После запрета эта мышь или клавиатура не разбудит компьютер. Кнопка питания сработает всегда.")
}

/// Switch waking on or off and make sure Windows kept it.
pub fn set(source: &Source, on: bool) -> Res<()> {
    match source {
        Source::Wake { ids } => win::set_wake_devices(ids, on),
        Source::WakeTask { path } => Tasks::connect()?.set_wake(path, on),
        _ => Err("Так эту запись изменить нельзя".into()),
    }
}

/// "8 с", "25 мин", "7 ч 40 мин"
pub fn length(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} с"),
        60..3600 => format!("{} мин", secs / 60),
        _ if secs % 3600 < 60 => format!("{} ч", secs / 3600),
        _ => format!("{} ч {} мин", secs / 3600, secs % 3600 / 60),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_log() {
        let e = |kind: &str, text: &str, owner: &str| format!("<Event><Data Name='SleepTime'>2026-12-11T21:28:27.37Z</Data><Data Name='WakeTime'>2026-12-11T21:28:35.45Z</Data><Data Name='WakeSourceType'>{kind}</Data><Data Name='WakeSourceText'>{text}</Data><Data Name='WakeTimerOwner'>{owner}</Data></Event>");
        let x = [e("5", "Card &amp; Co", ""), e("1", "", ""), e("0", "", ""), e("6", "", r"\Device\X\svchost.exe"), e("8", "", "")].concat() + "<Event>broken</Event>";
        let w = parse_wakes(&x);
        assert_eq!(w.iter().map(|w| w.why.as_str()).collect::<Vec<_>>(), [
            "устройство: Card & Co", "кнопка питания", "Windows не записала причину", "таймер: svchost.exe", "точно не известно, возможно таймер, чей - Windows не записала",
        ]);
        assert_eq!((w[0].slept, w[0].device.as_deref(), w[1].device.as_deref()), (8, Some("Card & Co"), None));
    }

    #[test]
    fn requests() {
        let t = "DISPLAY:\r\n[PROCESS] \\Device\\HarddiskVolume7\\Program Files\\VLC\\vlc.exe\r\nPlaying:\r\n\r\nSYSTEM:\r\n[DRIVER] Realtek Audio (HDAUDIO\\FUNC_01&VEN)\r\nИспользуется аудиопоток.\r\n[SERVICE] \\Device\\X\\svchost.exe (wuauserv)\r\n\r\nAWAYMODE:\r\nНет.\r\n\r\nВЫПОЛНЕНИЕ:\r\n[PROCESS] \\Device\\X\\claude.exe\r\nElectron\r\n\r\nPERFBOOST:\r\n[PROCESS] \\a.exe\r\n";
        let b = parse_requests(t, false);
        assert_eq!(b.iter().map(|b| (b.who.as_str(), b.what, b.reason.as_str())).collect::<Vec<_>>(), [
            ("программа vlc.exe", "не даёт погаснуть экрану", "Playing:"),
            ("драйвер Realtek Audio", "не даёт уснуть", "Используется аудиопоток."),
            ("служба wuauserv", "не даёт уснуть", ""),
        ]);
        assert_eq!(parse_requests(t, true).last().unwrap().who, "программа claude.exe");
        assert!(parse_requests("DISPLAY:\nНет.\n\nSYSTEM:\nНет.\n", false).is_empty());
        assert!(parse_timers("В системе нет активных таймеров пробуждения.").is_empty());
        assert_eq!(parse_timers(r"Timer set by [PROCESS] \Device\X\a.exe expires at 5:00"), ["Timer set by [PROCESS] a.exe expires at 5:00"]);
    }

    #[test]
    fn one_keyboard_is_one_entry() {
        let armed: BTreeMap<String, bool> = [("kb/1", true), ("kb/2", true), ("kb/3", false), ("net", true), ("off", false)].map(|(a, b)| (a.to_string(), b)).into();
        let root = |i: &str| i.split('/').next().unwrap().to_string();
        let show = |g: Vec<Group>| g.into_iter().map(|g| (g.ids.join(","), g.armed)).collect::<Vec<_>>();
        assert_eq!(show(group(&armed, &[], root)), [("kb/1,kb/2".into(), true), ("net".into(), true)]);
        // Switched off earlier: stays in the list so that it can be allowed again.
        let old = Source::Wake { ids: vec!["off".into()] };
        let gone = Source::Wake { ids: vec!["unplugged".into()] };
        assert_eq!(show(group(&armed, &[old.clone(), gone, old], root)), [("off".into(), false), ("kb/1,kb/2".into(), true), ("net".into(), true)]);
    }

    #[test]
    fn advice_needs_proof() {
        let src = |n: &str| Source::Wake { ids: vec![n.into()] };
        let mut i = entry(src("net"), "Card".into(), NETWORK, "", State::Wakes, None);
        let wake = Wake { time: 1, slept: 8, why: String::new(), device: Some("Card".into()) };
        let mut s = Sleep { wakes: vec![wake.clone()], names: [(src("net"), vec!["Card".to_string()])].into(), ..Default::default() };
        assert!(s.advise(&i).is_none(), "once is not a habit");
        s.wakes.push(wake);
        assert_eq!(s.advise(&i).unwrap().0, State::NoWake);
        s.names.insert(src("other"), vec!["Card".into()]);
        assert!(s.advise(&i).is_none(), "two devices with one name");
        s.names.remove(&src("other"));
        i.about = INPUT.into();
        assert!(s.advise(&i).is_none(), "a mouse is meant to wake the computer");
        i.about = NETWORK.into();
        i.state = State::NoWake;
        assert!(s.advise(&i).is_none());
    }

    #[test]
    fn words() {
        assert_eq!([8, 1500, 7200, 27600].map(length), ["8 с", "25 мин", "2 ч", "7 ч 40 мин"]);
        let d = |c: &[&str], p: Option<&str>| describe(&c.iter().map(|s| s.to_string()).collect::<Vec<_>>(), Some("own".into()), p.map(Into::into)).0;
        assert_eq!(d(&["Keyboard", "Mouse"], Some("Receiver")), "Клавиатура и мышь: Receiver");
        assert_eq!((d(&["Mouse"], None), d(&["Net"], Some("x")), d(&["USB"], None)), ("Мышь".into(), "own".into(), "own".into()));
        assert!(may_wake("<Settings><WakeToRun>true</WakeToRun></Settings>") && !may_wake("<Settings></Settings>"));
    }

    /// Reads this computer, changes nothing: `<test exe> --ignored --nocapture this_computer`
    #[test]
    #[ignore]
    fn this_computer() {
        println!("{:#?}", read());
        let (items, names, problems) = entries(&[]);
        for i in &items {
            println!("{} | {:?} | {} | {:?}", i.name, i.state, i.about, names.get(&i.source));
        }
        println!("{problems:?}");
    }

    /// Uses a switched off task of its own and removes it.
    #[test]
    #[ignore]
    fn own_task() {
        let t = Tasks::connect().unwrap();
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Triggers/><Settings><Enabled>false</Enabled><WakeToRun>true</WakeToRun></Settings><Actions><Exec><Command>none.exe</Command></Exec></Actions></Task>"#;
        t.put_our_task("wake-test", xml).unwrap();
        let path = t.our_task("wake-test").unwrap().path;
        let state = || { let i = t.our_task("wake-test").unwrap(); (may_wake(&i.xml), i.enabled) };
        let before = state();
        let source = Source::WakeTask { path };
        let off = set(&source, false).map(|_| state());
        let on = set(&source, true).map(|_| state());
        t.delete_our_task("wake-test").unwrap();
        assert_eq!((before, off, on), ((true, false), Ok((false, false)), Ok((true, false))));
        assert!(t.our_task("wake-test").is_none());
    }
}
