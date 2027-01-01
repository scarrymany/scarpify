//! Library transfer with a 6-digit code. No account, no central server, and no QR.
//!
//! The device that shows the code opens a temporary HTTP server and announces it
//! on the LAN. Each announcement is a UDP packet with a random session id and the
//! port, never the code. The other device listens, probes, then checks the code
//! over HTTP. The code expires, works once, and five wrong attempts lock the
//! session. Only loopback and private peers are answered. The body is the queue
//! plus the library.
//!
//! Announcements go out of every private IPv4 interface from a socket bound to
//! that interface. A socket bound only to `0.0.0.0` lets Windows pick one NIC,
//! often a virtual adapter, and the phone never hears it. The same packets are
//! also sent to a link-local multicast group, and a probe is answered with a
//! unicast copy, because Android Wi-Fi drops broadcasts unless a multicast lock
//! is held and still delivers a unicast reply.

use std::collections::HashSet;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use socket2::{Domain, Protocol, Socket, Type};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::library::Snapshot;
use crate::model::Track;

const TTL: Duration = Duration::from_secs(90);
const PATH: &str = "/v1/handoff";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackTransfer {
    pub queue: Vec<Track>,
    pub index: i64,
    pub position_ms: u64,
    pub status: String,
    pub repeat: String,
    pub shuffle: bool,
}

struct Running {
    shutdown: Arc<AtomicBool>,
    port: u16,
    threads: Mutex<Vec<JoinHandle<()>>>,
}

pub struct Handoff {
    phone: Mutex<Option<Running>>,
}

impl Handoff {
    pub fn new() -> Self {
        Self {
            phone: Mutex::new(None),
        }
    }

    /// Either device shows a 6-digit code. A UDP announcement carries only a random
    /// session id and the port, never the code. The other device checks the code
    /// over HTTP. Five wrong codes lock the session. The body is the queue plus
    /// the library, so the receiver can merge playlists and liked tracks.
    pub fn start_phone(&self, playback: PlaybackTransfer, library: Snapshot) -> Result<PhoneCode> {
        self.stop_phone();
        let hosts = lan_ipv4();
        if hosts.is_empty() {
            return Err(Error::Unavailable(
                "connect to a local network to show a transfer code".into(),
            ));
        }
        let code = random_code()?;
        let session_id = random_id()?;
        let expires_at_ms = unix_ms().saturating_add(TTL.as_millis() as u64);
        let running = spawn_phone(code.clone(), session_id, playback, library, TTL)?;
        *self.phone_lock() = Some(running);
        Ok(PhoneCode {
            code,
            expires_at_ms,
        })
    }

    pub fn stop_phone(&self) {
        stop_running(self.phone_lock().take());
    }

    fn phone_lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        self.phone
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCode {
    pub code: String,
    pub expires_at_ms: u64,
}

const DISCOVERY_PORT: u16 = 43121;
/// Organization-local group. Broadcasts alone miss Windows virtual adapters and
/// Android Wi-Fi filters, so every beacon is also sent here.
const DISCOVERY_GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 43, 21);
const MAX_WRONG_CODES: u32 = 5;
const ANNOUNCE_MAGIC: &[u8; 4] = b"SCY1";
const PROBE_MAGIC: &[u8; 4] = b"SCYQ";
const BEACON_EVERY: Duration = Duration::from_millis(300);
const DISCOVERY_BUDGET: Duration = Duration::from_secs(5);
const SWEEP: Duration = Duration::from_millis(40);

/// Playback fields stay at the top level; a transfer without a library is still accepted.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneTransfer {
    #[serde(flatten)]
    pub playback: PlaybackTransfer,
    #[serde(default)]
    pub includes_library: bool,
    #[serde(default)]
    pub library: Snapshot,
}

struct PhoneState {
    code: String,
    session_id: [u8; 8],
    expires_at: Instant,
    transfer: PhoneTransfer,
    used: bool,
    failures: u32,
    locked: bool,
}

impl Drop for Handoff {
    fn drop(&mut self) {
        self.stop_phone();
    }
}

fn stop_running(running: Option<Running>) {
    if let Some(running) = running {
        running.shutdown.store(true, Ordering::Relaxed);
        let threads = running
            .threads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .drain(..)
            .collect::<Vec<_>>();
        for thread in threads {
            let _ = thread.join();
        }
    }
}

struct Request {
    method: String,
    path: String,
    token: Option<String>,
}

fn parse_request(raw: &str) -> Option<Request> {
    let mut lines = raw.split("\r\n");
    let mut parts = lines.next()?.split(' ');
    let method = parts.next()?.to_string();
    let target = parts.next()?;
    let path = target.split('?').next()?.to_string();
    let mut token = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("authorization") {
            let value = value.trim();
            let rest = value
                .strip_prefix("Bearer ")
                .or_else(|| value.strip_prefix("bearer "))
                .unwrap_or("");
            if !rest.is_empty() {
                token = Some(rest.trim().to_string());
            }
        }
    }
    Some(Request {
        method,
        path,
        token,
    })
}

fn read_headers(stream: &mut TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 512];
    let mut stalls = 0;
    while !buf.windows(4).any(|window| window == b"\r\n\r\n") {
        if buf.len() > 8 * 1024 {
            return None;
        }
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                stalls = 0;
                buf.extend_from_slice(&tmp[..n]);
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            // Windows hands the accepted socket over still nonblocking. The
            // request can be a moment behind the accept, and treating that as
            // a failed read resets the client.
            Err(err) if err.kind() == ErrorKind::WouldBlock => {
                stalls += 1;
                if stalls > 100 {
                    return None;
                }
                thread::sleep(Duration::from_millis(10));
            }
            Err(_) => return None,
        }
    }
    String::from_utf8(buf).ok()
}

fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: &str) {
    let bytes = body.as_bytes();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type\r\nAccess-Control-Allow-Methods: GET, OPTIONS\r\nAccess-Control-Max-Age: 600\r\n\r\n",
        bytes.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(bytes);
    let _ = stream.flush();
    // A graceful FIN lets the receiver see the body. Dropping a nonblocking
    // socket on Windows often aborts it with WSAECONNRESET instead.
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

pub fn peer_allowed(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || is_lan_v4(ip),
        IpAddr::V6(ip) => ip.is_loopback(),
    }
}

fn is_lan_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _, _] = ip.octets();
    a == 10
        || (a == 192 && b == 168)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 169 && b == 254)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LanNic {
    ip: Ipv4Addr,
    /// Subnet broadcast. Absent on a /31 or /32, which has no broadcast domain.
    broadcast: Option<Ipv4Addr>,
}

fn lan_ipv4() -> Vec<String> {
    let mut hosts: Vec<String> = lan_nics()
        .into_iter()
        .map(|nic| nic.ip.to_string())
        .collect();
    hosts.sort();
    hosts.dedup();
    hosts
}

fn lan_nics() -> Vec<LanNic> {
    let mut nics = Vec::new();
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return nics;
    };
    for interface in interfaces {
        let if_addrs::IfAddr::V4(v4) = interface.addr else {
            continue;
        };
        if let Some(nic) = lan_nic(v4.ip, v4.netmask, v4.broadcast) {
            nics.push(nic);
        }
    }
    nics.sort_by_key(|nic| nic.ip);
    nics.dedup_by_key(|nic| nic.ip);
    nics
}

/// Builds one LAN target from an interface address. A missing or non-contiguous
/// mask still keeps the address and uses a broadcast the OS reported.
fn lan_nic(ip: Ipv4Addr, netmask: Ipv4Addr, reported: Option<Ipv4Addr>) -> Option<LanNic> {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_broadcast() || !is_lan_v4(ip) {
        return None;
    }
    let broadcast = match contiguous_prefix(netmask) {
        Some(prefix) if prefix >= 31 => None,
        Some(_) => usable_broadcast(Some(Ipv4Addr::from(u32::from(ip) | !u32::from(netmask)))),
        None => usable_broadcast(reported),
    };
    Some(LanNic { ip, broadcast })
}

fn contiguous_prefix(mask: Ipv4Addr) -> Option<u32> {
    let bits = u32::from(mask);
    if bits == 0 {
        return None;
    }
    let prefix = bits.leading_ones();
    if prefix == 0 {
        return None;
    }
    let expected = u32::MAX << (32 - prefix);
    (bits == expected).then_some(prefix)
}

fn usable_broadcast(broadcast: Option<Ipv4Addr>) -> Option<Ipv4Addr> {
    broadcast.filter(|ip| !ip.is_unspecified() && !ip.is_loopback() && !ip.is_broadcast())
}

fn tokens_match(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

fn spawn_phone(
    code: String,
    session_id: [u8; 8],
    playback: PlaybackTransfer,
    library: Snapshot,
    ttl: Duration,
) -> Result<Running> {
    let listener =
        TcpListener::bind(("0.0.0.0", 0)).map_err(|err| Error::Unavailable(err.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|err| Error::Unavailable(err.to_string()))?
        .port();
    let shutdown = Arc::new(AtomicBool::new(false));
    let state = Arc::new(Mutex::new(PhoneState {
        code,
        session_id,
        expires_at: Instant::now() + ttl,
        transfer: PhoneTransfer {
            playback,
            includes_library: true,
            library,
        },
        used: false,
        failures: 0,
        locked: false,
    }));
    let flag = shutdown.clone();
    let announce = state.clone();
    let announce_flag = shutdown.clone();
    let (beacons, wifi) = open_discovery();
    let discovery = thread::Builder::new()
        .name("handoff-announce".into())
        .spawn(move || discovery_loop(beacons, wifi, announce_flag, announce, port))
        .map_err(|err| Error::Unavailable(err.to_string()))?;
    let http = thread::Builder::new()
        .name("handoff-phone".into())
        .spawn(move || serve_phone(listener, flag, state));
    let http = match http {
        Ok(thread) => thread,
        Err(err) => {
            shutdown.store(true, Ordering::Relaxed);
            let _ = discovery.join();
            return Err(Error::Unavailable(err.to_string()));
        }
    };
    Ok(Running {
        shutdown,
        port,
        threads: Mutex::new(vec![discovery, http]),
    })
}

/// Sockets that can send and receive on one interface, or on every interface
/// when `nic` is absent. The per-interface socket is what actually leaves the
/// Wi-Fi adapter on a multi-homed Windows host.
struct Beacon {
    socket: UdpSocket,
    nic: Option<LanNic>,
}

#[cfg(not(target_os = "android"))]
type WifiHold = ();

#[cfg(not(target_os = "android"))]
fn take_wifi_hold() -> WifiHold {}

#[cfg(target_os = "android")]
type WifiHold = Option<WifiGuard>;

#[cfg(target_os = "android")]
fn take_wifi_hold() -> WifiHold {
    hold_wifi_locks()
}

#[cfg(target_os = "android")]
struct WifiGuard {
    vm: jni::JavaVM,
    locks: Vec<jni::objects::GlobalRef>,
}

#[cfg(target_os = "android")]
impl Drop for WifiGuard {
    fn drop(&mut self) {
        let Ok(mut env) = self.vm.attach_current_thread() else {
            return;
        };
        for lock in &self.locks {
            let _ = env.call_method(lock, "release", "()V", &[]);
            let _ = env.exception_clear();
        }
        // Delete the global refs while this thread is still attached.
        self.locks.clear();
    }
}

/// Samsung and other Android builds filter multicast, and often broadcast, until
/// the process holds a `MulticastLock`. A high-performance wifi lock keeps the
/// radio from dozing for the few seconds a transfer takes.
#[cfg(target_os = "android")]
fn hold_wifi_locks() -> Option<WifiGuard> {
    use jni::objects::{JObject, JValue};

    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm();
    let context_ptr = ctx.context();
    if vm_ptr.is_null() || context_ptr.is_null() {
        return None;
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm_ptr.cast()) }.ok()?;
    let locks = {
        let mut env = vm.attach_current_thread().ok()?;
        let context = unsafe { JObject::from_raw(context_ptr.cast()) };
        if context.as_raw().is_null() {
            return None;
        }
        let service = env.new_string("wifi").ok()?;
        let wifi = env
            .call_method(
                &context,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::from(&service)],
            )
            .ok()?
            .l()
            .ok()?;
        if wifi.as_raw().is_null() {
            let _ = env.exception_clear();
            return None;
        }
        let mut locks = Vec::new();
        if let Some(lock) = android_lock(&mut env, &wifi, true) {
            locks.push(lock);
        }
        if let Some(lock) = android_lock(&mut env, &wifi, false) {
            locks.push(lock);
        }
        locks
    };
    if locks.is_empty() {
        return None;
    }
    Some(WifiGuard { vm, locks })
}

#[cfg(target_os = "android")]
fn android_lock<'local>(
    env: &mut jni::JNIEnv<'local>,
    wifi: &jni::objects::JObject<'local>,
    multicast: bool,
) -> Option<jni::objects::GlobalRef> {
    use jni::objects::JValue;
    use jni::sys::jint;

    let name = env.new_string("scarpify-handoff").ok()?;
    let lock = if multicast {
        env.call_method(
            wifi,
            "createMulticastLock",
            "(Ljava/lang/String;)Landroid/net/wifi/WifiManager$MulticastLock;",
            &[JValue::from(&name)],
        )
        .ok()?
        .l()
        .ok()?
    } else {
        // WIFI_MODE_FULL_HIGH_PERF. Keeps directed broadcasts and multicast flowing
        // on Galaxy Wi-Fi power save for the length of the transfer.
        const WIFI_MODE_FULL_HIGH_PERF: jint = 3;
        env.call_method(
            wifi,
            "createWifiLock",
            "(ILjava/lang/String;)Landroid/net/wifi/WifiManager$WifiLock;",
            &[JValue::from(WIFI_MODE_FULL_HIGH_PERF), JValue::from(&name)],
        )
        .ok()?
        .l()
        .ok()?
    };
    if lock.as_raw().is_null() {
        return None;
    }
    env.call_method(&lock, "setReferenceCounted", "(Z)V", &[JValue::from(true)])
        .ok()?;
    env.call_method(&lock, "acquire", "()V", &[]).ok()?;
    env.new_global_ref(&lock).ok()
}

fn open_discovery() -> (Vec<Beacon>, WifiHold) {
    // The Android multicast lock has to be held before the IGMP join.
    let wifi = take_wifi_hold();
    (open_beacons(), wifi)
}

fn open_beacons() -> Vec<Beacon> {
    let nics = lan_nics();
    let mut beacons = Vec::new();
    for nic in &nics {
        if let Some(socket) = bind_udp(nic.ip, DISCOVERY_PORT) {
            beacons.push(Beacon {
                socket,
                nic: Some(nic.clone()),
            });
        } else if let Some(socket) = bind_udp(nic.ip, 0) {
            // The fixed port can be excluded (Hyper-V) or busy. An ephemeral
            // socket bound to the interface IP can still emit beacons and
            // receive a unicast reply to its own probe.
            beacons.push(Beacon {
                socket,
                nic: Some(nic.clone()),
            });
        }
    }
    if let Some(socket) = bind_udp(Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT) {
        beacons.push(Beacon { socket, nic: None });
    } else if beacons.is_empty() {
        if let Some(socket) = bind_udp(Ipv4Addr::UNSPECIFIED, 0) {
            beacons.push(Beacon { socket, nic: None });
        }
    }
    beacons
}

fn bind_udp(ip: Ipv4Addr, port: u16) -> Option<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    socket.set_reuse_address(true).ok()?;
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);
    socket.set_broadcast(true).ok()?;
    let _ = socket.set_multicast_loop_v4(true);
    let _ = socket.set_multicast_ttl_v4(1);
    disable_udp_connreset(&socket);
    socket
        .bind(&SocketAddr::new(IpAddr::V4(ip), port).into())
        .ok()?;
    if ip.is_unspecified() {
        let _ = socket.join_multicast_v4(&DISCOVERY_GROUP, &Ipv4Addr::UNSPECIFIED);
        for nic in lan_nics() {
            let _ = socket.join_multicast_v4(&DISCOVERY_GROUP, &nic.ip);
        }
    } else {
        let _ = socket.set_multicast_if_v4(&ip);
        let _ = socket.join_multicast_v4(&DISCOVERY_GROUP, &ip);
    }
    Some(UdpSocket::from(socket))
}

#[cfg(windows)]
fn disable_udp_connreset(socket: &Socket) {
    use std::os::windows::io::AsRawSocket;
    use windows_sys::Win32::Networking::WinSock::WSAIoctl;
    use windows_sys::Win32::System::IO::OVERLAPPED;
    // ICMP port-unreachable otherwise surfaces as WSAECONNRESET and stalls recv.
    const SIO_UDP_CONNRESET: u32 = 0x9800_000C;
    let mut returned = 0u32;
    let disabled: u32 = 0;
    let _ = unsafe {
        WSAIoctl(
            socket.as_raw_socket() as usize,
            SIO_UDP_CONNRESET,
            &disabled as *const u32 as *const std::ffi::c_void,
            std::mem::size_of::<u32>() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut::<OVERLAPPED>(),
            None,
        )
    };
}

#[cfg(not(windows))]
fn disable_udp_connreset(_socket: &Socket) {}

fn send_targets(nic: Option<&LanNic>) -> Vec<SocketAddr> {
    let mut targets = Vec::new();
    match nic {
        Some(nic) => {
            if let Some(broadcast) = nic.broadcast {
                targets.push(SocketAddr::new(IpAddr::V4(broadcast), DISCOVERY_PORT));
            }
        }
        None => {
            for nic in lan_nics() {
                if let Some(broadcast) = nic.broadcast {
                    targets.push(SocketAddr::new(IpAddr::V4(broadcast), DISCOVERY_PORT));
                }
            }
        }
    }
    targets.push(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::BROADCAST),
        DISCOVERY_PORT,
    ));
    targets.push(SocketAddr::new(IpAddr::V4(DISCOVERY_GROUP), DISCOVERY_PORT));
    targets.sort_by_key(|addr| (addr.ip(), addr.port()));
    targets.dedup();
    targets
}

fn send_packet(beacon: &Beacon, packet: &[u8]) {
    for target in send_targets(beacon.nic.as_ref()) {
        let _ = beacon.socket.send_to(packet, target);
    }
}

fn drain(socket: &UdpSocket, mut on_packet: impl FnMut(&[u8], SocketAddr)) {
    let mut buf = [0u8; 64];
    for _ in 0..32 {
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => on_packet(&buf[..n], from),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn discovery_loop(
    beacons: Vec<Beacon>,
    _wifi: WifiHold,
    shutdown: Arc<AtomicBool>,
    state: Arc<Mutex<PhoneState>>,
    http_port: u16,
) {
    for beacon in &beacons {
        let _ = beacon.socket.set_nonblocking(true);
    }
    let mut next_send = Instant::now();
    while !shutdown.load(Ordering::Relaxed) {
        let packet = {
            let state = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let remaining = state.expires_at.saturating_duration_since(Instant::now());
            let expires_at_ms = unix_ms().saturating_add(remaining.as_millis() as u64);
            announcement(state.session_id, http_port, expires_at_ms)
        };
        if Instant::now() >= next_send {
            for beacon in &beacons {
                send_packet(beacon, &packet);
            }
            next_send = Instant::now() + BEACON_EVERY;
        }
        for beacon in &beacons {
            reply_to_probes(&beacon.socket, &packet);
        }
        thread::sleep(SWEEP);
    }
}

fn reply_to_probes(socket: &UdpSocket, packet: &[u8]) {
    let mut buf = [0u8; 64];
    for _ in 0..32 {
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if is_probe(&buf[..n]) && peer_allowed(from.ip()) {
                    let _ = socket.send_to(packet, from);
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
}

fn is_probe(buf: &[u8]) -> bool {
    buf == PROBE_MAGIC
}

pub fn announcement(session_id: [u8; 8], port: u16, expires_at_ms: u64) -> [u8; 22] {
    let mut packet = [0u8; 22];
    packet[..4].copy_from_slice(ANNOUNCE_MAGIC);
    packet[4..12].copy_from_slice(&session_id);
    packet[12..14].copy_from_slice(&port.to_be_bytes());
    packet[14..22].copy_from_slice(&expires_at_ms.to_be_bytes());
    packet
}

/// Listens for phone announcements and pulls playback and the library with the typed code.
pub fn receive_from_phone(code: &str) -> Result<PhoneTransfer> {
    let code = code.trim();
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(Error::Unavailable("invalid code".into()));
    }
    let found = listen_for_phones(DISCOVERY_BUDGET);
    if found.is_empty() {
        return Err(Error::Unavailable(
            "device not found on the local network".into(),
        ));
    }
    let mut last = Error::Unavailable("denied".into());
    for phone in found {
        match pull_phone(&phone, code) {
            Ok(transfer) => return Ok(transfer),
            Err(err) => last = err,
        }
    }
    Err(last)
}

struct Discovered {
    addr: SocketAddr,
}

fn listen_for_phones(budget: Duration) -> Vec<Discovered> {
    let (beacons, _wifi) = open_discovery();
    if beacons.is_empty() {
        return Vec::new();
    }
    collect_announcements(&beacons, budget, true)
}

fn collect_announcements(beacons: &[Beacon], budget: Duration, probe: bool) -> Vec<Discovered> {
    for beacon in beacons {
        let _ = beacon.socket.set_nonblocking(true);
    }
    let deadline = Instant::now() + budget;
    let mut next_probe = Instant::now();
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    let mut first_hit = None;
    while Instant::now() < deadline {
        if probe && Instant::now() >= next_probe {
            for beacon in beacons {
                send_packet(beacon, PROBE_MAGIC);
            }
            next_probe = Instant::now() + BEACON_EVERY;
        }
        for beacon in beacons {
            drain(&beacon.socket, |buf, from| {
                let Some((port, _)) = decode_announcement(buf) else {
                    return;
                };
                if !peer_allowed(from.ip()) {
                    return;
                }
                let addr = SocketAddr::new(from.ip(), port);
                if seen.insert(addr) {
                    found.push(Discovered { addr });
                    if first_hit.is_none() {
                        first_hit = Some(Instant::now());
                    }
                }
            });
        }
        if first_hit.is_some_and(|at| at.elapsed() >= Duration::from_millis(700)) {
            break;
        }
        thread::sleep(SWEEP);
    }
    found
}

fn decode_announcement(buf: &[u8]) -> Option<(u16, u64)> {
    if buf.len() < 22 || &buf[..4] != ANNOUNCE_MAGIC {
        return None;
    }
    let port = u16::from_be_bytes([buf[12], buf[13]]);
    let expires_at_ms = u64::from_be_bytes(buf[14..22].try_into().ok()?);
    // The embedded clock is advisory. A phone and a PC are often minutes apart,
    // and rejecting the packet here looks the same as the device not existing.
    // The HTTP server enforces the real expiry with a monotonic clock.
    if port == 0 {
        return None;
    }
    Some((port, expires_at_ms))
}

fn pull_phone(phone: &Discovered, code: &str) -> Result<PhoneTransfer> {
    let mut stream = TcpStream::connect_timeout(&phone.addr, Duration::from_secs(2))
        .map_err(|err| Error::Unavailable(err.to_string()))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let request = format!(
        "GET {PATH} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {code}\r\nConnection: close\r\n\r\n",
        phone.addr.ip()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|err| Error::Unavailable(err.to_string()))?;
    let mut body = String::new();
    stream
        .read_to_string(&mut body)
        .map_err(|err| Error::Unavailable(err.to_string()))?;
    let (status, payload) =
        split_http(&body).ok_or_else(|| Error::Unavailable("bad response".into()))?;
    match status {
        200 => serde_json::from_str(payload).map_err(|err| Error::Unavailable(err.to_string())),
        429 => Err(Error::Unavailable("locked".into())),
        410 => Err(Error::Unavailable("expired".into())),
        _ => Err(Error::Unavailable("denied".into())),
    }
}

fn split_http(raw: &str) -> Option<(u16, &str)> {
    let (head, body) = raw.split_once("\r\n\r\n")?;
    let status = head.split_whitespace().nth(1)?.parse().ok()?;
    Some((status, body))
}

fn serve_phone(listener: TcpListener, shutdown: Arc<AtomicBool>, state: Arc<Mutex<PhoneState>>) {
    let _ = listener.set_nonblocking(true);
    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, addr)) => handle_phone(stream, addr, &state),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20))
            }
            Err(_) => break,
        }
    }
}

fn handle_phone(mut stream: TcpStream, peer: SocketAddr, state: &Mutex<PhoneState>) {
    // accept() on a nonblocking listener keeps the new socket nonblocking on
    // Windows, so the first read can fail before the request arrives.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    if !peer_allowed(peer.ip()) {
        respond(&mut stream, 403, "Forbidden", "{\"error\":\"lan\"}");
        return;
    }
    let Some(raw) = read_headers(&mut stream) else {
        respond(
            &mut stream,
            400,
            "Bad Request",
            "{\"error\":\"bad request\"}",
        );
        return;
    };
    let Some(request) = parse_request(&raw) else {
        respond(
            &mut stream,
            400,
            "Bad Request",
            "{\"error\":\"bad request\"}",
        );
        return;
    };
    if request.method == "OPTIONS" {
        respond(&mut stream, 204, "No Content", "");
        return;
    }
    if request.method != "GET" || request.path != PATH {
        respond(&mut stream, 404, "Not Found", "{\"error\":\"not found\"}");
        return;
    }
    let Some(code) = request.token else {
        respond(&mut stream, 401, "Unauthorized", "{\"error\":\"denied\"}");
        return;
    };
    match claim_phone(state, &code) {
        PhoneClaim::Denied => respond(&mut stream, 401, "Unauthorized", "{\"error\":\"denied\"}"),
        PhoneClaim::Locked => respond(
            &mut stream,
            429,
            "Too Many Requests",
            "{\"error\":\"locked\"}",
        ),
        PhoneClaim::Expired => respond(&mut stream, 410, "Gone", "{\"error\":\"expired\"}"),
        PhoneClaim::Used => respond(&mut stream, 410, "Gone", "{\"error\":\"used\"}"),
        PhoneClaim::Ready(transfer) => match serde_json::to_string(&transfer) {
            Ok(body) => respond(&mut stream, 200, "OK", &body),
            Err(_) => respond(&mut stream, 500, "Error", "{\"error\":\"encode\"}"),
        },
    }
}

enum PhoneClaim {
    Denied,
    Locked,
    Expired,
    Used,
    Ready(PhoneTransfer),
}

fn claim_phone(state: &Mutex<PhoneState>, code: &str) -> PhoneClaim {
    let mut state = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if state.locked {
        return PhoneClaim::Locked;
    }
    if Instant::now() >= state.expires_at {
        return PhoneClaim::Expired;
    }
    if state.used {
        return PhoneClaim::Used;
    }
    if !tokens_match(code, &state.code) {
        state.failures += 1;
        if state.failures >= MAX_WRONG_CODES {
            state.locked = true;
            return PhoneClaim::Locked;
        }
        return PhoneClaim::Denied;
    }
    state.used = true;
    PhoneClaim::Ready(state.transfer.clone())
}

fn random_code() -> Result<String> {
    let mut bytes = [0u8; 4];
    getrandom::getrandom(&mut bytes).map_err(|err| Error::Unavailable(err.to_string()))?;
    let number = u32::from_be_bytes(bytes) % 1_000_000;
    Ok(format!("{number:06}"))
}

fn random_id() -> Result<[u8; 8]> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|err| Error::Unavailable(err.to_string()))?;
    Ok(bytes)
}

fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;

    fn song() -> Track {
        Track {
            id: "abc".into(),
            provider: Provider::Youtube,
            title: "Song".into(),
            artists: vec!["A".into()],
            album: None,
            duration_ms: Some(1000),
            artwork: None,
            url: None,
        }
    }

    fn playback() -> PlaybackTransfer {
        PlaybackTransfer {
            queue: vec![song()],
            index: 0,
            position_ms: 10,
            status: "paused".into(),
            repeat: "off".into(),
            shuffle: false,
        }
    }

    fn empty_library() -> Snapshot {
        Snapshot {
            liked: Vec::new(),
            recent: Vec::new(),
            collections: Vec::new(),
        }
    }

    fn http_get(port: u16, token: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let request = format!(
            "GET /v1/handoff HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut body = String::new();
        stream.read_to_string(&mut body).unwrap();
        let status = body.split(' ').nth(1).unwrap_or("0").parse().unwrap_or(0);
        (status, body)
    }

    #[test]
    fn only_local_peers_may_connect() {
        assert!(peer_allowed(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(peer_allowed(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20))));
        assert!(peer_allowed(IpAddr::V4(Ipv4Addr::new(10, 0, 2, 2))));
        assert!(!peer_allowed(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!peer_allowed(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1))));
    }

    #[test]
    fn announcement_does_not_contain_the_code() {
        let code = "042817";
        let packet = announcement(*b"session!", 43123, 9_000_000_000_000);
        assert!(String::from_utf8_lossy(&packet).contains("SCY1"));
        assert!(!String::from_utf8_lossy(&packet).contains(code));
        assert_eq!(decode_announcement(&packet).unwrap().0, 43123);
        assert!(is_probe(PROBE_MAGIC));
        assert!(decode_announcement(PROBE_MAGIC).is_none());
        assert!(!is_probe(&packet));
    }

    #[test]
    fn a_clock_skewed_announcement_is_still_a_device() {
        let packet = announcement(*b"session!", 43123, 1);
        assert_eq!(decode_announcement(&packet).unwrap().0, 43123);
    }

    #[test]
    fn each_private_subnet_gets_its_own_broadcast() {
        let nic = lan_nic(
            Ipv4Addr::new(192, 168, 1, 20),
            Ipv4Addr::new(255, 255, 255, 0),
            None,
        )
        .unwrap();
        assert_eq!(nic.broadcast, Some(Ipv4Addr::new(192, 168, 1, 255)));
        let ten = lan_nic(
            Ipv4Addr::new(10, 8, 1, 4),
            Ipv4Addr::new(255, 255, 0, 0),
            None,
        )
        .unwrap();
        assert_eq!(ten.broadcast, Some(Ipv4Addr::new(10, 8, 255, 255)));
        let link_local = lan_nic(
            Ipv4Addr::new(169, 254, 1, 9),
            Ipv4Addr::new(255, 255, 0, 0),
            None,
        )
        .unwrap();
        assert_eq!(
            link_local.broadcast,
            Some(Ipv4Addr::new(169, 254, 255, 255))
        );
        let point_to_point = lan_nic(
            Ipv4Addr::new(172, 16, 0, 2),
            Ipv4Addr::new(255, 255, 255, 255),
            None,
        )
        .unwrap();
        assert_eq!(point_to_point.broadcast, None);
        let reported = lan_nic(
            Ipv4Addr::new(192, 168, 0, 9),
            Ipv4Addr::UNSPECIFIED,
            Some(Ipv4Addr::new(192, 168, 0, 255)),
        )
        .unwrap();
        assert_eq!(reported.broadcast, Some(Ipv4Addr::new(192, 168, 0, 255)));
        assert!(lan_nic(Ipv4Addr::LOCALHOST, Ipv4Addr::new(255, 0, 0, 0), None).is_none());
        assert!(lan_nic(
            Ipv4Addr::new(8, 8, 8, 8),
            Ipv4Addr::new(255, 255, 255, 0),
            None
        )
        .is_none());

        let targets = send_targets(Some(&nic));
        assert!(targets.contains(&SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 255)),
            DISCOVERY_PORT
        )));
        assert!(targets.contains(&SocketAddr::new(
            IpAddr::V4(Ipv4Addr::BROADCAST),
            DISCOVERY_PORT
        )));
        assert!(targets.contains(&SocketAddr::new(
            IpAddr::V4(DISCOVERY_GROUP),
            DISCOVERY_PORT
        )));
        assert!(!targets
            .iter()
            .any(|addr| addr.ip() == IpAddr::V4(Ipv4Addr::new(10, 8, 255, 255))));
    }

    #[test]
    fn a_probe_on_loopback_is_answered_with_the_http_port() {
        let listener = bind_loopback();
        let udp_port = listener.local_addr().unwrap().port();
        let http_port = 24771u16;
        let shutdown = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(PhoneState {
            code: "042817".into(),
            session_id: *b"session!",
            expires_at: Instant::now() + Duration::from_secs(30),
            transfer: PhoneTransfer {
                playback: playback(),
                includes_library: true,
                library: empty_library(),
            },
            used: false,
            failures: 0,
            locked: false,
        }));
        let flag = shutdown.clone();
        let thread = thread::spawn(move || {
            discovery_loop(
                vec![Beacon {
                    socket: listener,
                    nic: None,
                }],
                take_wifi_hold(),
                flag,
                state,
                http_port,
            )
        });
        let client = bind_loopback();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        client
            .send_to(PROBE_MAGIC, (Ipv4Addr::LOCALHOST, udp_port))
            .unwrap();
        let mut buf = [0u8; 64];
        let (n, _) = client.recv_from(&mut buf).expect("probe reply");
        assert_eq!(decode_announcement(&buf[..n]).unwrap().0, http_port);
        assert!(!String::from_utf8_lossy(&buf[..n]).contains("042817"));
        shutdown.store(true, Ordering::Relaxed);
        let _ = thread.join();
    }

    #[test]
    fn a_unicast_announcement_is_collected_without_a_broadcast() {
        let seeker = bind_loopback();
        let seeker_addr = seeker.local_addr().unwrap();
        let sender = bind_loopback();
        let packet = announcement(*b"session!", 12345, unix_ms().saturating_add(60_000));
        sender.send_to(&packet, seeker_addr).unwrap();
        let found = collect_announcements(
            &[Beacon {
                socket: seeker,
                nic: None,
            }],
            Duration::from_secs(2),
            false,
        );
        assert_eq!(found.len(), 1, "expected the unicast announcement");
        assert_eq!(
            found[0].addr,
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 12345)
        );
    }

    fn bind_loopback() -> UdpSocket {
        UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap()
    }

    #[test]
    fn an_old_phone_payload_is_playback_without_a_library() {
        let old = r#"{"queue":[],"index":0,"positionMs":0,"status":"paused","repeat":"off","shuffle":false}"#;
        let parsed: PhoneTransfer = serde_json::from_str(old).unwrap();
        assert!(!parsed.includes_library);
        assert!(parsed.library.collections.is_empty());
        assert!(parsed.playback.queue.is_empty());
    }

    #[test]
    fn phone_code_is_one_time_and_locks_after_five_misses() {
        let running = spawn_phone(
            "042817".into(),
            *b"session!",
            playback(),
            empty_library(),
            Duration::from_secs(30),
        )
        .unwrap();
        let port = running.port;
        let (denied, _) = http_get(port, "000000");
        assert_eq!(denied, 401);
        for _ in 0..3 {
            let _ = http_get(port, "000000");
        }
        let (locked, body) = http_get(port, "000000");
        assert_eq!(locked, 429, "{body}");
        let (still, _) = http_get(port, "042817");
        assert_eq!(still, 429);

        let mut library = empty_library();
        library.collections.push(crate::library::SavedCollection {
            id: "huy".into(),
            origin: crate::library::Origin::User,
            kind: crate::model::CollectionKind::Playlist,
            name: "HUY".into(),
            owner: None,
            artwork: None,
            custom_artwork: Some("data:cover".into()),
            provider: None,
            source: None,
            created_at: 1,
            pinned: false,
            tracks: Vec::new(),
        });
        let fresh = spawn_phone(
            "111111".into(),
            *b"session2",
            playback(),
            library,
            Duration::from_secs(30),
        )
        .unwrap();
        let (ok, body) = http_get(fresh.port, "111111");
        assert_eq!(ok, 200, "{body}");
        assert!(body.contains("\"Song\""));
        assert!(body.contains("\"includesLibrary\":true"));
        assert!(body.contains("\"HUY\""));
        assert!(body.contains("data:cover"));
        let payload = body.split("\r\n\r\n").nth(1).unwrap();
        let transfer: PhoneTransfer = serde_json::from_str(payload).unwrap();
        assert_eq!(transfer.library.collections[0].name, "HUY");
        let (used, _) = http_get(fresh.port, "111111");
        assert_eq!(used, 410);
        fresh.shutdown.store(true, Ordering::Relaxed);
        running.shutdown.store(true, Ordering::Relaxed);
    }
}
