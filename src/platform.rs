//! Platform services: process list, port ownership, admin rights, single
//! instance, system theme and autostart.
//!
//! Supported systems: Windows (full) and Linux (full; the packet filter uses
//! NFQUEUE and lives in `nfqueue.rs`). On other systems every function returns
//! a safe default, so the application and its tests still compile there.

use std::collections::HashMap;
#[cfg(windows)]
use std::collections::HashSet;
#[cfg(windows)]
use std::sync::{Mutex, OnceLock};
#[cfg(any(windows, target_os = "linux"))]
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
    #[cfg(target_os = "linux")]
    {
        lin::list_process_groups()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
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
    #[cfg(target_os = "linux")]
    {
        lin::scan_port_map(rule_names)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = rule_names;
        HashMap::new()
    }
}

/// "dark" or "light" according to the desktop app-theme setting.
pub fn detect_system_theme() -> &'static str {
    #[cfg(windows)]
    {
        win::detect_system_theme()
    }
    #[cfg(target_os = "linux")]
    {
        lin::detect_system_theme()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        "dark"
    }
}

pub fn is_admin() -> bool {
    #[cfg(windows)]
    {
        win::is_admin()
    }
    #[cfg(target_os = "linux")]
    {
        lin::is_admin()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        true
    }
}

/// Start this program again with elevated rights (UAC prompt / polkit prompt).
/// Returns true if the system accepted it.
pub fn relaunch_as_admin(args: &[String]) -> bool {
    #[cfg(windows)]
    {
        win::relaunch_as_admin(args)
    }
    #[cfg(target_os = "linux")]
    {
        lin::relaunch_as_admin(args)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = args;
        false
    }
}

/// Create the named mutex / socket. Returns false if another instance already
/// owns it.
pub fn acquire_single_instance() -> bool {
    #[cfg(windows)]
    {
        win::acquire_single_instance()
    }
    #[cfg(target_os = "linux")]
    {
        lin::acquire_single_instance()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        true
    }
}

/// Switch the native Windows title bar between dark and light. Has no effect
/// on other systems.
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

/// Show a desktop notification when the window is hidden to the tray.
/// Only Windows has a tray icon, so other systems do nothing.
pub fn notify(title: &str, text: &str) {
    #[cfg(windows)]
    {
        win::notify(title, text)
    }
    #[cfg(not(windows))]
    {
        let _ = (title, text);
    }
}

/// Show a simple native message box (used before the GUI exists).
pub fn message_box(title: &str, text: &str) {
    #[cfg(windows)]
    {
        win::message_box(title, text)
    }
    #[cfg(target_os = "linux")]
    {
        lin::message_box(title, text)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        eprintln!("{title}: {text}");
    }
}

pub mod autostart {
    /// True if the autostart entry exists.
    pub fn is_enabled() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_is_enabled()
        }
        #[cfg(target_os = "linux")]
        {
            super::lin::autostart_is_enabled()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    }

    /// Windows: create an elevated scheduled task. Linux: write an XDG
    /// autostart entry. Both start the app minimized at logon.
    pub fn enable() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_enable()
        }
        #[cfg(target_os = "linux")]
        {
            super::lin::autostart_enable()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            false
        }
    }

    /// Remove the autostart entry (succeeds if it does not exist).
    pub fn disable() -> bool {
        #[cfg(windows)]
        {
            super::win::autostart_disable()
        }
        #[cfg(target_os = "linux")]
        {
            super::lin::autostart_disable()
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            true
        }
    }
}

#[cfg(target_os = "linux")]
mod lin {
    use super::*;
    use std::collections::HashSet;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::OnceLock;

    /// Capability number of CAP_NET_ADMIN in `/proc/self/status` (`CapEff`).
    const CAP_NET_ADMIN: u32 = 12;

    /// Map socket inode -> owning process id (via `/proc/<pid>/fd/*`).
    fn socket_owners() -> HashMap<u64, u32> {
        let mut owners = HashMap::new();
        let Ok(processes) = fs::read_dir("/proc") else {
            return owners;
        };
        for entry in processes.flatten() {
            let file_name = entry.file_name();
            let Some(pid) = file_name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            let Ok(fds) = fs::read_dir(entry.path().join("fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(link) = fs::read_link(fd.path()) else {
                    continue;
                };
                let text = link.to_string_lossy();
                if let Some(rest) = text.strip_prefix("socket:[") {
                    if let Some(inode) = rest
                        .strip_suffix(']')
                        .and_then(|s| s.parse::<u64>().ok())
                    {
                        owners.insert(inode, pid);
                    }
                }
            }
        }
        owners
    }

    /// Parse a `/proc/net/{tcp,udp}{,6}` table into `(local port, inode)` rows.
    fn parse_net_table(text: &str) -> Vec<(u16, u64)> {
        let mut rows = Vec::new();
        for line in text.lines().skip(1) {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 10 {
                continue;
            }
            let Some((_, port_hex)) = fields[1].rsplit_once(':') else {
                continue;
            };
            let Ok(port) = u16::from_str_radix(port_hex, 16) else {
                continue;
            };
            let inode = fields[9].parse::<u64>().unwrap_or(0);
            if inode != 0 {
                rows.push((port, inode));
            }
        }
        rows
    }

    /// All TCP and UDP sockets: `(pid, protocol, local port)`.
    fn connection_rows() -> Vec<(u32, u8, u16)> {
        let owners = socket_owners();
        let mut result = Vec::new();
        for (file, protocol) in [
            ("tcp", PROTO_TCP),
            ("tcp6", PROTO_TCP),
            ("udp", PROTO_UDP),
            ("udp6", PROTO_UDP),
        ] {
            let Ok(text) = fs::read_to_string(format!("/proc/net/{file}")) else {
                continue;
            };
            for (port, inode) in parse_net_table(&text) {
                if let Some(pid) = owners.get(&inode) {
                    result.push((*pid, protocol, port));
                }
            }
        }
        result
    }

    /// Executable name of a process (full name, not the 15-character `comm`).
    fn process_name(pid: u32) -> Option<String> {
        let base = Path::new("/proc");
        let dir = base.join(pid.to_string());
        if let Ok(exe) = fs::read_link(dir.join("exe")) {
            let text = exe.to_string_lossy();
            let cleaned = text.strip_suffix(" (deleted)").unwrap_or(&text);
            if let Some(name) = Path::new(cleaned).file_name() {
                let name = name.to_string_lossy().to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
        fs::read_to_string(dir.join("comm"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    fn snapshot_processes() -> HashMap<u32, String> {
        let mut result = HashMap::new();
        let Ok(processes) = fs::read_dir("/proc") else {
            return result;
        };
        for entry in processes.flatten() {
            let file_name = entry.file_name();
            let Some(pid) = file_name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            if let Some(name) = process_name(pid) {
                result.insert(pid, name);
            }
        }
        result
    }

    pub fn list_process_groups() -> Vec<ProcessGroup> {
        let names = snapshot_processes();
        let mut connections_per_pid: HashMap<u32, u32> = HashMap::new();
        for (pid, _, _) in connection_rows() {
            *connections_per_pid.entry(pid).or_insert(0) += 1;
        }
        let mut groups: HashMap<String, ProcessGroup> = HashMap::new();
        for (pid, name) in &names {
            let group = groups.entry(name.clone()).or_insert_with(|| ProcessGroup {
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
        let names = snapshot_processes();
        let mut result = HashMap::new();
        for (pid, protocol, port) in connection_rows() {
            let Some(name) = names.get(&pid) else {
                continue;
            };
            let key = name.to_lowercase();
            if wanted.contains(&key) {
                result.insert((protocol, port), key);
            }
        }
        result
    }

    fn command_output(program: &str, args: &[&str]) -> Option<String> {
        let output = Command::new(program).args(args).output().ok()?;
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).to_string())
    }

    pub fn detect_system_theme() -> &'static str {
        if let Ok(theme) = std::env::var("GTK_THEME") {
            let theme = theme.to_lowercase();
            if theme.contains("dark") {
                return "dark";
            }
            if theme.contains("light") {
                return "light";
            }
        }
        if let Some(output) =
            command_output("gsettings", &["get", "org.gnome.desktop.interface", "color-scheme"])
        {
            let output = output.to_lowercase();
            if output.contains("dark") {
                return "dark";
            }
            if output.contains("light") {
                return "light";
            }
        }
        if let Some(output) =
            command_output("gsettings", &["get", "org.gnome.desktop.interface", "gtk-theme"])
        {
            if output.to_lowercase().contains("dark") {
                return "dark";
            }
        }
        "dark"
    }

    /// Check the `CapEff` line of `/proc/<pid>/status` for CAP_NET_ADMIN.
    fn cap_eff_allows(status: &str) -> bool {
        for line in status.lines() {
            if let Some(value) = line.strip_prefix("CapEff:") {
                let bits = u64::from_str_radix(value.trim(), 16).unwrap_or(0);
                return (bits >> CAP_NET_ADMIN) & 1 == 1;
            }
        }
        false
    }

    extern "C" {
        fn geteuid() -> u32;
        fn flock(fd: i32, operation: i32) -> i32;
    }

    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;

    pub fn is_admin() -> bool {
        if unsafe { geteuid() } == 0 {
            return true;
        }
        // A normal user can get the needed rights with
        // `sudo setcap cap_net_admin+eip BandwidthGuard`.
        fs::read_to_string("/proc/self/status")
            .map(|status| cap_eff_allows(&status))
            .unwrap_or(false)
    }

    pub fn relaunch_as_admin(args: &[String]) -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        Command::new("pkexec").arg(exe).args(args).spawn().is_ok()
    }

    static INSTANCE: OnceLock<fs::File> = OnceLock::new();

    /// Lock file path: `$XDG_RUNTIME_DIR/bandwidthguard-<uid>.lock` or
    /// `/tmp/bandwidthguard-<uid>.lock`.
    fn lock_file_path() -> PathBuf {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        dir.join(format!("bandwidthguard-{}.lock", unsafe { geteuid() }))
    }

    /// Try to take an exclusive, non-blocking lock on `path`.
    fn try_lock(path: &Path) -> Option<fs::File> {
        use std::os::unix::io::AsRawFd;
        let file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)
            .ok()?;
        let result = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
        if result == 0 {
            Some(file)
        } else {
            None
        }
    }

    pub fn acquire_single_instance() -> bool {
        let Some(file) = try_lock(&lock_file_path()) else {
            return false;
        };
        let _ = INSTANCE.set(file);
        true
    }

    fn has_display() -> bool {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }

    pub fn message_box(title: &str, text: &str) {
        if has_display() {
            for (program, args) in [
                ("zenity", vec!["--info", "--title", title, "--text", text]),
                ("kdialog", vec!["--title", title, "--msgbox", text]),
            ] {
                let shown = Command::new(program)
                    .args(&args)
                    .status()
                    .map(|status| status.success())
                    .unwrap_or(false);
                if shown {
                    return;
                }
            }
        }
        eprintln!("{title}: {text}");
    }

    // ------------------------------------------------------------- autostart

    fn autostart_dir() -> PathBuf {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("autostart")
    }

    fn autostart_file() -> PathBuf {
        autostart_dir().join("bandwidthguard.desktop")
    }

    fn desktop_entry(exe: &Path) -> String {
        let escaped = exe
            .to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace('$', "\\$")
            .replace('`', "\\`");
        let mut entry = String::new();
        entry.push_str("[Desktop Entry]\n");
        entry.push_str("Type=Application\n");
        entry.push_str("Name=BandwidthGuard\n");
        entry.push_str("Comment=Limit and monitor the bandwidth of individual programs\n");
        entry.push_str(&format!("Exec=\"{escaped}\" --minimized\n"));
        entry.push_str("Terminal=false\n");
        entry.push_str("Hidden=false\n");
        entry.push_str("X-GNOME-Autostart-enabled=true\n");
        entry
    }

    pub fn autostart_is_enabled() -> bool {
        autostart_file().is_file()
    }

    pub fn autostart_enable() -> bool {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let file = autostart_file();
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        fs::write(file, desktop_entry(&exe)).is_ok()
    }

    pub fn autostart_disable() -> bool {
        match fs::remove_file(autostart_file()) {
            Ok(_) => true,
            Err(error) => error.kind() == std::io::ErrorKind::NotFound,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_proc_net_tables() {
            let text = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n                           0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1 0000000000000000 100 0 0 10 0\n                           1: 00000000000000000000000000000000:01BB 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 0 2 0000000000000000 100 0 0 10 0\n";
            assert_eq!(parse_net_table(text), vec![(8080, 12345)]);
        }

        #[test]
        fn reads_cap_net_admin_from_status() {
            assert!(cap_eff_allows("Name:\tx\nCapEff:\t0000000000001000\n"));
            assert!(!cap_eff_allows("Name:\tx\nCapEff:\t0000000000000000\n"));
            assert!(!cap_eff_allows("Name:\tx\n"));
        }

        #[test]
        fn finds_own_process_and_its_listening_port() {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let exe = std::env::current_exe().unwrap();
            let own_name = exe.file_name().unwrap().to_string_lossy().to_string();

            let groups = list_process_groups();
            assert!(
                groups.iter().any(|g| g.name == own_name),
                "own process {own_name} not found"
            );

            let map = scan_port_map(&[own_name.clone()]);
            assert_eq!(
                map.get(&(PROTO_TCP, port)).map(String::as_str),
                Some(own_name.to_lowercase().as_str())
            );
        }

        #[test]
        fn single_instance_lock_is_exclusive() {
            let path = std::env::temp_dir().join(format!("bg-lock-test-{}.lock", std::process::id()));
            let first = try_lock(&path);
            assert!(first.is_some());
            assert!(try_lock(&path).is_none());
            drop(first);
            let _ = fs::remove_file(&path);
            // The lock is free again after the first owner closed it.
            assert!(try_lock(&path).is_some());
            let _ = fs::remove_file(&path);
        }

        #[test]
        fn writes_desktop_entry() {
            let entry = desktop_entry(Path::new("/opt/Bandwidth Guard/BandwidthGuard"));
            assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
            assert!(entry.contains("Exec=\"/opt/Bandwidth Guard/BandwidthGuard\" --minimized\n"));
            // No line may start with whitespace.
            assert!(entry.lines().all(|line| !line.starts_with(' ')));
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

    fn wide_buf<const N: usize>(text: &str) -> [u16; N] {
        let mut buffer = [0u16; N];
        let encoded: Vec<u16> = text.encode_utf16().take(N - 1).collect();
        buffer[..encoded.len()].copy_from_slice(&encoded);
        buffer
    }

    /// Show a balloon tip. The tray icon crate has no notification API, so a
    /// temporary tray icon shows the balloon and is removed after ten seconds.
    pub fn notify(title: &str, text: &str) {
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::UI::Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIIF_INFO, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, LoadIconW, IDI_INFORMATION, WS_OVERLAPPED,
        };

        let icon_data = |hwnd: HWND| NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..unsafe { std::mem::zeroed() }
        };

        unsafe {
            let hwnd = CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("BandwidthGuard").as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            );
            if hwnd.is_null() {
                return;
            }

            let nid = NOTIFYICONDATAW {
                uFlags: NIF_ICON | NIF_INFO,
                hIcon: LoadIconW(std::ptr::null_mut(), IDI_INFORMATION as *const u16),
                szInfoTitle: wide_buf(title),
                szInfo: wide_buf(text),
                dwInfoFlags: NIIF_INFO,
                ..icon_data(hwnd)
            };
            if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                DestroyWindow(hwnd);
                return;
            }

            // HWND is not Send, so the background cleanup thread gets it as usize.
            let hwnd_addr = hwnd as usize;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(10));
                let hwnd = hwnd_addr as HWND;
                let nid = icon_data(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &nid);
                DestroyWindow(hwnd);
            });
        }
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
