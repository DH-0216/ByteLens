//! Starting ByteLens when the user signs in to Windows, through a Task Scheduler task: only a
//! task can start a program as administrator without asking.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, VARIANT_FALSE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE,
    TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_HIGHEST, TASK_TRIGGER_LOGON, TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface, Result};
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
};
use windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles;
use windows_sys::core::{PCWSTR, w};

use super::{admin, shell};

/// Passed when Windows starts ByteLens, so it can open in the tray.
pub const FLAG: &str = "--startup";

/// Up to 0.4.1 a registry entry started ByteLens, and Windows asked for rights each time.
const OLD_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Windows notes the entries that the user turned off in Task Manager.
const OLD_KEY_STATE: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const OLD_NAME: PCWSTR = w!("ByteLens");

pub fn requested() -> bool {
    std::env::args_os().nth(1).is_some_and(|a| a == FLAG)
}

/// This program, if it is in Program Files. The task runs it as administrator without asking, so
/// it must be where other programs cannot replace it. Links are resolved: they could be changed.
fn installed_exe() -> Option<String> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let folder = shell::known_folder(&FOLDERID_ProgramFiles)?;
    path_inside(&exe, &folder.canonicalize().ok()?)
}

fn path_inside(exe: &Path, folder: &Path) -> Option<String> {
    let text = exe.to_str()?;
    exe.starts_with(folder)
        .then(|| text.strip_prefix(r"\\?\").unwrap_or(text).to_owned())
}

/// Why this copy cannot be set to start with Windows, if it cannot.
pub fn blocked() -> Option<&'static str> {
    if installed_exe().is_none() {
        Some("Only works when ByteLens is installed in Program Files.")
    } else if !admin::is_admin() {
        Some(
            "To change this, quit ByteLens, open it again and choose Yes when Windows asks for \
             permission.",
        )
    } else {
        None
    }
}

/// The Task Scheduler, its main folder, and the name of this user's task there. The uninstaller
/// deletes the task by the same name.
fn scheduler() -> Result<(ITaskService, ITaskFolder, BSTR)> {
    // SAFETY: plain COM calls. COM stays started on this thread until exit; if it already was,
    // the first call changes nothing.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        let folder = service.GetFolder(&"\\".into())?;
        let name = format!("ByteLens {}", service.ConnectedUser()?).into();
        Ok((service, folder, name))
    }
}

fn add_task(exe: &str) -> Result<()> {
    let (service, folder, name) = scheduler()?;
    // SAFETY: plain COM calls on live objects.
    unsafe {
        let user = format!(
            "{}\\{}",
            service.ConnectedDomain()?,
            service.ConnectedUser()?
        )
        .into();
        let task = service.NewTask(0)?;

        let principal = task.Principal()?;
        principal.SetUserId(&user)?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;

        let trigger = task.Triggers()?.Create(TASK_TRIGGER_LOGON)?;
        trigger.cast::<ILogonTrigger>()?.SetUserId(&user)?;

        let action: IExecAction = task.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&exe.into())?;
        action.SetArguments(&FLAG.into())?;

        // By default a task does not start on battery, is ended after three days, and runs at a
        // low priority that would slow down scans and speed tests.
        let settings = task.Settings()?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetExecutionTimeLimit(&"PT0S".into())?;
        settings.SetPriority(5)?;

        let none = VARIANT::default();
        folder.RegisterTaskDefinition(
            &name,
            &task,
            TASK_CREATE_OR_UPDATE.0,
            &none,
            &none,
            TASK_LOGON_INTERACTIVE_TOKEN,
            &none,
        )?;
    }
    Ok(())
}

fn remove_task() -> Result<()> {
    let (_, folder, name) = scheduler()?;
    // SAFETY: a plain COM call on a live object.
    match unsafe { folder.DeleteTask(&name, 0) } {
        Err(e) if e.code() != ERROR_FILE_NOT_FOUND.to_hresult() => Err(e),
        _ => Ok(()),
    }
}

/// The program that the task starts, if there is a task and it is turned on.
fn task_exe() -> Result<Option<String>> {
    let (_, folder, name) = scheduler()?;
    // SAFETY: plain COM calls on live objects; `path` outlives the call that fills it.
    unsafe {
        let task = folder.GetTask(&name)?;
        let action: IExecAction = task.Definition()?.Actions()?.get_Item(1)?.cast()?;
        let mut path = BSTR::new();
        action.Path(&mut path)?;
        Ok(task.Enabled()?.as_bool().then(|| path.to_string()))
    }
}

/// Whether the old registry entry is there, and not turned off in Task Manager.
fn old_entry() -> bool {
    let mut state = [0u8; 12];
    let mut bytes = size_of_val(&state) as u32;
    // SAFETY: the strings end in NUL and `bytes` is the size of `state`. The first call only asks
    // whether the value exists.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            OLD_KEY,
            OLD_NAME,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ) == ERROR_SUCCESS
            && (RegGetValueW(
                HKEY_CURRENT_USER,
                OLD_KEY_STATE,
                OLD_NAME,
                RRF_RT_REG_BINARY,
                std::ptr::null_mut(),
                state.as_mut_ptr().cast(),
                &mut bytes,
            ) != ERROR_SUCCESS
                // Odd means off.
                || state[0] & 1 == 0)
    }
}

/// False when the task starts another copy.
pub fn is_on() -> bool {
    let task = task_exe().ok().flatten();
    old_entry() || task.is_some_and(|t| installed_exe().is_some_and(|e| e.eq_ignore_ascii_case(&t)))
}

pub fn set(on: bool) -> std::result::Result<(), String> {
    if on {
        if let Some(reason) = blocked() {
            return Err(reason.to_owned());
        }
        add_task(&installed_exe().unwrap_or_default()).map_err(|e| e.message())?;
    } else {
        remove_task().map_err(|e| e.message())?;
    }
    // SAFETY: the strings end in NUL. Usually there is no such entry, and that is fine.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, OLD_KEY, OLD_NAME) };
    Ok(())
}

/// Replaces the old registry entry with a task. If that fails, the entry stays and still works.
pub fn upgrade() {
    if old_entry() && blocked().is_none() {
        let _ = set(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_copy_inside_the_folder_is_accepted() {
        let inside = |exe: &str| path_inside(exe.as_ref(), r"\\?\C:\Program Files".as_ref());
        let exe = r"C:\Program Files\ByteLens\bytelens.exe";
        assert_eq!(inside(&format!(r"\\?\{exe}")).as_deref(), Some(exe));
        assert_eq!(inside(r"\\?\C:\Program Files (x86)\bytelens.exe"), None);
        assert_eq!(inside(r"\\?\C:\Users\me\bytelens.exe"), None);
        // The test program is in the project folder.
        assert_eq!(installed_exe(), None);
        assert!(set(true).is_err());
    }

    /// Replaces the real task of this user for a moment, then deletes it.
    /// Run as administrator with: cargo test startup -- --ignored
    #[test]
    #[ignore = "needs administrator rights and changes this user's sign-in task"]
    fn adds_and_removes_the_task() {
        let exe = r"C:\Program Files\ByteLens\bytelens.exe";
        add_task(exe).unwrap();
        assert_eq!(task_exe().unwrap().as_deref(), Some(exe));
        remove_task().unwrap();
        assert!(task_exe().is_err());
        remove_task().unwrap();
    }
}
