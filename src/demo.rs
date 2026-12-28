//! Made-up data for `--demo`: shows the window without reading or changing anything on this computer.
use crate::boot::{Boot, Boots};
use crate::change::Record;
use crate::model::*;
use crate::sleep::{self, Blocker, Sleep, Wake};
use crate::slow::Hit;
use std::time::{SystemTime, UNIX_EPOCH};

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn items() -> Vec<Item> {
    let run = |n: &str| Source::Run { machine: false, wow: false, name: n.into() };
    let task = |n: &str| Source::Task { path: format!("\\{n}") };
    let svc = |n: &str| Source::Service { name: n.into() };
    let list = [
        (run("Discord"), "Discord", r"C:\Program Files\Discord\Discord.exe", "Discord Inc.", State::On, None),
        (run("EpicGamesLauncher"), "EpicGamesLauncher", r"C:\Program Files\Epic Games\EpicGamesLauncher.exe", "Epic Games, Inc.", State::On, None),
        (run("OldPrinterTool"), "OldPrinterTool", r"C:\Program Files\Old Printer\tool.exe", "", State::On, None),
        (run("RazerAppEngine"), "RazerAppEngine", r"C:\Program Files\Razer\RazerAppEngine.exe", "Razer Inc.", State::On, None),
        (run("Spotify"), "Spotify", r"C:\Program Files\Spotify\Spotify.exe", "Spotify AB", State::Off, None),
        (run("Steam"), "Steam", r"C:\Program Files (x86)\Steam\steam.exe", "Valve Corporation", State::Delay(60), None),
        (task("GoogleUpdaterTaskSystem"), "GoogleUpdaterTaskSystem", r"C:\Program Files (x86)\Google\GoogleUpdater\updater.exe", "Google LLC", State::Delay(60), None),
        (task("MSIAfterburner"), "MSIAfterburner", r"C:\Program Files (x86)\MSI Afterburner\MSIAfterburner.exe", "", State::On, None),
        (svc("NvContainerLocalSystem"), "NVIDIA LocalSystem Container", r"C:\Program Files\NVIDIA Corporation\NvContainer\nvcontainer.exe", "NVIDIA Corporation", State::On, Some(true)),
        (svc("ClickToRunSvc"), "Microsoft Office Click-to-Run Service", r"C:\Program Files\Common Files\OfficeClickToRun.exe", "Microsoft Corporation", State::On, Some(true)),
    ];
    list.into_iter()
        .map(|(source, name, exe, publisher, state, running)| {
            let known = crate::about::lookup(&[name, crate::about::stem(exe)], exe);
            let missing = name == "OldPrinterTool";
            Item {
                source,
                name: name.into(),
                command: format!("\"{exe}\""),
                exe: exe.into(),
                publisher: publisher.into(),
                about: if missing { "Файл программы не найден: запись осталась от удалённой программы, её можно выключить.".into() } else { known.map(|k| k.0.into()).unwrap_or_default() },
                warning: known.and_then(|k| k.1).map(Into::into),
                state,
                running,
                missing,
                system: false,
                locked: None,
            }
        })
        .chain(sleepers())
        .collect()
}

fn net() -> Source {
    Source::Wake { ids: vec!["net".into()] }
}

fn sleepers() -> Vec<Item> {
    let input = "После запрета эта мышь или клавиатура не разбудит компьютер. Кнопка питания сработает всегда.";
    let kb = Source::Wake { ids: vec!["kb".into()] };
    let task = Source::WakeTask { path: "\\NightBackup".into() };
    vec![
        sleep::entry(net(), "Realtek PCIe GbE Family Controller".into(), sleep::NETWORK, "После запрета компьютер нельзя будет разбудить по сети.", State::Wakes, None),
        sleep::entry(kb, "Клавиатура и мышь: Wireless Receiver".into(), "Мышь, клавиатура или их приёмник.", input, State::Wakes, None),
        sleep::entry(task, "NightBackup".into(), "Задача Планировщика: будит компьютер, чтобы выполниться вовремя.", "После запрета задача выполнится, только если компьютер в это время не спит.", State::Wakes, None),
    ]
}

pub fn sleep() -> Sleep {
    let wake = |days: u64, slept, why: &str, device: Option<&str>| Wake { time: now() - days * 86400 - slept / 3, slept, why: why.into(), device: device.map(Into::into) };
    let card = "Realtek PCIe GbE Family Controller";
    let by_card = format!("устройство: {card}");
    Sleep {
        wakes: vec![wake(0, 27600, "кнопка питания", None), wake(1, 22, &by_card, Some(card)), wake(1, 840, &by_card, Some(card)), wake(2, 10860, "таймер: NightBackup", None), wake(3, 31, &by_card, Some(card)), wake(4, 30200, "Windows не записала причину", None)],
        blockers: Some(vec![Blocker { who: "программа vlc.exe".into(), what: "не даёт погаснуть экрану", reason: "Идёт воспроизведение видео".into() }]),
        idle: Some(1800),
        names: [(net(), vec![card.to_string()])].into(),
        ..Default::default()
    }
}

pub fn records() -> Vec<Record> {
    items()
        .into_iter()
        .filter(|i| i.name == "Steam" || i.name == "Spotify")
        .map(|i| Record { time: now() - 4 * 86400, source: i.source, name: i.name, before: State::On, after: i.state, undone: false })
        .collect()
}

pub fn boots() -> Boots {
    let ms = [(7400, 9300), (7600, 9900), (7500, 9100), (7700, 12800), (7800, 12200), (8200, 13100), (7500, 13000), (8300, 14900)];
    let list = ms.iter().enumerate().map(|(i, &(d, s))| Boot { time: now() - 3600 * 5 - 86400 * i as u64 * 14 / 10, desktop_ms: d, settle_ms: s }).collect();
    let list: Vec<Boot> = list;
    let hit = |boot: usize, name: &str, path: &str, total_ms, extra_ms| Hit { boot: list[boot].time, name: name.into(), path: path.into(), total_ms, extra_ms };
    let hits = vec![
        hit(3, "Steam", r"C:\Program Files (x86)\Steam\steam.exe", 8400, 3100),
        hit(5, "Steam Client WebHelper", r"C:\Program Files (x86)\Steam\bin\steamwebhelper.exe", 4600, 2000),
        hit(0, "Epic Games Launcher", r"C:\Program Files\Epic Games\EpicGamesLauncher.exe", 6200, 2700),
        hit(1, "Epic Games Launcher", r"C:\Program Files\Epic Games\EpicGamesLauncher.exe", 5800, 2300),
        hit(0, "Razer App Engine", r"C:\Program Files\Razer\RazerAppEngine.exe", 3900, 1200),
        hit(2, "Blender", r"C:\Program Files\Blender\blender.exe", 14200, 9000),
    ];
    Boots { list, bios_ms: Some(9600), problem: None, hits }
}
