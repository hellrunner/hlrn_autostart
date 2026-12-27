//! What is worth switching off or postponing, and why.
use crate::about::{matches, stem};
use crate::model::*;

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
