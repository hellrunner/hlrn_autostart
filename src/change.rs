//! Applies changes and keeps the history needed to undo them.
use crate::model::*;
use crate::scan::*;
use crate::text::*;
use crate::win::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use winreg::enums::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub time: u64,
    pub source: Source,
    pub name: String,
    pub before: State,
    pub after: State,
    #[serde(default)]
    pub undone: bool,
}

/// `data` next to the program if it is there (portable), otherwise the user's AppData:
/// Program Files isn't writable, and a moved exe must not lose its history.
pub fn data_dir() -> Res<PathBuf> {
    let exe = std::env::current_exe().map_err(err)?;
    let local = exe.parent().unwrap_or(Path::new(".")).join("data");
    if local.is_dir() {
        return Ok(local);
    }
    user_data_dir()
}

pub fn user_data_dir() -> Res<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("Не найдена папка LOCALAPPDATA")?;
    Ok(Path::new(&base).join("HLRN").join("autostart"))
}

pub struct History {
    path: PathBuf,
    pub records: Vec<Record>,
}

impl History {
    pub fn load() -> Res<Self> {
        Self::load_from(data_dir()?.join("history.json"))
    }

    fn load_from(path: PathBuf) -> Res<Self> {
        let records = match std::fs::read(&path) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("Файл истории повреждён ({}): {e}", path.display()))?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
            Err(e) => return Err(format!("Не читается история {}: {e}", path.display())),
        };
        Ok(Self { path, records })
    }

    pub fn in_memory(records: Vec<Record>) -> Self {
        Self { path: PathBuf::new(), records }
    }

    #[cfg(test)]
    pub fn empty_for_test() -> Self {
        Self { path: PathBuf::from("Z:/none/history.json"), records: vec![] }
    }

    fn save(&self) -> Res<()> {
        let dir = self.path.parent().unwrap();
        std::fs::create_dir_all(dir).map_err(err)?;
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&self.records).map_err(err)?).map_err(err)?;
        std::fs::rename(&tmp, &self.path).map_err(err)
    }

    /// Adds the records of one history file to another.
    pub fn merge_into(from: &Path, to: &Path) -> Res<()> {
        let from = Self::load_from(from.to_path_buf())?;
        let mut all = Self::load_from(to.to_path_buf())?;
        for r in from.records {
            match all.records.iter_mut().find(|x| (x.time, &x.source, x.before, x.after) == (r.time, &r.source, r.before, r.after)) {
                Some(x) => x.undone |= r.undone,
                None => all.records.push(r),
            }
        }
        all.records.sort_by_key(|r| r.time);
        if all.records.is_empty() { Ok(()) } else { all.save() }
    }

    /// What to change to get back to how startup was before this program.
    pub fn restore_plan(&self, items: &[Item]) -> Vec<(Item, State)> {
        let mut done = HashSet::new();
        self.records
            .iter()
            .filter(|r| done.insert(&r.source))
            .filter_map(|r| items.iter().find(|i| i.source == r.source && i.state != r.before && i.locked.is_none()).map(|i| (i.clone(), r.before)))
            .collect()
    }

    pub fn touched(&self) -> Vec<Source> {
        self.records.iter().map(|r| r.source.clone()).collect()
    }

    pub fn touched_services(&self) -> HashSet<String> {
        self.records.iter().filter_map(|r| if let Source::Service { name } = &r.source { Some(name.clone()) } else { None }).collect()
    }

    /// Record first, then change: a change never happens without a way back.
    pub fn change(&mut self, item: &Item, to: State) -> Res<()> {
        if let Some(why) = &item.locked {
            return Err(why.clone());
        }
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        self.records.push(Record { time, source: item.source.clone(), name: item.name.clone(), before: item.state, after: to, undone: false });
        if let Err(e) = self.save() {
            self.records.pop();
            return Err(format!("Не удалось записать историю, изменение отменено: {e}"));
        }
        if let Err(e) = apply(&item.source, &item.command, to) {
            self.records.pop();
            let _ = self.save();
            return Err(explain(e));
        }
        Ok(())
    }

    pub fn undo(&mut self, index: usize, items: &[Item]) -> Res<()> {
        let r = self.records.get(index).ok_or("Нет такой записи")?.clone();
        let item = items.iter().find(|i| i.source == r.source).ok_or("Этой записи сейчас нет. Если это устройство, подключи его и попробуй снова.")?;
        apply(&r.source, &item.command, r.before).map_err(explain)?;
        self.records[index].undone = true;
        self.save()
    }
}

fn explain(e: String) -> String {
    if is_admin() { e } else { format!("{e} Возможно, нужны права администратора: кнопка вверху окна.") }
}

fn apply(src: &Source, command: &str, to: State) -> Res<()> {
    match (src, to) {
        (Source::Task { path }, State::Off) => Tasks::connect()?.set_enabled(path, false),
        (Source::Task { path }, State::On | State::Delay(_)) => {
            let tasks = Tasks::connect()?;
            tasks.set_delay(path, if let State::Delay(s) = to { s } else { 0 })?;
            tasks.set_enabled(path, true)
        }
        (Source::Service { name }, State::On | State::Later | State::Off) => {
            Services::connect()?.set_start(name, to != State::Off, to == State::Later)
        }
        (Source::Run { .. } | Source::Folder { .. }, State::On | State::Off | State::Delay(_)) => {
            let task = delay_task_name(src).unwrap();
            let tasks = Tasks::connect()?;
            if let State::Delay(secs) = to {
                // Task first: if it fails, the program still starts the usual way.
                let had = tasks.our_task(&task);
                tasks.put_our_task(&task, &delay_xml(src, command, secs)?)?;
                if let Err(e) = set_approved(src, false) {
                    let _ = match had {
                        Some(t) => tasks.put_our_task(&task, &t.xml),
                        None => tasks.delete_our_task(&task),
                    };
                    return Err(e);
                }
                Ok(())
            } else {
                set_approved(src, to == State::On)?;
                tasks.delete_our_task(&task)
            }
        }
        (Source::Wake { .. } | Source::WakeTask { .. }, State::Wakes | State::NoWake) => crate::sleep::set(src, to == State::Wakes),
        _ => Err("Так эту запись изменить нельзя".into()),
    }
}

/// The same mark Task Manager writes.
fn set_approved(src: &Source, on: bool) -> Res<()> {
    let (machine, key, name) = approved_place(src).ok_or("Так эту запись изменить нельзя")?;
    let mut bytes = vec![0u8; 12];
    bytes[0] = if on { 2 } else { 3 };
    if !on {
        let ticks = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() / 100).unwrap_or(0) as u64 + 116_444_736_000_000_000;
        bytes[4..].copy_from_slice(&ticks.to_le_bytes());
    }
    let (k, _) = hive(machine).create_subkey_with_flags(key, KEY_READ | KEY_WRITE).map_err(err)?;
    k.set_raw_value(name, &winreg::RegValue { bytes: bytes.into(), vtype: REG_BINARY }).map_err(err)?;
    if is_approved(src) != on {
        return Err("Windows не сохранила изменение".into());
    }
    Ok(())
}

fn delay_xml(src: &Source, command: &str, secs: u32) -> Res<String> {
    let cmd = expand_env(command);
    let (exe, args) = match src {
        // Explorer opens shortcuts the same way Startup does.
        Source::Folder { .. } => ("explorer.exe".to_string(), cmd.clone()),
        _ => split_command(&cmd, |p| Path::new(p).is_file()),
    };
    if exe.is_empty() {
        return Err("Пустая команда запуска".into());
    }
    let dir = Path::new(&exe).parent().filter(|p| p.is_dir()).map(|p| p.display().to_string());
    let dir = dir.map(|d| format!("<WorkingDirectory>{}</WorkingDirectory>", xml_escape(&d))).unwrap_or_default();
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").map_err(err)?, std::env::var("USERNAME").map_err(err)?);
    // An entry for all users is switched off for all of them, so its delayed copy must start for all too.
    let (trigger, principal) = match src {
        Source::Run { machine: true, .. } | Source::Folder { common: true, .. } => (String::new(), "<GroupId>S-1-5-32-545</GroupId>".to_string()),
        _ => {
            let id = format!("<UserId>{}</UserId>", xml_escape(&user));
            (id.clone(), format!("{id}<LogonType>InteractiveToken</LogonType>"))
        }
    };
    // Priority 5 = normal (Task Scheduler's default 7 is below normal);
    // PT0S = no time limit (the default would kill the program after 3 days).
    Ok(format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
<RegistrationInfo><Description>Отложенный запуск. Создано программой Autostart.</Description></RegistrationInfo>
<Triggers><LogonTrigger><Enabled>true</Enabled>{trigger}<Delay>PT{secs}S</Delay></LogonTrigger></Triggers>
<Principals><Principal id="Author">{principal}<RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>5</Priority></Settings>
<Actions Context="Author"><Exec><Command>{}</Command><Arguments>{}</Arguments>{dir}</Exec></Actions>
</Task>"#,
        xml_escape(&exe),
        xml_escape(&args)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_task_text() {
        let src = Source::Run { machine: false, wow: false, name: "a/b:c".into() };
        assert_eq!(delay_task_name(&src).unwrap(), "user-a+2fb+3ac");
        let x = delay_xml(&src, r#""C:\x & y\z.exe" --a "b""#, 45).unwrap();
        assert_eq!(xml_text(&x, "Command").unwrap(), r"C:\x & y\z.exe");
        assert_eq!(xml_text(&x, "Arguments").unwrap(), r#"--a "b""#);
        assert_eq!(xml_text(&x, "Delay").as_deref().and_then(parse_duration), Some(45));
        assert!(delay_xml(&src, "", 5).is_err());
    }

    #[test]
    fn history_file() {
        let dir = std::env::temp_dir().join(format!("autostart-test-{}", std::process::id()));
        let p = dir.join("history.json");
        let mut h = History::load_from(p.clone()).unwrap();
        h.records.push(Record { time: 1, source: Source::Service { name: "x".into() }, name: "X".into(), before: State::On, after: State::Delay(5), undone: false });
        h.save().unwrap();
        let h = History::load_from(p.clone()).unwrap();
        assert_eq!(h.records[0].after, State::Delay(5));
        assert!(h.touched_services().contains("x"));
        std::fs::write(&p, "{broken").unwrap();
        assert!(History::load_from(p).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn restore_and_merge() {
        let src = |n: &str| Source::Run { machine: false, wow: false, name: n.into() };
        let rec = |t, n: &str, before, after| Record { time: t, source: src(n), name: n.into(), before, after, undone: false };
        let item = |n: &str, state| Item {
            source: src(n), name: n.into(), command: String::new(), exe: String::new(), publisher: String::new(), about: String::new(),
            warning: None, state, running: None, missing: false, system: false, locked: None,
        };
        let mut h = History::empty_for_test();
        h.records = vec![rec(1, "a", State::On, State::Delay(5)), rec(2, "a", State::Delay(5), State::Off), rec(3, "b", State::On, State::Off), rec(4, "gone", State::On, State::Off)];
        let plan = h.restore_plan(&[item("a", State::Off), item("b", State::On), item("other", State::Off)]);
        assert_eq!(plan.iter().map(|p| (p.0.name.as_str(), p.1)).collect::<Vec<_>>(), [("a", State::On)]);

        let dir = std::env::temp_dir().join(format!("autostart-merge-{}", std::process::id()));
        let (x, y) = (dir.join("x.json"), dir.join("y.json"));
        History { path: x.clone(), records: h.records[..2].to_vec() }.save().unwrap();
        History { path: y.clone(), records: h.records[1..3].to_vec() }.save().unwrap();
        History::merge_into(&x, &y).unwrap();
        assert_eq!(History::load_from(y).unwrap().records, h.records[..3]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn locked_items_are_refused() {
        let mut h = History { path: PathBuf::from("Z:/none/history.json"), records: vec![] };
        let item = Item {
            source: Source::Service { name: "x".into() }, name: "x".into(), command: String::new(), exe: String::new(), publisher: String::new(),
            about: String::new(), warning: None, state: State::On, running: None, missing: false, system: true, locked: Some("no".into()),
        };
        assert_eq!(h.change(&item, State::Off).unwrap_err(), "no");
        assert!(h.records.is_empty());
    }
}
