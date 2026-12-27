//! What is worth switching off or postponing, and why.
use crate::about::{matches, stem};
use crate::model::*;
use crate::slow::Slow;

/// Slower than this is worth mentioning even for an unknown program.
const HEAVY_MS: u32 = 3000;

/// (pattern as in about.rs; what to do; why)
const RULES: &[(&str, Want, &str)] = &[
    ("telemost", Want::Off, "Нужен только для звонков. Откроется и без автозапуска."),
    ("=zoom", Want::Off, "Нужен только для звонков. Откроется и без автозапуска."),
    ("skype", Want::Off, "Нужен только для звонков. Откроется и без автозапуска."),
    ("epicgames", Want::Off, "Магазин нужен, только когда играешь."),
    ("eadesktop", Want::Off, "Магазин нужен, только когда играешь."),
    ("ubisoftconnect", Want::Off, "Магазин нужен, только когда играешь."),
    ("battle.net", Want::Off, "Магазин нужен, только когда играешь."),
    ("goggalaxy", Want::Off, "Магазин нужен, только когда играешь."),
    ("galaxyclient", Want::Off, "Магазин нужен, только когда играешь."),
    ("ccleaner", Want::Off, "Чистку можно запускать вручную."),
    ("ituneshelper", Want::Off, "Нужен, только если подключаешь iPhone по проводу."),
    ("spotify", Want::Off, "Откроется и без автозапуска."),
    // Browser updates bring security fixes, so they are postponed and never switched off.
    ("edgeupdate", Want::Wait(600), "Обновления Edge могут подождать, пока Windows загрузится."),
    ("googleupdate", Want::Wait(600), "Обновления Chrome могут подождать, пока Windows загрузится."),
    ("jusched", Want::Wait(600), "Проверка обновлений Java может подождать."),
    ("=steam", Want::Wait(60), "Клиент тяжёлый: пусть стартует, когда рабочий стол уже готов."),
    ("discord", Want::Wait(60), "Может запуститься чуть позже."),
    ("telegram", Want::Wait(60), "Может запуститься чуть позже."),
    ("whatsapp", Want::Wait(60), "Может запуститься чуть позже."),
    ("viber", Want::Wait(60), "Может запуститься чуть позже."),
    ("qbittorrent", Want::Wait(120), "Грузит диск и сеть: пусть начнёт позже."),
    ("utorrent", Want::Wait(120), "Грузит диск и сеть: пусть начнёт позже."),
];

#[derive(Clone, Copy)]
enum Want {
    Off,
    Wait(u32),
}

pub fn advise(i: &Item) -> Option<(State, &'static str)> {
    if i.locked.is_some() || i.system || i.state == State::Off {
        return None;
    }
    if i.missing {
        return Some((State::Off, "Файла программы уже нет, запись осталась от удалённой."));
    }
    let id = if let Source::Service { name } = &i.source { name.as_str() } else { "" };
    let names = [i.name.as_str(), stem(&i.exe), id];
    let &(_, want, why) = RULES.iter().find(|r| matches(r.0, &names, &i.exe))?;
    let to = match (want, &i.source, i.state) {
        (Want::Off, ..) => State::Off,
        // Services have no exact delay; an already postponed entry is fine as it is.
        (Want::Wait(_), Source::Service { .. }, State::On) => State::Later,
        (Want::Wait(_), Source::Service { .. }, _) => return None,
        (Want::Wait(s), _, State::Delay(now)) if now >= s => return None,
        (Want::Wait(s), ..) => State::Delay(s),
    };
    Some((to, why))
}

/// The same, backed by what Windows measured on this computer. An entry without a rule of its own
/// is worth postponing if it was slow and nothing important depends on it.
pub fn advise_measured(i: &Item, slow: Option<&Slow>) -> Option<(State, String)> {
    let seen = slow.filter(|s| !s.windows).map(|s| format!("По замерам Windows запускается {}.", seconds(s.total_ms)));
    if let Some((to, why)) = advise(i) {
        return Some((to, match seen { Some(m) if !i.missing => format!("{why} {m}"), _ => why.to_string() }));
    }
    let heavy = slow.is_some_and(|s| s.total_ms >= HEAVY_MS) && !i.system && i.locked.is_none() && i.warning.is_none() && i.source.can_delay() && i.state == State::On;
    if heavy { Some((State::Delay(60), format!("{} Можно запускать чуть позже.", seen?))) } else { None }
}

pub fn seconds(ms: u32) -> String {
    format!("{},{} с", ms / 1000, ms % 1000 / 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, source: Source, state: State) -> Item {
        Item {
            source, name: name.into(), command: String::new(), exe: String::new(), publisher: String::new(), about: String::new(),
            warning: None, state, running: None, missing: false, system: false, locked: None,
        }
    }

    #[test]
    fn measured() {
        let run = || Source::Run { machine: false, wow: false, name: "x".into() };
        let slow = |ms, windows| Slow { name: "x".into(), path: String::new(), source: Some(run()), windows, boots: 1, total_ms: ms, extra_ms: 1, last: 0 };
        let steam = item("Steam", run(), State::On);
        assert!(advise_measured(&steam, Some(&slow(11300, false))).unwrap().1.ends_with("запускается 11,3 с."));
        assert!(!advise_measured(&steam, None).unwrap().1.contains("замерам"));
        let mut other = item("Other", run(), State::On);
        assert_eq!(advise_measured(&other, Some(&slow(4000, false))).unwrap().0, State::Delay(60));
        assert!(advise_measured(&other, Some(&slow(900, false))).is_none());
        assert!(advise_measured(&other, None).is_none());
        other.warning = Some("important".into());
        assert!(advise_measured(&other, Some(&slow(4000, false))).is_none());
        other.warning = None;
        other.state = State::Delay(30);
        assert!(advise_measured(&other, Some(&slow(4000, false))).is_none());
    }

    #[test]
    fn rules() {
        let run = || Source::Run { machine: false, wow: false, name: "x".into() };
        let svc = || Source::Service { name: "GoogleUpdaterService1".into() };
        let to = |i: &Item| advise(i).map(|a| a.0);
        assert_eq!(to(&item("Yandex.Telemost", run(), State::On)), Some(State::Off));
        assert_eq!(to(&item("Steam", run(), State::On)), Some(State::Delay(60)));
        assert_eq!(to(&item("Steam", run(), State::Delay(90))), None);
        assert_eq!(to(&item("Steam", run(), State::Off)), None);
        assert_eq!(to(&item("GoogleUpdaterTask", Source::Task { path: "x".into() }, State::Delay(60))), Some(State::Delay(600)));
        assert_eq!(to(&item("s", svc(), State::On)), Some(State::Later));
        assert_eq!(to(&item("s", svc(), State::Later)), None);
        assert_eq!(to(&item("MSIAfterburner", run(), State::On)), None);
        let mut gone = item("Old", run(), State::On);
        gone.missing = true;
        assert_eq!(to(&gone), Some(State::Off));
        gone.system = true;
        assert_eq!(to(&gone), None);
    }
}
