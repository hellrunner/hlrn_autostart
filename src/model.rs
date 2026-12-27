use serde::{Deserialize, Serialize};

/// Where an entry lives. Also serves as its stable id in the history file.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    /// Registry Run key. `machine`: HKLM, `wow`: 32-bit view of HKLM.
    Run { machine: bool, wow: bool, name: String },
    RunOnce { machine: bool, name: String },
    /// File in a Startup folder.
    Folder { common: bool, file: String },
    /// Startup task of a Microsoft Store app.
    Store { package: String, task: String },
    Task { path: String },
    Service { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    On,
    /// Programs and tasks: start N seconds after logon (or boot).
    Delay(u32),
    /// Services: Windows' own "Automatic (delayed start)".
    Later,
    /// Programs and tasks: off. Services: manual start.
    Off,
}

impl State {
    pub fn label(self) -> String {
        match self {
            State::On => "сразу".into(),
            State::Delay(s) => format!("через {s} с"),
            State::Later => "отложенно, около 2 мин".into(),
            State::Off => "выключено".into(),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub source: Source,
    pub name: String,
    pub command: String,
    pub exe: String,
    pub publisher: String,
    pub about: String,
    pub warning: Option<String>,
    pub state: State,
    pub running: Option<bool>,
    /// The program's file no longer exists.
    pub missing: bool,
    pub system: bool,
    /// Why the entry can't be changed here, if it can't.
    pub locked: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Tab {
    Advice,
    Programs,
    Tasks,
    Services,
    Boot,
    History,
    Settings,
}

impl Source {
    pub fn tab(&self) -> Tab {
        match self {
            Source::Task { .. } => Tab::Tasks,
            Source::Service { .. } => Tab::Services,
            _ => Tab::Programs,
        }
    }
    pub fn can_delay(&self) -> bool {
        matches!(self, Source::Run { .. } | Source::Folder { .. } | Source::Task { .. })
    }
    pub fn place(&self) -> &'static str {
        match self {
            Source::Run { machine: false, .. } => "реестр, твой пользователь",
            Source::Run { machine: true, .. } => "реестр, все пользователи",
            Source::RunOnce { .. } => "реестр, один раз",
            Source::Folder { .. } => "папка автозагрузки",
            Source::Store { .. } => "приложение из Microsoft Store",
            Source::Task { .. } => "планировщик задач",
            Source::Service { .. } => "служба",
        }
    }
}
