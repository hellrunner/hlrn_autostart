//! Installs the program for the current user and removes it again.
use crate::change::{self, History};
use crate::win::{self, Res, err};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use winreg::{RegKey, enums::HKEY_CURRENT_USER};

const EXE: &str = "hlrn_autostart.exe";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\hlrn_autostart";
const NO_WINDOW: u32 = 0x0800_0000;

fn env_dir(name: &str) -> Res<PathBuf> {
    std::env::var_os(name).map(PathBuf::from).ok_or(format!("Не найдена папка {name}"))
}

fn target() -> Res<PathBuf> {
    Ok(env_dir("LOCALAPPDATA")?.join(r"Programs\HLRN\autostart").join(EXE))
}

fn shortcut() -> Res<PathBuf> {
    Ok(env_dir("APPDATA")?.join(r"Microsoft\Windows\Start Menu\Programs\hlrn_autostart.lnk"))
}

/// Is this very copy the installed one?
pub fn is_installed() -> bool {
    match (std::env::current_exe(), target()) {
        (Ok(a), Ok(b)) => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => false,
    }
}

/// Copies the program, its history and settings, adds the shortcut and the entry in Installed apps.
pub fn install() -> Res<PathBuf> {
    let to = target()?;
    let dir = to.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(err)?;
    let new = to.with_extension("new");
    std::fs::copy(std::env::current_exe().map_err(err)?, &new).map_err(err)?;
    if let Err(e) = std::fs::rename(&new, &to) {
        let _ = std::fs::remove_file(&new);
        return Err(format!("Не удалось заменить установленную версию, закрой её и попробуй снова. {e}"));
    }
    let (from, data) = (change::data_dir()?, change::user_data_dir()?);
    if from != data {
        std::fs::create_dir_all(&data).map_err(err)?;
        History::merge_into(&from.join("history.json"), &data.join("history.json"))?;
        for f in ["settings.json", "opacity.txt", "seen.json"] {
            if from.join(f).exists() && !data.join(f).exists() {
                std::fs::copy(from.join(f), data.join(f)).map_err(err)?;
            }
        }
    }
    win::make_shortcut(&shortcut()?, &to)?;
    let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(UNINSTALL).map_err(err)?;
    let exe = to.display().to_string();
    let size = std::fs::metadata(&to).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
    for (n, v) in [
        ("DisplayName", "hlrn_autostart".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").into()),
        ("Publisher", "HLRN".into()),
        ("DisplayIcon", exe.clone()),
        ("InstallLocation", dir.display().to_string()),
        ("UninstallString", format!("\"{exe}\" --uninstall")),
    ] {
        k.set_value(n, &v).map_err(err)?;
    }
    for (n, v) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", size)] {
        k.set_value(n, &v).map_err(err)?;
    }
    Ok(to)
}

pub fn launch(exe: &Path) -> Res<()> {
    Command::new(exe).arg("--installed").current_dir(exe.parent().unwrap()).spawn().map(|_| ()).map_err(err)
}

/// Removes the installed copy. The caller must exit right after: the exe is deleted once it stops running.
pub fn uninstall(delete_data: bool) -> Res<()> {
    if !is_installed() {
        return Err("Это портативная копия: чтобы её убрать, просто удали файл.".into());
    }
    let exe = target()?;
    let dir = exe.parent().unwrap().to_path_buf();
    remove_file(&shortcut()?)?;
    match RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(err(e)),
        _ => {}
    }
    if delete_data {
        let data = change::user_data_dir()?;
        for f in ["history.json", "settings.json", "opacity.txt", "seen.json"] {
            remove_file(&data.join(f))?;
        }
        // `remove_dir` only removes empty folders, so nothing foreign can be lost.
        let _ = std::fs::remove_dir(&data);
        let _ = data.parent().map(std::fs::remove_dir);
    }
    // Paths go through variables, so no character in a user name can break the command.
    Command::new("cmd")
        .raw_arg(r#"/d /s /c "(for /l %i in (1,1,20) do @if exist "%HLRN_EXE%" (ping -n 2 127.0.0.1 & del /f /q "%HLRN_EXE%")) & rd "%HLRN_DIR%" & rd "%HLRN_UP%" ""#)
        .env("HLRN_EXE", &exe)
        .env("HLRN_DIR", &dir)
        .env("HLRN_UP", dir.parent().unwrap())
        .current_dir(std::env::temp_dir())
        .creation_flags(NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(err)
}

fn remove_file(p: &Path) -> Res<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("Не удалить {}: {e}", p.display())),
        _ => Ok(()),
    }
}
