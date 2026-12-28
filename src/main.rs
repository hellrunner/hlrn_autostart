#![windows_subsystem = "windows"]
mod about;
mod advice;
mod boot;
mod change;
mod demo;
mod model;
mod scan;
mod seen;
mod settings;
mod setup;
mod sleep;
mod slow;
mod text;
mod ui;
mod win;

use change::History;
use model::State;

pub const MIN_WIDTH: f32 = 900.0;

/// Command line, for checks: --list | --slow | --set <place> <name> on|off|later|wake|nowake|<seconds> | --undo-last | --install | --uninstall-quiet keep|restore
/// <place> is a Source variant name: Run, Folder, Task, Service, Wake, WakeTask.
fn cli(args: &[String]) -> Result<String, String> {
    let mut h = History::load()?;
    let (mut items, mut problems) = scan::scan(&h.touched_services());
    let (wake, _, more) = sleep::entries(&h.touched());
    items.extend(wake);
    problems.extend(more);
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--list"] => serde_json::to_string_pretty(&serde_json::json!({ "items": items, "problems": problems })).map_err(|e| e.to_string()),
        ["--slow"] => {
            let b = boot::read();
            Ok(slow::group(&b.hits, &items, &b.list).iter().map(|s| format!("{s:?}\n")).collect())
        }
        ["--set", place, name, to] => {
            let found: Vec<_> = items.iter().filter(|i| i.name == name && format!("{:?}", i.source).starts_with(&format!("{place} "))).collect();
            let [item] = found[..] else { return Err(format!("found {} entries", found.len())) };
            let to = match to {
                "on" => State::On,
                "off" => State::Off,
                "later" => State::Later,
                "wake" => State::Wakes,
                "nowake" => State::NoWake,
                n => State::Delay(n.parse().map_err(|_| "bad state")?),
            };
            h.change(item, to).map(|_| "ok".into())
        }
        ["--install"] => setup::install().map(|p| p.display().to_string()),
        ["--uninstall-quiet", mode @ ("keep" | "restore")] => {
            if mode == "restore" {
                for (item, to) in h.restore_plan(&items) {
                    h.change(&item, to)?;
                }
            }
            setup::uninstall(mode == "restore").map(|_| "ok".into())
        }
        ["--undo-last"] => {
            let i = h.records.iter().rposition(|r| !r.undone).ok_or("nothing to undo")?;
            h.undo(i, &items).map(|_| "ok".into())
        }
        _ => Err("unknown arguments".into()),
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--demo` goes first and may be combined with `--open`
    let demo = args.first().is_some_and(|a| a == "--demo");
    let args = &args[demo as usize..];
    // `--open programs` starts on that tab
    let tab = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--open", "programs"] => Some(model::Tab::Programs),
        ["--open", "tasks"] => Some(model::Tab::Tasks),
        ["--open", "sleep"] => Some(model::Tab::Sleep),
        ["--open", "boot"] => Some(model::Tab::Boot),
        ["--open", "services"] => Some(model::Tab::Services),
        ["--open", "advice"] => Some(model::Tab::Advice),
        ["--open", "settings"] => Some(model::Tab::Settings),
        [] | ["--installed"] | ["--uninstall"] => {
            Some(change::data_dir().map(|d| settings::Settings::load(&d).start_tab).unwrap_or(model::Tab::Advice))
        }
        _ => None,
    };
    let Some(tab) = tab else {
        match cli(args) {
            Ok(s) => println!("{s}"),
            Err(e) => {
                println!("error: {e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    };
    let start = match args.first().map(String::as_str) {
        _ if demo => ui::Start::Demo,
        Some("--installed") => ui::Start::Installed,
        Some("--uninstall") => ui::Start::Uninstall,
        _ => ui::Start::Normal,
    };
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([980.0, 720.0]).with_min_inner_size([MIN_WIDTH, 480.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(ui::icon()),
        ..Default::default()
    };
    let result = eframe::run_native("hlrn_autostart", options, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, tab, start)))));
    if let Err(e) = &result {
        // There is no console, so without this the program would just not appear.
        win::show_error(&format!("Окно не открылось. Скорее всего, нужен свежий драйвер видеокарты (OpenGL 2.0 или новее).\n\n{e}"));
    }
    result
}
