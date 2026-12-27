//! Thin wrappers over Windows APIs.
use std::ffi::c_void;
use windows::Win32::Foundation::{VARIANT_BOOL, VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Services::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{IShellLinkW, IsUserAnAdmin, ShellExecuteW, ShellLink};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{BSTR, HSTRING, Interface, PCWSTR, PWSTR, w};

pub type Res<T> = Result<T, String>;

pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn is_admin() -> bool {
    unsafe { IsUserAnAdmin().as_bool() }
}

pub fn make_shortcut(at: &std::path::Path, exe: &std::path::Path) -> Res<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(err)?;
        link.SetPath(&HSTRING::from(exe.as_os_str())).map_err(err)?;
        if let Some(dir) = exe.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(err)?;
        }
        link.cast::<IPersistFile>().and_then(|f| f.Save(&HSTRING::from(at.as_os_str()), true)).map_err(err)
    }
}

pub fn show_error(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), w!("hlrn_autostart"), MB_ICONERROR);
    }
}

/// Start a second, elevated copy of this program.
pub fn relaunch_as_admin() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = HSTRING::from(exe.as_os_str());
    unsafe { ShellExecuteW(None, w!("runas"), &exe, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL).0 as usize > 32 }
}

/// (company, description) from the file's version resource.
pub fn file_info(path: &str) -> (String, String) {
    let p = HSTRING::from(path);
    unsafe {
        let size = GetFileVersionInfoSizeW(&p, None);
        if size == 0 {
            return Default::default();
        }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(&p, None, size, buf.as_mut_ptr() as *mut c_void).is_err() {
            return Default::default();
        }
        let query = |key: &str| -> Option<(*const u16, u32)> {
            let mut ptr: *mut c_void = std::ptr::null_mut();
            let mut len = 0u32;
            let ok = VerQueryValueW(buf.as_ptr() as *const c_void, &HSTRING::from(key), &mut ptr, &mut len);
            (ok.as_bool() && !ptr.is_null() && len > 0).then_some((ptr as *const u16, len))
        };
        let mut langs = vec!["040904b0".to_string(), "040904e4".into(), "000004b0".into()];
        if let Some((p, len)) = query("\\VarFileInfo\\Translation") {
            if len >= 4 {
                langs.insert(0, format!("{:04x}{:04x}", p.read_unaligned(), p.add(1).read_unaligned()));
            }
        }
        let text = |field: &str| -> String {
            for l in &langs {
                if let Some((p, len)) = query(&format!("\\StringFileInfo\\{l}\\{field}")) {
                    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len as usize));
                    let s = s.trim_end_matches('\0').trim().to_string();
                    if !s.is_empty() {
                        return s;
                    }
                }
            }
            String::new()
        };
        (text("CompanyName"), text("FileDescription"))
    }
}

// ---------- Task Scheduler ----------

pub const OUR_FOLDER: &str = "Autostart delays";

pub struct Tasks(ITaskService);

pub struct TaskInfo {
    pub name: String,
    pub path: String,
    pub enabled: bool,
    pub xml: String,
}

impl Tasks {
    pub fn connect() -> Res<Self> {
        unsafe {
            // Already initialised on this thread is fine, so the result is ignored.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER).map_err(err)?;
            let e = VARIANT::default();
            s.Connect(&e, &e, &e, &e).map_err(err)?;
            Ok(Self(s))
        }
    }

    pub fn all(&self) -> Res<Vec<TaskInfo>> {
        let mut out = vec![];
        let root = unsafe { self.0.GetFolder(&BSTR::from("\\")).map_err(err)? };
        Self::walk(&root, &mut out);
        Ok(out)
    }

    fn walk(folder: &ITaskFolder, out: &mut Vec<TaskInfo>) {
        unsafe {
            if let Ok(tasks) = folder.GetTasks(TASK_ENUM_HIDDEN.0) {
                for i in 1..=tasks.Count().unwrap_or(0) {
                    let Ok(t) = tasks.get_Item(&VARIANT::from(i)) else { continue };
                    if let Ok(t) = Self::info(&t) {
                        out.push(t);
                    }
                }
            }
            if let Ok(subs) = folder.GetFolders(0) {
                for i in 1..=subs.Count().unwrap_or(0) {
                    if let Ok(f) = subs.get_Item(&VARIANT::from(i)) {
                        Self::walk(&f, out);
                    }
                }
            }
        }
    }

    fn info(t: &IRegisteredTask) -> windows::core::Result<TaskInfo> {
        unsafe {
            Ok(TaskInfo {
                name: String::from_utf16_lossy(&t.Name()?),
                path: String::from_utf16_lossy(&t.Path()?),
                enabled: t.Enabled()? != VARIANT_FALSE,
                xml: String::from_utf16_lossy(&t.Xml()?),
            })
        }
    }

    fn get(&self, path: &str) -> windows::core::Result<IRegisteredTask> {
        unsafe { self.0.GetFolder(&BSTR::from("\\"))?.GetTask(&BSTR::from(path)) }
    }

    pub fn set_enabled(&self, path: &str, on: bool) -> Res<()> {
        let v: VARIANT_BOOL = if on { VARIANT_TRUE } else { VARIANT_FALSE };
        unsafe { self.get(path).and_then(|t| t.SetEnabled(v)).map_err(err) }
    }

    /// Change the delay of a task's logon/boot triggers, keeping everything else, permissions included.
    pub fn set_delay(&self, path: &str, secs: u32) -> Res<()> {
        const DACL: i32 = 4;
        let task = self.get(path).map_err(err)?;
        unsafe {
            let xml = String::from_utf16_lossy(&task.Xml().map_err(err)?);
            match crate::text::common_delay(&xml) {
                Some(d) if d == secs => return Ok(()),
                Some(_) => {}
                None => return Err("У этой задачи несколько разных задержек, меняй её в Планировщике заданий.".into()),
            }
            let def = task.Definition().map_err(err)?;
            let mut logon = TASK_LOGON_NONE;
            def.Principal().and_then(|p| p.LogonType(&mut logon)).map_err(err)?;
            if logon == TASK_LOGON_PASSWORD {
                return Err("Задача запускается с паролем, меняй её в Планировщике заданий.".into());
            }
            let delay = BSTR::from(if secs == 0 { String::new() } else { format!("PT{secs}S") });
            let triggers = def.Triggers().map_err(err)?;
            let mut n = 0;
            triggers.Count(&mut n).map_err(err)?;
            for i in 1..=n {
                let t = triggers.get_Item(i).map_err(err)?;
                if let Ok(t) = t.cast::<ILogonTrigger>() {
                    t.SetDelay(&delay).map_err(err)?;
                } else if let Ok(t) = t.cast::<IBootTrigger>() {
                    t.SetDelay(&delay).map_err(err)?;
                }
            }
            let sddl = VARIANT::from(String::from_utf16_lossy(&task.GetSecurityDescriptor(DACL).map_err(err)?).as_str());
            let (folder, name) = path.rsplit_once('\\').ok_or("Неверный путь задачи")?;
            let folder = self.0.GetFolder(&BSTR::from(if folder.is_empty() { "\\" } else { folder })).map_err(err)?;
            let e = VARIANT::default();
            let flags = TASK_UPDATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0 | TASK_IGNORE_REGISTRATION_TRIGGERS.0;
            folder.RegisterTaskDefinition(&BSTR::from(name), &def, flags, &e, &e, logon, &sddl).map_err(err)?;
            let now = String::from_utf16_lossy(&self.get(path).and_then(|t| t.Xml()).map_err(err)?);
            if crate::text::common_delay(&now) != Some(secs) {
                return Err("Windows не сохранила задержку".into());
            }
            Ok(())
        }
    }

    pub fn our_task(&self, name: &str) -> Option<TaskInfo> {
        self.get(&format!("\\{OUR_FOLDER}\\{name}")).ok().and_then(|t| Self::info(&t).ok())
    }

    pub fn put_our_task(&self, name: &str, xml: &str) -> Res<()> {
        unsafe {
            let root = self.0.GetFolder(&BSTR::from("\\")).map_err(err)?;
            let e = VARIANT::default();
            let logon = if xml.contains("<GroupId>") { TASK_LOGON_GROUP } else { TASK_LOGON_INTERACTIVE_TOKEN };
            let folder = match root.GetFolder(&BSTR::from(OUR_FOLDER)) {
                Ok(f) => f,
                Err(_) => root.CreateFolder(&BSTR::from(OUR_FOLDER), &e).map_err(err)?,
            };
            folder
                .RegisterTask(&BSTR::from(name), &BSTR::from(xml), TASK_CREATE_OR_UPDATE.0, &e, &e, logon, &e)
                .map(|_| ())
                .map_err(err)
        }
    }

    /// Remove our delay task; not an error if it doesn't exist.
    pub fn delete_our_task(&self, name: &str) -> Res<()> {
        if self.our_task(name).is_none() {
            return Ok(());
        }
        unsafe {
            let root = self.0.GetFolder(&BSTR::from("\\")).map_err(err)?;
            let folder = root.GetFolder(&BSTR::from(OUR_FOLDER)).map_err(err)?;
            folder.DeleteTask(&BSTR::from(name), 0).map_err(err)?;
            // Fails while other delay tasks are left in the folder, which is what we want.
            drop(folder);
            let _ = root.DeleteFolder(&BSTR::from(OUR_FOLDER), 0);
        }
        Ok(())
    }
}

// ---------- Services ----------

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

pub struct Services(Handle);

impl Services {
    pub fn connect() -> Res<Self> {
        unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).map(|h| Self(Handle(h))).map_err(err) }
    }

    pub fn display_name(&self, name: &str) -> Option<String> {
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        unsafe { GetServiceDisplayNameW(self.0.0, &HSTRING::from(name), Some(PWSTR(buf.as_mut_ptr())), &mut len).ok()? };
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }

    pub fn running(&self, name: &str) -> Option<bool> {
        unsafe {
            let h = Handle(OpenServiceW(self.0.0, &HSTRING::from(name), SERVICE_QUERY_STATUS).ok()?);
            let mut st = SERVICE_STATUS::default();
            QueryServiceStatus(h.0, &mut st).ok()?;
            Some(st.dwCurrentState == SERVICE_RUNNING)
        }
    }

    pub fn set_start(&self, name: &str, auto: bool, delayed: bool) -> Res<()> {
        unsafe {
            let h = Handle(OpenServiceW(self.0.0, &HSTRING::from(name), SERVICE_CHANGE_CONFIG).map_err(err)?);
            let null = PCWSTR::null;
            ChangeServiceConfigW(
                h.0,
                ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
                if auto { SERVICE_AUTO_START } else { SERVICE_DEMAND_START },
                SERVICE_ERROR(SERVICE_NO_CHANGE),
                null(), null(), None, null(), null(), null(), null(),
            )
            .map_err(err)?;
            if auto {
                let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: delayed.into() };
                ChangeServiceConfig2W(h.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(&info as *const _ as *const c_void)).map_err(err)?;
            }
            Ok(())
        }
    }
}
