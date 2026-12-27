//! Reads everything that starts with Windows. Changes nothing.
use crate::about;
use crate::model::*;
use crate::text::*;
use crate::win::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use winreg::RegKey;
use winreg::enums::*;

pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
const STORE: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";

pub fn hive(machine: bool) -> RegKey {
    RegKey::predef(if machine { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER })
}

fn value_text(k: &RegKey, name: &str) -> Option<String> {
    k.get_value::<String, _>(name).ok()
}

pub fn startup_dir(common: bool) -> Option<PathBuf> {
    let base = std::env::var_os(if common { "ProgramData" } else { "APPDATA" })?;
    Some(Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs\Startup"))
}

/// Where Windows keeps the on/off mark: (HKLM?, key path, value name).
pub fn approved_place(s: &Source) -> Option<(bool, String, String)> {
    Some(match s {
        Source::Run { machine, wow, name } => (*machine, format!("{APPROVED}\\{}", if *wow { "Run32" } else { "Run" }), name.clone()),
        Source::Folder { common, file } => (*common, format!("{APPROVED}\\StartupFolder"), file.clone()),
        _ => return None,
    })
}

pub fn is_approved(s: &Source) -> bool {
    let Some((machine, key, name)) = approved_place(s) else { return true };
    let raw = hive(machine).open_subkey(key).ok().and_then(|k| k.get_raw_value(name).ok());
    approved_enabled(raw.as_ref().map(|v| v.bytes.as_ref()))
}

/// Name of the delay task that belongs to a startup entry.
pub fn delay_task_name(s: &Source) -> Option<String> {
    let (prefix, name) = match s {
        Source::Run { machine: false, name, .. } => ("user", name),
        Source::Run { wow: false, name, .. } => ("machine", name),
        Source::Run { name, .. } => ("machine32", name),
        Source::Folder { common: false, file } => ("folder", file),
        Source::Folder { file, .. } => ("commonfolder", file),
        _ => return None,
    };
    // Encode the characters Task Scheduler forbids so that names can't collide.
    let mut safe = String::new();
    for c in name.chars() {
        if c.is_alphanumeric() || " .-_()".contains(c) { safe.push(c) } else { safe.push_str(&format!("+{:x}", c as u32)) }
    }
    Some(format!("{prefix}-{safe}"))
}

fn in_windows(path: &str) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into()).to_lowercase() + "\\";
    path.to_lowercase().starts_with(&root)
}

fn file_exists(p: &str) -> bool {
    Path::new(p).is_file()
}

/// Full path of a program given by bare name, looked up in System32.
fn resolve(exe: String) -> String {
    if !exe.contains('\\') && !exe.is_empty() {
        let p = format!(r"{}\System32\{exe}", std::env::var("SystemRoot").unwrap_or_default());
        for c in [p.clone(), format!("{p}.exe")] {
            if file_exists(&c) {
                return c;
            }
        }
    }
    exe
}

/// True only when we are sure the program is gone.
fn is_missing(command: &str, exe: &str) -> bool {
    // Another user's variables may expand differently for them than for us.
    if command.contains('%') || exe.contains('%') {
        return false;
    }
    let b = exe.as_bytes();
    // An unplugged or network drive is not a removed program.
    if b.len() < 4 || b[1] != b':' || b[2] != b'\\' || !Path::new(&exe[..3]).exists() {
        return false;
    }
    let gone = |p: &str| matches!(Path::new(p).try_exists(), Ok(false));
    // 32-bit programs say System32 and mean SysWOW64.
    let low = exe.to_lowercase();
    let twin = low.find("\\system32\\").map(|i| format!("{}\\SysWOW64\\{}", &exe[..i], &exe[i + 10..]));
    gone(exe) && twin.is_none_or(|t| gone(&t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_only_when_sure() {
        let w = std::env::var("SystemRoot").unwrap();
        let gone = |p: &str| is_missing(p, p);
        assert!(gone(&format!(r"{w}\no-such-file-1.exe")));
        assert!(gone(&format!(r"{w}\System32\no-such-file-1.exe")));
        assert!(!gone(&format!(r"{w}\explorer.exe")));
        let free = ('D'..='Z').rev().map(|c| format!(r"{c}:\")).find(|d| !Path::new(d).exists()).unwrap();
        assert!(!gone(&format!("{free}app.exe")), "unplugged drive");
        assert!(!gone(r"\\server\share\app.exe"));
        assert!(!gone("app.exe"));
        assert!(!is_missing(r"%LOCALAPPDATA%\x.exe", r"C:\none\x.exe"));
    }
}

struct Scanner {
    info: HashMap<String, (String, String)>,
}

impl Scanner {
    fn item(&mut self, source: Source, name: String, command: String, state: State) -> Item {
        let cmd = expand_env(&command);
        let (exe, _) = split_command(&cmd, file_exists);
        let exe = resolve(exe);
        let (publisher, desc) = self.info.entry(exe.clone()).or_insert_with(|| file_info(&exe)).clone();
        let known = about::lookup(&[&name, about::stem(&exe)], &exe);
        let missing = is_missing(&command, &exe);
        let about = match known {
            _ if missing => {
                "Файл программы не найден: запись осталась от удалённой программы, её можно выключить.".into()
            }
            Some((text, _)) => text.to_string(),
            None if !desc.is_empty() => desc,
            None => String::new(),
        };
        Item {
            source,
            name,
            command,
            exe,
            publisher,
            about,
            warning: known.and_then(|k| k.1).map(Into::into),
            state,
            running: None,
            missing,
            system: false,
            locked: None,
        }
    }
}

pub fn scan(touched_services: &HashSet<String>) -> (Vec<Item>, Vec<String>) {
    let mut s = Scanner { info: HashMap::new() };
    let mut items = vec![];
    let mut problems = vec![];
    let tasks = Tasks::connect().and_then(|t| t.all()).unwrap_or_else(|e| {
        problems.push(format!("Планировщик задач не прочитан: {e}"));
        vec![]
    });
    let ours = format!("\\{OUR_FOLDER}\\");
    let mut delays: HashMap<String, u32> = tasks
        .iter()
        .filter(|t| t.enabled)
        .filter_map(|t| Some((t.path.strip_prefix(&ours)?.to_string(), xml_text(&t.xml, "Delay").and_then(|d| parse_duration(&d)).unwrap_or(0))))
        .collect();

    programs(&mut s, &mut items, &mut delays);

    for t in &tasks {
        if let Some(name) = t.path.strip_prefix(&ours) {
            // A delay task whose original entry is gone would otherwise run unseen.
            if !delays.contains_key(name) && t.enabled {
                continue;
            }
        } else if !starts_with_windows(&t.xml) {
            continue;
        }
        let exe = xml_text(&t.xml, "Command").unwrap_or_default();
        let args = xml_text(&t.xml, "Arguments").unwrap_or_default();
        let exe = exe.trim_matches('"');
        let command = if exe.is_empty() { String::new() } else { format!("\"{exe}\" {args}").trim().to_string() };
        let state = match common_delay(&t.xml) {
            _ if !t.enabled => State::Off,
            Some(d) if d > 0 => State::Delay(d),
            _ => State::On,
        };
        let mut it = s.item(Source::Task { path: t.path.clone() }, t.name.clone(), command, state);
        if t.path.starts_with(&ours) {
            it.about = "Отложенный запуск, исходная запись которого пропала. Можно выключить.".into();
        }
        if also_scheduled(&t.xml) {
            it.about = format!("{} Ещё запускается по расписанию: задержка действует только на старт Windows, выключение - на всё.", it.about).trim().into();
        }
        it.system = t.path.starts_with("\\Microsoft\\");
        if it.system {
            it.locked = Some("Системная задача Windows, только просмотр".into());
        }
        items.push(it);
    }

    if let Err(e) = services(&mut s, &mut items, touched_services) {
        problems.push(format!("Службы не прочитаны: {e}"));
    }
    items.sort_by_key(|i| (i.system, i.name.to_lowercase()));
    (items, problems)
}

/// State of a startup entry; takes its delay out of `delays`.
fn startup_state(src: &Source, delays: &mut HashMap<String, u32>) -> (State, bool) {
    let on = is_approved(src);
    match delay_task_name(src).and_then(|n| delays.remove(&n)) {
        Some(d) => (State::Delay(d), on),
        None => (if on { State::On } else { State::Off }, false),
    }
}

fn programs(s: &mut Scanner, items: &mut Vec<Item>, delays: &mut HashMap<String, u32>) {
    let mut add = |s: &mut Scanner, src: Source, name: String, command: String| {
        let (state, twice) = startup_state(&src, delays);
        let mut it = s.item(src, name, command, state);
        it.system = in_windows(&it.exe) && !it.exe.to_lowercase().ends_with("onedrivesetup.exe");
        if twice {
            it.warning = Some("Запустится дважды: сразу и с задержкой. Выбери нужный вариант заново.".into());
        }
        items.push(it);
    };
    for (machine, wow, flag) in [(false, false, KEY_WOW64_64KEY), (true, false, KEY_WOW64_64KEY), (true, true, KEY_WOW64_32KEY)] {
        let Ok(k) = hive(machine).open_subkey_with_flags(RUN, KEY_READ | flag) else { continue };
        for (name, _) in k.enum_values().flatten() {
            let cmd = value_text(&k, &name).unwrap_or_default();
            if !cmd.trim().is_empty() {
                add(s, Source::Run { machine, wow, name: name.clone() }, name, cmd);
            }
        }
    }
    for common in [false, true] {
        let Some(dir) = startup_dir(common) else { continue };
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = f.file_name().to_string_lossy().to_string();
            if file.eq_ignore_ascii_case("desktop.ini") || !f.path().is_file() {
                continue;
            }
            let name = Path::new(&file).file_stem().unwrap_or_default().to_string_lossy().to_string();
            add(s, Source::Folder { common, file }, name, format!("\"{}\"", f.path().display()));
        }
    }
    for machine in [false, true] {
        let Ok(k) = hive(machine).open_subkey(format!("{RUN}Once")) else { continue };
        for (name, _) in k.enum_values().flatten() {
            let cmd = value_text(&k, &name).unwrap_or_default();
            let mut it = s.item(Source::RunOnce { machine, name: name.clone() }, name, cmd, State::On);
            it.locked = Some("Запустится один раз и исчезнет само".into());
            items.push(it);
        }
    }
    if let Ok(root) = hive(false).open_subkey(STORE) {
        for package in root.enum_keys().flatten() {
            let Ok(pk) = root.open_subkey(&package) else { continue };
            for task in pk.enum_keys().flatten() {
                let Some(st) = pk.open_subkey(&task).ok().and_then(|k| k.get_value::<u32, _>("State").ok()) else { continue };
                let name = package.split('_').next().unwrap_or(&package).to_string();
                // 2 = on, 4 = on by policy, others = off
                let state = if st == 2 || st == 4 { State::On } else { State::Off };
                let mut it = s.item(Source::Store { package: package.clone(), task }, name, String::new(), state);
                it.locked = Some("Меняется в Параметрах Windows: Приложения - Автозагрузка".into());
                items.push(it);
            }
        }
    }
}

fn service_exe(image: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or(r"C:\Windows".into());
    let p = expand_env(image);
    let p = p.strip_prefix(r"\??\").unwrap_or(&p);
    let low = p.to_lowercase();
    if low.starts_with(r"\systemroot\") {
        format!("{root}{}", &p[11..])
    } else if low.starts_with(r"system32\") {
        format!("{root}\\{p}")
    } else {
        p.to_string()
    }
}

pub fn service_state(name: &str) -> Option<State> {
    let k = hive(true).open_subkey(format!("{SERVICES}\\{name}")).ok()?;
    Some(match k.get_value::<u32, _>("Start").ok()? {
        2 if k.get_value::<u32, _>("DelayedAutostart").unwrap_or(0) == 1 => State::Later,
        2 => State::On,
        _ => State::Off,
    })
}

fn services(s: &mut Scanner, items: &mut Vec<Item>, touched: &HashSet<String>) -> Res<()> {
    let scm = Services::connect()?;
    let root = hive(true).open_subkey(SERVICES).map_err(err)?;
    for name in root.enum_keys().flatten() {
        let Ok(k) = root.open_subkey(&name) else { continue };
        // 0x30: ordinary services, not drivers
        if k.get_value::<u32, _>("Type").unwrap_or(0) & 0x30 == 0 {
            continue;
        }
        let Some(state) = service_state(&name) else { continue };
        if state == State::Off && !touched.contains(&name) {
            continue;
        }
        let command = service_exe(&value_text(&k, "ImagePath").unwrap_or_default());
        let title = scm.display_name(&name).unwrap_or(name.clone());
        let mut it = s.item(Source::Service { name: name.clone() }, title, command, state);
        if it.about.is_empty() || it.warning.is_none() {
            if let Some((a, w)) = about::lookup(&[&name], "") {
                it.about = a.into();
                it.warning = w.map(Into::into);
            }
        }
        it.running = scm.running(&name);
        it.system = in_windows(&it.exe) || it.exe.is_empty();
        if it.system {
            it.locked = Some("Системная служба или драйвер, только просмотр".into());
        }
        items.push(it);
    }
    Ok(())
}
