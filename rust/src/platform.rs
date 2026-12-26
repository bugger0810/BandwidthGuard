//! Platform services: process list, port ownership, admin rights, single
//! instance, system theme and autostart.
//!
//! On non-Windows systems every function returns a safe default, so the
//! application and its tests still compile there.

use std::collections::HashMap;
#[cfg(windows)]
use std::collections::HashSet;
#[cfg(windows)]
use std::sync::{Mutex, OnceLock};
#[cfg(windows)]
use crate::engine::{PROTO_TCP, PROTO_UDP};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessGroup {
    pub name: String,
    pub instances: u32,
    pub connections: u32,
}

pub fn list_process_groups() -> Vec<ProcessGroup> {
    #[cfg(windows)]
    {
        win::list_process_groups()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Map `(protocol, local port)` to the lower-case program name that owns it.
pub fn scan_port_map(rule_names: &[String]) -> HashMap<(u8, u16), String> {
    #[cfg(windows)]
    {
        win::scan_port_map(rule_names)
    }
    #[cfg(not(windows))]
    {
        let _ = rule_names;
        HashMap::new()
    }
}

/// "dark" or "light" according to the Windows app-theme setting.
pub fn detect_system_theme() -> &'static str {
    #[cfg(windows)]
    {
        win::detect_system_theme()
    }
    #[cfg(not(windows))]
    {
        "dark"
    }
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        win::is_admin()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Start this program again with a UAC prompt. Returns true if Windows accepted it.
pub fn relaunch_as_admin(args: &[String]) -> bool {
    #[cfg(windows)]
    {
        win::relaunch_as_admin(args)
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        false
    }
}

/// Create the named mutex. Returns false if another instance already owns it.
pub fn acquire_single_instance() -> bool {
    #[cfg(windows)]
    {
        win::acquire_single_instance()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Switch the native Windows title bar between dark and light.
pub fn set_dark_titlebar(title: &str, dark: bool) {
    #[cfg(windows)]
    {
        win::set_dark_titlebar(title, dark)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, dark);
    }
}

/// Show a simple native message box (used before the GUI exists).
pub fn message_box(title: &str, text: &str) {
    #[cfg(windows)]
    {
        win::message_box(title, text)
    }
    #[cfg(not(windows))]
    {
        eprintln!("{title}: {text}");
    }
}

pub mod autostart {
    /// True if the autostart task exists.
    pub fn is_enabled() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_is_enabled()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Create an elevated scheduled task that starts the app minimized at logon.
    pub fn enable() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_enable()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    /// Remove the autostart task (succeeds if it does not exist).
    pub fn disable() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_disable()
        }
        #[cfg(not(windows))]
        {
            true
        }
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        MIB_UDP6ROW_OWNER_PID, MIB_UDPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::Shell::{IsUserAnAdmin, ShellExecuteW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, MessageBoxW, MB_ICONINFORMATION, MB_OK};

    const AF_INET6: u32 = 23;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TASK_NAME: &str = "BandwidthGuard";
    const MUTEX_NAME: &str = "BandwidthGuardMutex";

    static MUTEX_HANDLE: OnceLock<Mutex<isize>> = OnceLock::new();

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn is_bad_handle(handle: HANDLE) -> bool {
        handle.is_null() || handle == INVALID_HANDLE_VALUE
    }

    /// All running processes: `pid -> executable name`.
    fn snapshot_processes() -> HashMap<u32, String> {
        let mut result = HashMap::new();
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if is_bad_handle(snapshot) {
                return result;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snapshot, &mut entry) != 0 {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                    if entry.th32ProcessID != 0 && !name.is_empty() {
                        result.insert(entry.th32ProcessID, name);
                    }
                    if Process32NextW(snapshot, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snapshot);
        }
        result
    }

    /// Call a Windows table function and return the raw buffer it filled.
    fn query_table(family: u32, class: i32, tcp: bool) -> Vec<u32> {
        let mut size: u32 = 0;
        unsafe {
            // First call asks for the needed buffer size.
            if tcp {
                GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, family, class, 0);
            } else {
                GetExtendedUdpTable(std::ptr::null_mut(), &mut size, 0, family, class, 0);
            }
        }
        if size == 0 || size > 256 * 1024 * 1024 {
            return Vec::new();
        }
        let mut buffer = vec![0u32; (size as usize).div_ceil(4)];
        let mut actual = (buffer.len() * 4) as u32;
        let status = unsafe {
            if tcp {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr() as *mut c_void,
                    &mut actual,
                    0,
                    family,
                    class,
                    0,
                )
            } else {
                GetExtendedUdpTable(
                    buffer.as_mut_ptr() as *mut c_void,
                    &mut actual,
                    0,
                    family,
                    class,
                    0,
                )
            }
        };
        if status != 0 {
            return Vec::new();
        }
        buffer.truncate(((actual as usize) + 3) / 4);
        buffer
    }

    /// Read every TCP and UDP connection: `(pid, protocol, local port)`.
    pub fn connections() -> Vec<(u32, u8, u16)> {
        let mut result = Vec::new();
        let families = [AF_INET as u32, AF_INET6];
        for family in families {
            // IPv4 TCP
            if family == AF_INET as u32 {
                let buffer = query_table(family, TCP_TABLE_OWNER_PID_ALL, true);
                if buffer.len() > 1 {
                    let count = buffer[0];
                    let rows = unsafe {
                        (buffer.as_ptr() as *const u8).add(4) as *const MIB_TCPROW_OWNER_PID
                    };
                    for i in 0..count as usize {
                        let row = unsafe { &*rows.add(i) };
                        let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                        result.push((row.dwOwningPid, PROTO_TCP, port));
                    }
                }
                let buffer = query_table(family, UDP_TABLE_OWNER_PID, false);
                if buffer.len() > 1 {
                    let count = buffer[0];
                    let rows = unsafe {
                        (buffer.as_ptr() as *const u8).add(4) as *const MIB_UDPROW_OWNER_PID
                    };
                    for i in 0..count as usize {
                        let row = unsafe { &*rows.add(i) };
                        let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                        result.push((row.dwOwningPid, PROTO_UDP, port));
                    }
                }
            } else {
                let buffer = query_table(family, TCP_TABLE_OWNER_PID_ALL, true);
                if buffer.len() > 1 {
                    let count = buffer[0];
                    let rows = unsafe {
                        (buffer.as_ptr() as *const u8).add(4) as *const MIB_TCP6ROW_OWNER_PID
                    };
                    for i in 0..count as usize {
                        let row = unsafe { &*rows.add(i) };
                        let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                        result.push((row.dwOwningPid, PROTO_TCP, port));
                    }
                }
                let buffer = query_table(family, UDP_TABLE_OWNER_PID, false);
                if buffer.len() > 1 {
                    let count = buffer[0];
                    let rows = unsafe {
                        (buffer.as_ptr() as *const u8).add(4) as *const MIB_UDP6ROW_OWNER_PID
                    };
                    for i in 0..count as usize {
                        let row = unsafe { &*rows.add(i) };
                        let port = u16::from_be((row.dwLocalPort & 0xFFFF) as u16);
                        result.push((row.dwOwningPid, PROTO_UDP, port));
                    }
                }
            }
        }
        result
    }

    pub fn list_process_groups() -> Vec<ProcessGroup> {
        let process_names = snapshot_processes();
        let mut connections_per_pid: HashMap<u32, u32> = HashMap::new();
        for (pid, _, _) in connections() {
            *connections_per_pid.entry(pid).or_insert(0) += 1;
        }

        let mut groups: HashMap<String, ProcessGroup> = HashMap::new();
        for (pid, name) in &process_names {
            let group = groups
                .entry(name.clone())
                .or_insert_with(|| ProcessGroup {
                    name: name.clone(),
                    instances: 0,
                    connections: 0,
                });
            group.instances += 1;
            group.connections += connections_per_pid.get(pid).copied().unwrap_or(0);
        }
        groups.into_values().collect()
    }

    pub fn scan_port_map(rule_names: &[String]) -> HashMap<(u8, u16), String> {
        let wanted: HashSet<String> = rule_names.iter().map(|n| n.to_lowercase()).collect();
        if wanted.is_empty() {
            return HashMap::new();
        }
        let process_names = snapshot_processes();
        let mut result = HashMap::new();
        for (pid, protocol, port) in connections() {
            let Some(name) = process_names.get(&pid) else {
                continue;
            };
            let key = name.to_lowercase();
            if wanted.contains(&key) {
                result.insert((protocol, port), key);
            }
        }
        result
    }

    pub fn detect_system_theme() -> &'static str {
        let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let value = wide("AppsUseLightTheme");
        let mut data: u32 = 0;
        let mut size = std::mem::size_of::<u32>() as u32;
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                &mut data as *mut u32 as *mut c_void,
                &mut size,
            )
        };
        if status == 0 && data != 0 {
            "light"
        } else {
            "dark"
        }
    }

    pub fn is_admin() -> bool {
        unsafe { IsUserAnAdmin() != 0 }
    }

    pub fn relaunch_as_admin(args: &[String]) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe_w = wide(&exe.to_string_lossy());
        let verb = wide("runas");
        // Quote arguments that contain spaces.
        let params: Vec<String> = args
            .iter()
            .map(|a| {
                if a.contains(' ') {
                    format!("\"{a}\"")
                } else {
                    a.clone()
                }
            })
            .collect();
        let params_w = wide(&params.join(" "));
        let result = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                exe_w.as_ptr(),
                params_w.as_ptr(),
                std::ptr::null(),
                1,
            )
        };
        result as usize > 32
    }

    pub fn acquire_single_instance() -> bool {
        let name = wide(MUTEX_NAME);
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return true; // if the check itself fails, do not block the start
        }
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let _ = MUTEX_HANDLE.set(Mutex::new(handle as isize));
        !already
    }

    pub fn set_dark_titlebar(title: &str, dark: bool) {
        let title_w = wide(title);
        let hwnd: HWND = unsafe { FindWindowW(std::ptr::null(), title_w.as_ptr()) };
        if hwnd.is_null() {
            return;
        }
        let value: i32 = if dark { 1 } else { 0 };
        unsafe {
            // Attribute 20 is the documented value; 19 was used before Windows 10 20H1.
            for attribute in [20u32, 19u32] {
                let result = DwmSetWindowAttribute(
                    hwnd,
                    attribute,
                    &value as *const i32 as *const c_void,
                    std::mem::size_of::<i32>() as u32,
                );
                if result == 0 {
                    break;
                }
            }
        }
    }

    pub fn message_box(title: &str, text: &str) {
        let title = wide(title);
        let text = wide(text);
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn run_hidden(program: &str, args: &[&str]) -> bool {
        Command::new(program)
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|out| out.status.success())
            .unwrap_or(false)
    }

    pub fn autostart_is_enabled() -> bool {
        run_hidden("schtasks", &["/Query", "/TN", TASK_NAME])
    }

    pub fn autostart_enable() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let exe_text = exe.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$exe = '{exe_text}'; \
             $user = \"$env:USERDOMAIN\\$env:USERNAME\"; \
             $action = New-ScheduledTaskAction -Execute $exe -Argument '--minimized' -WorkingDirectory (Split-Path $exe); \
             $trigger = New-ScheduledTaskTrigger -AtLogOn -User $user; \
             $principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest; \
             $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
             Register-ScheduledTask -TaskName '{TASK_NAME}' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null"
        );
        run_hidden(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ],
        )
    }

    pub fn autostart_disable() -> bool {
        if !autostart_is_enabled() {
            return true;
        }
        run_hidden("schtasks", &["/Delete", "/TN", TASK_NAME, "/F"])
    }
}
