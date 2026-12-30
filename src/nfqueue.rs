//! Linux packet filter backend based on Netfilter queues (NFQUEUE).
//!
//! This is the Linux counterpart of `windivert.rs`. `libnetfilter_queue.so.1`
//! is loaded at run time, so the build needs no development package. Two
//! `nftables` rules send TCP/UDP packets to queue 4242:
//!
//! * a `bypass` flag on the queue makes sure traffic is never blocked while
//!   BandwidthGuard is not running,
//! * the table is removed again when the filter session ends.
//!
//! If the app is killed hard, the table stays behind, but `bypass` keeps the
//! network working. The next start removes and recreates the table.
//!
//! Requirements: Linux, the `nft` tool, the `libnetfilter_queue` library
//! (Debian/Ubuntu: `libnetfilter-queue1`, Fedora: `libnetfilter_queue`) and
//! root or the `CAP_NET_ADMIN` capability.

use std::collections::VecDeque;
use std::ffi::{c_char, c_int, c_void, CString};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::engine::{PacketBackend, PacketMeta, MAX_PACKET_SIZE};

const QUEUE_NUM: u16 = 4242;
const TABLE_NAME: &str = "bandwidthguard";
const NF_ACCEPT: u32 = 1;
const NF_DROP: u32 = 0;
const NFQNL_COPY_PACKET: u8 = 2;
const NF_INET_LOCAL_OUT: u8 = 3;
const POLLIN: i16 = 0x0001;
const RTLD_NOW: c_int = 2;
/// A queue build-up in userspace must not grow without limit.
const MAX_PENDING: usize = 1024;
/// Kernel-side queue length. Delayed packets keep their queue slot until the
/// verdict is sent. With the small default (1024 packets) the queue fills up
/// quickly and the `bypass` flag would let further packets pass unthrottled.
const KERNEL_QUEUE_LEN: u32 = 16384;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

#[repr(C)]
struct NfqHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct NfqQHandle {
    _private: [u8; 0],
}

#[repr(C)]
struct NfqData {
    _private: [u8; 0],
}

type NfqCallback =
    extern "C" fn(*mut NfqQHandle, *mut c_void, *mut NfqData, *mut c_void) -> c_int;

#[link(name = "dl")]
extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

extern "C" {
    fn recv(fd: c_int, buf: *mut c_void, len: usize, flags: c_int) -> isize;
    fn poll(fds: *mut PollFd, nfds: u64, timeout: c_int) -> c_int;
}

struct Api {
    /// Library handle from `dlopen`, kept so the library stays loaded.
    _lib: usize,
    open: unsafe extern "C" fn() -> *mut NfqHandle,
    close: unsafe extern "C" fn(*mut NfqHandle) -> c_int,
    unbind_pf: unsafe extern "C" fn(*mut NfqHandle, u16) -> c_int,
    bind_pf: unsafe extern "C" fn(*mut NfqHandle, u16) -> c_int,
    create_queue:
        unsafe extern "C" fn(*mut NfqHandle, u16, NfqCallback, *mut c_void) -> *mut NfqQHandle,
    destroy_queue: unsafe extern "C" fn(*mut NfqQHandle) -> c_int,
    set_mode: unsafe extern "C" fn(*mut NfqQHandle, u8, u32) -> c_int,
    set_queue_maxlen: unsafe extern "C" fn(*mut NfqQHandle, u32) -> c_int,
    fd: unsafe extern "C" fn(*mut NfqHandle) -> c_int,
    handle_packet: unsafe extern "C" fn(*mut NfqHandle, *mut c_char, c_int) -> c_int,
    set_verdict: unsafe extern "C" fn(*mut NfqQHandle, u32, u32, u32, *const u8) -> c_int,
    get_payload: unsafe extern "C" fn(*mut NfqData, *mut *mut u8) -> c_int,
    get_msg_packet_hdr: unsafe extern "C" fn(*mut NfqData) -> *const NfqnlMsgPacketHdr,
}

/// Layout of `struct nfqnl_msg_packet_hdr` from the libnetfilter_queue header.
#[repr(C)]
struct NfqnlMsgPacketHdr {
    packet_id: u32,
    hw_protocol: u16,
    hook: u8,
    padding: u8,
}

static API: OnceLock<Api> = OnceLock::new();

unsafe fn symbol<T>(lib: *mut c_void, name: &str) -> Result<T, String> {
    let c_name = CString::new(name).map_err(|_| "invalid symbol name".to_string())?;
    let pointer = dlsym(lib, c_name.as_ptr());
    if pointer.is_null() {
        return Err(format!("libnetfilter_queue is missing the function {name}"));
    }
    Ok(std::mem::transmute_copy::<*mut c_void, T>(&pointer))
}

fn load_api() -> Result<&'static Api, String> {
    if let Some(api) = API.get() {
        return Ok(api);
    }
    unsafe {
        let by_soname = dlopen(
            b"libnetfilter_queue.so.1\0".as_ptr() as *const c_char,
            RTLD_NOW,
        );
        let lib = if by_soname.is_null() {
            dlopen(b"libnetfilter_queue.so\0".as_ptr() as *const c_char, RTLD_NOW)
        } else {
            by_soname
        };
        if lib.is_null() {
            return Err(
                "libnetfilter_queue.so.1 was not found. Install the libnetfilter-queue1 \
                 package (Debian/Ubuntu) or libnetfilter_queue (Fedora/Arch)."
                    .to_string(),
            );
        }
        let api = Api {
            _lib: lib as usize,
            open: symbol(lib, "nfq_open")?,
            close: symbol(lib, "nfq_close")?,
            unbind_pf: symbol(lib, "nfq_unbind_pf")?,
            bind_pf: symbol(lib, "nfq_bind_pf")?,
            create_queue: symbol(lib, "nfq_create_queue")?,
            destroy_queue: symbol(lib, "nfq_destroy_queue")?,
            set_mode: symbol(lib, "nfq_set_mode")?,
            set_queue_maxlen: symbol(lib, "nfq_set_queue_maxlen")?,
            fd: symbol(lib, "nfq_fd")?,
            handle_packet: symbol(lib, "nfq_handle_packet")?,
            set_verdict: symbol(lib, "nfq_set_verdict")?,
            get_payload: symbol(lib, "nfq_get_payload")?,
            get_msg_packet_hdr: symbol(lib, "nfq_get_msg_packet_hdr")?,
        };
        let _ = API.set(api);
    }
    API.get()
        .ok_or_else(|| "libnetfilter_queue could not be initialised".to_string())
}

struct Queued {
    id: u32,
    data: Vec<u8>,
    outbound: bool,
}

struct Inner {
    queue: Mutex<VecDeque<Queued>>,
    ready: Condvar,
    closed: AtomicBool,
}

/// Send the verdict for one queued packet. Returns false on error
/// (for example when the queue was already destroyed).
fn send_verdict(api: &Api, qh: *mut NfqQHandle, id: u32, verdict: u32, data: &[u8]) -> bool {
    unsafe {
        (api.set_verdict)(qh, id, verdict, data.len() as u32, data.as_ptr()) >= 0
    }
}

extern "C" fn on_packet(
    qh: *mut NfqQHandle,
    _nfgenmsg: *mut c_void,
    nfad: *mut NfqData,
    data: *mut c_void,
) -> c_int {
    let Some(api) = API.get() else { return 0 };
    let inner = unsafe { &*(data as *const Inner) };
    unsafe {
        let header = (api.get_msg_packet_hdr)(nfad);
        if header.is_null() {
            return 0;
        }
        let id = u32::from_be((*header).packet_id);
        let outbound = (*header).hook == NF_INET_LOCAL_OUT;

        let mut payload_ptr: *mut u8 = std::ptr::null_mut();
        let len = (api.get_payload)(nfad, &mut payload_ptr);
        if len <= 0 || payload_ptr.is_null() {
            // Nothing to copy: accept the packet unchanged.
            send_verdict(api, qh, id, NF_ACCEPT, &[]);
            return 0;
        }
        let packet = std::slice::from_raw_parts(payload_ptr, len as usize).to_vec();

        let mut queue = inner.queue.lock().unwrap_or_else(|e| e.into_inner());
        if queue.len() >= MAX_PENDING {
            drop(queue);
            send_verdict(api, qh, id, NF_DROP, &[]);
            return 0;
        }
        queue.push_back(Queued {
            id,
            data: packet,
            outbound,
        });
        drop(queue);
        inner.ready.notify_one();
    }
    0
}

/// Run `nft -f -` with the given script. Tries the usual install paths when
/// `nft` is not in the PATH (for example when the app runs as root).
fn run_nft(script: &str) -> Result<(), String> {
    for program in ["nft", "/usr/sbin/nft", "/sbin/nft"] {
        let mut child = match Command::new(program)
            .args(["-f", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => continue, // try the next install path
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(script.as_bytes());
        }
        let output = child
            .wait_with_output()
            .map_err(|e| format!("nft could not be run: {e}"))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if stderr.to_lowercase().contains("operation not permitted") {
            "Root rights or the CAP_NET_ADMIN capability are needed to set up the packet filter."
                .to_string()
        } else if stderr.is_empty() {
            "nft failed to set up the packet filter.".to_string()
        } else {
            format!("nft failed to set up the packet filter: {stderr}")
        });
    }
    Err("The nft tool was not found. Install the nftables package.".to_string())
}

fn install_nft_rules() -> Result<(), String> {
    // Remove leftovers from an earlier run (ignore errors).
    let _ = run_nft(&format!("delete table inet {TABLE_NAME}\n"));
    let script = format!(
        "table inet {TABLE_NAME} {{\n\
         \x20 chain input {{\n\
         \x20   type filter hook input priority -10; policy accept;\n\
         \x20   meta l4proto {{ tcp, udp }} iifname != \"lo\" queue num {QUEUE_NUM} bypass\n\
         \x20 }}\n\
         \x20 chain output {{\n\
         \x20   type filter hook output priority -10; policy accept;\n\
         \x20   meta l4proto {{ tcp, udp }} oifname != \"lo\" queue num {QUEUE_NUM} bypass\n\
         \x20 }}\n\
         }}\n"
    );
    run_nft(&script)
}

fn remove_nft_rules() {
    let _ = run_nft(&format!("delete table inet {TABLE_NAME}\n"));
}

fn reader_loop(fd: c_int, handle: usize, inner: Arc<Inner>) {
    let mut buffer = vec![0u8; MAX_PACKET_SIZE + 256];
    let mut pfd = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    while !inner.closed.load(Ordering::Acquire) {
        pfd.revents = 0;
        let ready = unsafe { poll(&mut pfd, 1, 100) };
        if ready > 0 && (pfd.revents & POLLIN) != 0 {
            let received = unsafe {
                recv(
                    fd,
                    buffer.as_mut_ptr() as *mut c_void,
                    buffer.len(),
                    0,
                )
            };
            if received > 0 {
                if let Some(api) = API.get() {
                    unsafe {
                        (api.handle_packet)(
                            handle as *mut NfqHandle,
                            buffer.as_mut_ptr() as *mut c_char,
                            received as c_int,
                        );
                    }
                }
            }
        } else if ready < 0 {
            // Interrupted system call or similar: sleep a moment, then retry.
            thread::sleep(Duration::from_millis(20));
        }
    }
}

pub struct NfqBackend {
    api: &'static Api,
    handle: *mut NfqHandle,
    qh: *mut NfqQHandle,
    inner: Arc<Inner>,
    reader: Mutex<Option<JoinHandle<()>>>,
}

unsafe impl Send for NfqBackend {}
unsafe impl Sync for NfqBackend {}

impl NfqBackend {
    fn open() -> Result<Arc<Self>, String> {
        let api = load_api()?;
        unsafe {
            let handle = (api.open)();
            if handle.is_null() {
                return Err(
                    "libnetfilter_queue could not be opened. Is the app running as root or \
                     with CAP_NET_ADMIN?"
                        .to_string(),
                );
            }
            // IPv4 (2) and IPv6 (10).
            (api.unbind_pf)(handle, 2);
            (api.unbind_pf)(handle, 10);
            if (api.bind_pf)(handle, 2) < 0 || (api.bind_pf)(handle, 10) < 0 {
                (api.close)(handle);
                return Err("libnetfilter_queue could not bind the IP families.".to_string());
            }

            let inner = Arc::new(Inner {
                queue: Mutex::new(VecDeque::new()),
                ready: Condvar::new(),
                closed: AtomicBool::new(false),
            });
            let qh = (api.create_queue)(
                handle,
                QUEUE_NUM,
                on_packet,
                Arc::as_ptr(&inner) as *mut c_void,
            );
            if qh.is_null() {
                (api.close)(handle);
                return Err(format!(
                    "Could not create the NFQUEUE (queue number {QUEUE_NUM})."
                ));
            }
            if (api.set_mode)(qh, NFQNL_COPY_PACKET, 0xFFFF) < 0 {
                (api.destroy_queue)(qh);
                (api.close)(handle);
                return Err("Could not set the NFQUEUE copy mode.".to_string());
            }
            // Best effort: the kernel caps the value at its own maximum.
            (api.set_queue_maxlen)(qh, KERNEL_QUEUE_LEN);

            let backend = Arc::new(Self {
                api,
                handle,
                qh,
                inner: inner.clone(),
                reader: Mutex::new(None),
            });

            // If the nftables rules cannot be installed, `backend` is dropped
            // here, which destroys the queue and closes the handle again.
            install_nft_rules()?;

            let fd = (api.fd)(handle);
            let handle_addr = handle as usize;
            let reader = thread::Builder::new()
                .name("bg-nfqueue".to_string())
                .spawn(move || reader_loop(fd, handle_addr, inner))
                .map_err(|e| format!("could not start packet thread: {e}"))?;
            *backend.reader.lock().unwrap_or_else(|e| e.into_inner()) = Some(reader);
            Ok(backend)
        }
    }

    fn verdict(&self, meta: &PacketMeta, verdict: u32, data: &[u8]) -> Result<(), String> {
        // The first four bytes of the shared address buffer hold the packet id.
        let id = u32::from_le_bytes([meta.address[0], meta.address[1], meta.address[2], meta.address[3]]);
        if send_verdict(self.api, self.qh, id, verdict, data) {
            Ok(())
        } else {
            Err("the packet verdict could not be sent to NFQUEUE".to_string())
        }
    }
}

impl PacketBackend for NfqBackend {
    fn recv(&self, buf: &mut [u8]) -> Result<(usize, PacketMeta), String> {
        let mut queue = self.inner.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(packet) = queue.pop_front() {
                drop(queue);
                let len = packet.data.len().min(buf.len());
                buf[..len].copy_from_slice(&packet.data[..len]);
                let mut address = [0u8; 80];
                address[..4].copy_from_slice(&packet.id.to_le_bytes());
                return Ok((
                    len,
                    PacketMeta {
                        outbound: packet.outbound,
                        address,
                    },
                ));
            }
            if self.inner.closed.load(Ordering::Acquire) {
                return Err("filter is closed".to_string());
            }
            queue = self
                .inner
                .ready
                .wait_timeout(queue, Duration::from_millis(100))
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn send(&self, data: &[u8], meta: &PacketMeta) -> Result<(), String> {
        self.verdict(meta, NF_ACCEPT, data)
    }

    fn drop_packet(&self, meta: &PacketMeta) {
        let _ = self.verdict(meta, NF_DROP, &[]);
    }

    fn shutdown(&self) {
        self.inner.closed.store(true, Ordering::Release);
        self.inner.ready.notify_all();
    }
}

impl Drop for NfqBackend {
    fn drop(&mut self) {
        self.inner.closed.store(true, Ordering::Release);
        self.inner.ready.notify_all();
        let reader = self
            .reader
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(handle) = reader {
            let _ = handle.join();
        }
        // Remove the rules first: no new packets may arrive at the queue
        // while it is being destroyed.
        remove_nft_rules();
        unsafe {
            (self.api.destroy_queue)(self.qh);
            (self.api.close)(self.handle);
        }
    }
}

/// Create the real packet filter backend for Linux. Fails if the library or
/// `nft` is missing or if the app has no permission to change netfilter rules.
pub fn open_default() -> Result<Arc<dyn PacketBackend>, String> {
    NfqBackend::open().map(|backend| backend as Arc<dyn PacketBackend>)
}
