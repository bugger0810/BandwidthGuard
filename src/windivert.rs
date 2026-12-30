//! Safe wrapper around the WinDivert 2.2 packet filter driver (Windows only).
//!
//! `WinDivert.dll` is loaded at run time from the folder of the executable, so
//! the build needs no C compiler and no import library. The driver file
//! `WinDivert64.sys` must be next to it as well.

use std::sync::Arc;

#[cfg(not(windows))]
use crate::engine::PacketBackend;
#[cfg(windows)]
use crate::engine::{PacketBackend, PacketMeta, MAX_PACKET_SIZE};

/// Create the real packet filter backend. Fails if the DLL/driver files are
/// missing or if the program does not run with administrator rights.
#[cfg(windows)]
pub fn open_default() -> Result<Arc<dyn PacketBackend>, String> {
    win::WinDivertBackend::open(crate::engine::PACKET_FILTER)
        .map(|backend| backend as Arc<dyn PacketBackend>)
}

/// Linux uses Netfilter queues (NFQUEUE) instead of WinDivert.
#[cfg(target_os = "linux")]
pub fn open_default() -> Result<Arc<dyn PacketBackend>, String> {
    crate::nfqueue::open_default()
}

/// Other systems have no packet filter backend.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn open_default() -> Result<Arc<dyn PacketBackend>, String> {
    Err("BandwidthGuard runs on Windows and Linux only.".to_string())
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::ffi::{c_void, CString};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows_sys::Win32::Foundation::{FreeLibrary, GetLastError, BOOL, HANDLE};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    // 1 ms timer resolution: the default of 15.6 ms is too coarse for pacing.
    #[link(name = "winmm")]
    extern "system" {
        fn timeBeginPeriod(uperiod: u32) -> u32;
        fn timeEndPeriod(uperiod: u32) -> u32;
    }

    const WINDIVERT_LAYER_NETWORK: i32 = 0;
    const WINDIVERT_SHUTDOWN_RECV: u32 = 1;

    /// Layout of `WINDIVERT_ADDRESS` from the WinDivert 2.2 header.
    ///
    /// `flags` holds the bitfield: Layer (bits 0-7), Event (8-15), Sniffed (16),
    /// Outbound (17), Loopback (18), Impostor (19), IPv6 (20), checksum flags...
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WinDivertAddress {
        timestamp: i64,
        flags: u32,
        reserved2: u32,
        data: [u8; 64],
    }

    const _: () = assert!(std::mem::size_of::<WinDivertAddress>() == 80);

    impl Default for WinDivertAddress {
        fn default() -> Self {
            Self {
                timestamp: 0,
                flags: 0,
                reserved2: 0,
                data: [0u8; 64],
            }
        }
    }

    impl WinDivertAddress {
        fn outbound(&self) -> bool {
            (self.flags >> 17) & 1 != 0
        }

        fn to_bytes(self) -> [u8; 80] {
            let mut bytes = [0u8; 80];
            // SAFETY: WinDivertAddress is repr(C), 80 bytes big and contains no
            // padding bytes that could be uninitialised in a harmful way.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    &self as *const WinDivertAddress as *const u8,
                    bytes.as_mut_ptr(),
                    80,
                );
            }
            bytes
        }

        fn from_bytes(bytes: &[u8; 80]) -> Self {
            let mut value = WinDivertAddress::default();
            // SAFETY: same size and alignment as the source array.
            unsafe {
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    &mut value as *mut WinDivertAddress as *mut u8,
                    80,
                );
            }
            value
        }
    }

    type OpenFn = unsafe extern "system" fn(*const u8, i32, i16, u64) -> HANDLE;
    type CloseFn = unsafe extern "system" fn(HANDLE) -> BOOL;
    type ShutdownFn = unsafe extern "system" fn(HANDLE, u32) -> BOOL;
    type RecvFn = unsafe extern "system" fn(
        HANDLE,
        *mut c_void,
        u32,
        *mut u32,
        *mut WinDivertAddress,
    ) -> BOOL;
    type SendFn = unsafe extern "system" fn(
        HANDLE,
        *const c_void,
        u32,
        *mut u32,
        *const WinDivertAddress,
    ) -> BOOL;

    struct Api {
        module: isize,
        open: OpenFn,
        close: CloseFn,
        shutdown: ShutdownFn,
        recv: RecvFn,
        send: SendFn,
    }

    // Function pointers and the module handle are plain values; the WinDivert
    // library itself is thread-safe for concurrent send/recv on one handle.
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    impl Drop for Api {
        fn drop(&mut self) {
            if self.module != 0 {
                unsafe {
                    FreeLibrary(self.module as *mut c_void);
                }
            }
        }
    }

    fn dll_path() -> PathBuf {
        let dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        dir.join("WinDivert.dll")
    }

    unsafe fn symbol<T>(module: isize, name: &str) -> Result<T, String> {
        let name = CString::new(name).map_err(|_| "invalid symbol name".to_string())?;
        let address = GetProcAddress(module as *mut c_void, name.as_ptr() as *const u8);
        match address {
            Some(func) => Ok(std::mem::transmute_copy::<unsafe extern "system" fn() -> isize, T>(
                &func,
            )),
            None => Err(format!("WinDivert.dll is missing the function {name:?}")),
        }
    }

    fn load_api() -> Result<Api, String> {
        let path = dll_path();
        if !path.is_file() {
            return Err(format!(
                "WinDivert.dll was not found in {}",
                path.parent().unwrap_or(&path).display()
            ));
        }
        let wide: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            let module = LoadLibraryW(wide.as_ptr());
            if module.is_null() {
                return Err(format!(
                    "WinDivert.dll could not be loaded (error {})",
                    GetLastError()
                ));
            }
            let module_addr = module as isize;
            let result = (|| {
                Ok(Api {
                    module: module_addr,
                    open: symbol(module_addr, "WinDivertOpen")?,
                    close: symbol(module_addr, "WinDivertClose")?,
                    shutdown: symbol(module_addr, "WinDivertShutdown")?,
                    recv: symbol(module_addr, "WinDivertRecv")?,
                    send: symbol(module_addr, "WinDivertSend")?,
                })
            })();
            if result.is_err() {
                FreeLibrary(module);
            }
            result
        }
    }

    use std::os::windows::ffi::OsStrExt;

    /// Human-readable message for a WinDivert / Windows error code.
    fn describe(code: u32) -> String {
        match code {
            5 => "Access denied (error 5). Start BandwidthGuard as administrator.".to_string(),
            2 => "The WinDivert driver files are missing next to BandwidthGuard.exe (error 2)."
                .to_string(),
            577 => "Windows blocked the WinDivert driver (error 577). Check your antivirus."
                .to_string(),
            other => format!("WinDivert error {other}"),
        }
    }

    pub struct WinDivertBackend {
        api: Arc<Api>,
        /// WinDivert handle; 0 when closed. Stored as an integer so the struct
        /// is `Send + Sync` without unsafe marker implementations.
        handle: isize,
        timer_active: AtomicBool,
    }

    impl WinDivertBackend {
        pub fn open(filter: &str) -> Result<Arc<Self>, String> {
            let api = Arc::new(load_api()?);
            let filter = CString::new(filter).map_err(|_| "invalid filter".to_string())?;
            let handle = unsafe { (api.open)(filter.as_ptr() as *const u8, WINDIVERT_LAYER_NETWORK, 0, 0) };
            if handle.is_null() || handle as isize == -1 {
                let code = unsafe { GetLastError() };
                return Err(describe(code));
            }
            unsafe {
                timeBeginPeriod(1);
            }
            Ok(Arc::new(Self {
                api,
                handle: handle as isize,
                timer_active: AtomicBool::new(true),
            }))
        }
    }

    impl PacketBackend for WinDivertBackend {
        fn recv(&self, buf: &mut [u8]) -> Result<(usize, PacketMeta), String> {
            if self.handle == 0 {
                return Err("filter is closed".to_string());
            }
            let capacity = buf.len().min(MAX_PACKET_SIZE);
            let mut received: u32 = 0;
            let mut address = WinDivertAddress::default();
            let ok = unsafe {
                (self.api.recv)(
                    self.handle as HANDLE,
                    buf.as_mut_ptr() as *mut c_void,
                    capacity as u32,
                    &mut received,
                    &mut address,
                )
            };
            if ok == 0 {
                let code = unsafe { GetLastError() };
                return Err(describe(code));
            }
            let len = (received as usize).min(capacity);
            Ok((
                len,
                PacketMeta {
                    outbound: address.outbound(),
                    address: address.to_bytes(),
                },
            ))
        }

        fn send(&self, data: &[u8], meta: &PacketMeta) -> Result<(), String> {
            if self.handle == 0 {
                return Err("filter is closed".to_string());
            }
            let address = WinDivertAddress::from_bytes(&meta.address);
            let mut injected: u32 = 0;
            let ok = unsafe {
                (self.api.send)(
                    self.handle as HANDLE,
                    data.as_ptr() as *const c_void,
                    data.len() as u32,
                    &mut injected,
                    &address,
                )
            };
            if ok == 0 {
                let code = unsafe { GetLastError() };
                return Err(describe(code));
            }
            Ok(())
        }

        fn shutdown(&self) {
            if self.handle != 0 && self.timer_active.load(Ordering::Acquire) {
                unsafe {
                    (self.api.shutdown)(self.handle as HANDLE, WINDIVERT_SHUTDOWN_RECV);
                }
            }
        }
    }

    impl Drop for WinDivertBackend {
        fn drop(&mut self) {
            if self.handle != 0 {
                unsafe {
                    (self.api.close)(self.handle as HANDLE);
                }
                self.handle = 0;
            }
            if self.timer_active.swap(false, Ordering::AcqRel) {
                unsafe {
                    timeEndPeriod(1);
                }
            }
        }
    }
}
