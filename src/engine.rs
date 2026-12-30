//! Packet engine: measures and throttles the traffic of several programs independently.
//!
//! How it works
//! ------------
//! * WinDivert lets us intercept network packets before Windows delivers them.
//!   One handle serves all programs.
//! * Every monitored program is a `Rule` with its own limit, its own waiting
//!   queue, its own pacer thread and its own counters – so limits never
//!   influence each other.
//! * A background thread keeps a map "protocol + local port -> rule" up to
//!   date. The platform layer reads the owning process of every TCP/UDP port.
//! * Every intercepted packet is looked up in that map:
//!     - no rule             -> re-injected immediately, untouched
//!     - rule, upload        -> counted, re-injected immediately
//!     - rule, download      -> counted and (unless "measure only") delayed by
//!                              the rule's pacer so its limit is never exceeded
//! * Delayed packets wait in the rule's queue. If the queue is full the packet
//!   is dropped; TCP then slows the sender down by itself.
//!
//! All threads of one filter session belong to a `Session`. Stopping a session
//! always happens in the same order: mark it stopped, wake the receiver,
//! join the receiver and the port scanner, flush and join the pacer threads,
//! and only then close the filter. This makes a stop followed by an immediate
//! start safe.
//!
//! The engine has no GUI code. The GUI only polls [`BandwidthEngine::snapshot`].

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::pacing::Pacer;

/// Only look at TCP/UDP that leaves the machine (loopback is irrelevant).
#[cfg_attr(not(windows), allow(dead_code))]
pub const PACKET_FILTER: &str = "!loopback and (tcp or udp)";
/// Waiting room per rule for delayed packets.
pub const MAX_QUEUE_BYTES: usize = 512 * 1024;
/// How often the port map is rebuilt.
pub const PORT_REFRESH: Duration = Duration::from_millis(250);
/// Maximum size of one captured packet (IPv6 header + 65535 bytes payload).
pub const MAX_PACKET_SIZE: usize = 40 + 0xFFFF;

pub const PROTO_TCP: u8 = 6;
pub const PROTO_UDP: u8 = 17;

/// Lock a mutex; a panic in another thread must not break the engine.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Lock a read-write lock, ignoring poisoning.
fn read<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|e| e.into_inner())
}

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|e| e.into_inner())
}

/// Platform data that travels with a captured packet.
#[derive(Clone)]
pub struct PacketMeta {
    pub outbound: bool,
    /// Opaque raw address of the packet filter (80 bytes for WinDivert).
    pub address: [u8; 80],
}

impl Default for PacketMeta {
    fn default() -> Self {
        Self {
            outbound: false,
            address: [0u8; 80],
        }
    }
}

/// Packet source/sink. Implemented by WinDivert on Windows and by a fake in tests.
pub trait PacketBackend: Send + Sync {
    /// Receive one packet into `buf` and return its length and metadata.
    /// Blocks until a packet arrives or [`PacketBackend::shutdown`] is called.
    fn recv(&self, buf: &mut [u8]) -> Result<(usize, PacketMeta), String>;
    /// Inject one packet back into the network stack.
    fn send(&self, data: &[u8], meta: &PacketMeta) -> Result<(), String>;
    /// Stop [`PacketBackend::recv`] (it must return an error). Sending stays possible.
    fn shutdown(&self);
    /// Called instead of [`PacketBackend::send`] when a packet is dropped on
    /// purpose (for example because a rule's waiting queue is full). On
    /// NFQUEUE every packet needs a verdict, so Linux must discard it here.
    fn drop_packet(&self, _meta: &PacketMeta) {}
}

/// Builds the port -> program name map: `(protocol, local port) -> process name`.
pub type PortScanner = Arc<dyn Fn(&[String]) -> HashMap<(u8, u16), String> + Send + Sync>;

/// Create a backend for a new filter session.
pub type BackendFactory = Arc<dyn Fn() -> Result<Arc<dyn PacketBackend>, String> + Send + Sync>;

struct QueuedPacket {
    data: Vec<u8>,
    meta: PacketMeta,
}

/// State of one monitored program.
pub struct Rule {
    pub name: String,
    pub key: String,
    pub limit_mbit: Option<f64>,
    pub in_bytes: AtomicU64,
    pub out_bytes: AtomicU64,
    queue: Mutex<VecDeque<QueuedPacket>>,
    queue_ready: Condvar,
    queued_bytes: AtomicUsize,
    stop: AtomicBool,
    sender: Mutex<Option<JoinHandle<()>>>,
}

impl Rule {
    fn new(name: &str, limit_mbit: Option<f64>) -> Self {
        Self {
            name: name.to_string(),
            key: name.to_lowercase(),
            limit_mbit,
            in_bytes: AtomicU64::new(0),
            out_bytes: AtomicU64::new(0),
            queue: Mutex::new(VecDeque::new()),
            queue_ready: Condvar::new(),
            queued_bytes: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            sender: Mutex::new(None),
        }
    }

    /// Stop the pacer thread. It first releases all waiting packets without delay.
    fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        self.queue_ready.notify_all();
        let handle = lock(&self.sender).take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

struct Shared {
    rules: RwLock<HashMap<String, Arc<Rule>>>,
    port_map: RwLock<HashMap<(u8, u16), Arc<Rule>>>,
    error: Mutex<Option<String>>,
    running: AtomicBool,
}

impl Shared {
    fn set_error(&self, message: String) {
        let mut slot = lock(&self.error);
        if slot.is_none() {
            *slot = Some(message);
        }
    }
}

struct Session {
    backend: Arc<dyn PacketBackend>,
    stop: Arc<AtomicBool>,
    receiver: JoinHandle<()>,
    scanner: JoinHandle<()>,
}

struct Inner {
    factory: BackendFactory,
    scanner: PortScanner,
    session: Option<Session>,
    shared: Arc<Shared>,
}

/// Measures (and optionally throttles) the traffic of any number of programs.
pub struct BandwidthEngine {
    inner: Mutex<Inner>,
}

impl BandwidthEngine {
    /// Engine that uses the real WinDivert packet filter (Windows only).
    pub fn new() -> Self {
        Self::with_parts(
            Arc::new(crate::windivert::open_default),
            Arc::new(crate::platform::scan_port_map),
        )
    }

    /// Engine with custom packet source and port scanner (used by tests).
    pub fn with_parts(factory: BackendFactory, scanner: PortScanner) -> Self {
        Self {
            inner: Mutex::new(Inner {
                factory,
                scanner,
                session: None,
                shared: Arc::new(Shared {
                    rules: RwLock::new(HashMap::new()),
                    port_map: RwLock::new(HashMap::new()),
                    error: Mutex::new(None),
                    running: AtomicBool::new(false),
                }),
            }),
        }
    }

    pub fn has_rule(&self, name: &str) -> bool {
        let inner = lock(&self.inner);
        let found = read(&inner.shared.rules).contains_key(&name.to_lowercase());
        found
    }

    pub fn rule_count(&self) -> usize {
        let inner = lock(&self.inner);
        let count = read(&inner.shared.rules).len();
        count
    }

    /// True while the packet filter is open.
    pub fn running(&self) -> bool {
        let inner = lock(&self.inner);
        inner.session.is_some() && inner.shared.running.load(Ordering::Acquire)
    }

    /// The last unexpected filter error, if any (clears it).
    pub fn take_error(&self) -> Option<String> {
        let inner = lock(&self.inner);
        let error = lock(&inner.shared.error).take();
        error
    }

    /// Start limiting (`limit_mbit` > 0) or just measuring (`None`) a program.
    ///
    /// Calling it again for a program that already has a rule replaces that rule.
    /// Returns an error if WinDivert cannot be opened (no administrator rights,
    /// an antivirus blocks the driver, files are missing, ...).
    pub fn add_rule(&self, name: &str, limit_mbit: Option<f64>) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() || name.len() > 260 {
            return Err("invalid program name".into());
        }
        if let Some(limit) = limit_mbit {
            if !limit.is_finite() || limit <= 0.0 || limit > 100_000.0 {
                return Err("invalid limit".into());
            }
        }

        let mut inner = lock(&self.inner);
        let mut created_session = false;
        if inner.session.is_none() {
            let backend = (inner.factory)()?;
            let stop = Arc::new(AtomicBool::new(false));

            let receiver = {
                let receiver_backend = backend.clone();
                let receiver_shared = inner.shared.clone();
                let receiver_stop = stop.clone();
                match thread::Builder::new()
                    .name("bg-receiver".into())
                    .spawn(move || receive_loop(receiver_backend, receiver_shared, receiver_stop))
                {
                    Ok(handle) => handle,
                    Err(e) => {
                        // No thread was started; dropping the backend closes the filter.
                        drop(backend);
                        return Err(format!("could not start receiver thread: {e}"));
                    }
                }
            };
            let scanner = {
                let scanner_shared = inner.shared.clone();
                let scanner_stop = stop.clone();
                let scan = inner.scanner.clone();
                match thread::Builder::new()
                    .name("bg-ports".into())
                    .spawn(move || scanner_loop(scanner_shared, scanner_stop, scan))
                {
                    Ok(handle) => handle,
                    Err(e) => {
                        // Stop and join the receiver before the filter is closed.
                        stop.store(true, Ordering::Release);
                        backend.shutdown();
                        let _ = receiver.join();
                        drop(backend);
                        return Err(format!("could not start port thread: {e}"));
                    }
                }
            };
            inner.shared.running.store(true, Ordering::Release);
            inner.session = Some(Session {
                backend,
                stop,
                receiver,
                scanner,
            });
            created_session = true;
        }

        // Start the pacer before the rule becomes visible to the receiver. If that
        // fails, nothing is inserted and a session created by this call is closed again.
        let rule = Arc::new(Rule::new(name, limit_mbit));
        if let Some(limit) = limit_mbit {
            let backend = match &inner.session {
                Some(session) => session.backend.clone(),
                None => {
                    if created_session {
                        stop_session(&mut inner);
                    }
                    return Err("filter session missing".into());
                }
            };
            let worker = rule.clone();
            let pacer = Pacer::new(limit * 1_000_000.0 / 8.0, 0.03);
            match thread::Builder::new()
                .name(format!("bg-sender-{}", rule.key))
                .spawn(move || pacer_loop(worker, pacer, backend))
            {
                Ok(handle) => *lock(&rule.sender) = Some(handle),
                Err(e) => {
                    // An existing session with other rules stays alive.
                    if created_session {
                        stop_session(&mut inner);
                    }
                    return Err(format!("could not start pacer thread: {e}"));
                }
            }
        }

        let old = write(&inner.shared.rules).insert(rule.key.clone(), rule);

        refresh_port_map(&inner.shared, &inner.scanner);
        drop(inner);

        // Flush the waiting packets of a replaced rule while the filter is still open.
        if let Some(old) = old {
            old.shutdown();
        }
        Ok(())
    }

    /// Stop limiting one program. When the last rule is gone the filter is closed.
    pub fn remove_rule(&self, name: &str) {
        let mut inner = lock(&self.inner);
        let removed = write(&inner.shared.rules).remove(&name.to_lowercase());
        refresh_port_map(&inner.shared, &inner.scanner);
        if let Some(rule) = removed {
            rule.shutdown();
        }
        let empty = read(&inner.shared.rules).is_empty();
        if empty {
            stop_session(&mut inner);
        }
    }

    /// Remove all rules and close the packet filter.
    pub fn stop(&self) {
        let mut inner = lock(&self.inner);
        stop_session(&mut inner);
    }

    /// `{lower-case name: (downloaded_bytes, uploaded_bytes)}` for every rule.
    pub fn snapshot(&self) -> HashMap<String, (u64, u64)> {
        let inner = lock(&self.inner);
        let rules = read(&inner.shared.rules);
        rules
            .iter()
            .map(|(key, rule)| {
                (
                    key.clone(),
                    (
                        rule.in_bytes.load(Ordering::Relaxed),
                        rule.out_bytes.load(Ordering::Relaxed),
                    ),
                )
            })
            .collect()
    }
}

impl Default for BandwidthEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for BandwidthEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Stop the active filter session, if any. Rules are always flushed before the
/// backend is dropped (which closes the filter handle).
fn stop_session(inner: &mut Inner) {
    let shared = inner.shared.clone();
    let rules: Vec<Arc<Rule>> = write(&shared.rules).drain().map(|(_, r)| r).collect();
    shared.running.store(false, Ordering::Release);
    write(&shared.port_map).clear();

    if let Some(session) = inner.session.take() {
        // 1. Wake the receiver and stop the scanner.
        session.stop.store(true, Ordering::Release);
        session.backend.shutdown();
        // 2. Wait until no thread can add packets to a rule queue any more.
        let _ = session.receiver.join();
        let _ = session.scanner.join();
        // 3. Flush the rule queues while sending is still possible.
        for rule in &rules {
            rule.shutdown();
        }
        // 4. Closing the filter happens when the last backend reference is dropped.
        drop(session.backend);
    } else {
        for rule in &rules {
            rule.shutdown();
        }
    }
}

fn refresh_port_map(shared: &Shared, scanner: &PortScanner) {
    let names: Vec<String> = read(&shared.rules).keys().cloned().collect();
    if names.is_empty() {
        write(&shared.port_map).clear();
        return;
    }
    let found = scanner(&names);
    let rules = read(&shared.rules);
    let map: HashMap<(u8, u16), Arc<Rule>> = found
        .into_iter()
        .filter_map(|(key, name)| {
            let rule = rules.get(&name.to_lowercase())?.clone();
            Some((key, rule))
        })
        .collect();
    *write(&shared.port_map) = map;
}

fn scanner_loop(shared: Arc<Shared>, stop: Arc<AtomicBool>, scanner: PortScanner) {
    while !stop.load(Ordering::Acquire) {
        refresh_port_map(&shared, &scanner);
        // Sleep in small steps so stopping is fast.
        let end = Instant::now() + PORT_REFRESH;
        while Instant::now() < end {
            if stop.load(Ordering::Acquire) {
                return;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Main receive loop: take every packet from the filter and decide what to do.
fn receive_loop(backend: Arc<dyn PacketBackend>, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let mut buf: Vec<u8> = vec![0u8; MAX_PACKET_SIZE];
    while !stop.load(Ordering::Acquire) {
        let (size, meta) = match backend.recv(&mut buf) {
            Ok(result) => result,
            Err(message) => {
                if stop.load(Ordering::Acquire) {
                    break; // shutdown() was called – expected
                }
                shared.set_error(message);
                shared.running.store(false, Ordering::Release);
                break;
            }
        };
        if size == 0 || size > buf.len() {
            continue;
        }
        let data = &buf[..size];

        let rule = parse_transport(data, meta.outbound)
            .and_then(|key| read(&shared.port_map).get(&key).cloned());

        let Some(rule) = rule else {
            let _ = backend.send(data, &meta); // not one of ours
            continue;
        };

        if meta.outbound {
            rule.out_bytes.fetch_add(size as u64, Ordering::Relaxed);
            let _ = backend.send(data, &meta);
        } else if rule.limit_mbit.is_some() {
            queue_delayed(&rule, data, &meta, &backend);
        } else {
            rule.in_bytes.fetch_add(size as u64, Ordering::Relaxed);
            let _ = backend.send(data, &meta);
        }
    }
}

/// Put an inbound packet into a rule's waiting queue, or drop it when it is full.
fn queue_delayed(rule: &Rule, data: &[u8], meta: &PacketMeta, backend: &Arc<dyn PacketBackend>) {
    let size = data.len();
    let mut queue = lock(&rule.queue);
    let queued = rule.queued_bytes.load(Ordering::Relaxed);
    if queued + size > MAX_QUEUE_BYTES {
        drop(queue);
        backend.drop_packet(meta); // drop -> TCP slows down
        return;
    }
    rule.queued_bytes.fetch_add(size, Ordering::Relaxed);
    queue.push_back(QueuedPacket {
        data: data.to_vec(),
        meta: meta.clone(),
    });
    drop(queue);
    rule.queue_ready.notify_one();
}

/// Release one rule's delayed download packets at its configured rate.
fn pacer_loop(rule: Arc<Rule>, mut pacer: Pacer, backend: Arc<dyn PacketBackend>) {
    let start = Instant::now();
    loop {
        let packet = {
            let mut queue = lock(&rule.queue);
            loop {
                if let Some(packet) = queue.pop_front() {
                    rule.queued_bytes
                        .fetch_sub(packet.data.len(), Ordering::Relaxed);
                    break Some(packet);
                }
                if rule.stop.load(Ordering::Acquire) {
                    break None;
                }
                let (guard, _) = rule
                    .queue_ready
                    .wait_timeout(queue, Duration::from_millis(100))
                    .unwrap_or_else(|e| e.into_inner());
                queue = guard;
            }
        };
        let Some(packet) = packet else {
            break;
        };
        let size = packet.data.len();
        if !rule.stop.load(Ordering::Acquire) {
            // While stopping, flush without delay so no packets get stuck.
            let wait = pacer.delay(size, start.elapsed().as_secs_f64());
            if wait > 0.002 {
                thread::sleep(Duration::from_secs_f64(wait.min(5.0)));
            }
        }
        let _ = backend.send(&packet.data, &packet.meta);
        rule.in_bytes.fetch_add(size as u64, Ordering::Relaxed);
    }
}

/// Find protocol and the local port of a captured IP packet.
///
/// For incoming packets the local port is the destination port, for outgoing
/// packets it is the source port. Packets we cannot parse (fragments, other
/// protocols, extension headers) are returned as `None` and passed through
/// untouched.
pub fn parse_transport(data: &[u8], outbound: bool) -> Option<(u8, u16)> {
    let first = *data.first()?;
    let (protocol, offset) = match first >> 4 {
        4 => {
            if data.len() < 24 {
                return None;
            }
            let ihl = ((first & 0x0F) as usize) * 4;
            if ihl < 20 || data.len() < ihl + 4 {
                return None;
            }
            let fragment = u16::from_be_bytes([data[6], data[7]]);
            if fragment & 0x1FFF != 0 {
                return None; // non-first fragment: no TCP/UDP header
            }
            (data[9], ihl)
        }
        6 => {
            if data.len() < 44 {
                return None;
            }
            let next = data[6];
            if next != PROTO_TCP && next != PROTO_UDP {
                return None; // extension header or other protocol
            }
            (next, 40)
        }
        _ => return None,
    };
    if protocol != PROTO_TCP && protocol != PROTO_UDP {
        return None;
    }
    if data.len() < offset + 4 {
        return None;
    }
    let src = u16::from_be_bytes([data[offset], data[offset + 1]]);
    let dst = u16::from_be_bytes([data[offset + 2], data[offset + 3]]);
    Some((protocol, if outbound { src } else { dst }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeState {
        incoming: VecDeque<(Vec<u8>, bool)>,
        /// (size, outbound, time since open, protocol + local port)
        sent: Vec<(usize, bool, f64, Option<(u8, u16)>)>,
        closed: bool,
    }

    struct FakeBackend {
        state: Mutex<FakeState>,
        ready: Condvar,
        opened_at: Instant,
    }

    impl FakeBackend {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(FakeState::default()),
                ready: Condvar::new(),
                opened_at: Instant::now(),
            })
        }

        fn push(&self, data: Vec<u8>, outbound: bool) {
            lock(&self.state).incoming.push_back((data, outbound));
            self.ready.notify_all();
        }

        fn sent(&self) -> Vec<(usize, bool, f64, Option<(u8, u16)>)> {
            lock(&self.state).sent.clone()
        }

        fn is_closed(&self) -> bool {
            lock(&self.state).closed
        }
    }

    impl PacketBackend for FakeBackend {
        fn recv(&self, buf: &mut [u8]) -> Result<(usize, PacketMeta), String> {
            let mut state = lock(&self.state);
            loop {
                if let Some((packet, outbound)) = state.incoming.pop_front() {
                    let size = packet.len().min(buf.len());
                    buf[..size].copy_from_slice(&packet[..size]);
                    return Ok((
                        size,
                        PacketMeta {
                            outbound,
                            ..PacketMeta::default()
                        },
                    ));
                }
                if state.closed {
                    return Err("handle closed".into());
                }
                state = self
                    .ready
                    .wait_timeout(state, Duration::from_millis(50))
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }

        fn send(&self, data: &[u8], meta: &PacketMeta) -> Result<(), String> {
            let t = self.opened_at.elapsed().as_secs_f64();
            let key = parse_transport(data, meta.outbound);
            lock(&self.state).sent.push((data.len(), meta.outbound, t, key));
            Ok(())
        }

        fn shutdown(&self) {
            lock(&self.state).closed = true;
            self.ready.notify_all();
        }
    }

    fn packet(port: u16, size: usize, outbound: bool) -> Vec<u8> {
        let mut data = vec![0u8; size.max(24)];
        data[0] = 0x45; // IPv4, 20 byte header
        data[9] = PROTO_TCP;
        if outbound {
            data[20..22].copy_from_slice(&port.to_be_bytes()); // source port
        } else {
            data[22..24].copy_from_slice(&port.to_be_bytes()); // destination port
        }
        data
    }

    fn wait_until(condition: impl Fn() -> bool, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if condition() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn parses_ipv4_and_ipv6_transport_headers() {
        assert_eq!(parse_transport(&packet(1234, 40, false), false), Some((6, 1234)));
        assert_eq!(parse_transport(&packet(4321, 40, true), true), Some((6, 4321)));
        let mut v6 = vec![0u8; 44];
        v6[0] = 0x60;
        v6[6] = PROTO_UDP;
        v6[40..42].copy_from_slice(&1234u16.to_be_bytes()); // source port
        v6[42..44].copy_from_slice(&8080u16.to_be_bytes()); // destination port
        assert_eq!(parse_transport(&v6, false), Some((17, 8080)));
        assert_eq!(parse_transport(&v6, true), Some((17, 1234)));
        let mut fragment = packet(80, 40, false);
        fragment[7] = 0x10;
        assert_eq!(parse_transport(&fragment, false), None);
        assert_eq!(parse_transport(&[0, 1, 2], false), None);
    }

    #[test]
    fn rules_work_independently() {
        let backend = FakeBackend::new();
        let b = backend.clone();
        let factory: BackendFactory = Arc::new(move || Ok(b.clone()));
        let scanner: PortScanner = Arc::new(|names: &[String]| {
            let mut map = HashMap::new();
            for name in names {
                match name.as_str() {
                    "a.exe" => {
                        map.insert((PROTO_TCP, 1111u16), "A.exe".to_string());
                    }
                    "b.exe" => {
                        map.insert((PROTO_TCP, 2222u16), "B.exe".to_string());
                    }
                    _ => {}
                }
            }
            map
        });

        let engine = BandwidthEngine::with_parts(factory, scanner);
        engine.add_rule("A.exe", Some(8.0)).unwrap(); // 1,000,000 byte/s
        engine.add_rule("B.exe", None).unwrap(); // measure only
        assert_eq!(engine.rule_count(), 2);
        assert!(engine.has_rule("a.EXE"));
        assert!(engine.running());

        // Wait until the scanner has published the map.
        thread::sleep(Duration::from_millis(80));

        for _ in 0..200 {
            backend.push(packet(1111, 1000, false), false); // A download -> paced
        }
        for _ in 0..200 {
            backend.push(packet(2222, 1000, false), false); // B download -> immediate
        }
        for _ in 0..50 {
            backend.push(packet(3333, 1000, false), false); // unrelated  -> immediate
        }
        for _ in 0..50 {
            backend.push(packet(1111, 1000, true), true); // A upload   -> immediate
        }

        assert!(
            wait_until(|| backend.sent().len() == 500, Duration::from_secs(5)),
            "not all packets were forwarded: {}",
            backend.sent().len()
        );
        let sent = backend.sent();

        // A's download packets are inbound with local port 1111.
        let a_download = |outbound: bool, key: Option<(u8, u16)>| {
            !outbound && key == Some((PROTO_TCP, 1111))
        };
        let finished = sent
            .iter()
            .filter(|(_, outbound, _, key)| a_download(*outbound, *key))
            .map(|(_, _, t, _)| *t)
            .fold(0.0f64, f64::max);
        // 200,000 bytes at 1,000,000 bytes/s need ~0.2 s (minus 30 ms burst).
        assert!(finished >= 0.10, "A was not paced: finished after {finished:.3} s");

        // Everything that is not A's download must have been forwarded much earlier.
        let fast_max = sent
            .iter()
            .filter(|(_, outbound, _, key)| !a_download(*outbound, *key))
            .map(|(_, _, t, _)| *t)
            .fold(0.0f64, f64::max);
        assert!(fast_max < 0.1, "unrelated traffic was delayed: {fast_max:.3} s");

        let snapshot = engine.snapshot();
        assert_eq!(snapshot["a.exe"], (200_000, 50_000));
        assert_eq!(snapshot["b.exe"], (200_000, 0));

        // Removing one rule keeps the filter alive for the other one ...
        engine.remove_rule("A.exe");
        assert!(engine.running());
        assert_eq!(engine.rule_count(), 1);
        assert!(!backend.is_closed());
        // ... removing the last rule closes it.
        engine.remove_rule("B.exe");
        assert!(!engine.running());
        assert!(backend.is_closed());
        assert!(engine.take_error().is_none());
    }

    #[test]
    fn stop_then_immediate_restart_is_safe() {
        let factory: BackendFactory = Arc::new(|| Ok(FakeBackend::new() as Arc<dyn PacketBackend>));
        let scanner: PortScanner = Arc::new(|_| HashMap::new());
        let engine = BandwidthEngine::with_parts(factory, scanner);

        for _ in 0..5 {
            engine.add_rule("A.exe", Some(8.0)).unwrap();
            engine.remove_rule("A.exe");
            assert!(!engine.running());
            assert!(engine.take_error().is_none(), "stale error after restart");
        }
        assert_eq!(engine.rule_count(), 0);
    }

    #[test]
    fn failed_open_leaves_engine_clean_and_can_retry() {
        use std::sync::atomic::AtomicUsize;

        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_factory = attempts.clone();
        let backend = FakeBackend::new();
        let b = backend.clone();
        let factory: BackendFactory = Arc::new(move || {
            if attempts_factory.fetch_add(1, Ordering::SeqCst) == 0 {
                Err("driver files missing".to_string())
            } else {
                Ok(b.clone() as Arc<dyn PacketBackend>)
            }
        });
        let scanner: PortScanner = Arc::new(|_| HashMap::new());
        let engine = BandwidthEngine::with_parts(factory, scanner);

        // The first attempt fails before any rule or thread exists.
        assert!(engine.add_rule("A.exe", Some(8.0)).is_err());
        assert_eq!(engine.rule_count(), 0);
        assert!(!engine.running());
        assert!(engine.take_error().is_none());

        // A second attempt works normally, and stopping closes the filter.
        engine.add_rule("A.exe", Some(8.0)).unwrap();
        assert_eq!(engine.rule_count(), 1);
        assert!(engine.running());
        engine.remove_rule("A.exe");
        assert_eq!(engine.rule_count(), 0);
        assert!(!engine.running());
        assert!(backend.is_closed());
        assert!(engine.take_error().is_none());
    }

    #[test]
    fn rejects_invalid_rules() {
        let backend = FakeBackend::new();
        let b = backend.clone();
        let factory: BackendFactory = Arc::new(move || Ok(b.clone()));
        let scanner: PortScanner = Arc::new(|_| HashMap::new());
        let engine = BandwidthEngine::with_parts(factory, scanner);
        assert!(engine.add_rule("", Some(5.0)).is_err());
        assert!(engine.add_rule("a.exe", Some(0.0)).is_err());
        assert!(engine.add_rule("a.exe", Some(f64::NAN)).is_err());
        assert!(engine.add_rule("a.exe", Some(f64::INFINITY)).is_err());
        assert_eq!(engine.rule_count(), 0);
    }
}
