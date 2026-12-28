use crate::advice::{advise_measured, seconds};
use crate::boot::{self, Boots};
use crate::change::History;
use crate::model::*;
use crate::scan;
use crate::seen::{self, Seen};
use crate::settings::Settings;
use crate::setup;
use crate::sleep::{self, Sleep};
use crate::slow::{self, Slow};
use crate::win;
use eframe::egui::{self, Color32, RichText};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{SystemTime, UNIX_EPOCH};

// HLRN brandbook: black, blood red, concrete, dirty white. RED and DIM are lighter than the
// originals (#721919, #77716F) wherever they colour text, to stay readable.
const BLACK: Color32 = Color32::from_rgb(9, 9, 9);
const BLOOD: Color32 = Color32::from_rgb(114, 25, 25);
const RED: Color32 = Color32::from_rgb(214, 62, 58);
const TEXT: Color32 = Color32::from_rgb(208, 199, 189);
const DIM: Color32 = Color32::from_rgb(152, 145, 141);

/// Concrete at the given strength: the layers of the see-through design.
fn veil(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(208, 199, 189, alpha)
}

fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(egui::FontId::new(size, egui::FontFamily::Name("bold".into()))).color(TEXT)
}

fn mono(text: &str, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(egui::FontId::new(size, egui::FontFamily::Name("mono-bold".into()))).color(color)
}

fn seen_file() -> Option<std::path::PathBuf> {
    // Tests must not touch the real list.
    if cfg!(test) { None } else { Some(crate::change::data_dir().ok()?.join("seen.json")) }
}

const ICON: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"));

pub fn icon() -> egui::IconData {
    egui::IconData { rgba: ICON.to_vec(), width: 64, height: 64 }
}

/// Worn-paper texture: specks and cracks, drawn once from a fixed seed.
fn grunge() -> egui::ColorImage {
    const N: usize = 512;
    let mut seed = 0x4853_4C52u32;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 8) as f32 / (1 << 24) as f32
    };
    let mut a = vec![0u8; N * N];
    for _ in 0..9000 {
        let i = (rnd() * (N * N) as f32) as usize % (N * N);
        a[i] = (8.0 + rnd() * 34.0) as u8;
    }
    for _ in 0..7 {
        let (mut x, mut y, mut dir) = (rnd() * N as f32, rnd() * N as f32, rnd() * 6.28);
        for _ in 0..(150.0 + rnd() * 260.0) as usize {
            dir += (rnd() - 0.5) * 0.9;
            x = (x + dir.cos()).rem_euclid(N as f32);
            y = (y + dir.sin()).rem_euclid(N as f32);
            if rnd() > 0.25 {
                a[(y as usize % N) * N + x as usize % N] = (12.0 + rnd() * 30.0) as u8;
            }
        }
    }
    egui::ColorImage::new([N, N], a.into_iter().map(veil).collect())
}

struct Art {
    logo: egui::TextureHandle,
    grunge: egui::TextureHandle,
}

impl Art {
    fn new(ctx: &egui::Context) -> Self {
        let logo = egui::ColorImage::from_rgba_unmultiplied([64, 64], ICON);
        let tile = egui::TextureOptions { wrap_mode: egui::TextureWrapMode::Repeat, ..egui::TextureOptions::LINEAR };
        Self { logo: ctx.load_texture("logo", logo, egui::TextureOptions::LINEAR), grunge: ctx.load_texture("grunge", grunge(), tile) }
    }
}

fn setup_style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    let mut fonts = egui::FontDefinitions::default();
    let fallback = fonts.families[&egui::FontFamily::Proportional].clone();
    let dir = std::env::var("SystemRoot").unwrap_or_default();
    let mut load = |file: &str, key: &str| -> Vec<String> {
        let mut family = fallback.clone();
        if let Ok(bytes) = std::fs::read(format!(r"{dir}\Fonts\{file}")) {
            let mut data = egui::FontData::from_owned(bytes);
            if key == "bahnschrift" {
                data.tweak.y_offset_factor = 0.08; // its letters sit too high
            }
            fonts.font_data.insert(key.into(), data.into());
            family.insert(0, key.into());
        }
        family
    };
    // Bahnschrift is the industrial face closest to the brandbook; it ships with Windows 10 and 11.
    let regular = load("bahnschrift.ttf", "bahnschrift");
    let semibold = regular.clone();
    let mono = load("consolab.ttf", "consolas-bold");
    fonts.families.insert(egui::FontFamily::Proportional, regular);
    fonts.families.insert(egui::FontFamily::Name("bold".into()), semibold);
    fonts.families.insert(egui::FontFamily::Name("mono-bold".into()), mono);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        for (kind, size) in [(egui::TextStyle::Body, 14.5), (egui::TextStyle::Button, 14.0), (egui::TextStyle::Small, 12.0), (egui::TextStyle::Heading, 24.0)] {
            s.text_styles.insert(kind, egui::FontId::proportional(size));
        }
        s.spacing.item_spacing = egui::vec2(8.0, 7.0);
        s.spacing.button_padding = egui::vec2(13.0, 6.0);
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.interaction.selectable_labels = false;
        let v = &mut s.visuals;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = Color32::from_rgb(18, 16, 16);
        v.window_stroke = egui::Stroke::new(1.0, BLOOD);
        v.window_corner_radius = egui::CornerRadius::same(2);
        v.extreme_bg_color = Color32::from_black_alpha(90);
        v.selection.bg_fill = BLOOD;
        v.selection.stroke = egui::Stroke::new(1.0, Color32::from_rgb(240, 232, 224));
        v.weak_text_color = Some(DIM);
        let w = &mut v.widgets;
        for (style, fill, text) in [(&mut w.noninteractive, 0, TEXT), (&mut w.inactive, 18, TEXT), (&mut w.hovered, 38, Color32::WHITE), (&mut w.active, 56, Color32::WHITE), (&mut w.open, 38, Color32::WHITE)] {
            style.corner_radius = egui::CornerRadius::same(2);
            style.bg_fill = veil(fill);
            style.weak_bg_fill = veil(fill);
            style.bg_stroke = egui::Stroke::NONE;
            style.fg_stroke = egui::Stroke::new(1.2, text);
            style.expansion = 0.0;
        }
        w.noninteractive.bg_stroke = egui::Stroke::new(1.0, veil(22));
    });
}

/// Entry name with the brandbook's red cross in front.
fn plus(name: &str) -> egui::text::LayoutJob {
    let font = egui::FontId::new(16.5, egui::FontFamily::Name("bold".into()));
    let mut job = egui::text::LayoutJob::default();
    job.append("+", 0.0, egui::TextFormat::simple(font.clone(), RED));
    job.append(name, 9.0, egui::TextFormat::simple(font, TEXT));
    job
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(veil(10)).stroke(egui::Stroke::new(1.0, veil(26))).corner_radius(2).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

/// Pill with a tinted background, for the state of an entry.
fn badge(ui: &mut egui::Ui, text: String, color: Color32) {
    egui::Frame::new().stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.55))).corner_radius(1).inner_margin(egui::Margin::symmetric(7, 1)).show(ui, |ui| {
        ui.label(RichText::new(text).size(12.0).color(color));
    });
}

#[derive(Clone, Copy)]
enum Sign {
    Close,
    Maximize,
    Minimize,
}

fn window_button(ui: &mut egui::Ui, sign: Sign) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(36.0, 28.0), egui::Sense::click());
    let p = ui.painter();
    if r.hovered() {
        p.rect_filled(rect, 2.0, if matches!(sign, Sign::Close) { Color32::from_rgb(160, 32, 32) } else { veil(34) });
    }
    let (c, line) = (rect.center(), egui::Stroke::new(1.3, TEXT));
    let d = 4.5;
    match sign {
        Sign::Close => {
            p.line_segment([c - egui::vec2(d, d), c + egui::vec2(d, d)], line);
            p.line_segment([c + egui::vec2(-d, d), c + egui::vec2(d, -d)], line);
        }
        Sign::Maximize => {
            p.rect_stroke(egui::Rect::from_center_size(c, egui::vec2(9.0, 9.0)), 2.0, line, egui::StrokeKind::Middle);
        }
        Sign::Minimize => {
            p.line_segment([c - egui::vec2(d, 0.0), c + egui::vec2(d, 0.0)], line);
        }
    }
    r.clicked()
}

/// The window has no system frame, so its edges are resized here.
fn resize_edges(ctx: &egui::Context, rect: egui::Rect) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    const EDGE: f32 = 6.0;
    let (pos, pressed) = ctx.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed()));
    let Some(p) = pos.filter(|p| rect.contains(*p)) else { return };
    let (l, r) = (p.x < rect.left() + EDGE, p.x > rect.right() - EDGE);
    let (t, b) = (p.y < rect.top() + EDGE, p.y > rect.bottom() - EDGE);
    let (dir, cursor) = match (l, r, t, b) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNwSe),
        (_, true, _, true) => (D::SouthEast, C::ResizeNwSe),
        (_, true, true, _) => (D::NorthEast, C::ResizeNeSw),
        (true, _, _, true) => (D::SouthWest, C::ResizeNeSw),
        (true, ..) => (D::West, C::ResizeHorizontal),
        (_, true, ..) => (D::East, C::ResizeHorizontal),
        (_, _, true, _) => (D::North, C::ResizeVertical),
        (.., true) => (D::South, C::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

type Scan = (Vec<Item>, Vec<String>, Boots, Sleep);

pub struct App {
    history: Result<History, String>,
    items: Vec<Item>,
    problems: Vec<String>,
    loading: Option<Receiver<Scan>>,
    boots: Boots,
    sleep: Sleep,
    slow: Vec<Slow>,
    confirm_restart: bool,
    confirm_uninstall: bool,
    installed: bool,
    /// None until the first scan.
    seen: Option<Seen>,
    tab: Tab,
    search: String,
    delays: HashMap<Source, u32>,
    confirm: Option<(Item, State)>,
    message: Option<(bool, String)>,
    admin: bool,
    demo: bool,
    settings: Settings,
    saved: Settings,
    confirm_restore: bool,
    art: Art,
}

pub enum Start {
    Normal,
    Installed,
    Uninstall,
    Demo,
}

enum Action {
    Set(Item, State),
    SetAll(Vec<(Item, State)>),
    Undo(usize),
    Restart,
    Install,
    /// true: put startup back the way it was first.
    Uninstall(bool),
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, tab: Tab, start: Start) -> Self {
        let ctx = &cc.egui_ctx;
        setup_style(ctx);
        let demo = matches!(start, Start::Demo);
        let settings = if demo { Settings::default() } else { crate::change::data_dir().map(|d| Settings::load(&d)).unwrap_or_default() };
        let mut app = Self {
            history: if demo { Ok(History::in_memory(crate::demo::records())) } else { History::load() },
            items: vec![],
            problems: vec![],
            loading: None,
            boots: Boots::default(),
            sleep: Sleep::default(),
            slow: vec![],
            confirm_restart: false,
            confirm_uninstall: matches!(start, Start::Uninstall),
            installed: setup::is_installed(),
            seen: None,
            tab,
            search: String::new(),
            delays: HashMap::new(),
            confirm: None,
            message: matches!(start, Start::Installed).then(|| (true, "Установлено. Ярлык hlrn_autostart есть в меню Пуск, портативный файл можно удалить.".into())),
            admin: win::is_admin(),
            demo,
            saved: settings.clone(),
            settings,
            confirm_restore: false,
            art: Art::new(ctx),
        };
        app.refresh(ctx);
        app
    }

    /// Scan in the background so the window never freezes.
    fn refresh(&mut self, ctx: &egui::Context) {
        let touched = self.history.as_ref().map(|h| h.touched_services()).unwrap_or_default();
        let all_touched = self.history.as_ref().map(|h| h.touched()).unwrap_or_default();
        let (tx, rx) = channel();
        let demo = self.demo;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if demo {
                let _ = tx.send((crate::demo::items(), vec![], crate::demo::boots(), crate::demo::sleep()));
                ctx.request_repaint();
                return;
            }
            let boots = std::thread::spawn(boot::read);
            let sleep = std::thread::spawn(sleep::read);
            let wake = std::thread::spawn(move || sleep::entries(&all_touched));
            let (mut items, mut problems) = scan::scan(&touched);
            let mut sleep = sleep.join().unwrap_or_default();
            if let Ok((more, names, trouble)) = wake.join() {
                items.extend(more);
                problems.extend(trouble);
                sleep.names = names;
            }
            let _ = tx.send((items, problems, boots.join().unwrap_or_default(), sleep));
            ctx.request_repaint();
        });
        self.loading = Some(rx);
    }

    fn run(&mut self, action: Action, ctx: &egui::Context) {
        if self.demo {
            self.message = Some((true, "Это демо: на компьютере ничего не меняется.".into()));
            return;
        }
        // These two end this window when they succeed.
        let ending = match action {
            Action::Install => Some(setup::install().and_then(|exe| setup::launch(&exe))),
            Action::Uninstall(restore) => Some(self.uninstall(restore)),
            _ => None,
        };
        if let Some(result) = ending {
            match result {
                Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Err(e) => {
                    self.message = Some((false, e));
                    self.refresh(ctx);
                }
            }
            return;
        }
        let result = match &mut self.history {
            Err(e) => Err(format!("Изменения запрещены: без истории их нельзя отменить. {e}")),
            Ok(h) => match action {
                Action::Set(item, to) => h.change(&item, to).map(|_| format!("{}: {}.{}", item.name, to.label(), when(&[&item]))),
                Action::SetAll(list) => {
                    let total = list.len();
                    let bad: Vec<String> = list.iter().filter_map(|(i, to)| h.change(i, *to).err().map(|e| format!("{}: {e}", i.name))).collect();
                    if bad.is_empty() {
                        Ok(format!("Готово, изменено: {total}.{}", when(&list.iter().map(|x| &x.0).collect::<Vec<_>>())))
                    } else {
                        Err(format!("Изменено {} из {total}. Не вышло: {}", total - bad.len(), bad.join("; ")))
                    }
                }
                Action::Install | Action::Uninstall(_) => unreachable!(),
                Action::Restart => boot::restart().map(|_| "Перезагружаю.".to_string()),
                Action::Undo(i) => h.undo(i, &self.items).map(|_| "Изменение отменено.".to_string()),
            },
        };
        self.message = Some(match result {
            Ok(m) => (true, m),
            Err(e) => (false, e),
        });
        self.delays.clear();
        self.refresh(ctx);
    }

    fn update_seen(&mut self) {
        if self.demo {
            let mut s = Seen::default();
            s.accept(&self.items.iter().filter(|i| i.name != "RazerAppEngine").cloned().collect::<Vec<_>>(), true);
            self.seen = Some(s);
            return;
        }
        let Some(path) = seen_file() else { return };
        let old = Seen::load(&path);
        let now = seen::update(old.clone(), &self.items, self.admin, self.problems.is_empty());
        if old.as_ref() != Some(&now) {
            now.save(&path);
        }
        self.seen = Some(now);
    }

    fn advice(&self, i: &Item) -> Option<(State, String)> {
        if self.own_delay(i) && !i.missing {
            return None;
        }
        if i.source.tab() == Tab::Sleep {
            return self.sleep.advise(i);
        }
        advise_measured(i, self.slow.iter().find(|s| s.source.as_ref() == Some(&i.source)))
    }

    /// The user picked this delay, so there is nothing to argue about. Programs only get a delay through
    /// this app; a task may have come with one, so for tasks the history has to confirm it.
    fn own_delay(&self, i: &Item) -> bool {
        let State::Delay(_) = i.state else { return false };
        !matches!(i.source, Source::Task { .. })
            || self.history.as_ref().is_ok_and(|h| h.records.iter().rfind(|r| r.source == i.source && !r.undone).is_some_and(|r| r.after == i.state))
    }

    fn is_new(&self, i: &Item) -> bool {
        self.settings.mark_new && self.seen.as_ref().is_some_and(|s| s.is_new(i))
    }

    fn news(&mut self, ui: &mut egui::Ui) {
        let new: Vec<&str> = self.items.iter().filter(|i| self.is_new(i)).map(|i| i.name.as_str()).collect();
        if new.is_empty() {
            return;
        }
        let text = format!("Новое в автозапуске ({}): {}", new.len(), new.join(", "));
        let mut accept = false;
        egui::Frame::new().fill(BLOOD.gamma_multiply(0.45)).stroke(egui::Stroke::new(1.0, BLOOD)).corner_radius(2).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width() - 110.0);
                    ui.add(egui::Label::new(&text).truncate()).on_hover_text(&text);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| accept = ui.button("Понятно").clicked());
            });
        });
        if accept && let Some(s) = &mut self.seen {
            s.accept(&self.items, self.admin);
            if !self.demo && let Some(p) = seen_file() {
                s.save(&p);
            }
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let bar = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), 40.0));
        let drag = ui.interact(bar, ui.scope_id().with("title"), egui::Sense::click_and_drag());
        let send = |ui: &egui::Ui, c| ui.ctx().send_viewport_cmd(c);
        if drag.double_clicked() {
            send(ui, egui::ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            send(ui, egui::ViewportCommand::StartDrag);
        }
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.art.logo).fit_to_exact_size(egui::vec2(34.0, 34.0)));
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.label(mono("hlrn_", 25.0, RED));
            ui.label(mono("autostart", 25.0, TEXT));
            ui.add_space(12.0);
            if self.loading.is_some() {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if window_button(ui, Sign::Close) {
                    send(ui, egui::ViewportCommand::Close);
                }
                if window_button(ui, Sign::Maximize) {
                    send(ui, egui::ViewportCommand::Maximized(!maximized));
                }
                if window_button(ui, Sign::Minimize) {
                    send(ui, egui::ViewportCommand::Minimized(true));
                }
                ui.add_space(14.0);
                if ui.selectable_label(self.tab == Tab::Settings, "Настройки").clicked() {
                    self.tab = Tab::Settings;
                }
            });
        });
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        self.title_bar(ui);
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            let count = |tab| self.items.iter().filter(|i| i.source.tab() == tab && (self.settings.show_system || !i.system)).count();
            let tabs = [
                (Tab::Advice, format!("СОВЕТЫ ({})", self.items.iter().filter(|i| self.advice(i).is_some()).count())),
                (Tab::Programs, format!("ПРОГРАММЫ ({})", count(Tab::Programs))),
                (Tab::Tasks, format!("ЗАДАЧИ ({})", count(Tab::Tasks))),
                (Tab::Services, format!("СЛУЖБЫ ({})", count(Tab::Services))),
                (Tab::Boot, "ВРЕМЯ ЗАГРУЗКИ".into()),
                (Tab::Sleep, "СОН".into()),
                (Tab::History, "ИСТОРИЯ".into()),
            ];
            egui::Frame::new().stroke(egui::Stroke::new(1.0, veil(26))).corner_radius(2).inner_margin(3).show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (tab, title) in tabs {
                    ui.selectable_value(&mut self.tab, tab, title);
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Обновить").clicked() {
                    if !self.demo {
                        self.history = History::load();
                    }
                    self.message = None;
                    self.refresh(ui.ctx());
                }
            });
        });
        if !matches!(self.tab, Tab::History | Tab::Advice | Tab::Boot | Tab::Sleep | Tab::Settings) {
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Поиск").desired_width(260.0).margin(egui::Margin::symmetric(10, 6)));
                ui.checkbox(&mut self.settings.show_system, "Показать системные");
            });
        }
        if !self.admin {
            ui.horizontal(|ui| {
                ui.colored_label(RED, "Без прав администратора видно не всё и часть изменений не сработает.");
                if ui.button("Перезапустить с правами").clicked() && win::relaunch_as_admin() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        }
        for p in &self.problems {
            ui.colored_label(RED, p);
        }
        if let Err(e) = &self.history {
            ui.colored_label(RED, e);
        }
        self.news(ui);
        if let Some((ok, m)) = &self.message {
            ui.horizontal(|ui| {
                ui.colored_label(RED, if *ok { "+" } else { "!" });
                ui.colored_label(if *ok { TEXT } else { RED }, m);
            });
        }
        ui.add_space(6.0);
    }

    fn row(&mut self, ui: &mut egui::Ui, item: &Item) -> Option<State> {
        let mut to = None;
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let color = match item.state {
                    State::On => RED,
                    State::Off => DIM,
                    _ => TEXT,
                };
                // Leave room for the badge and the buttons: some names are very long.
                let taken = if item.locked.is_some() { 640.0 } else if item.running.is_some() { 680.0 } else { 460.0 };
                let room = (ui.available_width() - taken).max(110.0);
                ui.scope(|ui| {
                    ui.set_max_width(room);
                    ui.add(egui::Label::new(plus(&item.name)).truncate()).on_hover_text(&item.name);
                });
                badge(ui, item.state.label(), color);
                if self.is_new(item) {
                    badge(ui, "новое".into(), RED);
                }
                match item.running {
                    Some(true) => { ui.weak("работает сейчас"); }
                    Some(false) => { ui.weak("сейчас остановлена"); }
                    None => {}
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(why) = &item.locked {
                        ui.weak(why);
                    } else {
                        egui::Frame::new().fill(Color32::from_black_alpha(60)).stroke(egui::Stroke::new(1.0, veil(20))).corner_radius(2).inner_margin(3).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            to = self.controls(ui, item);
                        });
                    }
                });
            });
            if !item.about.is_empty() {
                ui.label(&item.about);
            }
            if let Some(w) = &item.warning {
                ui.colored_label(RED, w);
            }
            let maker = if item.publisher.is_empty() { "издатель не указан" } else { &item.publisher };
            ui.add(egui::Label::new(RichText::new(format!("{maker} · {} · {}", item.source.place(), item.command)).small().weak()).truncate())
                .on_hover_text(&item.command);
        });
        to
    }

    /// Buttons at the right of a row; laid out right to left.
    fn controls(&mut self, ui: &mut egui::Ui, item: &Item) -> Option<State> {
        let mut to = None;
        let service = matches!(item.source, Source::Service { .. });
        let mut pick = |ui: &mut egui::Ui, selected: bool, text: &str, state: State| {
            if ui.selectable_label(selected, text).clicked() && !selected {
                to = Some(state);
            }
        };
        pick(ui, item.state == State::Off, if service { "Вручную" } else { "Выкл" }, State::Off);
        if service {
            pick(ui, item.state == State::Later, "Отложенно (~2 мин)", State::Later);
        }
        if item.source.can_delay() {
            let current = if let State::Delay(s) = item.state { Some(s) } else { None };
            let mut secs = self.delays.get(&item.source).copied().or(current).unwrap_or(self.settings.delay);
            if ui.add(egui::DragValue::new(&mut secs).range(1..=3600).suffix(" с")).on_hover_text("Потяни мышью или нажми и впиши секунды").changed() {
                self.delays.insert(item.source.clone(), secs);
            }
            let selected = current == Some(secs);
            pick(ui, selected, if current.is_some() && !selected { "Сохранить" } else { "Через" }, State::Delay(secs));
        }
        pick(ui, item.state == State::On, "Сразу", State::On);
        to
    }

    fn advice_tab(&self, ui: &mut egui::Ui) -> Option<Action> {
        let list: Vec<_> = self.items.iter().filter_map(|i| self.advice(i).map(|(to, why)| (i, to, why))).collect();
        if list.is_empty() {
            if self.loading.is_none() {
                ui.label("Всё в порядке: отключать больше нечего.");
            }
            return None;
        }
        let mut act = None;
        ui.horizontal(|ui| {
            ui.weak("Это можно отключить или отложить. Любой шаг отменяется в Истории.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new(format!("Сделать всё ({})", list.len())).color(Color32::WHITE)).fill(BLOOD)).clicked() {
                    act = Some(Action::SetAll(list.iter().map(|(i, to, _)| ((*i).clone(), *to)).collect()));
                }
            });
        });
        for (item, to, why) in list {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 130.0);
                        ui.add(egui::Label::new(plus(&item.name)).truncate());
                        ui.label(why);
                        if let (Some(w), false, State::Off) = (&item.warning, item.missing, if to == State::NoWake { State::Off } else { to }) {
                            ui.colored_label(RED, w);
                        }
                        ui.label(RichText::new(format!("{} · сейчас: {}", item.source.place(), item.state.label())).small().color(DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let text = match to {
                            State::Off if matches!(item.source, Source::Service { .. }) => "Вручную".to_string(),
                            State::Off => "Выключить".into(),
                            State::NoWake => "Не будить".into(),
                            State::Delay(s) => format!("Через {s} с"),
                            _ => "Отложить".into(),
                        };
                        if ui.button(text).clicked() {
                            act = Some(Action::Set(item.clone(), to));
                        }
                    });
                });
            });
        }
        act
    }

    fn history_tab(&self, ui: &mut egui::Ui) -> Option<usize> {
        let mut undo = None;
        let Ok(h) = &self.history else { return None };
        if h.records.is_empty() {
            ui.weak("Пока ничего не менялось. Каждое изменение появится здесь, и его можно будет отменить.");
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        for (i, r) in h.records.iter().enumerate().rev() {
            ui.horizontal(|ui| {
                ui.add(egui::Label::new(bold(&r.name, 14.5)).truncate());
                ui.label(format!("{} -> {}", r.before.label(), r.after.label()));
                ui.weak(ago(now.saturating_sub(r.time)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if r.undone {
                        ui.weak("отменено");
                    } else if ui.button(format!("Вернуть: {}", r.before.label())).clicked() {
                        undo = Some(i);
                    }
                });
            });
            ui.separator();
        }
        undo
    }

    /// Programs Windows blamed for a slow start.
    fn slow_card(&self, ui: &mut egui::Ui, now: u64) -> Option<(Item, State)> {
        let mut act = None;
        let shown: Vec<&Slow> = self.slow.iter().filter(|s| !s.windows || self.settings.show_system).collect();
        card(ui, |ui| {
            ui.label(bold("КТО ТОРМОЗИТ", 16.0).color(RED));
            if shown.is_empty() {
                ui.label("Windows не отметила ни одной медленной программы. Она записывает только те, что запускались заметно дольше обычного.");
            }
            let mut outside = false;
            for s in shown {
                let item = s.source.as_ref().and_then(|src| self.items.iter().find(|i| i.source == *src));
                if item.is_none() && !s.windows && !outside {
                    outside = true;
                    ui.add_space(4.0);
                    ui.label(RichText::new("Нет в автозапуске, но мешали старту. Скорее всего, их открыли сразу после входа.").small().color(DIM));
                }
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 150.0);
                        ui.add(egui::Label::new(plus(&s.name)).truncate()).on_hover_text(&s.path);
                        ui.label(RichText::new(format!(
                            "запускается {}, на {} дольше обычного · загрузок: {} из {} · последний раз {}",
                            seconds(s.total_ms), seconds(s.extra_ms), s.boots, self.boots.list.len(), ago(now.saturating_sub(s.last))
                        )).size(13.0).color(DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match item {
                        _ if s.windows => {
                            ui.weak("часть Windows");
                        }
                        Some(i) if i.state == State::On && i.warning.is_some() => {
                            ui.weak("лучше не трогать").on_hover_text(i.warning.as_deref().unwrap_or_default());
                        }
                        Some(i) if i.locked.is_none() && i.state == State::On => {
                            let to = if i.source.can_delay() { State::Delay(self.settings.delay) } else { State::Later };
                            if ui.button("Отложить").on_hover_text(format!("Запускать {}", to.label())).clicked() {
                                act = Some((i.clone(), to));
                            }
                        }
                        Some(i) if i.state != State::On => {
                            ui.weak(format!("уже {}", i.state.label()));
                        }
                        _ => {}
                    });
                });
            }
        });
        act
    }

    fn boot_tab(&mut self, ui: &mut egui::Ui) -> Option<(Item, State)> {
        if let Some(p) = &self.boots.problem {
            ui.colored_label(RED, p);
            return None;
        }
        let Some(last) = self.boots.list.first().copied() else {
            if self.loading.is_none() {
                ui.label("Windows ещё не записала ни одной загрузки. Перезагрузи компьютер и загляни сюда через пару минут.");
            }
            return None;
        };
        let changes: Vec<u64> = self.history.iter().flat_map(|h| &h.records).filter(|r| !r.undone).map(|r| r.time).collect();
        let cmp = boot::compare(&self.boots.list, &changes);
        card(ui, |ui| {
            ui.horizontal(|ui| {
                let mut big = |title: &str, value: String, note: String, color| {
                    ui.vertical(|ui| {
                        ui.set_width(210.0);
                        ui.label(RichText::new(title).size(13.0).color(DIM));
                        ui.label(mono(&value, 30.0, color));
                        ui.label(RichText::new(note).small().color(DIM));
                    });
                };
                match &cmp {
                    None => big("СЕЙЧАС", seconds(last.total()), "изменений пока не было".into(), TEXT),
                    Some(c) => {
                        let show = |b: Option<boot::Boot>| b.map_or("-".to_string(), |b| seconds(b.total()));
                        big("ДО", show(c.before), format!("загрузок: {}", c.before_n), TEXT);
                        big("ПОСЛЕ", show(c.after), format!("загрузок: {}", c.after_n), RED);
                        if let (Some(a), Some(b)) = (c.before, c.after) {
                            let diff = a.total() as i64 - b.total() as i64;
                            let sign = if diff >= 0 { "-" } else { "+" };
                            big("РАЗНИЦА", format!("{sign}{}", seconds(diff.unsigned_abs() as u32)), match diff {
                                1000.. => "стало быстрее",
                                ..=-1000 => "стало медленнее",
                                _ => "в пределах погрешности",
                            }.into(), TEXT);
                        }
                    }
                }
            });
            if let Some(c) = &cmp {
                if c.after_n == 0 {
                    ui.label("После изменений перезагрузки ещё не было. Перезагрузи и загляни сюда через пару минут.");
                } else if c.after_n < 3 {
                    ui.label("Время от раза к разу немного гуляет: точнее станет после 3 перезагрузок.");
                }
            }
            if ui.button("Перезагрузить и замерить").clicked() {
                self.confirm_restart = true;
            }
        });
        if let Some(ms) = self.boots.bios_ms {
            ui.weak(format!("До Windows, BIOS: {} при последнем включении. От автозапуска не зависит, меняется в настройках BIOS.", seconds(ms)));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let act = self.slow_card(ui, now);
        let (first, latest) = (changes.iter().min().copied(), changes.iter().max().copied());
        egui::Grid::new("boots").num_columns(5).spacing([34.0, 8.0]).show(ui, |ui| {
            for t in ["Когда", "Всего", "До рабочего стола", "Догрузка программ", ""] {
                ui.label(RichText::new(t).small().color(DIM));
            }
            ui.end_row();
            for b in &self.boots.list {
                ui.label(ago(now.saturating_sub(b.time)));
                ui.label(bold(seconds(b.total()), 14.5));
                ui.label(seconds(b.desktop_ms));
                ui.label(seconds(b.settle_ms));
                let mark = match (first, latest) {
                    (_, Some(l)) if b.time > l => "после",
                    (Some(f), _) if b.time > f => "между изменениями",
                    _ => "",
                };
                ui.colored_label(RED, mark);
                ui.end_row();
            }
        });
        act
    }

    fn sleep_tab(&self, ui: &mut egui::Ui) -> Option<(Item, State)> {
        if self.loading.is_some() {
            return None;
        }
        let s = &self.sleep;
        let title = |ui: &mut egui::Ui, t: &str| ui.label(bold(t, 16.0).color(RED));
        card(ui, |ui| {
            title(ui, "КТО НЕ ДАЁТ УСНУТЬ");
            let idle = |secs: u32| if secs == 0 { "никогда".to_string() } else { format!("через {} без дела", sleep::length(secs as u64)) };
            match (s.idle, s.idle_battery) {
                (Some(0), None) => {
                    ui.label("Сам компьютер не засыпает: так стоит в настройках Windows. Это \"Параметры\" - \"Система\" - \"Питание\".");
                }
                (Some(ac), None) => {
                    ui.label(format!("Компьютер засыпает сам {}.", idle(ac)));
                }
                (Some(ac), Some(dc)) => {
                    ui.label(format!("Компьютер засыпает сам. От сети: {}. От батареи: {}.", idle(ac), idle(dc)));
                }
                _ => {}
            }
            match &s.blockers {
                None => {
                    ui.colored_label(RED, "Кто мешает прямо сейчас, видно только с правами администратора.");
                }
                Some(b) if b.is_empty() => {
                    ui.label("Сейчас ни одна программа не мешает.");
                }
                Some(list) => {
                    for b in list {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(plus(&b.who));
                            ui.label(b.what);
                            if !b.reason.is_empty() {
                                ui.weak(&b.reason);
                            }
                        });
                    }
                }
            }
        });
        let mut act = None;
        card(ui, |ui| {
            title(ui, "КТО МОЖЕТ РАЗБУДИТЬ");
            let list: Vec<&Item> = self.items.iter().filter(|i| i.source.tab() == Tab::Sleep).collect();
            if list.is_empty() {
                ui.label("Ни одно устройство и ни одна задача будить компьютер не могут.");
            }
            for i in list {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width() - 190.0);
                        ui.add(egui::Label::new(plus(&i.name)).truncate()).on_hover_text(&i.name);
                        let n = s.woke(&i.source);
                        let woke = if n > 0 { format!(" Пробуждений: {n} из {}.", s.wakes.len()) } else { String::new() };
                        ui.label(RichText::new(format!("{}{woke}", i.about)).size(13.0).color(DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match (&i.locked, i.state) {
                        (Some(why), _) => {
                            ui.add(egui::Label::new(RichText::new(why).weak()).wrap());
                        }
                        (None, State::NoWake) => {
                            if ui.button("Разрешить будить").on_hover_text("Сейчас не будит").clicked() {
                                act = Some((i.clone(), State::Wakes));
                            }
                        }
                        _ => {
                            if ui.button("Запретить будить").on_hover_text(i.warning.as_deref().unwrap_or_default()).clicked() {
                                act = Some((i.clone(), State::NoWake));
                            }
                        }
                    });
                });
            }
            for t in &s.timers {
                ui.label(t);
            }
        });
        card(ui, |ui| {
            title(ui, "КТО БУДИЛ");
            if let Some(p) = &s.problem {
                ui.colored_label(RED, p);
            } else if s.wakes.is_empty() {
                ui.label("В журнале Windows пробуждений нет.");
            }
            if s.modern {
                ui.weak("У этого компьютера современный режим ожидания: в нём Windows записывает не все пробуждения.");
            }
            egui::Grid::new("wakes").num_columns(3).spacing([28.0, 7.0]).show(ui, |ui| {
                for w in s.wakes.iter().take(15) {
                    ui.label(bold(win::local_time(w.time), 14.5));
                    ui.label(format!("проспал {}", sleep::length(w.slept)));
                    ui.label(&w.why);
                    ui.end_row();
                }
            });
        });
        act
    }

    fn settings_tab(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut act = None;
        let title = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t).font(egui::FontId::new(16.0, egui::FontFamily::Name("bold".into()))).color(RED));
        };
        // One line: name on the left, control on the right.
        fn line(ui: &mut egui::Ui, name: &str, control: impl FnOnce(&mut egui::Ui)) {
            ui.horizontal(|ui| {
                ui.label(name);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
            });
        }
        card(ui, |ui| {
            title(ui, "ПРОГРАММА");
            ui.label(if self.installed {
                "Установлена на этот компьютер. При удалении спрошу, что делать с автозапуском."
            } else {
                "Сейчас это портативная версия: один файл без установки. Можно установить её на компьютер: появится ярлык в меню Пуск, история и настройки перенесутся."
            });
            if self.installed {
                if ui.button("Удалить программу").clicked() {
                    self.confirm_uninstall = true;
                }
            } else if ui.add(egui::Button::new(RichText::new("Установить программу").color(Color32::WHITE)).fill(BLOOD)).clicked() {
                act = Some(Action::Install);
            }
            ui.label(RichText::new(format!("hlrn_autostart {}", env!("CARGO_PKG_VERSION"))).small().color(DIM));
        });
        let s = &mut self.settings;
        card(ui, |ui| {
            title(ui, "ВНЕШНИЙ ВИД");
            line(ui, "Прозрачность окна", |ui| {
                let mut clear = 100 - s.opacity;
                ui.label(format!("{clear}%"));
                ui.spacing_mut().slider_width = 180.0;
                ui.add(egui::Slider::new(&mut clear, 0..=70).show_value(false));
                s.opacity = 100 - clear;
            });
            line(ui, "Потёртости и трещины на фоне", |ui| {
                ui.checkbox(&mut s.texture, "");
            });
        });
        card(ui, |ui| {
            title(ui, "ПОВЕДЕНИЕ");
            line(ui, "Какую вкладку открывать при запуске", |ui| {
                // Right to left, so listed backwards.
                for (tab, name) in [(Tab::Sleep, "Сон"), (Tab::Boot, "Время загрузки"), (Tab::Services, "Службы"), (Tab::Tasks, "Задачи"), (Tab::Programs, "Программы"), (Tab::Advice, "Советы")] {
                    ui.selectable_value(&mut s.start_tab, tab, name);
                }
            });
            line(ui, "Задержка, которую предлагать по умолчанию", |ui| {
                ui.add(egui::DragValue::new(&mut s.delay).range(1..=3600).suffix(" с")).on_hover_text("Потяни мышью или нажми и впиши секунды");
            });
            line(ui, "Отмечать новое в автозапуске", |ui| {
                ui.checkbox(&mut s.mark_new, "");
            });
            line(ui, "Показывать системные записи", |ui| {
                ui.checkbox(&mut s.show_system, "");
            });
        });
        card(ui, |ui| {
            title(ui, "ДАННЫЕ");
            line(ui, "Отменить все изменения и вернуть автозапуск как было", |ui| {
                let any = self.history.as_ref().is_ok_and(|h| !h.restore_plan(&self.items).is_empty());
                if ui.add_enabled(any, egui::Button::new("Вернуть как было")).clicked() {
                    self.confirm_restore = true;
                }
            });
            line(ui, "Папка с историей и настройками", |ui| {
                if ui.button("Открыть папку").clicked() && let Ok(d) = crate::change::data_dir() {
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::process::Command::new("explorer").arg(d).spawn();
                }
            });
        });
        act
    }

    fn restore_window(&mut self, ctx: &egui::Context) -> Option<Action> {
        if !self.confirm_restore {
            return None;
        }
        let plan = self.history.as_ref().map(|h| h.restore_plan(&self.items)).unwrap_or_default();
        let mut act = None;
        egui::Window::new("Вернуть автозапуск как было?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(480.0);
            for (i, to) in &plan {
                ui.add(egui::Label::new(format!("{}: {}", i.name, to.label())).truncate());
            }
            ui.horizontal(|ui| {
                if ui.button("Отмена").clicked() {
                    self.confirm_restore = false;
                }
                if ui.button(format!("Вернуть ({})", plan.len())).clicked() {
                    self.confirm_restore = false;
                    act = Some(Action::SetAll(plan.clone()));
                }
            });
        });
        act
    }

    fn uninstall_window(&mut self, ctx: &egui::Context) -> Option<Action> {
        if !self.confirm_uninstall {
            return None;
        }
        let mut act = None;
        egui::Window::new("Удалить hlrn_autostart?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(520.0);
            ui.label("Что сделать с автозапуском? Отложенные программы запускает сама Windows, они будут работать и без этой программы.");
            ui.add_enabled_ui(self.loading.is_none(), |ui| {
                if ui.button("Удалить и вернуть автозапуск как было").clicked() {
                    act = Some(Action::Uninstall(true));
                }
                if ui.button("Удалить, мои настройки оставить").clicked() {
                    act = Some(Action::Uninstall(false));
                }
            });
            if ui.button("Отмена").clicked() {
                self.confirm_uninstall = false;
            }
        });
        if act.is_some() {
            self.confirm_uninstall = false;
        }
        act
    }

    fn uninstall(&mut self, restore: bool) -> Result<(), String> {
        if restore {
            let h = self.history.as_mut().map_err(|e| e.clone())?;
            for (item, to) in h.restore_plan(&self.items) {
                h.change(&item, to).map_err(|e| format!("Программа не удалена: не вышло вернуть {}. {e}", item.name))?;
            }
        }
        setup::uninstall(restore)
    }

    fn restart_window(&mut self, ctx: &egui::Context) -> Option<Action> {
        if !self.confirm_restart {
            return None;
        }
        let mut act = None;
        egui::Window::new("Перезагрузить компьютер?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label("Сохрани открытые файлы. Время появится здесь примерно через 2 минуты после включения.");
            ui.horizontal(|ui| {
                if ui.button("Не сейчас").clicked() {
                    self.confirm_restart = false;
                }
                if ui.button("Перезагрузить").clicked() {
                    self.confirm_restart = false;
                    act = Some(Action::Restart);
                }
            });
        });
        act
    }

    fn confirm_window(&mut self, ctx: &egui::Context) -> Option<Action> {
        let (item, to) = self.confirm.clone()?;
        let mut act = None;
        egui::Window::new("Точно изменить?").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(RichText::new(format!("{}: {}", item.name, to.label())).strong());
            ui.colored_label(RED, item.warning.as_deref().unwrap_or("Программа, которой нужна эта служба, может перестать работать."));
            ui.horizontal(|ui| {
                if ui.button("Оставить как есть").clicked() {
                    self.confirm = None;
                }
                if ui.button("Изменить").clicked() {
                    self.confirm = None;
                    act = Some(Action::Set(item.clone(), to));
                }
            });
        });
        act
    }
}

/// Startup changes wait for the next logon, wake changes don't.
fn when(items: &[&Item]) -> &'static str {
    let wake = items.iter().filter(|i| i.source.tab() == Tab::Sleep).count();
    if wake == items.len() { " Действует сразу." } else if wake == 0 { " Подействует при следующем входе в Windows." } else { " Сон - сразу, автозапуск - при следующем входе в Windows." }
}

fn ago(secs: u64) -> String {
    match secs {
        0..60 => "только что".into(),
        60..3600 => format!("{} мин назад", secs / 60),
        3600..86400 => format!("{} ч назад", secs / 3600),
        _ => format!("{} дн назад", secs / 86400),
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if let Some(a) = self.draw(ui) {
            self.run(a, &ui.ctx().clone());
        }
    }
}

impl App {
    /// Draws the window and returns what the user asked for.
    fn draw(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        if let Some(scan) = self.loading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.items, self.problems, self.boots, self.sleep) = scan;
            self.slow = slow::group(&self.boots.hits, &self.items, &self.boots.list);
            self.update_seen();
            self.loading = None;
        }
        // Saved once the mouse is released, not on every step of a slider.
        if self.settings != self.saved && !ui.input(|i| i.pointer.any_down()) {
            self.saved = self.settings.clone();
            if !cfg!(test) && !self.demo && let Ok(d) = crate::change::data_dir() {
                self.settings.save(&d);
            }
        }
        let ctx = ui.ctx().clone();
        let mut action = None;
        let window = ui.max_rect();
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        let fill = BLACK.gamma_multiply(self.settings.opacity as f32 / 100.0);
        let p = ui.painter();
        p.rect_filled(window, 0.0, fill);
        if self.settings.texture {
            let uv = egui::Rect::from_min_size(egui::Pos2::ZERO, window.size() / 512.0);
            p.image(self.art.grunge.id(), window, uv, Color32::WHITE);
        }
        p.rect_stroke(window, 0.0, egui::Stroke::new(1.0, veil(46)), egui::StrokeKind::Inside);
        // Torn red line under the title, thinner towards the end.
        for (from, to, dy, w) in [(0.0, 0.34, 0.0, 2.0), (0.06, 0.52, 1.5, 1.2), (0.30, 0.78, 0.5, 0.7)] {
            let y = window.top() + 58.0 + dy;
            let x = |t: f32| window.left() + 18.0 + (window.width() - 36.0) * t;
            p.line_segment([egui::pos2(x(from), y), egui::pos2(x(to), y - 1.0)], egui::Stroke::new(w, Color32::from_rgb(150, 30, 30)));
        }
        if !maximized {
            resize_edges(&ctx, window);
        }
        let pad = egui::Frame::new().inner_margin(egui::Margin { left: 18, right: 18, top: 12, bottom: 4 });
        egui::Panel::top("header").frame(pad).show_separator_line(false).show(ui, |ui| self.header(ui));
        egui::CentralPanel::default().frame(pad).show(ui, |ui| {
            // No changes while the list is being re-read or a question is open.
            ui.add_enabled_ui(self.loading.is_none() && self.confirm.is_none() && !self.confirm_restart && !self.confirm_uninstall && !self.confirm_restore, |ui| {
                egui::ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink([false, false]).show(ui, |ui| {
                    if self.tab == Tab::Advice {
                        action = self.advice_tab(ui);
                        return;
                    }
                    if self.tab == Tab::Settings {
                        action = self.settings_tab(ui);
                        return;
                    }
                    if self.tab == Tab::Boot {
                        if let Some((item, to)) = self.boot_tab(ui) {
                            action = Some(Action::Set(item, to));
                        }
                        return;
                    }
                    if self.tab == Tab::Sleep {
                        if let Some((item, to)) = self.sleep_tab(ui) {
                            // Forbidding always asks: the computer may stop waking the way its owner is used to.
                            if to == State::NoWake { self.confirm = Some((item, to)) } else { action = Some(Action::Set(item, to)) }
                        }
                        return;
                    }
                    if self.tab == Tab::History {
                        action = self.history_tab(ui).map(Action::Undo);
                        return;
                    }
                    let q = self.search.to_lowercase();
                    let shown: Vec<Item> = self
                        .items
                        .iter()
                        .filter(|i| i.source.tab() == self.tab && (self.settings.show_system || !i.system))
                        .filter(|i| q.is_empty() || format!("{} {} {}", i.name, i.command, i.publisher).to_lowercase().contains(&q))
                        .cloned()
                        .collect();
                    if shown.is_empty() && self.loading.is_none() {
                        ui.weak("Ничего не найдено.");
                    }
                    for item in shown {
                        if let Some(to) = self.row(ui, &item) {
                            // Any service may matter to something, so stopping one always asks.
                            let service = matches!(item.source, Source::Service { .. }) && to == State::Off;
                            if (item.warning.is_some() || service) && to != State::On {
                                self.confirm = Some((item, to));
                            } else {
                                action = Some(Action::Set(item, to));
                            }
                        }
                    }
                });
            });
        });
        self.confirm_window(&ctx).or(self.restart_window(&ctx)).or(self.uninstall_window(&ctx)).or(self.restore_window(&ctx)).or(action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, Pos2, RawInput, Rect, Shape, vec2};

    fn item(name: &str, warning: Option<&str>, state: State) -> Item {
        Item {
            source: Source::Run { machine: false, wow: false, name: name.into() }, name: name.into(), command: "x.exe".into(), exe: "x.exe".into(),
            publisher: String::new(), about: String::new(), warning: warning.map(Into::into), state, running: None, missing: false, system: false, locked: None,
        }
    }

    fn app(items: Vec<Item>, ctx: &egui::Context) -> App {
        App {
            history: Err("test".into()), boots: Boots::default(), sleep: Sleep::default(), slow: vec![], confirm_restart: false, confirm_uninstall: false, installed: false, seen: None, items, problems: vec![], loading: None, tab: Tab::Programs, search: String::new(),
            delays: HashMap::new(), confirm: None, message: None, admin: true, demo: false, settings: Settings::default(), saved: Settings::default(), confirm_restore: false, art: Art::new(ctx),
        }
    }

    fn test_ctx() -> egui::Context {
        let ctx = egui::Context::default();
        setup_style(&ctx);
        ctx
    }

    #[test]
    fn no_advice_against_own_delay() {
        let ctx = test_ctx();
        let mut a = app(vec![], &ctx);
        let mut steam = item("Steam", None, State::Delay(25));
        assert!(a.advice(&steam).is_none());
        steam.state = State::On;
        assert!(a.advice(&steam).is_some());
        steam.state = State::Delay(25);
        steam.missing = true;
        assert_eq!(a.advice(&steam).unwrap().0, State::Off);

        // A task's own delay still gets advice, a delay from the history doesn't.
        let mut task = item("GoogleUpdaterTask", None, State::Delay(60));
        task.source = Source::Task { path: "x".into() };
        assert!(a.advice(&task).is_some());
        let rec = |after, undone| crate::change::Record { time: 1, source: Source::Task { path: "x".into() }, name: "x".into(), before: State::On, after, undone };
        a.history = Ok(History::in_memory(vec![rec(State::Delay(60), false)]));
        assert!(a.advice(&task).is_none());
        a.history = Ok(History::in_memory(vec![rec(State::Delay(60), true)]));
        assert!(a.advice(&task).is_some());
        a.history = Ok(History::in_memory(vec![rec(State::Delay(60), false), rec(State::On, false)]));
        assert!(a.advice(&task).is_some());
    }

    #[test]
    fn advice_buttons() {
        let ctx = test_ctx();
        let mut a = app(vec![item("Steam", None, State::On), item("Telemost", None, State::On), item("Other", None, State::On)], &ctx);
        a.tab = Tab::Advice;
        assert_eq!(set(click(&mut a, &ctx, "Выключить")), Some(State::Off));
        assert_eq!(set(click(&mut a, &ctx, "Через 60 с")), Some(State::Delay(60)));
        let Some(Action::SetAll(all)) = click(&mut a, &ctx, "Сделать всё (2)") else { panic!() };
        assert_eq!(all.iter().map(|x| x.1).collect::<Vec<_>>(), [State::Delay(60), State::Off]);
    }

    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<Event>) -> (Option<Action>, Vec<(String, Pos2)>) {
        let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(980.0, 720.0))), events, ..Default::default() };
        let mut action = None;
        let out = ctx.run_ui(input, |ui| action = app.draw(ui).or(action.take()));
        fn texts(s: &Shape, v: &mut Vec<(String, Pos2)>) {
            match s {
                Shape::Text(t) => v.push((t.galley.text().to_string(), t.pos + t.galley.size() / 2.0)),
                Shape::Vec(l) => l.iter().for_each(|s| texts(s, v)),
                _ => {}
            }
        }
        let mut v = vec![];
        out.shapes.iter().for_each(|s| texts(&s.shape, &mut v));
        (action, v)
    }

    /// Click the visible text the way a mouse would.
    fn click(app: &mut App, ctx: &egui::Context, text: &str) -> Option<Action> {
        frame(app, ctx, vec![]);
        let (_, seen) = frame(app, ctx, vec![]);
        let pos = seen.iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text} in {seen:?}")).1;
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(app, ctx, vec![Event::PointerMoved(pos)]);
        let a = frame(app, ctx, vec![button(true)]).0;
        a.or(frame(app, ctx, vec![button(false)]).0)
    }

    fn set(a: Option<Action>) -> Option<State> {
        if let Some(Action::Set(_, s)) = a { Some(s) } else { None }
    }

    #[test]
    fn buttons() {
        let ctx = test_ctx();
        let mut a = app(vec![item("A", None, State::On)], &ctx);
        assert_eq!(set(click(&mut a, &ctx, "Выкл")), Some(State::Off));
        assert_eq!(set(click(&mut a, &ctx, "Через")), Some(State::Delay(30)));
        assert_eq!(set(click(&mut a, &ctx, "Сразу")), None, "already on");
        a.items[0].state = State::Delay(20);
        a.delays.insert(a.items[0].source.clone(), 50);
        assert_eq!(set(click(&mut a, &ctx, "Сохранить")), Some(State::Delay(50)));
        assert_eq!(set(click(&mut a, &ctx, "Сразу")), Some(State::On));
    }

    #[test]
    fn header_fits_the_smallest_window() {
        let ctx = test_ctx();
        let mut a = app(vec![], &ctx);
        let input = || RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(crate::MIN_WIDTH, 480.0))), ..Default::default() };
        let mut right = 0.0f32;
        let mut left = f32::MAX;
        for _ in 0..2 {
            let out = ctx.run_ui(input(), |ui| { a.draw(ui); });
            for s in &out.shapes {
                if let Shape::Text(t) = &s.shape {
                    match t.galley.text() {
                        "ИСТОРИЯ" => right = t.pos.x + t.galley.size().x,
                        "Обновить" => left = t.pos.x,
                        _ => {}
                    }
                }
            }
        }
        assert!(right > 0.0 && right + 16.0 < left, "{right} {left}");
    }

    #[test]
    fn install_uninstall_and_news() {
        let ctx = test_ctx();
        let mut a = app(vec![item("Old", None, State::On), item("Fresh", None, State::On)], &ctx);
        let mut s = Seen::default();
        s.accept(&a.items[..1], true);
        a.seen = Some(s);
        let has = |a: &mut App, t: &str| frame(a, &ctx, vec![]).1.iter().any(|x| x.0 == t);
        has(&mut a, "");
        assert!(has(&mut a, "Новое в автозапуске (1): Fresh") && has(&mut a, "новое"));
        click(&mut a, &ctx, "Понятно");
        assert!(!has(&mut a, "новое"));
        click(&mut a, &ctx, "Настройки");
        assert!(a.tab == Tab::Settings);
        assert!(matches!(click(&mut a, &ctx, "Установить программу"), Some(Action::Install)));
        a.installed = true;
        assert!(click(&mut a, &ctx, "Удалить программу").is_none() && a.confirm_uninstall);
        click(&mut a, &ctx, "Отмена");
        assert!(!a.confirm_uninstall);
        click(&mut a, &ctx, "Удалить программу");
        assert!(matches!(click(&mut a, &ctx, "Удалить и вернуть автозапуск как было"), Some(Action::Uninstall(true))));
    }

    #[test]
    fn slow_program_can_be_postponed() {
        let ctx = test_ctx();
        let mut a = app(vec![item("Steam", None, State::On), item("Fan", Some("careful"), State::On)], &ctx);
        a.boots.list = vec![boot::Boot { time: 1, desktop_ms: 1, settle_ms: 1 }];
        let slow = |i: &Item| Slow { name: i.name.clone(), path: "p".into(), source: Some(i.source.clone()), windows: false, boots: 1, total_ms: 11300, extra_ms: 6300, last: 1 };
        a.slow = vec![slow(&a.items[0])];
        a.tab = Tab::Boot;
        assert_eq!(set(click(&mut a, &ctx, "Отложить")), Some(State::Delay(30)));
        a.items[0].state = State::Delay(25);
        frame(&mut a, &ctx, vec![]);
        assert!(frame(&mut a, &ctx, vec![]).1.iter().any(|t| t.0 == "уже через 25 с"));
        a.slow = vec![slow(&a.items[1])];
        frame(&mut a, &ctx, vec![]);
        let seen = frame(&mut a, &ctx, vec![]).1;
        assert!(seen.iter().any(|t| t.0 == "лучше не трогать") && !seen.iter().any(|t| t.0 == "Отложить"));
    }

    #[test]
    fn settings_work() {
        let ctx = test_ctx();
        let mut a = app(vec![item("A", None, State::Off)], &ctx);
        a.tab = Tab::Settings;
        click(&mut a, &ctx, "Задачи");
        assert!(a.settings.start_tab == Tab::Tasks && a.tab == Tab::Settings);
        let mut h = History::empty_for_test();
        h.records.push(crate::change::Record { time: 0, source: a.items[0].source.clone(), name: "A".into(), before: State::On, after: State::Off, undone: false });
        a.history = Ok(h);
        assert!(click(&mut a, &ctx, "Вернуть как было").is_none() && a.confirm_restore);
        let Some(Action::SetAll(all)) = click(&mut a, &ctx, "Вернуть (1)") else { panic!() };
        assert_eq!(all[0].1, State::On);
        a.settings.delay = 75;
        a.items[0].state = State::On;
        a.tab = Tab::Programs;
        assert_eq!(set(click(&mut a, &ctx, "Через")), Some(State::Delay(75)));
    }

    #[test]
    fn waking_is_forbidden_after_a_question() {
        let ctx = test_ctx();
        let source = Source::Wake { ids: vec!["net".into()] };
        let mut a = app(vec![sleep::entry(source.clone(), "Card".into(), sleep::NETWORK, "careful", State::Wakes, None)], &ctx);
        a.tab = Tab::Sleep;
        let has = |a: &mut App, t: &str| { frame(a, &ctx, vec![]); frame(a, &ctx, vec![]).1.iter().any(|x| x.0.contains(t)) };
        assert!(has(&mut a, "только с правами администратора"));
        a.sleep.blockers = Some(vec![]);
        a.sleep.idle = Some(0);
        assert!(has(&mut a, "ни одна программа не мешает") && has(&mut a, "Сам компьютер не засыпает"));
        assert!(click(&mut a, &ctx, "Запретить будить").is_none() && a.confirm.is_some() && has(&mut a, "careful"));
        assert_eq!(set(click(&mut a, &ctx, "Изменить")), Some(State::NoWake));
        // The advice needs wakes from the log, and says what will stop working.
        a.tab = Tab::Advice;
        assert!(!has(&mut a, "Не будить"));
        a.sleep.names = [(source, vec!["Card".to_string()])].into();
        a.sleep.wakes = vec![sleep::Wake { time: 1, slept: 8, why: "x".into(), device: Some("Card".into()) }; 2];
        assert!(has(&mut a, "2 из 2") && has(&mut a, "careful"));
        assert_eq!(set(click(&mut a, &ctx, "Не будить")), Some(State::NoWake));
        a.tab = Tab::Sleep;
        a.items[0].state = State::NoWake;
        assert_eq!(set(click(&mut a, &ctx, "Разрешить будить")), Some(State::Wakes));
        a.items[0].locked = Some("часть Windows".into());
        assert!(!has(&mut a, "Разрешить будить"));
        // Not a startup entry, so never "new" there.
        assert!(!has(&mut a, "Новое в автозапуске"));
    }

    #[test]
    fn restart_asks_first() {
        let ctx = test_ctx();
        let mut a = app(vec![], &ctx);
        a.boots.list = vec![boot::Boot { time: 1, desktop_ms: 7740, settle_ms: 12800 }];
        a.tab = Tab::Boot;
        assert!(click(&mut a, &ctx, "Перезагрузить и замерить").is_none());
        assert!(frame(&mut a, &ctx, vec![]).1.iter().any(|t| t.0 == "20,5 с"));
        assert!(click(&mut a, &ctx, "Не сейчас").is_none() && !a.confirm_restart);
        click(&mut a, &ctx, "Перезагрузить и замерить");
        assert!(matches!(click(&mut a, &ctx, "Перезагрузить"), Some(Action::Restart)));
    }

    #[test]
    fn long_name_stays_clear_of_buttons() {
        let ctx = test_ctx();
        let mut i = item(&"Long service name ".repeat(12), None, State::Later);
        i.source = Source::Service { name: "x".into() };
        i.running = Some(false);
        let mut a = app(vec![i], &ctx);
        a.tab = Tab::Services;
        frame(&mut a, &ctx, vec![]);
        let seen = frame(&mut a, &ctx, vec![]).1;
        let x = |t: &str| seen.iter().find(|s| s.0 == t).unwrap().1.x;
        assert!(x("сейчас остановлена") + 60.0 < x("Сразу") - 20.0, "{seen:?}");
    }

    #[test]
    fn warning_asks_first() {
        let ctx = test_ctx();
        let mut a = app(vec![item("A", Some("careful"), State::On)], &ctx);
        assert!(click(&mut a, &ctx, "Выкл").is_none());
        assert!(a.confirm.is_some());
        assert!(click(&mut a, &ctx, "Оставить как есть").is_none());
        assert!(a.confirm.is_none());
        click(&mut a, &ctx, "Выкл");
        assert_eq!(set(click(&mut a, &ctx, "Изменить")), Some(State::Off));
    }

    #[test]
    fn tabs_and_undo() {
        let ctx = test_ctx();
        let mut a = app(vec![], &ctx);
        let mut h = History::empty_for_test();
        h.records.push(crate::change::Record { time: 0, source: Source::Service { name: "s".into() }, name: "S".into(), before: State::On, after: State::Off, undone: false });
        a.history = Ok(h);
        click(&mut a, &ctx, "ИСТОРИЯ");
        assert!(a.tab == Tab::History);
        assert!(matches!(click(&mut a, &ctx, "Вернуть: сразу"), Some(Action::Undo(0))));
        click(&mut a, &ctx, "СЛУЖБЫ (0)");
        assert!(a.tab == Tab::Services);
    }
}
