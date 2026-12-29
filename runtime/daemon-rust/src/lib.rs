use std::collections::VecDeque;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command as ProcessCommand, Output as ProcessOutput, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

mod app_controls;
mod app_runtime;
mod bypass_policy;
mod conditional;
mod dexopt;
mod diagnostics;
mod foreground_app;
mod foreground_fps;
mod fps_record;
mod mtk_control;
mod profile_manager;
mod service_control;
mod subsystem_clocks;
mod system_colors;
mod telemetry;
mod touch_resampler;

pub const SOCKET_NAME: &str = "dash_essentiald_v15";
pub const REVERSE_SOCKET_NAME: &str = "dash_essential_app_v15";
pub const PROTOCOL_VERSION: &str = "13.6";
const LOOPBACK_PORT: u16 = 732;

const AF_UNIX: i32 = 1;
#[cfg(target_os = "android")]
const AF_NETLINK: i32 = 16;
const SOCK_STREAM: i32 = 1;
#[cfg(target_os = "android")]
const SOCK_DGRAM: i32 = 2;
const SOCK_CLOEXEC: i32 = 0x80000;
#[cfg(target_os = "android")]
const NETLINK_KOBJECT_UEVENT: i32 = 15;
const SOL_SOCKET: i32 = 1;
const SO_PEERCRED: i32 = 17;

#[repr(C)]
struct SockAddrUn {
    sun_family: u16,
    sun_path: [i8; 108],
}

#[repr(C)]
struct UCred {
    pid: i32,
    uid: u32,
    gid: u32,
}

#[repr(C)]
#[cfg(target_os = "android")]
struct SockAddrNl {
    nl_family: u16,
    nl_pad: u16,
    nl_pid: u32,
    nl_groups: u32,
}

unsafe extern "C" {
    fn socket(domain: i32, ty: i32, protocol: i32) -> i32;
    fn bind(fd: i32, addr: *const c_void, len: u32) -> i32;
    fn listen(fd: i32, backlog: i32) -> i32;
    fn accept4(fd: i32, addr: *mut c_void, len: *mut u32, flags: i32) -> i32;
    fn connect(fd: i32, addr: *const c_void, len: u32) -> i32;
    fn getsockopt(fd: i32, level: i32, name: i32, value: *mut c_void, len: *mut u32) -> i32;
    #[cfg(target_os = "android")]
    fn recv(fd: i32, buf: *mut c_void, len: usize, flags: i32) -> isize;
    fn close(fd: i32) -> i32;
}

#[cfg(target_os = "android")]
mod vendor_binder;

#[cfg(not(target_os = "android"))]
mod vendor_binder {
    pub fn touch_available() -> bool {
        false
    }
    pub fn display_available() -> bool {
        false
    }
    pub fn set_touch_mode(_: i32, _: i32, _: i32) -> bool {
        false
    }
    pub fn set_display_feature(_: i32, _: i32, _: i32) -> bool {
        false
    }
}

static TOUCH_STATE: AtomicI32 = AtomicI32::new(-1);
static TOUCH_SUSTAINED_RATE: AtomicI32 = AtomicI32::new(-1);
static TOUCH_INSTANT_RATE: AtomicI32 = AtomicI32::new(-1);
static TOUCH_PANEL: AtomicI32 = AtomicI32::new(0);
static TOUCH_CONTROL_PATH: AtomicI32 = AtomicI32::new(0);
static DISPLAY_COLOR_STATE: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_TEMP_STATE: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_SUNLIGHT_STATE: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_SILKY_STATE: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_VIDEO_STATE: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_DOLBY_STATE: AtomicI32 = AtomicI32::new(-1);
static PERFORMANCE_STATE: AtomicI32 = AtomicI32::new(-1);

fn abstract_addr(name: &str) -> Result<(SockAddrUn, u32), String> {
    let bytes = name.as_bytes();
    if bytes.len() + 1 >= 108 {
        return Err("socket name too long".into());
    }

    let mut addr = SockAddrUn {
        sun_family: AF_UNIX as u16,
        sun_path: [0; 108],
    };
    addr.sun_path[0] = 0;
    for (i, b) in bytes.iter().enumerate() {
        addr.sun_path[i + 1] = *b as i8;
    }
    Ok((addr, (2 + 1 + bytes.len()) as u32))
}

pub fn bind_listener(name: &str) -> Result<RawFd, String> {
    let (addr, len) = abstract_addr(name)?;
    let fd = unsafe { socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(format!(
            "socket failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    if unsafe { bind(fd, &addr as *const _ as *const c_void, len) } != 0 {
        let e = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("bind failed: {e}"));
    }
    if unsafe { listen(fd, 16) } != 0 {
        let e = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("listen failed: {e}"));
    }
    Ok(fd)
}

pub fn accept_stream(listener: RawFd) -> Result<UnixStream, String> {
    let fd = unsafe {
        accept4(
            listener,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            SOCK_CLOEXEC,
        )
    };
    if fd < 0 {
        return Err(format!(
            "accept failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(unsafe { UnixStream::from_raw_fd(fd) })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AppUidPolicy {
    Enforce(u32),
    EnforceAppId(u32),
    Reject,
}

static APP_UID_POLICY: OnceLock<AppUidPolicy> = OnceLock::new();
static APP_CLIENT_SEEN: AtomicI32 = AtomicI32::new(0);
static APP_CLIENT_TRANSPORT: AtomicI32 = AtomicI32::new(0);

fn package_app_id_from_packages_list(contents: &str, package: &str) -> Option<u32> {
    contents.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        if fields.next()? != package {
            return None;
        }
        fields
            .next()?
            .parse::<u32>()
            .ok()
            .filter(|uid| *uid >= 10_000)
            .map(|uid| uid % 100_000)
    })
}

fn configured_app_uid_policy() -> AppUidPolicy {
    *APP_UID_POLICY.get_or_init(|| match std::env::var("DASH_APP_UID") {
        Err(std::env::VarError::NotPresent) => match std::env::var("DASH_APP_PACKAGE") {
            Err(std::env::VarError::NotPresent) => AppUidPolicy::Reject,
            Err(std::env::VarError::NotUnicode(_)) => AppUidPolicy::Reject,
            Ok(package) => fs::read_to_string("/data/system/packages.list")
                .ok()
                .and_then(|contents| package_app_id_from_packages_list(&contents, &package))
                .map(AppUidPolicy::EnforceAppId)
                .unwrap_or(AppUidPolicy::Reject),
        },
        Err(std::env::VarError::NotUnicode(_)) => AppUidPolicy::Reject,
        Ok(value) => value
            .parse::<u32>()
            .ok()
            .filter(|uid| *uid >= 10_000)
            .map(AppUidPolicy::Enforce)
            .unwrap_or(AppUidPolicy::Reject),
    })
}

fn peer_uid(stream: &UnixStream) -> Result<u32, String> {
    let mut credentials = UCred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut length = std::mem::size_of::<UCred>() as u32;
    let result = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            SOL_SOCKET,
            SO_PEERCRED,
            &mut credentials as *mut UCred as *mut c_void,
            &mut length,
        )
    };
    if result != 0 {
        return Err(format!(
            "SO_PEERCRED failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    if length != std::mem::size_of::<UCred>() as u32 {
        return Err(format!("unexpected SO_PEERCRED length: {length}"));
    }
    Ok(credentials.uid)
}

fn tcp_endpoint(value: &str) -> Option<(&str, u16)> {
    let (address, port) = value.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    Some((address, port))
}

fn tcp_client_uid_from_table(table: &str, server_port: u16, client_port: u16) -> Option<u32> {
    table.lines().skip(1).find_map(|line| {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.len() < 8 || fields[3] != "01" {
            return None;
        }
        let (local_address, local_port) = tcp_endpoint(fields[1])?;
        let (remote_address, remote_port) = tcp_endpoint(fields[2])?;
        if local_address != "0100007F"
            || remote_address != "0100007F"
            || local_port != client_port
            || remote_port != server_port
        {
            return None;
        }
        fields[7].parse::<u32>().ok()
    })
}

fn tcp_peer_uid(stream: &TcpStream) -> Result<u32, String> {
    let server_port = stream
        .local_addr()
        .map_err(|error| format!("loopback local address: {error}"))?
        .port();
    let client_port = stream
        .peer_addr()
        .map_err(|error| format!("loopback peer address: {error}"))?
        .port();

    let mut last_read_error = None;
    // Android's proc socket table can lag accept() briefly on vendor kernels.
    // Stay within the app's three-second request timeout, but do not reject a
    // legitimate package connection merely because the first snapshot raced.
    for _ in 0..500 {
        match read_node_text("/proc/net/tcp") {
            Ok(table) => {
                if let Some(uid) = tcp_client_uid_from_table(&table, server_port, client_port) {
                    return Ok(uid);
                }
            }
            Err(error) => last_read_error = Some(error.to_string()),
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    Err(format!(
        "loopback peer UID unavailable from /proc/net/tcp for 127.0.0.1:{client_port} -> 127.0.0.1:{server_port}{}",
        last_read_error
            .map(|error| format!(" ({error})"))
            .unwrap_or_default()
    ))
}

fn client_uid_allowed(peer: u32, policy: AppUidPolicy) -> bool {
    peer == 0
        || match policy {
            AppUidPolicy::Enforce(expected) => peer == expected,
            AppUidPolicy::EnforceAppId(expected) => peer >= 10_000 && peer % 100_000 == expected,
            AppUidPolicy::Reject => false,
        }
}

fn record_app_client(peer: u32, transport: i32) {
    if peer != 0 {
        APP_CLIENT_SEEN.store(1, Ordering::Release);
        APP_CLIENT_TRANSPORT.store(transport, Ordering::Release);
    }
}

pub fn connect_stream(name: &str) -> Result<UnixStream, String> {
    let (addr, len) = abstract_addr(name)?;
    let fd = unsafe { socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0) };
    if fd < 0 {
        return Err(format!(
            "socket failed: {}",
            std::io::Error::last_os_error()
        ));
    }
    if unsafe { connect(fd, &addr as *const _ as *const c_void, len) } != 0 {
        let e = std::io::Error::last_os_error();
        unsafe { close(fd) };
        return Err(format!("connect failed: {e}"));
    }
    Ok(unsafe { UnixStream::from_raw_fd(fd) })
}

/// The size of the buffer a kernel node is read into.
///
/// A node's reported size is often zero, and the standard library then reads
/// it through a 32-byte stack probe. A driver is not required to honour the
/// length it is given: the Novatek touch driver copies a fixed 64-byte block
/// into the caller's buffer whatever length was asked for, so that probe
/// overflows, the bytes past its end are zeroes, and the saved return
/// address is zeroed. A buffer larger than any fixed block such a driver
/// copies keeps the read inside the allocation.
const NODE_READ_BUFFER: usize = 4096;

/// The most a node is allowed to yield in one read.
const NODE_READ_LIMIT: usize = 1024 * 1024;

/// Reads a node as text without the standard library's small stack probe.
///
/// The content is taken from the length the read reported and never from the
/// whole buffer, so a driver that copies more than it reports cannot extend
/// the value. The read goes on until the node says it has no more, because a
/// node that hands out its content in pieces hands out a short piece before
/// the end of it. A driver that answers with the same short piece every time
/// is read once, so its answer cannot fill the value with itself.
pub(crate) fn read_node_text<P: AsRef<Path>>(path: P) -> std::io::Result<String> {
    let path = path.as_ref();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; NODE_READ_BUFFER];
    let mut content: Vec<u8> = Vec::with_capacity(NODE_READ_BUFFER);
    let mut previous: Vec<u8> = Vec::new();
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        let chunk = &buffer[..count];
        if count < buffer.len() && !previous.is_empty() && chunk == previous.as_slice() {
            break;
        }
        content.extend_from_slice(chunk);
        previous.clear();
        previous.extend_from_slice(chunk);
        if content.len() >= NODE_READ_LIMIT {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&content).into_owned())
}

/// Reads a node until it answers with something.
///
/// The Novatek rate node answers every other read with nothing, so a single
/// empty read is not evidence that the node is empty.
fn read_node_text_retry(path: &Path, attempts: usize) -> std::io::Result<String> {
    let mut content = String::new();
    for attempt in 0..attempts.max(1) {
        content = read_node_text(path)?;
        if !content.trim().is_empty() {
            break;
        }
        if attempt + 1 < attempts.max(1) {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(content)
}

fn read_trimmed<P: AsRef<Path>>(path: P) -> Result<String, String> {
    read_node_text(path.as_ref())
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("read {}: {e}", path.as_ref().display()))
}

/// Reads a node until it answers with something, and trims it.
fn read_trimmed_retry<P: AsRef<Path>>(path: P, attempts: usize) -> Result<String, String> {
    read_node_text_retry(path.as_ref(), attempts)
        .map(|s| s.trim().to_string())
        .map_err(|e| format!("read {}: {e}", path.as_ref().display()))
}

fn write_verified(path: &Path, value: &str) -> Result<String, String> {
    service_control::write(path, format!("{value}\n"))
        .map_err(|e| format!("write {}: {e}", path.display()))?;
    read_trimmed(path)
}

const DASH_MAX_FCC_UA: i64 = 22_000_000;
const BYPASS_CHARGING_PATHS: [&str; 2] = [
    "/sys/class/power_supply/battery/bypass_charging",
    "/sys/class/power_supply/battery/bypass_charge",
];

static CHARGING_LAST_USB_ONLINE: AtomicI32 = AtomicI32::new(-1);
static CHARGING_BOOT_RESTORE_DONE: AtomicI32 = AtomicI32::new(0);

fn charging_path() -> PathBuf {
    PathBuf::from("/sys/class/power_supply/usb/sic_mode")
}

fn charging_fcc_path() -> Option<PathBuf> {
    [
        "/sys/class/power_supply/battery/constant_charge_current",
        "/sys/class/power_supply/bms/constant_charge_current",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| path.exists())
}

fn bypass_charging_path() -> Option<PathBuf> {
    let capability = Path::new("/sys/class/power_supply/battery/bypass_charging_supported");
    if !Path::new("/sys/class/power_supply/battery/bypass_charging_active").exists()
        || read_trimmed(capability)
            .ok()
            .and_then(|value| parse_kernel_bool(&value))
            != Some(true)
    {
        return None;
    }
    BYPASS_CHARGING_PATHS
        .into_iter()
        .map(PathBuf::from)
        .find(|path| path.exists())
}

fn parse_kernel_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "y" | "yes" | "true" | "on" | "enabled" => Some(true),
        "0" | "n" | "no" | "false" | "off" | "disabled" => Some(false),
        _ => None,
    }
}

fn bypass_charging_state() -> i32 {
    bypass_charging_path()
        .and_then(|path| read_trimmed(path).ok())
        .and_then(|value| parse_kernel_bool(&value))
        .map(i32::from)
        .unwrap_or(-1)
}

fn apply_bypass_charging(enabled: bool) -> Result<(), String> {
    let path = bypass_charging_path()
        .ok_or_else(|| "bypass charging is not supported by this kernel".to_string())?;
    // The OEM driver restarts its neutral-current observation on a write,
    // including a repeated enable. Reads, page changes and wake restoration
    // must not restart that hardware settling interval.
    if read_trimmed(&path)
        .ok()
        .and_then(|value| parse_kernel_bool(&value))
        == Some(enabled)
    {
        return Ok(());
    }
    let requested = if enabled { "1" } else { "0" };
    let readback = write_verified(&path, requested)?;
    let actual = parse_kernel_bool(&readback)
        .ok_or_else(|| format!("bypass charging readback is invalid: {readback}"))?;
    if actual != enabled {
        return Err(format!(
            "bypass charging verify failed: requested {}, live {}",
            i32::from(enabled),
            i32::from(actual)
        ));
    }
    Ok(())
}

#[derive(Default)]
struct BypassPolicyRuntime {
    selection: Option<(bool, i32)>,
    held: bool,
    last_write: Option<Instant>,
}

static BYPASS_POLICY: OnceLock<Mutex<BypassPolicyRuntime>> = OnceLock::new();
static BYPASS_TRANSACTION: Mutex<()> = Mutex::new(());
static BYPASS_POLICY_ERROR: AtomicI32 = AtomicI32::new(0);
static BYPASS_MONITOR_DIRTY: Mutex<bool> = Mutex::new(true);
static BYPASS_MONITOR_WAKE: Condvar = Condvar::new();

fn wake_bypass_monitor() {
    if let Ok(mut dirty) = BYPASS_MONITOR_DIRTY.lock() {
        *dirty = true;
    }
    BYPASS_MONITOR_WAKE.notify_one();
}

fn reconcile_bypass(enabled: bool, threshold: i32, explicit: bool) -> Result<(), String> {
    let mut policy = BYPASS_POLICY
        .get_or_init(|| Mutex::new(BypassPolicyRuntime::default()))
        .lock()
        .map_err(|_| "bypass policy lock poisoned".to_string())?;
    let live = bypass_charging_state();
    if live < 0 {
        return Err("bypass charging is not supported by this kernel".into());
    }
    if policy.selection != Some((enabled, threshold)) {
        // Recover the threshold latch from the real hardware after a daemon
        // restart, rather than briefly resuming charging in its release band.
        policy.held = live == 1;
        policy.selection = Some((enabled, threshold));
    }
    let desired = bypass_policy::target(
        enabled,
        threshold,
        battery("capacity").parse::<i32>().ok(),
        policy.held,
    )?;
    let transition = desired != policy.held;
    if live != i32::from(desired) {
        // Events drive normal transitions. Bound retries of a vendor conflict;
        // never run a sysfs write loop or restart an unchanged request.
        if !explicit
            && !transition
            && policy
                .last_write
                .is_some_and(|time| time.elapsed() < Duration::from_secs(5))
        {
            return Ok(());
        }
        policy.last_write = Some(Instant::now());
        apply_bypass_charging(desired)?;
    }
    policy.held = desired;
    BYPASS_POLICY_ERROR.store(0, Ordering::Release);
    Ok(())
}

fn maintain_bypass_policy() {
    let Some(_transaction) = BYPASS_TRANSACTION.lock().ok() else {
        return;
    };
    let state = persisted_state().lock().ok().map(|state| state.clone());
    if let Some(state) = state.filter(|state| state.bypass_charging == 1)
        && let Err(error) = reconcile_bypass(true, state.bypass_threshold, false)
        && BYPASS_POLICY_ERROR.swap(1, Ordering::AcqRel) == 0
    {
        eprintln!("DASH_BYPASS_POLICY_FAIL {error}");
    }
}

fn configure_bypass(enabled: Option<bool>, threshold: Option<i32>) -> Result<(), String> {
    let _transaction = BYPASS_TRANSACTION
        .lock()
        .map_err(|_| "bypass transaction poisoned")?;
    let old = persisted_state()
        .lock()
        .map_err(|_| "persisted state poisoned")?
        .clone();
    let threshold_only = enabled.is_none();
    let enabled = enabled.unwrap_or(old.bypass_charging == 1);
    let threshold = threshold.unwrap_or(old.bypass_threshold);
    if !bypass_policy::valid_threshold(threshold) {
        return Err("invalid bypass threshold".into());
    }
    if threshold_only && !enabled {
        if bypass_charging_path().is_none() {
            return Err("bypass charging is not supported by this kernel".into());
        }
        // Selecting a future threshold while OFF must not change hardware.
        return mutate_persisted_state(|state| state.bypass_threshold = threshold);
    }
    if enabled && old.bypass_charging != 1 && old.charging > 0 && charging_fcc_path().is_some() {
        // While armed, threshold charging belongs to OEM, not a saved watt tier.
        apply_charging_profile(0)?;
    }
    reconcile_bypass(enabled, threshold, true)?;
    if let Err(error) = mutate_persisted_state(|state| {
        state.bypass_charging = i32::from(enabled);
        state.bypass_threshold = threshold;
    }) {
        let _ = reconcile_bypass(old.bypass_charging == 1, old.bypass_threshold, true);
        return Err(error);
    }
    if !enabled && old.bypass_charging == 1 && charging_fcc_path().is_some() {
        apply_charging_profile(normalize_charging_profile(old.charging))?;
    }
    wake_bypass_monitor();
    Ok(())
}

fn valid_charging_profile(profile: i32) -> bool {
    matches!(profile, 0 | 25 | 33 | 65 | 85 | 90)
}

fn normalize_charging_profile(profile: i32) -> i32 {
    match profile {
        // v1.18.x stored the old boost switch as 8. Preserve that intent as
        // the full Dash charging tier after upgrading.
        8 => 90,
        value if valid_charging_profile(value) => value,
        _ => 0,
    }
}

fn charging_profile_fcc_ua(profile: i32) -> Option<i64> {
    match profile {
        25 => Some(6_111_000),
        33 => Some(8_067_000),
        65 => Some(15_889_000),
        85 => Some(20_778_000),
        90 => Some(DASH_MAX_FCC_UA),
        _ => None,
    }
}

fn read_i64(path: &Path) -> Option<i64> {
    read_trimmed(path).ok()?.parse::<i64>().ok()
}

fn write_charging_if_present(path: &Path, value: &str) -> Result<Option<String>, String> {
    if path.exists() {
        write_verified(path, value).map(Some)
    } else {
        Ok(None)
    }
}

fn apply_charging_profile(profile: i32) -> Result<(), String> {
    if !valid_charging_profile(profile) {
        return Err("invalid charging profile".into());
    }

    let fcc_path = charging_fcc_path()
        .ok_or_else(|| "Dash FCC charging control is unavailable".to_string())?;

    if profile == 0 {
        // Release any Dash Essential ceiling once, then return ownership to
        // the ROM and charger controller. This does not touch thermal_remove,
        // JEITA, OVP/OCP, or any charger-IC emergency protection.
        let _ = write_charging_if_present(&charging_path(), "0")?;
        let _ = write_verified(&fcc_path, &DASH_MAX_FCC_UA.to_string())?;
        CHARGING_LAST_USB_ONLINE.store(
            usb("online").parse::<i32>().unwrap_or(-1),
            Ordering::Release,
        );
        return Ok(());
    }

    let target = charging_profile_fcc_ua(profile)
        .ok_or_else(|| "charging profile has no FCC mapping".to_string())?;

    // Establish the current ceiling before requesting Xiaomi's authenticated
    // fast-charge path. A lower immediate readback is valid battery/charger
    // taper; a value above the requested ceiling is not.
    let actual = write_verified(&fcc_path, &target.to_string())?
        .parse::<i64>()
        .map_err(|_| "charging FCC readback is invalid".to_string())?;
    if actual > target {
        return Err(format!(
            "charging FCC verify failed: requested <= {target}, live {actual}"
        ));
    }

    let _ = write_charging_if_present(&charging_path(), "8")?;
    CHARGING_LAST_USB_ONLINE.store(
        usb("online").parse::<i32>().unwrap_or(-1),
        Ordering::Release,
    );
    Ok(())
}

#[cfg(target_os = "android")]
fn maintain_charging_state(profile: i32, bypass_charging: i32) -> Result<(), String> {
    let profile = normalize_charging_profile(profile);
    let online = usb("online").parse::<i32>().unwrap_or(-1);
    let previous_online = CHARGING_LAST_USB_ONLINE.swap(online, Ordering::AcqRel);

    if bypass_charging == 1 {
        maintain_bypass_policy();
        if previous_online != online {
            wake_bypass_monitor();
        }
        return Ok(());
    }
    if online != 1 || previous_online == 1 {
        return Ok(());
    }

    if profile != 0 {
        apply_charging_profile(profile)?;
    }

    Ok(())
}

fn normalize_reported_power_w(raw: i64) -> i32 {
    if raw <= 0 {
        -1
    } else if raw <= 500 {
        raw as i32
    } else if raw <= 500_000 {
        (raw / 1_000) as i32
    } else {
        (raw / 1_000_000) as i32
    }
}

fn charging_adapter_watts() -> i32 {
    [usb("apdo_max"), usb("power_max"), bms("adapting_power")]
        .into_iter()
        .filter_map(|value| value.parse::<i64>().ok())
        .map(normalize_reported_power_w)
        .max()
        .unwrap_or(-1)
}

fn battery(name: &str) -> String {
    read_trimmed(format!("/sys/class/power_supply/battery/{name}"))
        .unwrap_or_else(|_| "NA".to_string())
}

fn usb(name: &str) -> String {
    read_trimmed(format!("/sys/class/power_supply/usb/{name}")).unwrap_or_else(|_| "NA".to_string())
}

fn bms(name: &str) -> String {
    read_trimmed(format!("/sys/class/power_supply/bms/{name}")).unwrap_or_else(|_| "NA".to_string())
}

fn sanitize(value: String) -> String {
    value.replace(';', ",").replace(['\n', '\r'], " ")
}

fn read_cpu_online_mask_string() -> String {
    read_trimmed("/sys/devices/system/cpu/online").unwrap_or_else(|_| "NA".into())
}

fn live_cpu_mask() -> i32 {
    let mut mask = 0x01;

    for cpu in 1..=7 {
        let path = format!("/sys/devices/system/cpu/cpu{cpu}/online");

        if read_trimmed(&path)
            .map(|value| value == "1")
            .unwrap_or(false)
        {
            mask |= 1 << cpu;
        }
    }

    mask
}

fn core_ctl_paths() -> Vec<PathBuf> {
    let mut paths = Vec::<PathBuf>::new();

    for cpu in 0..=7 {
        let path = PathBuf::from(format!("/sys/devices/system/cpu/cpu{cpu}/core_ctl/enable"));

        if path.exists() && !paths.contains(&path) {
            paths.push(path);
        }
    }

    for policy in [0, 4, 7] {
        let path = PathBuf::from(format!(
            "/sys/devices/system/cpu/cpufreq/policy{policy}/core_ctl/enable"
        ));

        if path.exists() && !paths.contains(&path) {
            paths.push(path);
        }
    }

    let global = PathBuf::from("/sys/devices/system/cpu/core_ctl/enable");

    if global.exists() && !paths.contains(&global) {
        paths.push(global);
    }

    paths
}

fn set_core_ctl_enabled(enabled: bool) -> Result<usize, String> {
    let paths = core_ctl_paths();

    CORE_CTL_NODE_COUNT.store(paths.len() as i32, Ordering::Release);

    let desired = if enabled { "1" } else { "0" };

    for path in &paths {
        let actual = write_verified(path, desired)?;

        if actual != desired {
            return Err(format!("core_ctl verify {}={actual}", path.display()));
        }
    }

    Ok(paths.len())
}

fn write_cpu_online(cpu: usize, online: bool) -> Result<(), String> {
    if !(1..=7).contains(&cpu) {
        return Err("CPU0 is pinned online; valid manual cores are CPU1-CPU7".into());
    }

    let path = PathBuf::from(format!("/sys/devices/system/cpu/cpu{cpu}/online"));

    if !path.exists() {
        return Err(format!("CPU{cpu} online node missing"));
    }

    let desired = if online { "1" } else { "0" };
    // Avoid redundant hotplug transitions. Vendor CPU teardown can briefly
    // return EBUSY while migrating work; retry only that transient, finitely.
    if read_trimmed(&path)? == desired {
        return Ok(());
    }
    for attempt in 0..3 {
        match service_control::write(&path, format!("{desired}\n")) {
            Ok(()) => break,
            Err(error) if error.raw_os_error() == Some(16) && attempt < 2 => {
                std::thread::sleep(Duration::from_millis(20 * (attempt + 1)));
            }
            Err(error) => return Err(format!("write {}: {error}", path.display())),
        }
    }
    let actual = read_trimmed(&path)?;

    if actual != desired {
        return Err(format!(
            "CPU{cpu} online verify expected={desired} actual={actual}"
        ));
    }

    Ok(())
}

fn apply_saved_cpu_mask(mask: i32) -> Result<(), String> {
    let mask = (mask | 0x01) & 0xFF;

    for cpu in 1..=7 {
        if (mask & (1 << cpu)) != 0 {
            write_cpu_online(cpu, true)?;
        }
    }

    for cpu in 1..=7 {
        if (mask & (1 << cpu)) == 0 {
            write_cpu_online(cpu, false)?;
        }
    }

    let actual = live_cpu_mask();

    if actual != mask {
        return Err(format!(
            "CPU online mask verify expected=0x{mask:02x} actual=0x{actual:02x}"
        ));
    }

    Ok(())
}

fn set_cpu_manual(enabled: bool) -> Result<(), String> {
    CPU_WRITE_ACK.store(-1, Ordering::Release);

    let result = (|| -> Result<(), String> {
        if enabled {
            let _ = set_core_ctl_enabled(false)?;
            let current = live_cpu_mask();

            mutate_persisted_state(|state| {
                state.cpu_manual = 1;
                state.cpu_online_mask = current | 0x01;
            })?;
        } else {
            apply_saved_cpu_mask(0xFF)?;
            let _ = set_core_ctl_enabled(true)?;

            mutate_persisted_state(|state| {
                state.cpu_manual = 0;
                state.cpu_online_mask = 0xFF;
            })?;
        }

        Ok(())
    })();

    CPU_WRITE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);

    result
}

fn set_cpu_core(cpu: usize, online: bool) -> Result<(), String> {
    let manual = persisted_state()
        .lock()
        .ok()
        .map(|state| state.cpu_manual == 1)
        .unwrap_or(false);

    if !manual {
        CPU_WRITE_ACK.store(0, Ordering::Release);
        return Err("manual CPU core control is disabled".into());
    }

    CPU_WRITE_ACK.store(-1, Ordering::Release);

    match write_cpu_online(cpu, online) {
        Ok(()) => {
            let mask = live_cpu_mask();

            let persisted = mutate_persisted_state(|state| {
                state.cpu_online_mask = mask | 0x01;
            });
            CPU_WRITE_ACK.store(if persisted.is_ok() { 1 } else { 0 }, Ordering::Release);
            persisted
        }
        Err(error) => {
            CPU_WRITE_ACK.store(0, Ordering::Release);
            Err(error)
        }
    }
}

fn restore_cpu_state() {
    let state = persisted_state()
        .lock()
        .ok()
        .map(|state| state.clone())
        .unwrap_or_default();

    if state.cpu_manual == 1 {
        let result =
            set_core_ctl_enabled(false).and_then(|_| apply_saved_cpu_mask(state.cpu_online_mask));

        CPU_WRITE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);
    } else if state.cpu_manual == 0 {
        let result = apply_saved_cpu_mask(0xFF).and_then(|_| set_core_ctl_enabled(true));

        CPU_WRITE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);

        if result.is_ok() {
            let _ = mutate_persisted_state(|state| {
                state.cpu_manual = 0;
                state.cpu_online_mask = 0xFF;
            });
        }
    }
}

fn cpu_freq(cpu: usize) -> String {
    let candidates = [
        format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/scaling_cur_freq"),
        format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/cpuinfo_cur_freq"),
    ];
    for p in candidates {
        if let Ok(v) = read_trimmed(&p) {
            return v;
        }
    }
    "NA".into()
}

fn policy_governor(policy: i32) -> String {
    read_trimmed(format!(
        "/sys/devices/system/cpu/cpufreq/policy{policy}/scaling_governor"
    ))
    .unwrap_or_else(|_| "unknown".into())
}

/// Reads a node from the GPU devfreq sysfs, trying both primary and fallback paths.
fn gpu_read_sysfs(node: &str) -> Option<String> {
    gpu_devfreq_sysfs_path().and_then(|path| read_trimmed(path.join(node)).ok())
}

/// Reads a node from the GPU devfreq misc path, trying both primary and fallback paths.
fn gpu_read_misc(node: &str) -> Option<String> {
    gpu_devfreq_misc_path().and_then(|path| read_trimmed(path.join(node)).ok())
}

/// Reads a GPU node trying sysfs first, then misc path.
fn gpu_read(node: &str) -> Option<String> {
    gpu_read_sysfs(node).or_else(|| gpu_read_misc(node))
}

fn gpu_governor() -> String {
    gpu_read("governor").unwrap_or_else(|| "unknown".into())
}

fn scheduler_name(path: &Path) -> Option<String> {
    let raw = read_trimmed(path).ok()?;
    if let (Some(a), Some(b)) = (raw.find('['), raw.find(']'))
        && b > a + 1
    {
        return Some(raw[a + 1..b].to_string());
    }
    None
}

fn ufs_scheduler_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let Ok(entries) = fs::read_dir("/sys/block") else {
        return paths;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("sd") {
            continue;
        }

        let device = entry.path().join("device");
        let is_ufs = fs::canonicalize(&device)
            .ok()
            .map(|path| path.to_string_lossy().contains("ufshci"))
            .unwrap_or(false);
        if !is_ufs {
            continue;
        }

        let scheduler = entry.path().join("queue/scheduler");
        if scheduler.is_file() {
            paths.push(scheduler);
        }
    }

    paths.sort();
    paths
}

fn io_scheduler() -> String {
    let mut active: Option<String> = None;
    for path in ufs_scheduler_paths() {
        let Some(current) = scheduler_name(&path) else {
            return "unknown".into();
        };
        if active.as_ref().is_some_and(|value| value != &current) {
            return "mixed".into();
        }
        active = Some(current);
    }
    active.unwrap_or_else(|| "unknown".into())
}

fn list_contains(path: &str, target: &str) -> bool {
    read_trimmed(path)
        .map(|v| {
            v.split_whitespace()
                .map(|x| x.trim_matches(&['[', ']'][..]))
                .any(|x| x == target)
        })
        .unwrap_or(false)
}

fn set_cpu_governor(policy: i32, governor: &str) -> Result<(), String> {
    const SAFE: &[&str] = &[
        "sugov_ext",
        "conservative",
        "powersave",
        "performance",
        "schedutil",
    ];
    if !matches!(policy, 0 | 4 | 7) || !SAFE.contains(&governor) {
        return Err("invalid cpu governor request".into());
    }
    let base = format!("/sys/devices/system/cpu/cpufreq/policy{policy}");
    let available = format!("{base}/scaling_available_governors");
    if !list_contains(&available, governor) {
        // The policy governor list is re-published while a thermal mode change
        // or hotplug is in flight, so a single read can come back short and
        // the very next read has the governor back. Re-read once before
        // refusing the control.
        std::thread::sleep(Duration::from_millis(50));
        if !list_contains(&available, governor) {
            return Err(format!(
                "governor {governor} not available for policy{policy}"
            ));
        }
    }
    let path = PathBuf::from(format!("{base}/scaling_governor"));
    let actual = write_verified(&path, governor)?;
    if actual == governor {
        Ok(())
    } else {
        Err(format!("cpu governor verify {actual}"))
    }
}

/// CPU indices published by the kernel, parsed from /sys/devices/system/cpu/present.
/// The same layout the frequency controls already assume, reused so a hotplugged
/// or big.LITTLE asymmetric layout cannot move a clamp to the wrong CPU.
fn uclamp_cpu_indices() -> Vec<u32> {
    read_trimmed("/sys/devices/system/cpu/present")
        .ok()
        .and_then(|raw| {
            let span = raw.rsplit('-').next().unwrap_or("0");
            span.parse::<u32>().ok().map(|last| last + 1)
        })
        .map(|count| (0..count).collect())
        .unwrap_or_else(|| (0..8).collect())
}

/// Whether the kernel publishes per-CPU scheduler utilisation clamps.
fn uclamp_supported() -> bool {
    Path::new("/sys/devices/system/cpu/cpu0/uclamp_min").exists()
}

/// The live clamp pair of every published CPU, for capture and restore.
fn read_cpu_uclamp() -> serde_json::Value {
    let mut cpus = serde_json::json!({});
    for cpu in uclamp_cpu_indices() {
        let min = read_trimmed(format!("/sys/devices/system/cpu/cpu{cpu}/uclamp_min"))
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        let max = read_trimmed(format!("/sys/devices/system/cpu/cpu{cpu}/uclamp_max"))
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        if let (Some(min), Some(max)) = (min, max) {
            cpus[cpu.to_string()] = serde_json::json!([min, max]);
        }
    }
    serde_json::json!({"cpus": cpus})
}

/// Write a utilisation floor and ceiling to every published CPU.
///
/// A clamp survives the vendor thermal service: the scheduler keeps the
/// aggregated clamps, so a profile keeps its floor even when the same service
/// rewrites scaling_min_freq. Both bounds are honoured exactly, because unlike
/// the frequency nodes the kernel never narrows these on its own.
fn set_cpu_uclamp(min: u32, max: u32) -> Result<(), String> {
    if min > 1024 || max > 1024 || min > max {
        return Err("invalid uclamp request".into());
    }
    for cpu in uclamp_cpu_indices() {
        for (attr, value) in [("uclamp_min", min), ("uclamp_max", max)] {
            let path = PathBuf::from(format!("/sys/devices/system/cpu/cpu{cpu}/{attr}"));
            if !path.exists() {
                continue;
            }
            let actual = write_verified(&path, &value.to_string())?;
            if actual.parse::<u32>().unwrap_or(u32::MAX) != value {
                return Err(format!("cpu{cpu} {attr} verify {actual}"));
            }
        }
    }
    Ok(())
}

/// Restore the clamps captured before a profile was applied.
fn restore_cpu_uclamp(saved: &serde_json::Value) -> Result<(), String> {
    let Some(cpus) = saved.get("cpus").and_then(serde_json::Value::as_object) else {
        return Ok(());
    };
    for (cpu, pair) in cpus {
        let Some(values) = pair.as_array() else {
            continue;
        };
        let (Some(min), Some(max)) = (
            values.first().and_then(serde_json::Value::as_u64),
            values.get(1).and_then(serde_json::Value::as_u64),
        ) else {
            continue;
        };
        for (attr, value) in [("uclamp_min", min), ("uclamp_max", max)] {
            let path = PathBuf::from(format!("/sys/devices/system/cpu/cpu{cpu}/{attr}"));
            if path.exists() {
                write_verified(&path, &value.to_string())?;
            }
        }
    }
    Ok(())
}

/// Whether the FPSGO frame scheduler publishes its enable switch.
fn fpsgo_supported() -> bool {
    Path::new("/sys/kernel/fpsgo/common/fpsgo_enable").exists()
}

/// The live FPSGO switch, for capture and restore.
fn read_fpsgo() -> serde_json::Value {
    let enabled = read_trimmed("/sys/kernel/fpsgo/common/fpsgo_enable")
        .ok()
        .and_then(|v| v.trim().parse::<i64>().ok());
    serde_json::json!({"enabled": enabled})
}

/// Enable or disable the MediaTek FPSGO frame-deadline scheduler.
fn set_fpsgo_enabled(enabled: bool) -> Result<(), String> {
    let path = PathBuf::from("/sys/kernel/fpsgo/common/fpsgo_enable");
    let value = if enabled { "1" } else { "0" };
    let actual = write_verified(&path, value)?;
    if actual.trim() == value {
        Ok(())
    } else {
        Err(format!("fpsgo_enable verify {actual}"))
    }
}
/// Sets the panel backlight through the system setting, the same value the
/// stock brightness slider writes, and verifies it landed.
fn set_screen_brightness(level: u16) -> Result<(), String> {
    if !(1..=255).contains(&level) {
        return Err("brightness must be 1..255".into());
    }
    dash_settings_put("screen_brightness", &level.to_string())?;
    let readback = dash_settings_get("system", "screen_brightness");
    if readback.as_deref() == Some(level.to_string().as_str()) {
        Ok(())
    } else {
        Err(format!("screen_brightness verify {readback:?}"))
    }
}

fn cpu_policy_default_range(policy: i32) -> Option<(i32, i32)> {
    match policy {
        0 => Some((300, 2100)),
        4 => Some((400, 3000)),
        7 => Some((1000, 3250)),
        _ => None,
    }
}

fn parse_cpu_frequency_table(raw: &str) -> Vec<i32> {
    let mut frequencies = raw
        .split_whitespace()
        .filter_map(|value| value.parse::<i64>().ok())
        .filter(|khz| *khz > 0 && *khz % 1_000 == 0)
        .map(|khz| (khz / 1_000) as i32)
        .collect::<Vec<_>>();
    frequencies.sort_unstable();
    frequencies.dedup();
    frequencies
}

fn parse_cpu_time_in_state(raw: &str) -> Vec<i32> {
    let mut frequencies = raw
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter_map(|value| value.parse::<i64>().ok())
        .filter(|khz| *khz > 0 && *khz % 1_000 == 0)
        .map(|khz| (khz / 1_000) as i32)
        .collect::<Vec<_>>();
    frequencies.sort_unstable();
    frequencies.dedup();
    frequencies
}

fn cpu_available_frequencies(policy: i32) -> Vec<i32> {
    if !matches!(policy, 0 | 4 | 7) {
        return Vec::new();
    }

    let available = read_trimmed(format!(
        "/sys/devices/system/cpu/cpufreq/policy{policy}/scaling_available_frequencies"
    ))
    .map(|raw| parse_cpu_frequency_table(&raw))
    .unwrap_or_default();
    if !available.is_empty() {
        return available;
    }

    read_trimmed(format!(
        "/sys/devices/system/cpu/cpufreq/policy{policy}/stats/time_in_state"
    ))
    .map(|raw| parse_cpu_time_in_state(&raw))
    .unwrap_or_default()
}

fn cpu_frequency_table_csv(policy: i32) -> String {
    cpu_available_frequencies(policy)
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn read_cpu_cluster_limit(policy: i32, node: &str) -> Result<i32, String> {
    read_trimmed(format!(
        "/sys/devices/system/cpu/cpufreq/policy{policy}/{node}"
    ))
    .map_err(|error| format!("policy{policy} {node} read: {error}"))?
    .parse::<i64>()
    .map_err(|error| format!("policy{policy} {node} parse: {error}"))
    .and_then(|khz| {
        let mhz = (khz / 1_000) as i32;
        if mhz > 0 {
            Ok(mhz)
        } else {
            Err(format!("policy{policy} {node} reported {khz} kHz"))
        }
    })
}

fn get_cpu_cluster_live_limit(policy: i32, node: &str, fallback: i32) -> i32 {
    read_cpu_cluster_limit(policy, node).unwrap_or(fallback)
}

fn get_cpu_cluster_live_min_freq(policy: i32) -> i32 {
    let fallback = cpu_policy_default_range(policy)
        .map(|range| range.0)
        .unwrap_or(0);
    get_cpu_cluster_live_limit(policy, "scaling_min_freq", fallback)
}

fn get_cpu_cluster_live_max_freq(policy: i32) -> i32 {
    let fallback = cpu_policy_default_range(policy)
        .map(|range| range.1)
        .unwrap_or(0);
    get_cpu_cluster_live_limit(policy, "scaling_max_freq", fallback)
}

fn persisted_cpu_range(state: &PersistedState, policy: i32) -> Option<(i32, i32)> {
    let range = match policy {
        0 => (state.cpu_min_freq0, state.cpu_max_freq0),
        4 => (state.cpu_min_freq4, state.cpu_max_freq4),
        7 => (state.cpu_min_freq7, state.cpu_max_freq7),
        _ => return None,
    };

    (range.0 > 0 && range.1 > 0).then_some(range)
}

fn effective_cpu_target_range(state: &PersistedState, policy: i32) -> (i32, i32) {
    persisted_cpu_range(state, policy).unwrap_or_else(|| {
        let defaults = cpu_policy_default_range(policy).unwrap_or((0, 0));
        (
            get_cpu_cluster_live_limit(policy, "scaling_min_freq", defaults.0),
            get_cpu_cluster_live_limit(policy, "scaling_max_freq", defaults.1),
        )
    })
}

fn validate_cpu_frequency_range_against(
    policy: i32,
    min_mhz: i32,
    max_mhz: i32,
    available: &[i32],
) -> Result<(), String> {
    if !matches!(policy, 0 | 4 | 7) || min_mhz <= 0 || max_mhz <= 0 {
        return Err("invalid cpu frequency range".into());
    }
    if min_mhz > max_mhz {
        return Err("cpu minimum frequency exceeds maximum".into());
    }

    if available.is_empty() {
        return Err(format!("policy{policy} frequency table unavailable"));
    }
    if !available.contains(&min_mhz) {
        return Err(format!(
            "{min_mhz} MHz is not a supported policy{policy} frequency"
        ));
    }
    if !available.contains(&max_mhz) {
        return Err(format!(
            "{max_mhz} MHz is not a supported policy{policy} frequency"
        ));
    }

    Ok(())
}

fn validate_cpu_frequency_range(policy: i32, min_mhz: i32, max_mhz: i32) -> Result<(), String> {
    let available = cpu_available_frequencies(policy);
    validate_cpu_frequency_range_against(policy, min_mhz, max_mhz, &available)
}

const MI_THERMAL_CPU_LIMITS: &str = "/sys/devices/virtual/thermal/thermal_message/cpu_limits";
const MI_THERMAL_SCONFIG: &str = "/sys/devices/virtual/thermal/thermal_message/sconfig";
const MI_THERMAL_NO_LIMITS_MODE: i32 = 6;
// ponytail: -1 disables the GPU thermal borrow; set to the device's thermal_ap
// mode id after verifying on device (sconfig readback per ROM thermal profile).
const MI_THERMAL_AP_MODE: i32 = -1;
const MTK_POWERHAL_CPU_FREQ: &str = "/proc/powerhal_cpu_ctrl/perfserv_freq";

static CPU_FREQ_APPLY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn cpu_freq_apply_lock() -> &'static Mutex<()> {
    CPU_FREQ_APPLY_LOCK.get_or_init(|| Mutex::new(()))
}

fn mi_thermal_cpu_limit_request(policy: i32, max_mhz: i32) -> String {
    format!("cpu{policy} {}", max_mhz as i64 * 1_000)
}

fn mtk_powerhal_cpu_range_request(policy: i32, min_mhz: i32, max_mhz: i32) -> String {
    format!(
        "{policy} {} {}",
        min_mhz as i64 * 1_000,
        max_mhz as i64 * 1_000
    )
}

fn persisted_cpu_ranges_active(state: &PersistedState) -> bool {
    [
        (state.cpu_min_freq0, state.cpu_max_freq0),
        (state.cpu_min_freq4, state.cpu_max_freq4),
        (state.cpu_min_freq7, state.cpu_max_freq7),
    ]
    .into_iter()
    .any(|(min_mhz, max_mhz)| min_mhz > 0 && max_mhz > 0)
}

fn valid_mi_thermal_config_mode(mode: i32) -> bool {
    (0..=0x800).contains(&mode)
}

fn normalize_mi_thermal_config_mode(mode: i32) -> Result<i32, String> {
    // The kernel interface reports -1 until Xiaomi userspace publishes its
    // first explicit selection. mi_thermald is already running the normal
    // configuration at that point, so preserve it as mode 0 when taking
    // temporary ownership for a custom CPU range.
    if mode == -1 {
        Ok(0)
    } else if valid_mi_thermal_config_mode(mode) {
        Ok(mode)
    } else {
        Err(format!("MI thermal config reported invalid mode {mode}"))
    }
}

fn read_mi_thermal_config_mode() -> Result<i32, String> {
    read_trimmed(MI_THERMAL_SCONFIG)
        .map_err(|error| format!("MI thermal config read: {error}"))?
        .parse::<i32>()
        .map_err(|error| format!("MI thermal config parse: {error}"))
        .and_then(normalize_mi_thermal_config_mode)
}

fn write_mi_thermal_config_mode(mode: i32) -> Result<(), String> {
    if !valid_mi_thermal_config_mode(mode) {
        return Err(format!("invalid MI thermal config mode {mode}"));
    }

    service_control::write(MI_THERMAL_SCONFIG, mode.to_string())
        .map_err(|error| format!("MI thermal config write: {error}"))?;
    let actual = read_mi_thermal_config_mode()?;
    if actual != mode {
        return Err(format!(
            "MI thermal config verify requested {mode}, live {actual}"
        ));
    }

    Ok(())
}

fn ensure_cpu_unrestricted_mode_unlocked() -> Result<(), String> {
    CPU_THERMAL_MODE_ACK.store(-1, Ordering::Release);
    let result = (|| {
        let state = persisted_state()
            .lock()
            .ok()
            .map(|state| state.clone())
            .unwrap_or_default();
        let current = read_mi_thermal_config_mode()?;

        if state.cpu_thermal_mode_prev < 0 {
            mutate_persisted_state(|state| state.cpu_thermal_mode_prev = current)?;
        }

        if current != MI_THERMAL_NO_LIMITS_MODE {
            write_mi_thermal_config_mode(MI_THERMAL_NO_LIMITS_MODE)?;
            // mi_thermald reloads the selected encrypted policy asynchronously.
            // Let it remove the stock CPU algorithms before publishing cpufreq.
            std::thread::sleep(Duration::from_millis(300));
        }

        Ok(())
    })();
    CPU_THERMAL_MODE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);
    result
}

fn ensure_cpu_unrestricted_mode() -> Result<(), String> {
    let _guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string())?;
    ensure_cpu_unrestricted_mode_unlocked()
}

fn restore_cpu_thermal_mode_unlocked() -> Result<(), String> {
    CPU_THERMAL_MODE_ACK.store(-1, Ordering::Release);
    let previous = persisted_state()
        .lock()
        .ok()
        .map(|state| state.cpu_thermal_mode_prev)
        .unwrap_or(-1);
    if previous < 0 {
        return Ok(());
    }

    let result = (|| {
        if read_mi_thermal_config_mode()? != previous {
            write_mi_thermal_config_mode(previous)?;
            std::thread::sleep(Duration::from_millis(300));
        }

        mutate_persisted_state(|state| state.cpu_thermal_mode_prev = -1)?;
        Ok(())
    })();
    CPU_THERMAL_MODE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);
    result
}

fn restore_cpu_thermal_mode() -> Result<(), String> {
    let _guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string())?;
    restore_cpu_thermal_mode_unlocked()
}

/// GPU thermal borrow: for Gaming Dynamic / Extreme Beast profiles, take the
/// vendor's thermal_ap config instead of the nolimits one CPU ranges use.
/// Disabled by default (MI_THERMAL_AP_MODE = -1). Enable after on-device
/// verification by setting the mode id.
fn ensure_gpu_thermal_mode_unlocked() -> Result<(), String> {
    if MI_THERMAL_AP_MODE < 0 {
        return Ok(());
    }
    let state = persisted_state()
        .lock()
        .ok()
        .map(|state| state.clone())
        .unwrap_or_default();
    // CPU range ownership already holds the stricter nolimits mode.
    if persisted_cpu_ranges_active(&state) {
        return Ok(());
    }
    // Journal the baseline the same way EB DVFS does.
    let current = read_mi_thermal_config_mode()?;
    if service_control::original("gpu.thermal_mode").is_none() {
        service_control::remember("gpu.thermal_mode", serde_json::json!(current))?;
    }
    if current != MI_THERMAL_AP_MODE {
        write_mi_thermal_config_mode(MI_THERMAL_AP_MODE)?;
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

pub(crate) fn ensure_gpu_thermal_mode() -> Result<(), String> {
    let _guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string())?;
    ensure_gpu_thermal_mode_unlocked()
}

fn restore_gpu_thermal_mode_unlocked() -> Result<(), String> {
    if MI_THERMAL_AP_MODE < 0 {
        return Ok(());
    }
    let Some(mode) =
        service_control::original("gpu.thermal_mode").and_then(|v| v.as_i64().map(|m| m as i32))
    else {
        return Ok(());
    };
    if read_mi_thermal_config_mode()? != mode {
        write_mi_thermal_config_mode(mode)?;
        std::thread::sleep(Duration::from_millis(300));
    }
    service_control::forget(&["gpu.thermal_mode".to_string()])?;
    Ok(())
}

fn restore_gpu_thermal_mode() -> Result<(), String> {
    let _guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string())?;
    restore_gpu_thermal_mode_unlocked()
}

fn write_optional_cpu_control(path: &str, value: &str, label: &str) -> Result<(), String> {
    if !Path::new(path).exists() {
        return Ok(());
    }

    service_control::write(path, value).map_err(|error| format!("{label} write: {error}"))
}

fn apply_cluster_freq_controls_unlocked(
    policy: i32,
    min_mhz: i32,
    max_mhz: i32,
) -> Result<(), String> {
    validate_cpu_frequency_range(policy, min_mhz, max_mhz)?;

    let min_khz = min_mhz as i64 * 1_000;
    let max_khz = max_mhz as i64 * 1_000;
    let path_min = format!("/sys/devices/system/cpu/cpufreq/policy{policy}/scaling_min_freq");
    let path_max = format!("/sys/devices/system/cpu/cpufreq/policy{policy}/scaling_max_freq");

    let write_min = || {
        service_control::write(&path_min, format!("{min_khz}\n"))
            .map_err(|error| format!("policy{policy} minimum write: {error}"))
    };
    let write_max = || {
        service_control::write(&path_max, format!("{max_khz}\n"))
            .map_err(|error| format!("policy{policy} maximum write: {error}"))
    };

    let write_vendor_constraints = || {
        // Xiaomi's live Dash thermal daemon writes this request directly.
        // Updating the same per-policy request prevents its ceiling from
        // silently clamping a user-selected range below the requested OPP.
        write_optional_cpu_control(
            MI_THERMAL_CPU_LIMITS,
            &mi_thermal_cpu_limit_request(policy, max_mhz),
            "MI thermal CPU limit",
        )?;

        // MT6991 accepts one policy leader plus its minimum and maximum in
        // kHz. This updates only the selected policy; it does not replace the
        // frequency table for either of the other CPU clusters.
        write_optional_cpu_control(
            MTK_POWERHAL_CPU_FREQ,
            &mtk_powerhal_cpu_range_request(policy, min_mhz, max_mhz),
            "MediaTek PowerHAL CPU range",
        )
    };

    let mut actual_min = get_cpu_cluster_live_min_freq(policy);
    let mut actual_max = get_cpu_cluster_live_max_freq(policy);
    let mut clamped = false;
    for attempt in 0..4 {
        write_vendor_constraints()?;

        // Choose the write order that keeps every intermediate range valid.
        if min_mhz > actual_max {
            write_max()?;
            write_min()?;
        } else if max_mhz < actual_min {
            write_min()?;
            write_max()?;
        } else {
            write_max()?;
            write_min()?;
        }

        // cpufreq writes are synchronous on Dash, but a short bounded retry
        // also handles vendor policy activity occurring in the same instant.
        std::thread::sleep(Duration::from_millis(if attempt == 0 { 5 } else { 20 }));
        actual_min = read_cpu_cluster_limit(policy, "scaling_min_freq")?;
        actual_max = read_cpu_cluster_limit(policy, "scaling_max_freq")?;

        if actual_min == min_mhz && actual_max == max_mhz {
            // Final verification after a longer delay to catch thermal daemon override
            std::thread::sleep(Duration::from_millis(100));
            actual_min = read_cpu_cluster_limit(policy, "scaling_min_freq")?;
            actual_max = read_cpu_cluster_limit(policy, "scaling_max_freq")?;
            if actual_min == min_mhz && actual_max == max_mhz {
                return Ok(());
            }
            if cpu_range_clamped(policy, min_mhz, max_mhz, actual_min, actual_max) {
                clamped = true;
                break;
            }
            // Thermal daemon overrode our settings, retry
        } else if cpu_range_clamped(policy, min_mhz, max_mhz, actual_min, actual_max) {
            // The vendor thermal service narrowed the range on the same write
            // instead of overriding it afterwards. Stop fighting it: the exact
            // retry loop would refuse a range the platform will keep, and a
            // refused per-app control rolls the whole profile back.
            clamped = true;
            break;
        }
    }

    if clamped {
        // The hardware holds a narrower range than requested, but still inside
        // it: the vendor thermal service clamped the ceiling or raised the
        // floor. Report it as armed-but-capped like the GPU path does, instead
        // of failing the write and losing the rest of the profile.
        diagnostics::record(
            diagnostics::AREA_CPU,
            "warn",
            "cpu_freq.clamped",
            &format!(
                "policy{policy} requested {min_mhz}-{max_mhz} MHz, live {actual_min}-{actual_max} MHz"
            ),
        );
        return Ok(());
    }

    Err(format!(
        "policy{policy} frequency verify requested {min_mhz}-{max_mhz} MHz, live {actual_min}-{actual_max} MHz"
    ))
}

/// Whether the live CPU range is a vendor clamp of the requested one.
///
/// A clamp narrows the range: the floor went up or the ceiling went down, but
/// the live range never widens past what was asked for. Widening means the
/// write genuinely did not land, so the caller keeps failing.
fn cpu_range_clamped(
    _policy: i32,
    min_mhz: i32,
    max_mhz: i32,
    actual_min: i32,
    actual_max: i32,
) -> bool {
    (min_mhz..=max_mhz).contains(&actual_min)
        && (min_mhz..=max_mhz).contains(&actual_max)
        && actual_min <= actual_max
        && (actual_min != min_mhz || actual_max != max_mhz)
}

fn apply_cluster_freq_controls(policy: i32, min_mhz: i32, max_mhz: i32) -> Result<(), String> {
    let _guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string())?;
    apply_cluster_freq_controls_unlocked(policy, min_mhz, max_mhz)
}

fn set_cpu_cluster_min_freq(policy: i32, mhz: i32) -> Result<(), String> {
    let state = persisted_state()
        .lock()
        .ok()
        .map(|state| state.clone())
        .unwrap_or_default();
    let (_, current_max) = effective_cpu_target_range(&state, policy);
    set_cpu_cluster_freq_range(policy, mhz, current_max.max(mhz))
}

fn set_cpu_cluster_max_freq(policy: i32, mhz: i32) -> Result<(), String> {
    let state = persisted_state()
        .lock()
        .ok()
        .map(|state| state.clone())
        .unwrap_or_default();
    let (current_min, _) = effective_cpu_target_range(&state, policy);
    set_cpu_cluster_freq_range(policy, current_min.min(mhz), mhz)
}

fn set_cpu_cluster_freq_range(policy: i32, min_mhz: i32, max_mhz: i32) -> Result<(), String> {
    CPU_FREQ_WRITE_ACK.store(-1, Ordering::Release);
    let state_before = persisted_state()
        .lock()
        .ok()
        .map(|state| state.clone())
        .unwrap_or_default();
    let had_saved_range = persisted_cpu_ranges_active(&state_before);
    let guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string());
    let result = match guard {
        Ok(_guard) => {
            let mut result = validate_cpu_frequency_range(policy, min_mhz, max_mhz)
                .and_then(|_| ensure_cpu_unrestricted_mode_unlocked())
                .and_then(|_| apply_cluster_freq_controls_unlocked(policy, min_mhz, max_mhz));
            if result.is_ok() {
                result = mutate_persisted_state(|state| match policy {
                    0 => {
                        state.cpu_min_freq0 = min_mhz;
                        state.cpu_max_freq0 = max_mhz;
                    }
                    4 => {
                        state.cpu_min_freq4 = min_mhz;
                        state.cpu_max_freq4 = max_mhz;
                    }
                    7 => {
                        state.cpu_min_freq7 = min_mhz;
                        state.cpu_max_freq7 = max_mhz;
                    }
                    _ => {}
                });
            } else if !had_saved_range {
                // The first custom range did not apply. Do not leave the
                // vendor thermal configuration changed for a failed command.
                let _ = restore_cpu_thermal_mode_unlocked();
            }
            result
        }
        Err(error) => Err(error),
    };

    CPU_FREQ_WRITE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);
    result
}

fn reset_cpu_cluster_freq_range(policy: i32) -> Result<(), String> {
    CPU_FREQ_WRITE_ACK.store(-1, Ordering::Release);
    let available = cpu_available_frequencies(policy);
    let Some((&min_mhz, &max_mhz)) = available.first().zip(available.last()) else {
        CPU_FREQ_WRITE_ACK.store(0, Ordering::Release);
        return Err(format!("policy{policy} frequency table unavailable"));
    };

    let guard = cpu_freq_apply_lock()
        .lock()
        .map_err(|_| "CPU frequency apply lock poisoned".to_string());
    let result = match guard {
        Ok(_guard) => {
            let state_before = persisted_state()
                .lock()
                .ok()
                .map(|state| state.clone())
                .unwrap_or_default();
            let mut result = if persisted_cpu_ranges_active(&state_before) {
                ensure_cpu_unrestricted_mode_unlocked()
                    .and_then(|_| apply_cluster_freq_controls_unlocked(policy, min_mhz, max_mhz))
            } else {
                apply_cluster_freq_controls_unlocked(policy, min_mhz, max_mhz)
            };
            if result.is_ok() {
                result = mutate_persisted_state(|state| match policy {
                    0 => {
                        state.cpu_min_freq0 = -1;
                        state.cpu_max_freq0 = -1;
                    }
                    4 => {
                        state.cpu_min_freq4 = -1;
                        state.cpu_max_freq4 = -1;
                    }
                    7 => {
                        state.cpu_min_freq7 = -1;
                        state.cpu_max_freq7 = -1;
                    }
                    _ => {}
                });
            }

            if result.is_ok() {
                let state_after = persisted_state()
                    .lock()
                    .ok()
                    .map(|state| state.clone())
                    .unwrap_or_default();
                if !persisted_cpu_ranges_active(&state_after) {
                    restore_cpu_thermal_mode_unlocked()
                } else {
                    Ok(())
                }
            } else {
                result
            }
        }
        Err(error) => Err(error),
    };

    CPU_FREQ_WRITE_ACK.store(if result.is_ok() { 1 } else { 0 }, Ordering::Release);
    result
}

fn set_gpu_governor(governor: &str) -> Result<(), String> {
    const SAFE: &[&str] = &[
        "dummy",
        "powersave",
        "performance",
        "simple_ondemand",
        "userspace",
    ];
    if !SAFE.contains(&governor) {
        return Err("invalid gpu governor request".into());
    }
    let path = gpu_devfreq_misc_path()
        .map(|p| p.join("governor"))
        .ok_or_else(|| "GPU devfreq misc path not found".to_string())?;
    let actual = write_verified(&path, governor)?;
    if actual == governor {
        mutate_persisted_state(|state| {
            state.gpu = governor.to_string();
            state.gpu_governor = governor.to_string();
        })?;
        Ok(())
    } else {
        Err(format!("gpu governor verify {actual}"))
    }
}

fn set_io_scheduler(scheduler: &str) -> Result<(), String> {
    const SAFE: &[&str] = &["none", "mq-deadline", "kyber", "bfq"];
    if !SAFE.contains(&scheduler) {
        return Err("invalid io scheduler request".into());
    }

    let paths = ufs_scheduler_paths();
    if paths.is_empty() {
        return Err("no UFS scheduler nodes detected".into());
    }

    for path in &paths {
        if !list_contains(path.to_string_lossy().as_ref(), scheduler) {
            return Err(format!(
                "scheduler {scheduler} not available on {}",
                path.display()
            ));
        }
    }

    for path in &paths {
        service_control::write(path, format!("{scheduler}\n"))
            .map_err(|error| format!("write {}: {error}", path.display()))?;
        let actual = scheduler_name(path).unwrap_or_else(|| "unknown".into());
        if actual != scheduler {
            return Err(format!(
                "scheduler verify {} expected {scheduler}, read {actual}",
                path.display()
            ));
        }
    }

    Ok(())
}

#[allow(dead_code)]
fn write_if_present(path: &str, value: &str) -> Result<bool, String> {
    let p = Path::new(path);
    if !p.exists() {
        return Ok(false);
    }
    service_control::write(p, format!("{value}\n")).map_err(|e| format!("write {path}: {e}"))?;
    Ok(true)
}

/// The cooling device that caps the GPU.
///
/// The cooling_device index is probe-order dependent, so it is resolved at
/// runtime by matching the device type against the name Dash's thermal map
/// registers. The vendor thermal map names the Mali cooler
/// `devfreq-48000000.mali`.
fn gpu_cooling_device_path() -> Option<PathBuf> {
    let entries = fs::read_dir("/sys/class/thermal").ok()?;
    let mut mali = None;

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("cooling_device") {
            continue;
        }
        let Ok(kind) = read_node_text(entry.path().join("type")) else {
            continue;
        };
        let kind = kind.trim();
        if kind == "devfreq-48000000.mali" {
            return Some(entry.path().join("cur_state"));
        }
        if kind.contains("mali") {
            mali = Some(entry.path().join("cur_state"));
        }
    }

    mali
}

pub(crate) fn clear_gpu_cooling_cap() {
    if let Some(path) = gpu_cooling_device_path() {
        let _ = service_control::write(&path, "0");
    }
}

/// The vendor's EB DVFS policy.
///
/// The policy drives the GPU's own DVFS curve from the vendor's thermal
/// model. While Dash owns the GPU, that curve works against the profile
/// that was asked for: the profile is verified against the nodes it wrote,
/// and the vendor's policy then moves the GPU somewhere else. The knob is
/// the vendor's own switch, so the vendor's setting is put back when the
/// service is released.
const EB_DVFS_POLICY: &str = "/sys/kernel/ged/hal/eb_dvfs_policy";

/// The mode the vendor's EB DVFS policy is in.
///
/// The node answers with a short report. The mode is the number the node
/// accepts back, so it can be written to put the policy the way it was.
fn parse_eb_dvfs_mode(raw: &str) -> Option<String> {
    let start = raw.find("EB_policy_mode(")? + "EB_policy_mode(".len();
    let rest = raw.get(start..)?;
    let end = rest.find(')')?;
    Some(rest[..end].trim().to_string())
}

fn eb_dvfs_mode() -> Option<String> {
    parse_eb_dvfs_mode(&read_node_text(EB_DVFS_POLICY).ok()?)
}

/// Whether the vendor's EB DVFS policy is shaping the GPU.
fn eb_dvfs_enabled() -> bool {
    read_node_text(EB_DVFS_POLICY)
        .map(|raw| raw.contains("EB DVFS enable"))
        .unwrap_or(false)
}

/// Turn the vendor's EB DVFS policy off.
///
/// The mode the policy was in is remembered, so that the vendor's setting
/// can be put back when the service is released.
pub(crate) fn disable_eb_dvfs_policy() -> Result<(), String> {
    if !eb_dvfs_enabled() {
        return Ok(());
    }
    if let Some(mode) = eb_dvfs_mode() {
        service_control::remember("gpu.eb_dvfs", serde_json::json!(mode))?;
    }
    fs::write(EB_DVFS_POLICY, "0").map_err(|e| format!("EB DVFS policy: {e}"))?;
    if eb_dvfs_enabled() {
        return Err("EB DVFS policy still enabled".into());
    }
    diagnostics::record(
        diagnostics::AREA_GPU,
        "info",
        "vendor.eb_dvfs",
        "state=disabled",
    );
    Ok(())
}

/// Put the vendor's EB DVFS policy back the way it was.
fn restore_eb_dvfs_policy() -> Result<(), String> {
    let Some(mode) = service_control::original("gpu.eb_dvfs")
        .and_then(|v| v.as_str().map(|mode| mode.to_string()))
    else {
        return Ok(());
    };
    fs::write(EB_DVFS_POLICY, &mode).map_err(|e| format!("EB DVFS policy: {e}"))?;
    service_control::forget(&["gpu.eb_dvfs".to_string()])?;
    Ok(())
}

fn profile_uses_ged_boost(profile: i32) -> bool {
    matches!(profile, 1 | 3)
}

/// A devfreq readback that stayed inside the operating range was clamped by
/// the vendor thermal/power service instead of being rejected by the node.
fn gpu_devfreq_readback_is_clamped(actual: &str) -> bool {
    let Some(actual_hz) = actual.trim().parse::<u64>().ok() else {
        return false;
    };
    let floor_hz = DASH_GPU_FLOOR_MHZ as u64 * 1_000_000;
    let top_hz = DASH_GPU_TOP_MHZ as u64 * 1_000_000;
    (floor_hz..=top_hz).contains(&actual_hz)
}

/// Write a devfreq node of the Mali device.
///
/// The vendor thermal/power service may clamp what the node keeps below (for
/// max_freq) or above (for min_freq) what was written. That is not a failure:
/// the write landed as far as the platform allows, so the accepted value is
/// recorded and the caller keeps what it got instead of erroring out and
/// rolling the whole profile back. A readback outside the operating range is
/// still an error.
fn gpu_write_devfreq(node: &str, value: &str) -> Result<(), String> {
    let write_one = |full: &Path| -> Result<String, String> {
        service_control::write(full, value).map_err(|e| format!("{node}: {e}"))?;
        read_trimmed(full).map_err(|e| format!("{node} verify: {e}"))
    };
    let accept_clamped = |actual: &str| {
        if !gpu_devfreq_readback_is_clamped(actual) {
            return false;
        }
        diagnostics::record(
            diagnostics::AREA_GPU,
            "warn",
            "devfreq.clamped",
            &format!("node={node} requested={value} actual={actual}"),
        );
        true
    };
    for path in gpu_devfreq_sysfs_path()
        .into_iter()
        .chain(gpu_devfreq_misc_path())
    {
        let full = path.join(node);
        if !full.exists() {
            continue;
        }
        let actual = write_one(&full)?;
        if actual == value || accept_clamped(&actual) {
            return Ok(());
        }
        return Err(format!(
            "gpu {node} verify: requested {value}, got {actual}"
        ));
    }
    Err("GPU devfreq path not found".into())
}

/// Read a devfreq node of the Mali device.
fn gpu_read_devfreq(node: &str) -> Option<String> {
    gpu_read(node)
}

/// The ladder's highest operating point, in hertz.
fn gpu_top_hz() -> u64 {
    gpu_devfreq_table_hz()
        .into_iter()
        .max()
        .unwrap_or(DASH_GPU_TOP_MHZ as u64 * 1_000_000)
}

/// The ladder's lowest operating point, in hertz.
fn gpu_floor_hz() -> u64 {
    gpu_devfreq_table_hz()
        .into_iter()
        .min()
        .unwrap_or(DASH_GPU_FLOOR_MHZ as u64 * 1_000_000)
}

/// The Battery Saver ceiling, in hertz.
///
/// The request names an operating point exactly, so the ceiling is the
/// ladder entry at or below it. If the ladder does not carry that step the
/// next slower entry is used rather than a frequency the driver cannot hold.
fn gpu_saver_ceiling_hz() -> u64 {
    gpu_devfreq_ceiling_hz(DASH_GPU_SAVER_CEILING_MHZ as u64 * 1_000_000)
        .unwrap_or(DASH_GPU_SAVER_CEILING_MHZ as u64 * 1_000_000)
}

/// Publish a GPU floor and ceiling the way MediaTek's own tooling does.
///
/// `custom_boost_gpu_freq` carries the ladder position of the requested
/// minimum and `custom_upbound_gpu_freq` the position of the requested
/// maximum. The boost node is a floor: the lowest step the GPU may not go
/// below. The module parameters carry the frequencies themselves.
///
/// The positions are resolved against the ladder the driver publishes. A
/// request the ladder cannot satisfy is an error rather than a guessed
/// index, because a wrong index moves the floor to an unrelated frequency.
/// Read a GED ladder index node.
fn gpu_ged_index(node: &str) -> Option<i32> {
    read_node_text(node)
        .ok()
        .and_then(|value| value.trim().parse().ok())
}

/// Publish a GPU floor and ceiling the way MediaTek's own tooling does.
///
/// `custom_boost_gpu_freq` carries the ladder position of the requested
/// minimum and `custom_upbound_gpu_freq` the position of the requested
/// maximum. The boost node is a floor: the lowest step the GPU may not go
/// below. The frequency parameters carry the frequencies themselves.
///
/// The positions are resolved against the ladder the driver publishes. A
/// request the ladder cannot satisfy is an error rather than a guessed
/// index, because a wrong index moves the floor to an unrelated frequency.
///
/// Only a node that has actually drifted is written. The background guard
/// calls this on every tick, and rewriting the whole pair each time both
/// fought the vendor's own services and hid which write had mattered.
fn write_gpu_bounds(floor_hz: u64, ceiling_hz: u64) -> Result<(), String> {
    let ladder = gpu_ged_ladder_hz()
        .ok_or_else(|| format!("GPU ladder is unavailable at {DASH_GPU_GED_LADDER}"))?;

    let floor_index = gpu_ged_index_for_floor(floor_hz, &ladder).ok_or_else(|| {
        format!(
            "GPU ladder has no operating point at or above {} MHz",
            gpu_hz_to_mhz(floor_hz)
        )
    })?;
    let ceiling_index = gpu_ged_index_for_ceiling(ceiling_hz, &ladder).ok_or_else(|| {
        format!(
            "GPU ladder has no operating point at or below {} MHz",
            gpu_hz_to_mhz(ceiling_hz)
        )
    })?;

    if gpu_ged_index("/sys/kernel/ged/hal/custom_boost_gpu_freq") != Some(floor_index as i32) {
        service_control::write(
            "/sys/kernel/ged/hal/custom_boost_gpu_freq",
            floor_index.to_string(),
        )
        .map_err(|error| format!("GPU floor index write failed: {error}"))?;
    }
    if gpu_ged_index("/sys/kernel/ged/hal/custom_upbound_gpu_freq") != Some(ceiling_index as i32) {
        service_control::write(
            "/sys/kernel/ged/hal/custom_upbound_gpu_freq",
            ceiling_index.to_string(),
        )
        .map_err(|error| format!("GPU ceiling index write failed: {error}"))?;
    }

    // Only the custom floor and ceiling carry the user's request. The
    // `gpu_bottom_freq` parameter is the driver's own voltage-derived floor
    // on Dash and is left alone.
    let floor_khz = (floor_hz / 1_000).to_string();
    let ceiling_khz = (ceiling_hz / 1_000).to_string();
    if read_trimmed("/sys/module/ged/parameters/gpu_cust_boost_freq")
        .ok()
        .as_deref()
        != Some(floor_khz.as_str())
    {
        let _ = service_control::write("/sys/module/ged/parameters/gpu_cust_boost_freq", floor_khz);
    }
    if read_trimmed("/sys/module/ged/parameters/gpu_cust_upbound_freq")
        .ok()
        .as_deref()
        != Some(ceiling_khz.as_str())
    {
        let _ = service_control::write(
            "/sys/module/ged/parameters/gpu_cust_upbound_freq",
            ceiling_khz,
        );
    }

    Ok(())
}

fn write_beast_gpu_constraints() {
    // Only a node that has drifted is written. The guard calls this on every
    // tick, and rewriting the whole profile each time fought the vendor's
    // own services and hid which write had actually mattered.
    if gpu_get_power_policy() != "always_on" {
        let _ = service_control::write("/sys/class/misc/mali0/device/power_policy", "always_on");
    }
    if read_trimmed("/sys/kernel/ged/hal/gpu_boost_level")
        .ok()
        .as_deref()
        != Some("2")
    {
        let _ = service_control::write("/sys/kernel/ged/hal/gpu_boost_level", "2");
    }
    if !gpu_boost_pipeline_matches(true) {
        let _ = service_control::write("/sys/module/ged/parameters/ged_boost_enable", "1");
        let _ = service_control::write("/sys/module/ged/parameters/boost_gpu_enable", "1");
        let _ = service_control::write("/sys/module/ged/parameters/ged_smart_boost", "1");
    }

    let top = gpu_top_hz();
    let top_mhz = gpu_hz_to_mhz(top);
    let _ = write_gpu_bounds(top, top);
    if gpu_get_max_freq_mhz() != top_mhz {
        let _ = gpu_write_devfreq("max_freq", &top.to_string());
    }
    if gpu_get_min_freq_mhz() != top_mhz {
        let _ = gpu_write_devfreq("min_freq", &top.to_string());
    }
    if gpu_get_governor() != "performance" {
        let _ = gpu_write_devfreq("governor", "performance");
    }
}

// Beast must never disable DVFS while the GPU is still running a previous
// OPP. This is especially important during boot: the MediaTek power service
// can publish its own stock target after sys.boot_completed, and freezing
// DVFS at that point leaves the GPU stuck below the target until the UI
// submits another profile command. Keep DVFS enabled while arming the top
// operating point, and disable it only after the live GED frequency confirms
// the target.
fn arm_or_lock_beast_gpu() -> bool {
    write_beast_gpu_constraints();

    let top_mhz = gpu_hz_to_mhz(gpu_top_hz());
    if gpu_get_cur_freq_mhz() != top_mhz {
        let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
        if let Some(ladder) = gpu_ged_ladder_hz()
            && let Some(index) = gpu_ged_index_for_ceiling(gpu_top_hz(), &ladder)
        {
            let _ = service_control::write(
                "/sys/kernel/ged/hal/custom_boost_gpu_freq",
                index.to_string(),
            );
        }
        return false;
    }

    let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "0");
    gpu_get_cur_freq_mhz() == top_mhz && gpu_get_dvfs_enabled() == 0
}

fn settle_beast_gpu_lock(attempts: usize, delay: Duration) -> bool {
    let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");

    for _ in 0..attempts {
        if arm_or_lock_beast_gpu() {
            return true;
        }
        std::thread::sleep(delay);
    }

    // Leaving DVFS enabled is intentional. The background guard will lock it
    // as soon as the GPU becomes active and GED reports the top operating
    // point; disabling it here would preserve whichever lower boot OPP
    // happened to be current.
    let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
    false
}

/// Last computed hysteresis mode for the current profile, so the next
/// enforcement step can close the hysteresis loop without re-deriving state.
fn cached_profile_mode(profile: i32) -> Option<crate::profile_manager::ProfileMode> {
    static LAST: Mutex<Option<(i32, crate::profile_manager::ProfileMode)>> = Mutex::new(None);
    let guard = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match guard.as_ref() {
        Some((p, mode)) if *p == profile => Some(*mode),
        _ => None,
    }
}

fn store_profile_mode(profile: i32, mode: crate::profile_manager::ProfileMode) {
    static LAST: Mutex<Option<(i32, crate::profile_manager::ProfileMode)>> = Mutex::new(None);
    let mut guard = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *guard = Some((profile, mode));
}

pub fn enforce_performance_profile(profile: i32) -> bool {
    if matches!(profile, 1 | 3) {
        clear_gpu_cooling_cap();
        let _ = ensure_gpu_thermal_mode();
    } else {
        let _ = restore_gpu_thermal_mode();
    }

    // The vendor's EB DVFS policy shapes the GPU's own curve, and that shape
    // works against a profile that Dash drives itself: the policy adds a
    // margin of its own over the load target and brakes the GPU on its own
    // thermal limits, so the profile does not reach the frequency it asked
    // for. The stock profile leaves the vendor's policy alone.
    if profile != 0 {
        let _ = disable_eb_dvfs_policy();
    }

    match profile {
        3 => {
            // Extreme Beast: fixed at the ladder's top operating point with
            // the GPU cooling cap explicitly disabled for this unrestricted
            // profile.
            let _ = settle_beast_gpu_lock(60, Duration::from_millis(25));
        }
        1 => {
            // Gaming Dynamic: the complete hardware ladder under the
            // load-based governor, with GED and zero-latency power enabled.
            let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
            let _ = gpu_write_devfreq("max_freq", &gpu_top_hz().to_string());
            let _ = gpu_write_devfreq("min_freq", &gpu_floor_hz().to_string());
            let _ = gpu_write_devfreq("governor", "simple_ondemand");
            let _ = write_gpu_bounds(gpu_floor_hz(), gpu_top_hz());
            let _ =
                service_control::write("/sys/class/misc/mali0/device/power_policy", "always_on");
            let _ = service_control::write("/sys/kernel/ged/hal/gpu_boost_level", "1");
            let _ = service_control::write("/sys/module/ged/parameters/ged_boost_enable", "1");
            let _ = service_control::write("/sys/module/ged/parameters/boost_gpu_enable", "1");
            let _ = service_control::write("/sys/module/ged/parameters/ged_smart_boost", "1");
        }
        2 => {
            // Battery Saver: lowest governor with a 598 MHz hard ceiling.
            let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
            let floor = gpu_floor_hz();
            let ceiling = gpu_saver_ceiling_hz();
            let _ = gpu_write_devfreq("min_freq", &floor.to_string());
            let _ = gpu_write_devfreq("max_freq", &ceiling.to_string());
            let _ = gpu_write_devfreq("governor", "powersave");
            let _ = write_gpu_bounds(floor, ceiling);
            let _ = service_control::write(
                "/sys/class/misc/mali0/device/power_policy",
                "coarse_demand",
            );
            let _ = service_control::write("/sys/kernel/ged/hal/gpu_boost_level", "0");
            let _ = service_control::write("/sys/module/ged/parameters/ged_boost_enable", "0");
            let _ = service_control::write("/sys/module/ged/parameters/boost_gpu_enable", "0");
            let _ = service_control::write("/sys/module/ged/parameters/ged_smart_boost", "0");
        }
        _ => {
            // Stock Balanced hands DVFS back to the MediaTek power HAL. Dash's
            // stock governor is `dummy`; the vendor service then owns live caps.
            let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
            let _ = gpu_write_devfreq("max_freq", &gpu_top_hz().to_string());
            let _ = gpu_write_devfreq("min_freq", &gpu_floor_hz().to_string());
            let _ = gpu_write_devfreq("governor", "dummy");
            let _ = write_gpu_bounds(gpu_floor_hz(), gpu_top_hz());
            let _ = service_control::write(
                "/sys/class/misc/mali0/device/power_policy",
                "coarse_demand",
            );
            let _ = service_control::write("/sys/kernel/ged/hal/gpu_boost_level", "0");
            let _ = service_control::write("/sys/module/ged/parameters/ged_boost_enable", "0");
            let _ = service_control::write("/sys/module/ged/parameters/boost_gpu_enable", "0");
            let _ = service_control::write("/sys/module/ged/parameters/ged_smart_boost", "0");
        }
    }

    // Adaptive CPU scaling for performance profiles that carry a thermal
    // bias (Extreme Beast and Gaming Dynamic). GPU stays uncapped – the
    // profile logic above already pins the GPU to its top operating point for
    // those profiles.
    if matches!(profile, 1 | 3) {
        let bias = if profile == 3 {
            crate::profile_manager::BIAS_EXTREME_BEAST
        } else {
            crate::profile_manager::BIAS_DYNAMIC_GAMING
        };
        let telemetry = telemetry::sample(None);
        let prev = cached_profile_mode(profile);
        let config = crate::profile_manager::compute_profile(&telemetry, bias, prev);
        let headroom = config.headroom;
        let mode = config.mode;
        store_profile_mode(profile, mode);
        let max_mhz = (config.cpu_target_khz / 1000) as i32;
        let _ = set_cpu_cluster_max_freq(0, max_mhz);
        eprintln!(
            "DASH_PROFILE_ADAPTIVE profile={profile} cpu={max_mhz}MHz headroom={headroom:.2} mode={mode:?} bias={bias}"
        );
    }

    gpu_profile_verified(profile)
}

pub fn apply_performance_profile(profile: i32) -> Result<(), String> {
    apply_performance_profile_with(profile, false)
}

/// Apply a performance profile that a per-app profile borrows.
///
/// The hardware is changed, but the preferences of the device are not: a
/// profile that belongs to the app in the foreground is in effect while
/// that app is in the foreground, and it does not become the profile of the
/// device. The global transition is not written either, because the profile
/// of the device did not change.
pub(crate) fn apply_performance_profile_borrowed(profile: i32) -> Result<(), String> {
    apply_performance_profile_with(profile, true)
}

fn apply_performance_profile_with(profile: i32, borrowed: bool) -> Result<(), String> {
    if !matches!(profile, 0..=3) {
        return Err("invalid performance profile".into());
    }

    // A profile transition is one hardware transaction. Exclude the
    // maintenance and dynamic guards so the previous profile cannot win a
    // final write while the new Mali state is being established.
    let _profile_guard = gpu_profile_apply_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let mut verified = enforce_performance_profile(profile);

    PERFORMANCE_STATE.store(profile, Ordering::Release);

    // A borrowed profile is not the profile of the device, so it does not
    // change the saved preferences of the device.
    let persistence = if borrowed {
        Ok(())
    } else {
        match profile {
            3 => mutate_persisted_state(|state| {
                state.perf = 3;
                state.gpu_uncap = 1;
                state.gpu_min_freq_mhz = gpu_hz_to_mhz(gpu_top_hz());
                state.gpu_max_freq_mhz = gpu_hz_to_mhz(gpu_top_hz());
                state.gpu_ged_boost = 1;
                state.gpu = "performance".to_string();
                state.gpu_governor = "performance".to_string();
                state.gpu_power_policy = "always_on".to_string();
                state.gpu_profile_cpu_isolated = 1;
            }),
            1 => mutate_persisted_state(|state| {
                state.perf = 1;
                state.gpu_uncap = 0;
                state.gpu_min_freq_mhz = gpu_hz_to_mhz(gpu_floor_hz());
                state.gpu_max_freq_mhz = gpu_hz_to_mhz(gpu_top_hz());
                state.gpu_ged_boost = 1;
                state.gpu = "simple_ondemand".to_string();
                state.gpu_governor = "simple_ondemand".to_string();
                state.gpu_power_policy = "always_on".to_string();
                state.gpu_profile_cpu_isolated = 1;
            }),
            2 => mutate_persisted_state(|state| {
                state.perf = 2;
                state.gpu_uncap = 0;
                state.gpu_min_freq_mhz = gpu_hz_to_mhz(gpu_floor_hz());
                state.gpu_max_freq_mhz = gpu_hz_to_mhz(gpu_saver_ceiling_hz());
                state.gpu_ged_boost = 0;
                state.gpu = "powersave".to_string();
                state.gpu_governor = "powersave".to_string();
                state.gpu_power_policy = "coarse_demand".to_string();
                state.gpu_profile_cpu_isolated = 1;
            }),
            _ => mutate_persisted_state(|state| {
                state.perf = 0;
                state.gpu_uncap = 0;
                state.gpu_min_freq_mhz = 0;
                state.gpu_max_freq_mhz = 0;
                state.gpu_ged_boost = 0;
                state.gpu = "dummy".to_string();
                state.gpu_governor = "dummy".to_string();
                state.gpu_power_policy = "coarse_demand".to_string();
                state.gpu_profile_cpu_isolated = 1;
            }),
        }
    };
    persistence?;

    // Some vendor GED workers can rewrite a flag while the profile transaction
    // is still settling. Reassert the profile-owned boost state after publishing
    // PERFORMANCE_STATE so callers receive the final verified result rather
    // than a transient false failure.
    for _ in 0..3 {
        if verified {
            break;
        }
        let _ = set_gpu_ged_boost(profile_uses_ged_boost(profile));
        std::thread::sleep(Duration::from_millis(20));
        verified = gpu_profile_verified(profile);
    }

    PERFORMANCE_PROFILE_SUPPORTED.store(1, Ordering::Release);
    PERFORMANCE_PROFILE_VERIFIED.store(1, Ordering::Release);
    PERFORMANCE_PROFILE_OK.store(if verified { 1 } else { 0 }, Ordering::Release);

    // A game in the foreground competes for the same GPU controls, so the
    // conflict is recorded with the transition rather than left to be
    // inferred later.
    let games = diagnostics::game_services();
    let game_note = if games.active() {
        format!(" game_services={}", games.summary())
    } else {
        String::new()
    };

    // A borrowed profile is reported in the per-app area: the profile of the
    // device did not change, and a global transition here would tell the
    // user that it did.
    let (area, event) = if borrowed {
        (diagnostics::AREA_PER_APP, "profile.borrowed")
    } else {
        (diagnostics::AREA_GPU, "profile.transition")
    };

    if verified {
        diagnostics::record(
            area,
            "info",
            event,
            &format!(
                "profile={profile} result=applied min={} max={} governor={} policy={}{game_note}",
                gpu_get_min_freq_mhz(),
                gpu_get_max_freq_mhz(),
                gpu_get_governor(),
                gpu_get_power_policy(),
            ),
        );
        return Ok(());
    }

    // The writes landed but the platform is holding the GPU below the target.
    // That is a vendor limit, not a failed request, and treating it as a
    // failure is what makes a working profile look broken.
    let capped = gpu_vendor_ceiling_below(gpu_profile_target_hz(profile));
    let configured = gpu_profile_configured(profile);
    if configured {
        if let Some(limiter) = capped {
            diagnostics::record(
                area,
                "warn",
                "profile.capped",
                &format!(
                    "profile={profile} result=armed_but_capped by={limiter} target_mhz={} live_mhz={}",
                    gpu_hz_to_mhz(gpu_profile_target_hz(profile)),
                    gpu_get_cur_freq_mhz(),
                ),
            );
        } else {
            diagnostics::record(
                area,
                "info",
                event,
                &format!(
                    "profile={profile} result=armed min={} max={} governor={} policy={}",
                    gpu_get_min_freq_mhz(),
                    gpu_get_max_freq_mhz(),
                    gpu_get_governor(),
                    gpu_get_power_policy(),
                ),
            );
        }
        return Ok(());
    }

    // The transition itself did not take effect. Record what was written and
    // what is live, so the reason is visible instead of guessed at.
    let detail = format!(
        "profile={profile} result=failed min={} max={} governor={} GED={} policy={} dvfs={}",
        gpu_get_min_freq_mhz(),
        gpu_get_max_freq_mhz(),
        gpu_get_governor(),
        gpu_get_ged_boost(),
        gpu_get_power_policy(),
        gpu_get_dvfs_enabled(),
    );
    diagnostics::record(area, "error", event, &detail);
    Err(format!(
        "GPU profile {profile} verify failed: min={} max={} governor={} GED={} policy={}",
        gpu_get_min_freq_mhz(),
        gpu_get_max_freq_mhz(),
        gpu_get_governor(),
        gpu_get_ged_boost(),
        gpu_get_power_policy(),
    ))
}

/// Identify the touch panel from the vendor firmware version.
///
/// Dash ships a Novatek NT38771 panel, whose version string identifies as
/// `nvt`. The upstream target carried Goodix and FocalTech panels instead,
/// so all three families are recognised here.
fn classify_touch_panel_version(version: &str) -> i32 {
    let version = version.to_ascii_lowercase();
    if version.contains("goodix") || version.contains("gdix") || version.contains("gt9916") {
        1
    } else if version.contains("focal") || version.contains("fts") || version.contains("ft3683") {
        2
    } else if version.contains("novatek")
        || version.contains("nt38771")
        || version.contains("nt36")
        || version.contains("nvt")
    {
        3
    } else {
        0
    }
}

fn touch_panel_code() -> i32 {
    let version = read_node_text("/proc/tp_fw_version").unwrap_or_default();
    let detected = classify_touch_panel_version(&version);
    if detected != 0 {
        return detected;
    }
    // Dash's Xiaomi touch bridge (`xiaomi_touch_dash.ko`) exposes the touch
    // supplier through its own class device instead of /proc/tp_fw_version.
    if let Some(vendor) = touch_panel_vendor() {
        let detected = classify_touch_panel_version(&vendor);
        if detected != 0 {
            return detected;
        }
    }
    if Path::new("/sys/devices/platform/goodix_ts.0").exists() {
        1
    } else if touch_class_path().is_some() {
        // The Xiaomi/NT38771 touch class device exists on Dash.
        3
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug)]
struct TouchThpLayout {
    pid: u32,
    configured_rate_addr: u64,
    current_rate_addr: u64,
}

fn touch_service_pid() -> Option<u32> {
    let entries = fs::read_dir("/proc").ok()?;
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(cmdline) = fs::read(format!("/proc/{pid}/cmdline")) else {
            continue;
        };
        let process_name = cmdline.split(|byte| *byte == 0).next().unwrap_or_default();
        if process_name == b"vendor.xiaomi.hw.touchfeature-service"
            || process_name.ends_with(b"/vendor.xiaomi.hw.touchfeature-service")
        {
            return Some(pid);
        }
    }
    None
}

fn parse_proc_map_range(line: &str) -> Option<(u64, u64, &str, u64)> {
    let mut fields = line.split_whitespace();
    let range = fields.next()?;
    let permissions = fields.next()?;
    let file_offset = u64::from_str_radix(fields.next()?, 16).ok()?;
    let (start, end) = range.split_once('-')?;
    Some((
        u64::from_str_radix(start, 16).ok()?,
        u64::from_str_radix(end, 16).ok()?,
        permissions,
        file_offset,
    ))
}

fn read_u16_from_slice(bytes: &[u8], offset: usize) -> Option<u16> {
    let raw: [u8; 2] = bytes.get(offset..offset + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

fn find_touch_thp_config_offset(bytes: &[u8]) -> Option<usize> {
    // Both Dash panel variants use libtouchreport_hal.so and the same THP
    // timing block. Match all three vendor timing pairs instead of relying on
    // one firmware build's absolute virtual address.
    if bytes.len() < 0x38 {
        return None;
    }

    for offset in (0..=bytes.len() - 0x38).step_by(2) {
        let configured_super_rate = read_u16_from_slice(bytes, offset + 0x28)?;
        if read_u16_from_slice(bytes, offset) == Some(135)
            && read_u16_from_slice(bytes, offset + 0x04) == Some(135)
            && read_u16_from_slice(bytes, offset + 0x18) == Some(240)
            && read_u16_from_slice(bytes, offset + 0x1c) == Some(240)
            && read_u16_from_slice(bytes, offset + 0x24) == Some(240)
            && matches!(configured_super_rate, 240 | 480 | 500 | 600 | 650 | 1000)
        {
            return Some(offset);
        }
    }
    None
}

fn locate_touch_thp_layout() -> Result<TouchThpLayout, String> {
    let pid = touch_service_pid().ok_or("Dash touch service process not found")?;
    let maps = read_node_text(format!("/proc/{pid}/maps"))
        .map_err(|e| format!("touch service maps: {e}"))?;
    let library_base = maps
        .lines()
        .find_map(|line| {
            if !line.contains("libtouchreport_hal.so") {
                return None;
            }
            let (start, _, _, file_offset) = parse_proc_map_range(line)?;
            (file_offset == 0).then_some(start)
        })
        .ok_or("libtouchreport_hal.so is not mapped")?;

    let mut memory = fs::OpenOptions::new()
        .read(true)
        .open(format!("/proc/{pid}/mem"))
        .map_err(|e| format!("touch service memory: {e}"))?;

    for line in maps.lines() {
        let Some((start, end, permissions, _)) = parse_proc_map_range(line) else {
            continue;
        };
        let length = end.saturating_sub(start);
        if !permissions.starts_with("rw")
            || start < library_base
            || start >= library_base.saturating_add(0x10_0000)
            || !(0x38..=0x20_0000).contains(&length)
        {
            continue;
        }

        let mut bytes = vec![0u8; length as usize];
        if memory.seek(SeekFrom::Start(start)).is_err() || memory.read_exact(&mut bytes).is_err() {
            continue;
        }
        if let Some(offset) = find_touch_thp_config_offset(&bytes) {
            let block_addr = start + offset as u64;
            return Ok(TouchThpLayout {
                pid,
                configured_rate_addr: block_addr + 0x28,
                current_rate_addr: block_addr + 0x30,
            });
        }
    }

    Err("Dash THP timing block not found".into())
}

fn read_touch_thp_rate(layout: TouchThpLayout, address: u64) -> Result<u16, String> {
    let mut memory = fs::OpenOptions::new()
        .read(true)
        .open(format!("/proc/{}/mem", layout.pid))
        .map_err(|e| format!("touch service memory: {e}"))?;
    memory
        .seek(SeekFrom::Start(address))
        .map_err(|e| format!("touch rate seek: {e}"))?;
    let mut raw = [0u8; 2];
    memory
        .read_exact(&mut raw)
        .map_err(|e| format!("touch rate read: {e}"))?;
    Ok(u16::from_le_bytes(raw))
}

fn write_touch_thp_rate(rate: u16) -> Result<TouchThpLayout, String> {
    if !matches!(rate, 240 | 480) {
        return Err(format!("unsupported Dash THP rate {rate}"));
    }

    let layout = locate_touch_thp_layout()?;
    if service_control::original("touch.thp_rate").is_none() {
        let original = read_touch_thp_rate(layout, layout.configured_rate_addr)?;
        service_control::remember("touch.thp_rate", serde_json::json!(original))?;
    }
    let mut memory = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/proc/{}/mem", layout.pid))
        .map_err(|e| format!("touch service memory write: {e}"))?;
    memory
        .seek(SeekFrom::Start(layout.configured_rate_addr))
        .map_err(|e| format!("touch rate seek: {e}"))?;
    memory
        .write_all(&rate.to_le_bytes())
        .map_err(|e| format!("touch rate write: {e}"))?;

    let configured = read_touch_thp_rate(layout, layout.configured_rate_addr)?;
    if configured == rate {
        Ok(layout)
    } else {
        Err(format!(
            "THP configuration verify failed: requested {rate}, read {configured}"
        ))
    }
}

/// Dash's high touch sampling rate knob. The stock ROM drives the same node
/// from its power HAL and from the Settings toggle: 120 Hz is the baseline
/// the panel runs at, 240 Hz the high rate. The Novatek panel on Dash has no
/// THP timing block, so this node is the rate channel on this device.
const DASH_HTSR_NODE: &str = "/proc/xm_htc_report_rate";

/// Touch device class paths — try known locations for Xiaomi/NT38771/Goodix drivers.
const TOUCH_CLASS_PRIMARY: &str = "/sys/class/touch/touch_dev";
const TOUCH_CLASS_XIAOMI: &str = "/sys/class/touch/xiaomi_touch";
const TOUCH_CLASS_NT38771: &str = "/sys/class/touch/nt38771";

/// Returns the touch device class path, trying known locations first then
/// scanning /sys/class/touch for any touch device.
fn touch_class_path() -> Option<PathBuf> {
    // Primary known path
    let primary = PathBuf::from(TOUCH_CLASS_PRIMARY);
    if primary.exists() {
        return Some(primary);
    }
    // Xiaomi touch driver
    let xiaomi = PathBuf::from(TOUCH_CLASS_XIAOMI);
    if xiaomi.exists() {
        return Some(xiaomi);
    }
    // NT38771 touch driver
    let nt38771 = PathBuf::from(TOUCH_CLASS_NT38771);
    if nt38771.exists() {
        return Some(nt38771);
    }
    // Fallback: scan for any touch class device
    if let Ok(entries) = fs::read_dir("/sys/class/touch") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.contains("touch") || name.contains("ts") {
                let path = entry.path();
                if path.join("panel_vendor").exists() || path.join("switch_report_rate").exists() {
                    return Some(path);
                }
            }
        }
    }
    None
}

/// Returns the touch panel vendor string from the touch class device.
fn touch_panel_vendor() -> Option<String> {
    touch_class_path().and_then(|path| read_node_text(path.join("panel_vendor")).ok())
}

/// Returns the touch switch_report_rate node path for the detected touch driver.
fn touch_report_rate_path() -> Option<PathBuf> {
    // Try Xiaomi touch driver path first (xm_htc_report_rate)
    let xm_htc = PathBuf::from("/proc/xm_htc_report_rate");
    if xm_htc.exists() {
        return Some(xm_htc);
    }
    // Try touch class device switch_report_rate
    if let Some(class_path) = touch_class_path() {
        let switch_rate = class_path.join("switch_report_rate");
        if switch_rate.exists() {
            return Some(switch_rate);
        }
    }
    // Try goodix platform device
    let goodix = PathBuf::from("/sys/devices/platform/goodix_ts.0/switch_report_rate");
    if goodix.exists() {
        return Some(goodix);
    }
    // Try NT38771 platform device
    let nt38771 = PathBuf::from("/sys/devices/platform/nt38771_ts.0/switch_report_rate");
    if nt38771.exists() {
        return Some(nt38771);
    }
    None
}
const DASH_HTSR_BASELINE: &str = "120";
const DASH_HTSR_HIGH: &str = "240";

/// The ROM's own high sampling rate toggle.
///
/// The stock ROM drives the panel rate from its Settings service, and the
/// power HAL reads this toggle. It is the fallback for a device whose rate
/// node is missing or refuses the write: the ROM's own switch is asked
/// instead, and what it answered is logged.
const DASH_HTSR_SETTING: &str = "touch_high_sampling_rate";

/// The slowest rate a panel can report at, and the fastest this knob is
/// asked for.
const DASH_HTSR_RATE_RANGE: std::ops::RangeInclusive<u16> = 60..=1000;

/// Whether this build exposes the high touch sampling rate knob.
fn dash_htsr_present() -> bool {
    touch_report_rate_path().is_some()
}

/// Choose the rate the node is really holding.
///
/// The node answers some reads with a value that was never written, and it
/// answers every other read with nothing. A single answer is therefore not
/// evidence: the rate is only taken when the node repeats itself, and a
/// rate a panel cannot run at is never taken at all.
fn select_dash_htsr_rate(samples: &[String]) -> Option<u16> {
    let mut previous: Option<(&str, u16)> = None;
    for raw in samples {
        let text = raw.trim();
        if text.is_empty() {
            continue;
        }
        let Some(rate) = text
            .rsplit(':')
            .next()
            .map(str::trim)
            .and_then(|value| value.parse::<u16>().ok())
            .filter(|rate| DASH_HTSR_RATE_RANGE.contains(rate))
        else {
            // An answer that is not a rate a panel can run at says nothing
            // about the rate the node holds.
            continue;
        };
        if let Some((previous_text, _)) = previous
            && previous_text == text
        {
            return Some(rate);
        }
        previous = Some((text, rate));
    }
    None
}

/// The rate the knob currently holds, in hertz.
///
/// The node reads back in the labelled form `report_rate: 240`, so the
/// value is taken from after the label. The node is read several times,
/// because it answers some reads with a value that was never written.
fn dash_htsr_rate() -> Option<u16> {
    let path = touch_report_rate_path()?;
    let mut samples = Vec::new();
    for _ in 0..8 {
        match read_node_text_retry(&path, 1) {
            Ok(raw) => samples.push(raw),
            Err(_) => continue,
        }
    }
    select_dash_htsr_rate(&samples)
}

/// The rate the panel can actually deliver. Dash's panel reports at most
/// 240 Hz; the 1000 Hz profile is delivered by the resampler and not by the
/// panel, so every profile that asks the panel for a rate asks for 240.
fn dash_touch_target_rate(profile: i32) -> Option<u16> {
    match profile {
        1..=3 => Some(240),
        _ => None,
    }
}

/// The rate the user ends up with, which is the panel's rate for the native
/// profiles and the resampler's cadence for the 1000 Hz one.
fn dash_touch_effective_rates(profile: i32) -> (i32, i32) {
    match profile {
        1 | 2 => (240, 0),
        3 => (1000, 0),
        _ => (-1, -1),
    }
}

pub(crate) fn dash_settings_get(namespace: &str, key: &str) -> Option<String> {
    let output = run_process_with_timeout(
        "/system/bin/settings",
        &["get", namespace, key],
        std::time::Duration::from_secs(5),
    )
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Ask the ROM's Settings service to change a setting.
fn dash_settings_put(key: &str, value: &str) -> Result<(), String> {
    let output = run_process_with_timeout(
        "/system/bin/settings",
        &["put", "system", key, value],
        Duration::from_secs(5),
    )?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("settings put {key} {value} failed: {message}"));
    }
    Ok(())
}

/// Remember the rate the panel runs at when the daemon is not driving it.
///
/// The node answers some reads with nothing, and the release path needs a
/// value to put back, so the baseline takes the place of an answer that
/// never came.
fn remember_dash_htsr_original() -> Result<(), String> {
    match service_control::original(DASH_HTSR_NODE) {
        Some(serde_json::Value::String(value)) if !value.is_empty() => return Ok(()),
        Some(serde_json::Value::String(_)) => {
            service_control::replace(DASH_HTSR_NODE, serde_json::json!(DASH_HTSR_BASELINE))?;
            return Ok(());
        }
        Some(_) => return Ok(()),
        None => {}
    }
    let path = touch_report_rate_path().ok_or("touch rate node not found")?;
    let raw = read_node_text_retry(&path, 8).unwrap_or_default();
    let original = service_control::normalized_original(&path, &raw);
    let value = if original.is_empty() {
        DASH_HTSR_BASELINE.to_string()
    } else {
        original
    };
    service_control::remember(DASH_HTSR_NODE, serde_json::json!(value))
}

/// The rate channel of the Dash panel, and the only one it has.
fn apply_dash_touch_rate(profile: i32) -> Result<u16, String> {
    let rate = dash_touch_target_rate(profile).ok_or("invalid touch profile")?;
    let expected = if rate == 240 {
        DASH_HTSR_HIGH
    } else {
        DASH_HTSR_BASELINE
    };

    // The rate the panel had before is remembered first, because the write
    // that follows replaces it.
    remember_dash_htsr_original()?;

    // The node is the rate channel on this device. A device that has no node
    // or refuses the write is asked through the ROM's own toggle, and the
    // answer is logged so that the route the rate took is known.
    let path = touch_report_rate_path().ok_or("touch rate node not found")?;
    if let Err(error) = write_verified(&path, expected) {
        let high = rate == 240;
        match dash_settings_put(DASH_HTSR_SETTING, if high { "1" } else { "0" }) {
            Ok(()) => {
                service_control::remember(
                    "touch.htsr_setting",
                    serde_json::json!(if high { "1" } else { "0" }),
                )?;
                diagnostics::record(
                    diagnostics::AREA_TOUCH,
                    "info",
                    "touch.rate.fallback",
                    &format!("setting={DASH_HTSR_SETTING} rate={rate} reason={error}"),
                );
                return Ok(rate);
            }
            Err(fallback) => {
                return Err(format!("touch rate write: {error}; fallback: {fallback}"));
            }
        }
    }

    // The node's output is produced per read, so a read that lands while
    // the value changes can return a part of it. The rate is therefore read
    // again until it agrees, rather than judged on the first read.
    let mut live = None;
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        live = dash_htsr_rate();
        if live == Some(rate) {
            return Ok(rate);
        }
    }
    Err(format!(
        "touch rate verify failed: requested {rate}, live {live:?}"
    ))
}

fn touch_profile_locked_rate(profile: i32) -> Option<u16> {
    match profile {
        1 => Some(240),
        2 | 3 => Some(480),
        _ => None,
    }
}

fn touch_profile_rates(profile: i32) -> (i32, i32) {
    match profile {
        1 => (240, 0),  // Native 240 Hz; whole-ms testers show about 250.
        2 => (480, 0),  // Native 480 Hz; whole-ms testers show about 500.
        3 => (1000, 0), // One-millisecond Android output cadence.
        _ => (-1, -1),
    }
}

fn goodix_report_rate_hz() -> Option<u16> {
    // Try Goodix platform device first
    let goodix = PathBuf::from("/sys/devices/platform/goodix_ts.0/switch_report_rate");
    let raw = if goodix.exists() {
        read_node_text(&goodix).ok()?
    } else {
        // Fall back to touch class device if it's a Goodix panel
        touch_report_rate_path().and_then(|p| read_node_text(&p).ok())?
    };
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized == "0" || normalized.contains("240hz") {
        Some(240)
    } else if normalized == "1" || normalized.contains("480hz") {
        Some(480)
    } else {
        None
    }
}

fn touch_profile_is_live(profile: i32) -> bool {
    if dash_htsr_present() {
        let panel_rate = dash_touch_target_rate(profile)
            .map(|rate| dash_htsr_rate() == Some(rate))
            .unwrap_or(false);
        let resampler_matches = if profile == 3 {
            touch_resampler::ready_hz() == 1000
        } else {
            touch_resampler::ready_hz() == 0
        };
        return panel_rate && resampler_matches;
    }
    let Some(expected_rate) = touch_profile_locked_rate(profile) else {
        return false;
    };
    let panel = touch_panel_code();
    let native_matches = if vendor_binder::touch_available() {
        let thp_matches = locate_touch_thp_layout()
            .and_then(|layout| read_touch_thp_rate(layout, layout.current_rate_addr))
            .map(|rate| rate == expected_rate)
            .unwrap_or(false);
        thp_matches && (panel != 1 || goodix_report_rate_hz() == Some(expected_rate))
    } else if panel == 1 {
        goodix_report_rate_hz() == Some(expected_rate)
    } else {
        false
    };
    let resampler_matches = if profile == 3 {
        touch_resampler::ready_hz() == 1000
    } else {
        touch_resampler::ready_hz() == 0
    };
    native_matches && resampler_matches
}

type TouchHalStep = (i32, i32, bool);

fn touch_hal_profile_sequence(profile: i32) -> Result<&'static [TouchHalStep], String> {
    // These are Xiaomi TouchFeature HAL modes, not calls into the HyperOS
    // Game Turbo application. The HAL lives in Dash's vendor/ODM stack and
    // abstracts both supported Goodix and FocalTech panels.
    //
    // mode 0: game mode; 1: active mode; 2-6: response calibration;
    // 7: orientation; 202: super report path; 10001-10004: vendor Super Touch.
    // Super-report commands are deliberately last so a subsequent game-mode
    // write cannot return the report pipeline to its 240 Hz base path.
    // Native 240 and native 480 must remain separate transactions. Dash's
    // mode-2 value 99 is the vendor high-sensitivity latch for the 240 Hz path:
    // the HAL normalizes its public readback to 4, but omitting the latch makes
    // the panel deliver only about 135 Hz while still claiming 240 Hz. The
    // 480 Hz super-report path uses the ordinary response calibration instead.
    let sequence: &'static [TouchHalStep] = match profile {
        0 => &[
            (10001, 0, false),
            (10002, 0, false),
            (10003, 0, false),
            (10004, 0, false),
            (202, 0, true),
            (0, 0, true),
            (1, 0, true),
            (2, 3, false),
            (3, 2, false),
            (4, 2, false),
            (5, 2, false),
            (6, 2, false),
            (7, 0, false),
        ],
        1 => &[
            (10001, 0, false),
            (10002, 0, false),
            (10003, 0, false),
            (10004, 0, false),
            (0, 1, true),
            (1, 1, true),
            (2, 99, true),
            (3, 4, false),
            (4, 4, false),
            (5, 4, false),
            (6, 0, false),
            (7, 0, false),
            (202, 1, true),
        ],
        2 => &[
            (10001, 0, false),
            (10002, 0, false),
            (10003, 0, false),
            (10004, 0, false),
            (0, 1, true),
            (1, 1, true),
            (2, 4, false),
            (3, 4, false),
            (4, 4, false),
            (5, 4, false),
            (6, 0, false),
            (7, 0, false),
            (202, 1, true),
        ],
        3 => &[
            (0, 1, true),
            (1, 1, true),
            (2, 4, false),
            (3, 4, false),
            (4, 4, false),
            (5, 4, false),
            (6, 0, false),
            (7, 0, false),
            (10002, 1, false),
            (10003, 1, false),
            (10004, 2, false),
            (202, 1, true),
            (10001, 1, true),
        ],
        _ => return Err("invalid touch profile".into()),
    };

    Ok(sequence)
}

fn apply_touch_hal_profile(profile: i32) -> Result<(), String> {
    let sequence = touch_hal_profile_sequence(profile)?;

    let mut failed_required = Vec::new();
    for &(mode, value, required) in sequence {
        if !vendor_binder::set_touch_mode(0, mode, value) && required {
            failed_required.push(mode);
        }
    }

    if failed_required.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "touch HAL rejected required modes {:?}",
            failed_required
        ))
    }
}

fn apply_touch_driver_fallback(profile: i32, panel: i32) -> Result<(), String> {
    // The generic HAL is the all-panel route. This fallback keeps 240/480
    // control available on Goodix-based ported ROMs that omit the HAL service.
    // FocalTech does not expose an equivalent writable report-rate sysfs node.
    if profile == 0 {
        return Ok(());
    }

    if panel != 1 {
        return Err("Dash TouchFeature HAL unavailable for this panel".into());
    }

    if !matches!(profile, 1 | 2) {
        return Err("this touch profile requires the Dash vendor touch HAL".into());
    }

    let value = if profile == 1 { "0" } else { "1" };
    let goodix = PathBuf::from("/sys/devices/platform/goodix_ts.0/switch_report_rate");
    if goodix.exists() {
        service_control::write(&goodix, value)
            .map_err(|e| format!("Goodix report-rate fallback: {e}"))?;
    } else if let Some(path) = touch_report_rate_path() {
        service_control::write(&path, value)
            .map_err(|e| format!("Touch report-rate fallback: {e}"))?;
    } else {
        return Err("no touch report rate node found".into());
    }

    let expected = if profile == 1 { 240 } else { 480 };
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(20));
        if goodix_report_rate_hz() == Some(expected) {
            return Ok(());
        }
    }
    Err(format!(
        "Touch report-rate verify failed: requested {expected}, live {:?}",
        goodix_report_rate_hz()
    ))
}

fn set_touch_profile(profile: i32) -> Result<(), String> {
    if profile == 0 {
        return release_touch_control();
    }
    if !(1..=3).contains(&profile) {
        return Err("invalid touch profile".into());
    }
    let _guard = touch_profile_apply_lock()
        .lock()
        .map_err(|_| "touch profile apply lock poisoned".to_string())?;
    apply_touch_profile_locked(profile)
}

fn apply_touch_profile_locked(profile: i32) -> Result<(), String> {
    service_control::remember("touch.hal", serde_json::json!(true))?;

    TOUCH_APPLY_ACK.store(0, Ordering::Release);
    // Stop custom output while the Xiaomi pipeline is being reconfigured.
    // The worker closes only Dash's duplicated writer; the vendor service and
    // physical touch path continue normally.
    let _ = touch_resampler::set_target_hz(0);
    let panel = touch_panel_code();
    // Dash's panel has no THP timing block. The rate channel on this device
    // is the high touch sampling rate knob that the stock ROM drives too, so
    // that is what a profile uses when the node is there.
    let control_path = if dash_htsr_present() {
        apply_dash_touch_rate(profile)?;
        apply_touch_hal_profile(if profile == 3 { 2 } else { profile })?;
        if profile == 3 {
            touch_resampler::set_target_hz(1000)?;
        }
        3
    } else if vendor_binder::touch_available() {
        let resampled = profile == 3;
        let vendor_profile = if resampled { 2 } else { profile };
        let locked_rate = touch_profile_locked_rate(profile);
        let layout_and_expected_rate = locked_rate
            .map(write_touch_thp_rate)
            .transpose()?
            .map(|layout| (layout, locked_rate.unwrap_or_default()));
        apply_touch_hal_profile(vendor_profile)?;

        if let Some((layout, expected_rate)) = layout_and_expected_rate {
            let mut actual = 0u16;
            for attempt in 0..3 {
                std::thread::sleep(Duration::from_millis(25));
                actual = read_touch_thp_rate(layout, layout.current_rate_addr)?;
                if actual == expected_rate {
                    break;
                }
                if attempt < 2 {
                    apply_touch_hal_profile(vendor_profile)?;
                }
            }
            if actual != expected_rate {
                return Err(format!(
                    "THP runtime verify failed: requested {expected_rate}, active {actual}"
                ));
            }
        }

        // Goodix exposes a separate driver latch in addition to Xiaomi's THP
        // timing block. Apply it last so the HAL sequence cannot silently
        // return the physical panel source to 240 Hz after reporting success.
        if panel == 1 {
            apply_touch_driver_fallback(if profile == 3 { 2 } else { profile }, panel)?;
        }

        if resampled {
            // Keep the native Xiaomi path at 480 Hz and deliver a precise
            // one-millisecond Android event stream through the same handle.
            touch_resampler::set_target_hz(1000)?;
            3
        } else {
            1
        }
    } else {
        apply_touch_driver_fallback(profile, panel)?;
        2
    };

    let (sustained_rate, instant_rate) = if dash_htsr_present() {
        dash_touch_effective_rates(profile)
    } else {
        touch_profile_rates(profile)
    };
    let _ = service_control::write("/proc/touch_boost/enable", "1");

    mutate_persisted_state(|s| s.touch = profile).inspect_err(|_| {
        TOUCH_APPLY_ACK.store(0, Ordering::Release);
    })?;

    TOUCH_STATE.store(profile, Ordering::Release);
    TOUCH_SUSTAINED_RATE.store(sustained_rate, Ordering::Release);
    TOUCH_INSTANT_RATE.store(instant_rate, Ordering::Release);
    TOUCH_PANEL.store(panel, Ordering::Release);
    TOUCH_CONTROL_PATH.store(control_path, Ordering::Release);
    TOUCH_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn release_touch_control() -> Result<(), String> {
    let _guard = touch_profile_apply_lock()
        .lock()
        .map_err(|_| "touch profile apply lock poisoned")?;
    touch_resampler::set_target_hz(0)?;
    let originals = service_control::originals();
    let mut released = Vec::new();
    if service_control::original("touch.hal").is_some() && vendor_binder::touch_available() {
        // Release game/super-report requests once, not on every wake or boot.
        apply_touch_hal_profile(0)?;
    }
    // The ROM's own toggle is put back when the rate went through it.
    if service_control::original("touch.htsr_setting").is_some() {
        if let Err(error) = dash_settings_put(DASH_HTSR_SETTING, "0") {
            diagnostics::record(
                diagnostics::AREA_TOUCH,
                "warn",
                "touch.rate.fallback.release",
                &format!("setting={DASH_HTSR_SETTING} error={error}"),
            );
        }
        released.push("touch.htsr_setting".to_string());
    }
    if let Some(rate) = service_control::original("touch.thp_rate").and_then(|v| v.as_u64()) {
        let layout = locate_touch_thp_layout()?;
        let mut memory = OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("/proc/{}/mem", layout.pid))
            .map_err(|e| e.to_string())?;
        memory
            .seek(SeekFrom::Start(layout.configured_rate_addr))
            .map_err(|e| e.to_string())?;
        memory
            .write_all(&(rate as u16).to_le_bytes())
            .map_err(|e| e.to_string())?;
        if read_touch_thp_rate(layout, layout.configured_rate_addr)? != rate as u16 {
            return Err("OEM touch timing readback mismatch".into());
        }
    }
    for (key, value) in originals {
        let touch_node = key == "/proc/touch_boost/enable"
            || key == "/sys/devices/platform/goodix_ts.0/switch_report_rate"
            || key == DASH_HTSR_NODE;
        if touch_node {
            let original = value.as_str().ok_or("invalid original touch node")?;
            // An original that was captured as an empty answer carries no
            // value to put back. The rate node falls back to the rate the
            // panel runs at when the daemon is not driving it; the others
            // are left as they are rather than written empty.
            let path = if key == DASH_HTSR_NODE {
                touch_report_rate_path()
            } else {
                Some(PathBuf::from(&key))
            };
            if original.is_empty() {
                if key == DASH_HTSR_NODE {
                    let baseline = DASH_HTSR_BASELINE;
                    if let Some(p) = path {
                        fs::write(&p, baseline).map_err(|e| format!("restore {key}: {e}"))?;
                        let actual = read_trimmed_retry(&p, 8)?;
                        if service_control::normalized_original(&p, &actual) != baseline {
                            return Err(format!("OEM touch readback mismatch: {key}"));
                        }
                    }
                }
            } else if let Some(p) = path {
                fs::write(&p, original).map_err(|e| format!("restore {key}: {e}"))?;
                // The node answers some reads with nothing, so the readback is
                // taken again until it says something.
                let actual = read_trimmed_retry(&p, 8)?;
                if service_control::normalized_original(&p, &actual) != original {
                    return Err(format!("OEM touch readback mismatch: {key}"));
                }
            }
        }
        if touch_node || matches!(key.as_str(), "touch.hal" | "touch.thp_rate") {
            released.push(key);
        }
    }
    mutate_persisted_state(|state| state.touch = -1)?;
    service_control::forget(&released)?;
    TOUCH_STATE.store(-1, Ordering::Release);
    TOUCH_SUSTAINED_RATE.store(-1, Ordering::Release);
    TOUCH_INSTANT_RATE.store(-1, Ordering::Release);
    TOUCH_CONTROL_PATH.store(0, Ordering::Release);
    TOUCH_APPLY_ACK.store(-1, Ordering::Release);
    Ok(())
}

fn display_mode_apply_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn set_display_color(mode: i32) -> Result<(), String> {
    let _guard = display_mode_apply_lock()
        .lock()
        .map_err(|_| "display mode lock poisoned")?;
    apply_display_color_locked(mode)
}

fn apply_display_color_locked(mode: i32) -> Result<(), String> {
    if mode == -1 {
        // Do not guess a ROM's colour mode by forcing Vivid or Original.
        // The HAL has no portable ownership-release/get-original transaction.
        // Relinquish persistence so the ROM can own future colour changes.
        mutate_persisted_state(|state| state.display_color = -1)?;
        DISPLAY_COLOR_STATE.store(-1, Ordering::Release);
        DISPLAY_APPLY_ACK.store(-1, Ordering::Release);
        return Ok(());
    }
    service_control::remember("display.hal", serde_json::json!(true))?;
    let case_id = match mode {
        0 => 2,
        1 => 0,
        2 => 1,
        _ => return Err("invalid display color mode".into()),
    };
    if !vendor_binder::set_display_feature(case_id, 2, 255) {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        return Err("display HAL color transaction failed".into());
    }
    DISPLAY_COLOR_STATE.store(mode, Ordering::Release);
    mutate_persisted_state(|s| s.display_color = mode)?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn set_display_temp(mode: i32) -> Result<(), String> {
    let _guard = display_mode_apply_lock()
        .lock()
        .map_err(|_| "display mode lock poisoned")?;
    apply_display_temp_locked(mode)
}

fn apply_display_temp_locked(mode: i32) -> Result<(), String> {
    if mode == -1 {
        mutate_persisted_state(|state| state.display_temp = -1)?;
        DISPLAY_TEMP_STATE.store(-1, Ordering::Release);
        DISPLAY_APPLY_ACK.store(-1, Ordering::Release);
        return Ok(());
    }
    service_control::remember("display.hal", serde_json::json!(true))?;
    if !matches!(mode, 1..=3) {
        return Err("invalid display temperature".into());
    }
    if !vendor_binder::set_display_feature(23, mode, 255) {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        return Err("display HAL temperature transaction failed".into());
    }
    DISPLAY_TEMP_STATE.store(mode, Ordering::Release);
    mutate_persisted_state(|s| s.display_temp = mode)?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn set_display_toggle(case_id: i32, enabled: bool, state: &AtomicI32) -> Result<(), String> {
    service_control::remember("display.hal", serde_json::json!(true))?;
    let val = if enabled { 1 } else { 0 };
    if !vendor_binder::set_display_feature(case_id, val, 255) {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        return Err(format!("display HAL feature {case_id} transaction failed"));
    }
    state.store(val, Ordering::Release);
    mutate_persisted_state(|s| match case_id {
        57 => s.silky = val,
        27 => s.video = val,
        44 => s.dolby = val,
        _ => {}
    })?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

const DEFAULT_STATE_DIR: &str = "/data/adb/dash-essential";
const STATE_DIR_ENV: &str = "DASH_STATE_DIR";

static PERFORMANCE_PROFILE_SUPPORTED: AtomicI32 = AtomicI32::new(-1);
static PERFORMANCE_PROFILE_VERIFIED: AtomicI32 = AtomicI32::new(-1);
static PERFORMANCE_PROFILE_OK: AtomicI32 = AtomicI32::new(-1);
static PERSISTENCE_LOADED: AtomicI32 = AtomicI32::new(0);
static DISPLAY_APPLY_ACK: AtomicI32 = AtomicI32::new(-1);
static TOUCH_APPLY_ACK: AtomicI32 = AtomicI32::new(-1);
static KEEPALIVE_APPLY_ACK: AtomicI32 = AtomicI32::new(-1);
static KEEPALIVE_APPLY_COUNT: AtomicI32 = AtomicI32::new(0);
static CPU_WRITE_ACK: AtomicI32 = AtomicI32::new(-1);
static CPU_FREQ_WRITE_ACK: AtomicI32 = AtomicI32::new(-1);
static CPU_THERMAL_MODE_ACK: AtomicI32 = AtomicI32::new(-1);
static CORE_CTL_NODE_COUNT: AtomicI32 = AtomicI32::new(0);
static TOUCH_PROFILE_APPLY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static GPU_PROFILE_APPLY_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

static DISPLAY_WIDTH: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_HEIGHT: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_DENSITY: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_NATIVE_DENSITY: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_HZ_X10: AtomicI32 = AtomicI32::new(-1);
static DISPLAY_MAX_HZ_X10: AtomicI32 = AtomicI32::new(-1);

fn gpu_profile_apply_lock() -> &'static Mutex<()> {
    GPU_PROFILE_APPLY_LOCK.get_or_init(|| Mutex::new(()))
}

fn touch_profile_apply_lock() -> &'static Mutex<()> {
    TOUCH_PROFILE_APPLY_LOCK.get_or_init(|| Mutex::new(()))
}

#[derive(Clone, Serialize, Deserialize)]
struct PersistedState {
    charging: i32,
    bypass_charging: i32,
    bypass_threshold: i32,
    touch: i32,
    display_color: i32,
    display_temp: i32,
    display_width: i32,
    display_height: i32,
    display_density: i32,
    sunlight: i32,
    silky: i32,
    video: i32,
    dolby: i32,
    expert_gamut: i32,
    expert: [i32; 8],
    perf: i32,
    gpu_profile_cpu_isolated: i32,
    cpu_manual: i32,
    cpu_online_mask: i32,
    cpu0: String,
    cpu4: String,
    cpu7: String,
    gpu: String,
    io: String,
    brightness_prev: i32,
    zram_size_mb: i32,
    zram_algorithm: String,
    zram_swappiness: i32,
    gpu_min_freq_mhz: i32,
    gpu_max_freq_mhz: i32,
    gpu_governor: String,
    gpu_ged_boost: i32,
    gpu_uncap: i32,
    gpu_power_policy: String,
    cpu_min_freq0: i32,
    cpu_max_freq0: i32,
    cpu_min_freq4: i32,
    cpu_max_freq4: i32,
    cpu_min_freq7: i32,
    cpu_max_freq7: i32,
    cpu_thermal_mode_prev: i32,
}

/// One `key=value` line of state.conf. Persistence is driven entirely by
/// `PERSISTED_FIELDS`, in both directions, so a field cannot be written
/// without also being read back: every field of `PersistedState` needs an
/// entry here.
struct PersistedField {
    key: &'static str,
    read: fn(&PersistedState) -> i32,
    write: fn(&mut PersistedState, i32),
    text: bool,
    read_text: fn(&PersistedState) -> &str,
    write_text: fn(&mut PersistedState, &str),
    /// Validates a parsed value; `None` keeps the current one, which is how a
    /// corrupt line never replaces a good default.
    parse: fn(i32) -> Option<i32>,
    /// Normalizes what is written, so an in-memory value that `parse` would
    /// reject cannot turn a reload into a silent reset.
    emit: fn(i32) -> i32,
}

const fn number(
    key: &'static str,
    read: fn(&PersistedState) -> i32,
    write: fn(&mut PersistedState, i32),
    emit: fn(i32) -> i32,
) -> PersistedField {
    PersistedField {
        key,
        read,
        write,
        text: false,
        read_text: |_| "",
        write_text: |_, _| {},
        parse: Some,
        emit,
    }
}

const fn flag(
    key: &'static str,
    read: fn(&PersistedState) -> i32,
    write: fn(&mut PersistedState, i32),
) -> PersistedField {
    PersistedField {
        // A stored boolean that is not exactly 1 is 0, in both directions.
        parse: |value| Some(i32::from(value == 1)),
        emit: |value| i32::from(value == 1),
        ..number(key, read, write, |value| value)
    }
}

/// Core 0 cannot be offlined, and the mask is an eight-core bitfield. A value
/// the file does not carry that bit for is corrected rather than kept, and
/// what is written carries it too.
const fn online_mask(
    key: &'static str,
    read: fn(&PersistedState) -> i32,
    write: fn(&mut PersistedState, i32),
) -> PersistedField {
    PersistedField {
        parse: |mask| Some((mask | 0x01) & 0xFF),
        emit: |value| value | 0x01,
        ..number(key, read, write, |value| value)
    }
}

const fn checked(
    key: &'static str,
    read: fn(&PersistedState) -> i32,
    write: fn(&mut PersistedState, i32),
    parse: fn(i32) -> Option<i32>,
) -> PersistedField {
    PersistedField {
        parse,
        ..number(key, read, write, |value| value)
    }
}

const fn text(
    key: &'static str,
    read_text: fn(&PersistedState) -> &str,
    write_text: fn(&mut PersistedState, &str),
) -> PersistedField {
    PersistedField {
        key,
        read: |_| 0,
        write: |_, _| {},
        text: true,
        read_text,
        write_text,
        parse: |_| None,
        emit: |value| value,
    }
}

const PERSISTED_FIELDS: &[PersistedField] = &[
    checked(
        "charging",
        |state| state.charging,
        |state, value| state.charging = value,
        // -1 is the "never set" marker and survives as is. Everything else is
        // a profile, and a file written by an older build carried the old
        // boost switch as 8, which is the full Dash tier now.
        |profile| {
            Some(if profile == -1 {
                -1
            } else {
                normalize_charging_profile(profile)
            })
        },
    ),
    flag(
        "bypass_charging",
        |state| state.bypass_charging,
        |state, value| state.bypass_charging = value,
    ),
    checked(
        "bypass_threshold",
        |state| state.bypass_threshold,
        |state, value| state.bypass_threshold = value,
        |threshold| bypass_policy::valid_threshold(threshold).then_some(threshold),
    ),
    checked(
        "touch",
        |state| state.touch,
        |state, value| state.touch = value,
        |profile| (1..=3).contains(&profile).then_some(profile),
    ),
    checked(
        "display_color",
        |state| state.display_color,
        |state, value| state.display_color = value,
        |mode| (-1..=2).contains(&mode).then_some(mode),
    ),
    checked(
        "display_temp",
        |state| state.display_temp,
        |state, value| state.display_temp = value,
        |mode| matches!(mode, -1 | 1..=3).then_some(mode),
    ),
    number(
        "display_width",
        |state| state.display_width,
        |state, value| state.display_width = value,
        |value| value,
    ),
    number(
        "display_height",
        |state| state.display_height,
        |state, value| state.display_height = value,
        |value| value,
    ),
    number(
        "display_density",
        |state| state.display_density,
        |state, value| state.display_density = value,
        |value| value,
    ),
    checked(
        "sunlight",
        |state| state.sunlight,
        |state, value| state.sunlight = value,
        |mode| matches!(mode, -1..=1).then_some(mode),
    ),
    checked(
        "silky",
        |state| state.silky,
        |state, value| state.silky = value,
        |mode| matches!(mode, -1..=1).then_some(mode),
    ),
    checked(
        "video",
        |state| state.video,
        |state, value| state.video = value,
        |mode| matches!(mode, -1..=1).then_some(mode),
    ),
    checked(
        "dolby",
        |state| state.dolby,
        |state, value| state.dolby = value,
        |mode| matches!(mode, -1..=1).then_some(mode),
    ),
    number(
        "expert_gamut",
        |state| state.expert_gamut,
        |state, value| state.expert_gamut = value,
        |value| value,
    ),
    number(
        "expert_1",
        |state| state.expert[0],
        |state, value| state.expert[0] = value,
        |value| value,
    ),
    number(
        "expert_2",
        |state| state.expert[1],
        |state, value| state.expert[1] = value,
        |value| value,
    ),
    number(
        "expert_3",
        |state| state.expert[2],
        |state, value| state.expert[2] = value,
        |value| value,
    ),
    number(
        "expert_4",
        |state| state.expert[3],
        |state, value| state.expert[3] = value,
        |value| value,
    ),
    number(
        "expert_5",
        |state| state.expert[4],
        |state, value| state.expert[4] = value,
        |value| value,
    ),
    number(
        "expert_6",
        |state| state.expert[5],
        |state, value| state.expert[5] = value,
        |value| value,
    ),
    number(
        "expert_7",
        |state| state.expert[6],
        |state, value| state.expert[6] = value,
        |value| value,
    ),
    number(
        "expert_8",
        |state| state.expert[7],
        |state, value| state.expert[7] = value,
        |value| value,
    ),
    number(
        "perf",
        |state| state.perf,
        |state, value| state.perf = value,
        |value| value,
    ),
    flag(
        "gpu_profile_cpu_isolated",
        |state| state.gpu_profile_cpu_isolated,
        |state, value| state.gpu_profile_cpu_isolated = value,
    ),
    checked(
        "cpu_manual",
        |state| state.cpu_manual,
        |state, value| state.cpu_manual = value,
        |mode| {
            Some(match mode {
                -1 => -1,
                1 => 1,
                _ => 0,
            })
        },
    ),
    online_mask(
        "cpu_online_mask",
        |state| state.cpu_online_mask,
        |state, value| state.cpu_online_mask = value,
    ),
    text(
        "cpu0",
        |state| &state.cpu0,
        |state, value| state.cpu0 = value.to_string(),
    ),
    text(
        "cpu4",
        |state| &state.cpu4,
        |state, value| state.cpu4 = value.to_string(),
    ),
    text(
        "cpu7",
        |state| &state.cpu7,
        |state, value| state.cpu7 = value.to_string(),
    ),
    text(
        "gpu",
        |state| &state.gpu,
        |state, value| state.gpu = value.to_string(),
    ),
    text(
        "io",
        |state| &state.io,
        |state, value| state.io = value.to_string(),
    ),
    number(
        "brightness_prev",
        |state| state.brightness_prev,
        |state, value| state.brightness_prev = value,
        |value| value,
    ),
    number(
        "zram_size_mb",
        |state| state.zram_size_mb,
        |state, value| state.zram_size_mb = value,
        |value| value,
    ),
    text(
        "zram_algorithm",
        |state| &state.zram_algorithm,
        |state, value| state.zram_algorithm = value.to_string(),
    ),
    number(
        "zram_swappiness",
        |state| state.zram_swappiness,
        |state, value| state.zram_swappiness = value,
        |value| value,
    ),
    number(
        "gpu_min_freq_mhz",
        |state| state.gpu_min_freq_mhz,
        |state, value| state.gpu_min_freq_mhz = value,
        |value| value,
    ),
    number(
        "gpu_max_freq_mhz",
        |state| state.gpu_max_freq_mhz,
        |state, value| state.gpu_max_freq_mhz = value,
        |value| value,
    ),
    text(
        "gpu_governor",
        |state| &state.gpu_governor,
        |state, value| state.gpu_governor = value.to_string(),
    ),
    number(
        "gpu_ged_boost",
        |state| state.gpu_ged_boost,
        |state, value| state.gpu_ged_boost = value,
        |value| value,
    ),
    number(
        "gpu_uncap",
        |state| state.gpu_uncap,
        |state, value| state.gpu_uncap = value,
        |value| value,
    ),
    text(
        "gpu_power_policy",
        |state| &state.gpu_power_policy,
        |state, value| state.gpu_power_policy = value.to_string(),
    ),
    number(
        "cpu_min_freq0",
        |state| state.cpu_min_freq0,
        |state, value| state.cpu_min_freq0 = value,
        |value| value,
    ),
    number(
        "cpu_max_freq0",
        |state| state.cpu_max_freq0,
        |state, value| state.cpu_max_freq0 = value,
        |value| value,
    ),
    number(
        "cpu_min_freq4",
        |state| state.cpu_min_freq4,
        |state, value| state.cpu_min_freq4 = value,
        |value| value,
    ),
    number(
        "cpu_max_freq4",
        |state| state.cpu_max_freq4,
        |state, value| state.cpu_max_freq4 = value,
        |value| value,
    ),
    number(
        "cpu_min_freq7",
        |state| state.cpu_min_freq7,
        |state, value| state.cpu_min_freq7 = value,
        |value| value,
    ),
    number(
        "cpu_max_freq7",
        |state| state.cpu_max_freq7,
        |state, value| state.cpu_max_freq7 = value,
        |value| value,
    ),
    checked(
        "cpu_thermal_mode_prev",
        |state| state.cpu_thermal_mode_prev,
        |state, value| state.cpu_thermal_mode_prev = value,
        |mode| {
            Some(if valid_mi_thermal_config_mode(mode) {
                mode
            } else {
                -1
            })
        },
    ),
];

impl Default for PersistedState {
    fn default() -> Self {
        let mut state = Self {
            charging: 0,
            bypass_charging: 0,
            bypass_threshold: 0,
            touch: -1,
            display_color: -1,
            display_temp: -1,
            display_width: -1,
            display_height: -1,
            display_density: -1,
            sunlight: -1,
            silky: -1,
            video: -1,
            dolby: -1,
            expert_gamut: 1,
            expert: [128, 128, 128, 128, 0, 0, 50, 255],
            perf: 0,
            gpu_profile_cpu_isolated: 1,
            cpu_manual: 0,
            cpu_online_mask: 0xFF,
            cpu0: String::new(),
            cpu4: String::new(),
            cpu7: String::new(),
            gpu: String::new(),
            io: String::new(),
            brightness_prev: -1,
            zram_size_mb: 8192,
            zram_algorithm: "lz4".to_string(),
            zram_swappiness: 100,
            gpu_min_freq_mhz: DASH_GPU_FLOOR_MHZ,
            gpu_max_freq_mhz: DASH_GPU_TOP_MHZ,
            gpu_governor: "simple_ondemand".to_string(),
            gpu_ged_boost: 0,
            gpu_uncap: 0,
            gpu_power_policy: "coarse_demand".to_string(),
            cpu_min_freq0: -1,
            cpu_max_freq0: -1,
            cpu_min_freq4: -1,
            cpu_max_freq4: -1,
            cpu_min_freq7: -1,
            cpu_max_freq7: -1,
            cpu_thermal_mode_prev: -1,
        };
        // Defaults live above because they carry ROM-specific values. The
        // loop enforces that every non-text field is table-driven, so none can
        // be added to the struct and read back as nothing but its bare default.
        for field in PERSISTED_FIELDS {
            if !field.text {
                let value = (field.emit)((field.read)(&state));
                (field.write)(&mut state, value);
            }
        }
        state
    }
}

fn legacy_gpu_profile_cpu_signature(state: &PersistedState) -> bool {
    let governors = (
        state.cpu0.as_str(),
        state.cpu4.as_str(),
        state.cpu7.as_str(),
    );
    let ranges = (
        state.cpu_min_freq0,
        state.cpu_max_freq0,
        state.cpu_min_freq4,
        state.cpu_max_freq4,
        state.cpu_min_freq7,
        state.cpu_max_freq7,
    );

    match state.perf {
        3 => {
            governors == ("performance", "performance", "performance")
                && ranges == (2100, 2100, 3000, 3000, 3250, 3250)
        }
        1 => {
            governors == ("schedutil", "schedutil", "schedutil")
                && ranges == (300, 2100, 400, 3000, 1000, 3250)
        }
        2 => {
            governors == ("schedutil", "schedutil", "schedutil")
                && ranges == (300, 1400, 400, 1800, 1000, 1800)
        }
        0 => {
            governors == ("sugov_ext", "sugov_ext", "sugov_ext")
                && ranges == (-1, -1, -1, -1, -1, -1)
        }
        _ => false,
    }
}

fn migrate_legacy_gpu_profile_cpu_state(state: &mut PersistedState) -> bool {
    if state.gpu_profile_cpu_isolated == 1 {
        return false;
    }

    let reset_legacy_cpu = legacy_gpu_profile_cpu_signature(state);
    if reset_legacy_cpu {
        state.cpu0.clear();
        state.cpu4.clear();
        state.cpu7.clear();
        state.cpu_min_freq0 = -1;
        state.cpu_max_freq0 = -1;
        state.cpu_min_freq4 = -1;
        state.cpu_max_freq4 = -1;
        state.cpu_min_freq7 = -1;
        state.cpu_max_freq7 = -1;
    }

    state.gpu_profile_cpu_isolated = 1;
    reset_legacy_cpu
}

fn restore_vendor_cpu_defaults() {
    for policy in [0, 4, 7] {
        if set_cpu_governor(policy, "sugov_ext").is_err() {
            let _ = set_cpu_governor(policy, "schedutil");
        }
    }
    let _ = apply_cluster_freq_controls(0, 300, 2100);
    let _ = apply_cluster_freq_controls(4, 400, 3000);
    let _ = apply_cluster_freq_controls(7, 1000, 3250);
}

static PERSISTED_STATE: OnceLock<Mutex<PersistedState>> = OnceLock::new();
static RESOLVED_STATE_DIR: OnceLock<PathBuf> = OnceLock::new();

fn state_dir() -> &'static Path {
    RESOLVED_STATE_DIR
        .get_or_init(|| {
            std::env::var_os(STATE_DIR_ENV)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .unwrap_or_else(|| PathBuf::from(DEFAULT_STATE_DIR))
        })
        .as_path()
}

fn state_file() -> PathBuf {
    state_dir().join("state.conf")
}

fn load_persisted_state() -> PersistedState {
    let Ok(raw) = fs::read_to_string(state_file()) else {
        return cleared_device_state();
    };
    parse_persisted_state(&raw)
}

fn parse_persisted_state(raw: &str) -> PersistedState {
    parse_persisted_state_reported(raw).0
}

/// The same parse, naming every `key=value` line the field table could not
/// consume. Import reporting relies on this: a line the destination device
/// cannot honour must reach the user instead of vanishing.
fn parse_persisted_state_reported(raw: &str) -> (PersistedState, Vec<String>) {
    // State written before GPU/CPU profile isolation did not carry this key.
    // Mark an existing file as legacy until the parser finds the new marker.
    let mut state = PersistedState {
        gpu_profile_cpu_isolated: 0,
        ..PersistedState::default()
    };
    let mut rejected = Vec::new();

    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let Some((key, value)) = line.split_once('=') else {
            rejected.push(line.to_string());
            continue;
        };
        let (key, value) = (key.trim(), value.trim());

        let mut matched = false;
        for field in PERSISTED_FIELDS {
            if field.key != key {
                continue;
            }
            if field.text {
                (field.write_text)(&mut state, value);
                matched = true;
            } else if let Some(parsed) = value.parse().ok().and_then(field.parse) {
                (field.write)(&mut state, parsed);
                matched = true;
            }
            break;
        }
        if !matched {
            rejected.push(line.to_string());
        }
    }

    (state, rejected)
}

fn persisted_state() -> &'static Mutex<PersistedState> {
    PERSISTED_STATE.get_or_init(|| Mutex::new(load_persisted_state()))
}

fn persisted_state_text(state: &PersistedState) -> String {
    let mut out = String::new();
    for field in PERSISTED_FIELDS {
        let value = if field.text {
            (field.read_text)(state).to_string()
        } else {
            (field.emit)((field.read)(state)).to_string()
        };
        out.push_str(&format!("{}={}\n", field.key, value));
    }
    out
}

fn save_persisted_state(state: &PersistedState) -> Result<(), String> {
    // Maintenance guards consume effective targets. Only the user's global
    // preferences may reach state.conf while an app temporarily owns controls.
    let global = app_runtime::global_preferences(state)?;
    let out = persisted_state_text(&global);
    let state_dir = state_dir();
    fs::create_dir_all(state_dir).map_err(|e| format!("state mkdir: {e}"))?;
    fs::set_permissions(state_dir, fs::Permissions::from_mode(0o700))
        .map_err(|e| format!("state directory permissions: {e}"))?;

    let state_file = state_file();
    let tmp = state_dir.join("state.conf.tmp");
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)
        .map_err(|e| format!("state open: {e}"))?;
    file.set_permissions(fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("state temporary-file permissions: {e}"))?;
    file.write_all(out.as_bytes())
        .map_err(|e| format!("state write: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("state file sync: {e}"))?;
    drop(file);
    fs::rename(&tmp, &state_file).map_err(|e| format!("state rename: {e}"))?;
    fs::set_permissions(&state_file, fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("state file permissions: {e}"))?;
    fs::File::open(state_dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| format!("state directory sync: {e}"))?;
    Ok(())
}

/// The export ceiling. The host bridge reads at most 786,432 bytes of a reply
/// (`backend_bridge.rs`) and Dart allocates 1 MiB, so an export answers this
/// error instead of letting the host truncate the reply out from under it.
const EXPORT_BUNDLE_BUDGET: usize = 700_000;

/// The durable half of a settings bundle: the persisted `key=value` lines and
/// the three JSON stores, each `null` when it has never been written. Every
/// value leaves through the same parser a manual change or a boot restore
/// uses, so export can never carry a shape import cannot replay.
fn save_bundle() -> Result<serde_json::Value, String> {
    backup_hardware_bundle()
}

/// The restorable hardware half of a settings backup. Shared by
/// `GET save.bundle` (the manual export) and the scheduled automatic backup,
/// so both always carry exactly the same domains.
fn backup_hardware_bundle() -> Result<serde_json::Value, String> {
    let global = {
        let state = persisted_state()
            .lock()
            .map_err(|_| "persisted state lock poisoned")?;
        app_runtime::global_preferences(&state)?
    };
    let lines = persisted_state_text(&global)
        .lines()
        .map(str::to_string)
        .collect::<Vec<String>>();

    let profiles_path = state_dir().join("app-profiles.json");
    // `Config::load` answers the default config for a missing file, so the
    // file's existence is what distinguishes "never configured" from "empty".
    let profiles = if profiles_path.exists() {
        serde_json::to_value(app_controls::Config::load(&profiles_path)?.json())
            .map_err(|e| e.to_string())?
    } else {
        serde_json::Value::Null
    };

    let bundle = serde_json::json!({
        "state": lines,
        "profiles": profiles,
        "conditionals": read_store_json("conditionals.json")?,
        "dexopt": read_store_json("dexopt.json")?,
    });
    if serde_json::to_string(&bundle)
        .map_err(|e| e.to_string())?
        .len()
        > EXPORT_BUNDLE_BUDGET
    {
        return Err("export bundle too large".into());
    }
    Ok(bundle)
}

/// One JSON store under the state directory as a value, or `null` when the
/// file has never been written. A file that exists but cannot be parsed is an
/// error: silently omitting a store the user has would hide a fault as a
/// clean export.
fn read_store_json(name: &str) -> Result<serde_json::Value, String> {
    let path = state_dir().join(name);
    if !path.exists() {
        return Ok(serde_json::Value::Null);
    }
    let raw = fs::read_to_string(&path).map_err(|e| format!("export {name}: {e}"))?;
    serde_json::from_str(&raw).map_err(|e| format!("export {name}: {e}"))
}

/// One in-flight import upload. Chunks arrive as bounded commands because
/// the framed reader caps a command at 4096 bytes; the accumulator lets a
/// bundle of any sane size cross that cap without raising it for every
/// command.
struct ImportUpload {
    next_index: usize,
    bytes: Vec<u8>,
}

/// The accumulator is bounded: an import that grows past this is refused
/// instead of consuming daemon memory.
const IMPORT_UPLOAD_LIMIT: usize = 1024 * 1024;

static IMPORT_UPLOAD: Mutex<Option<ImportUpload>> = Mutex::new(None);

/// Append one chunk of an import upload. Index 0 starts an upload and
/// discards anything a previous, abandoned attempt left behind; every later
/// index must extend the upload in order. Any refusal drops the buffer, so a
/// failed upload can never leave a half-written bundle behind for the next
/// one.
fn import_chunk(raw: &str) -> Result<(), String> {
    let (index, part) = raw
        .split_once(' ')
        .ok_or("import chunk needs an index and a part")?;
    let index: usize = index.parse().map_err(|_| "invalid import chunk index")?;
    let mut upload = IMPORT_UPLOAD
        .lock()
        .map_err(|_| "import upload lock poisoned")?;
    if index == 0 {
        *upload = Some(ImportUpload {
            next_index: 1,
            bytes: part.as_bytes().to_vec(),
        });
        return Ok(());
    }
    let pending = upload.as_mut().ok_or("import chunk out of order")?;
    if index != pending.next_index {
        *upload = None;
        return Err("import chunk out of order".into());
    }
    if pending.bytes.len() + part.len() > IMPORT_UPLOAD_LIMIT {
        *upload = None;
        return Err("import chunk too large".into());
    }
    pending.bytes.extend_from_slice(part.as_bytes());
    pending.next_index += 1;
    Ok(())
}

/// Apply the bundle the chunked upload assembled. Import replaces everything:
/// per-app profiles, the conditional stack, the dexopt schedule, and the
/// persisted hardware state. Each domain is applied independently, because
/// aborting a replace-everything import midway leaves the phone on a blank
/// slate, which is worse than a transfer minus one domain; the reply names
/// every domain's outcome and every line the state parser refused.
fn import_apply() -> Result<serde_json::Value, String> {
    let raw = {
        let mut upload = IMPORT_UPLOAD
            .lock()
            .map_err(|_| "import upload lock poisoned")?;
        upload
            .take()
            .ok_or_else(|| "no import upload pending".to_string())?
            .bytes
    };
    let bundle: serde_json::Value =
        serde_json::from_slice(&raw).map_err(|e| format!("import JSON: {e}"))?;
    if bundle["schema"].as_u64() != Some(1) {
        return Err("unsupported backup schema".into());
    }
    if bundle["app"]["platform"].as_str() != Some("dash") {
        return Err("bundle is not from this platform".into());
    }
    if !service_control::enabled() {
        return Err("Dash Essential is disabled; enable it in Settings".into());
    }
    let hardware = bundle["hardware"]
        .as_object()
        .ok_or("missing hardware block")?;

    // Per-app profiles: release any borrowed control and clear the profiles
    // first, then make the imported config durable and live.
    let profiles = (|| -> Result<serde_json::Value, String> {
        app_runtime::reset_all()?;
        let config = match &hardware["profiles"] {
            serde_json::Value::Null => app_controls::Config::default(),
            value => {
                let text = serde_json::to_string(value).map_err(|e| e.to_string())?;
                app_controls::Config::parse(&text)?
            }
        };
        app_runtime::apply_config(config)?;
        Ok(serde_json::json!({"ok": true}))
    })();
    let profiles =
        profiles.unwrap_or_else(|error| serde_json::json!({"ok": false, "error": error}));

    // The conditional stack: `null` on the exporter means no stack, which
    // replaces with an empty one here.
    let conditionals = app_runtime::replace_conditionals(&hardware["conditionals"])
        .unwrap_or_else(|error| serde_json::json!({"ok": false, "error": error}));

    // The dexopt schedule: `null` means the exporter never set one, so the
    // schedule on this device is left alone.
    let dexopt = match &hardware["dexopt"] {
        serde_json::Value::Null => serde_json::json!({"ok": true, "skipped": true}),
        value => match serde_json::to_string(value)
            .map_err(|e| e.to_string())
            .and_then(|text| dexopt::set_schedule(&text))
        {
            Ok(()) => serde_json::json!({"ok": true}),
            Err(error) => serde_json::json!({"ok": false, "error": error}),
        },
    };

    // The persisted hardware state, replayed through the exact path a `SET`
    // takes and then through the boot-restore path, so both the file and the
    // live device carry the import.
    let state = (|| -> Result<serde_json::Value, String> {
        let lines = hardware["state"].as_array().ok_or("missing state lines")?;
        let raw: String = lines
            .iter()
            .filter_map(|line| line.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let (parsed, rejected) = parse_persisted_state_reported(&raw);
        mutate_persisted_state(|current| *current = parsed.clone())?;
        restore_persisted_state();
        let runtime_result = reassert_runtime_state(true);
        reassert_persisted_governors();
        // Charging is restored only once per boot by design
        // (CHARGING_BOOT_RESTORE_DONE), so an import applies the profile now:
        // without this, the imported setting would stay dormant until the
        // next reboot.
        if parsed.bypass_charging != 1 && valid_charging_profile(parsed.charging) {
            let _ = apply_charging_profile(parsed.charging);
        }
        let mut result = serde_json::json!({"ok": true, "rejected": rejected});
        if let Err(error) = runtime_result {
            result["error"] = serde_json::json!(error);
        }
        Ok(result)
    })();
    let state = state.unwrap_or_else(|error| serde_json::json!({"ok": false, "error": error}));

    let summary = format!(
        "state={} profiles={} conditionals={} dexopt={}",
        state["ok"], profiles["ok"], conditionals["ok"], dexopt["ok"]
    );
    diagnostics::record(diagnostics::AREA_BACKUP, "info", "import", &summary);

    Ok(serde_json::json!({
        "state": state,
        "profiles": profiles,
        "conditionals": conditionals,
        "dexopt": dexopt,
    }))
}

fn mutate_persisted_state<F>(f: F) -> Result<(), String>
where
    F: FnOnce(&mut PersistedState),
{
    let mut guard = persisted_state()
        .lock()
        .map_err(|_| "persisted state lock poisoned".to_string())?;
    let mut candidate = guard.clone();
    f(&mut candidate);
    if app_runtime::transient_write() {
        // A per-app profile borrows the control: it is in effect while the
        // app is in the foreground, and the preferences of the device stay
        // what they are. Writing them here is what makes a borrowed profile
        // look like it changed the profile of the device.
        return Ok(());
    }
    save_persisted_state(&candidate)?;
    *guard = candidate;
    Ok(())
}

fn expert_value_range(channel: i32) -> Option<(i32, i32)> {
    match channel {
        1..=3 => Some((0, 255)),
        4 => Some((0, 255)),
        5 => Some((-40, 50)),
        6 => Some((-240, 255)),
        7 => Some((0, 100)),
        8 => Some((254, 270)),
        _ => None,
    }
}

fn set_expert_gamut(gamut: i32) -> Result<(), String> {
    service_control::remember("display.hal", serde_json::json!(true))?;
    if !matches!(gamut, 1..=3) {
        return Err("invalid expert gamut".into());
    }

    let display_color = persisted_state()
        .lock()
        .ok()
        .map(|state| state.display_color)
        .unwrap_or(-1);

    if display_color != 0 {
        return Err("expert calibration requires Original PRO".into());
    }

    if !vendor_binder::set_display_feature(26, gamut, 0) {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        return Err("display HAL expert gamut transaction failed".into());
    }

    mutate_persisted_state(|s| s.expert_gamut = gamut).inspect_err(|_| {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
    })?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn set_expert_channel(channel: i32, value: i32) -> Result<(), String> {
    service_control::remember("display.hal", serde_json::json!(true))?;
    let display_color = persisted_state()
        .lock()
        .ok()
        .map(|state| state.display_color)
        .unwrap_or(-1);

    if display_color != 0 {
        return Err("expert calibration requires Original PRO".into());
    }

    let Some((min, max)) = expert_value_range(channel) else {
        return Err("invalid expert channel".into());
    };

    if value < min || value > max {
        return Err(format!(
            "expert channel {channel} out of range {min}..{max}: {value}"
        ));
    }

    if !vendor_binder::set_display_feature(26, value, channel) {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        return Err(format!(
            "display HAL expert channel transaction failed channel={channel}"
        ));
    }

    mutate_persisted_state(|s| s.expert[(channel - 1) as usize] = value).inspect_err(|_| {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
    })?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn reset_expert_display() -> Result<(), String> {
    const DEFAULTS: &[(i32, i32)] = &[
        (1, 255),
        (2, 255),
        (3, 255),
        (4, 0),
        (5, 0),
        (6, 0),
        (7, 50),
        (8, 262),
    ];

    set_display_color(0)?;
    set_display_temp(2)?;

    if !vendor_binder::set_display_feature(26, 1, 0) {
        return Err("display HAL reset gamut failed".into());
    }

    for &(channel, value) in DEFAULTS {
        if !vendor_binder::set_display_feature(26, value, channel) {
            return Err(format!("display HAL reset channel {channel} failed"));
        }
    }

    mutate_persisted_state(|s| {
        s.display_color = 0;
        s.display_temp = 2;
        s.expert_gamut = 1;
        s.expert = [255, 255, 255, 0, 0, 0, 50, 262];
    })
    .inspect_err(|_| {
        DISPLAY_APPLY_ACK.store(0, Ordering::Release);
    })?;
    DISPLAY_APPLY_ACK.store(1, Ordering::Release);

    Ok(())
}

fn run_process_with_timeout(
    program: &str,
    args: &[&str],
    timeout: Duration,
) -> Result<ProcessOutput, String> {
    let mut child = ProcessCommand::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("{} {} spawn: {error}", program, args.join(" ")))?;

    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("{} {} stdout unavailable", program, args.join(" ")))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("{} {} stderr unavailable", program, args.join(" ")))?;
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stderr.read_to_end(&mut bytes).map(|_| bytes)
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!(
                    "{} {} timed out after {} ms",
                    program,
                    args.join(" "),
                    timeout.as_millis()
                ));
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = stdout_reader.join();
                let _ = stderr_reader.join();
                return Err(format!("{} {} wait: {error}", program, args.join(" ")));
            }
        }
    };

    let stdout = stdout_reader
        .join()
        .map_err(|_| format!("{} {} stdout reader panicked", program, args.join(" ")))?
        .map_err(|error| format!("{} {} stdout: {error}", program, args.join(" ")))?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| format!("{} {} stderr reader panicked", program, args.join(" ")))?
        .map_err(|error| format!("{} {} stderr: {error}", program, args.join(" ")))?;

    Ok(ProcessOutput {
        status,
        stdout,
        stderr,
    })
}

fn run_settings_command(args: &[&str]) -> Result<String, String> {
    let mut command_args = Vec::with_capacity(args.len() + 1);
    command_args.push("settings");
    command_args.extend_from_slice(args);
    let output =
        run_process_with_timeout("/system/bin/cmd", &command_args, Duration::from_secs(3))?;

    if !output.status.success() {
        return Err(format!(
            "settings {:?} failed status={}",
            args, output.status
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn set_sunlight(enabled: bool) -> Result<(), String> {
    // Sunlight shifts the backlight through the same setting a per-app
    // profile owns, so it must not take the panel back from that profile.
    if app_runtime::owns_brightness() {
        return Err("the foreground app's Per-App Controls profile owns the backlight".into());
    }
    service_control::remember("display.hal", serde_json::json!(true))?;
    if enabled {
        let current = run_settings_command(&["get", "system", "screen_brightness"])?
            .parse::<i32>()
            .map_err(|_| "screen_brightness is not numeric".to_string())?;

        if !vendor_binder::set_display_feature(12, 1, 255) {
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
            return Err("display HAL sunlight enable failed".into());
        }

        let target = (current + 13).clamp(1, 255);

        if let Err(e) =
            run_settings_command(&["put", "system", "screen_brightness", &target.to_string()])
        {
            let _ = vendor_binder::set_display_feature(12, 0, 255);
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
            return Err(e);
        }

        mutate_persisted_state(|s| {
            s.sunlight = 1;
            s.brightness_prev = current;
        })
        .inspect_err(|_| {
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        })?;
        DISPLAY_SUNLIGHT_STATE.store(1, Ordering::Release);
        DISPLAY_APPLY_ACK.store(1, Ordering::Release);

        Ok(())
    } else {
        if !vendor_binder::set_display_feature(12, 0, 255) {
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
            return Err("display HAL sunlight disable failed".into());
        }

        let previous = persisted_state()
            .lock()
            .ok()
            .map(|s| s.brightness_prev)
            .unwrap_or(-1);

        if previous >= 1 {
            run_settings_command(&["put", "system", "screen_brightness", &previous.to_string()])?;
        }

        mutate_persisted_state(|s| {
            s.sunlight = 0;
            s.brightness_prev = -1;
        })
        .inspect_err(|_| {
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        })?;
        DISPLAY_SUNLIGHT_STATE.store(0, Ordering::Release);
        DISPLAY_APPLY_ACK.store(1, Ordering::Release);

        Ok(())
    }
}

fn record_successful_command(cmd: &str) -> Result<(), String> {
    if let Some(arg) = cmd.strip_prefix("SET charging ") {
        let value = arg
            .trim()
            .parse::<i32>()
            .map_err(|_| "charging persistence parse failed".to_string())?;
        if !valid_charging_profile(value) {
            return Err("charging persistence profile invalid".into());
        }
        return mutate_persisted_state(|state| state.charging = value);
    }

    if let Some(arg) = cmd.strip_prefix("SET charging.bypass ") {
        let value = match arg.trim() {
            "1" => 1,
            "0" => 0,
            _ => return Err("bypass charging persistence state invalid".into()),
        };
        return mutate_persisted_state(|state| state.bypass_charging = value);
    }

    if let Some(arg) = cmd.strip_prefix("SET charging.bypass_threshold ") {
        let value = arg
            .trim()
            .parse::<i32>()
            .map_err(|_| "invalid bypass threshold")?;
        if !bypass_policy::valid_threshold(value) {
            return Err("invalid bypass threshold".into());
        }
        return mutate_persisted_state(|state| state.bypass_threshold = value);
    }

    if let Some(rest) = cmd.strip_prefix("SET cpu.gov ") {
        let mut parts = rest.split_whitespace();
        let policy = parts
            .next()
            .ok_or_else(|| "CPU governor persistence policy missing".to_string())?
            .parse::<i32>()
            .map_err(|_| "CPU governor persistence policy invalid".to_string())?;
        let gov = parts.next().unwrap_or("").to_string();
        if gov.is_empty() {
            return Err("CPU governor persistence value missing".into());
        }
        return mutate_persisted_state(|state| match policy {
            0 => state.cpu0 = gov.clone(),
            4 => state.cpu4 = gov.clone(),
            7 => state.cpu7 = gov.clone(),
            _ => {}
        });
    }

    if let Some(arg) = cmd.strip_prefix("SET io.scheduler ") {
        let value = arg.trim().to_string();
        return mutate_persisted_state(|state| state.io = value);
    }

    Ok(())
}

fn drift_status(desired: &str, actual: &str) -> i32 {
    if desired.is_empty() {
        -1
    } else if desired == actual {
        0
    } else {
        1
    }
}

fn cpu_frequency_drift_status(
    target_min: i32,
    target_max: i32,
    live_min: i32,
    live_max: i32,
) -> i32 {
    if target_min <= 0 || target_max <= 0 {
        -1
    } else if target_min == live_min && target_max == live_max {
        0
    } else {
        1
    }
}

fn parse_number_after(line: &str, key: &str) -> Option<f64> {
    let pos = line.find(key)?;
    let tail = &line[pos + key.len()..];

    let token: String = tail
        .chars()
        .skip_while(|c| c.is_whitespace() || *c == '=' || *c == ':')
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();

    token.parse::<f64>().ok()
}

fn scaled_display_density(native_density: i32, width: i32) -> i32 {
    (native_density * width + 640) / 1280
}

fn refresh_display_info() {
    let mut width = -1;
    let mut height = -1;
    let mut density = -1;
    let mut native_density = -1;
    let mut current_x10 = -1;
    let mut max_x10 = -1;

    if let Ok(output) = run_process_with_timeout(
        "/system/bin/cmd",
        &["window", "size"],
        Duration::from_millis(1500),
    ) {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut physical_size = None;
        let mut override_size = None;

        for line in text.lines() {
            let parsed = line
                .split_once(':')
                .and_then(|(_, raw)| raw.trim().split_once('x'))
                .and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)));

            if line.contains("Override size:") {
                override_size = parsed;
            } else if line.contains("Physical size:") {
                physical_size = parsed;
            }
        }

        if let Some((parsed_width, parsed_height)) = override_size.or(physical_size) {
            width = parsed_width;
            height = parsed_height;
        }
    }

    if let Ok(output) = run_process_with_timeout(
        "/system/bin/cmd",
        &["window", "density"],
        Duration::from_millis(1500),
    ) {
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            if line.contains("Override density:") {
                density = line
                    .split(':')
                    .nth(1)
                    .and_then(|raw| raw.trim().parse::<i32>().ok())
                    .unwrap_or(-1);
            } else if line.contains("Physical density:") {
                native_density = line
                    .split(':')
                    .nth(1)
                    .and_then(|raw| raw.trim().parse::<i32>().ok())
                    .unwrap_or(-1);
            }
        }
    }

    if native_density <= 0
        && let Ok(output) = run_process_with_timeout(
            "/system/bin/getprop",
            &["ro.sf.lcd_density"],
            Duration::from_millis(1500),
        )
    {
        native_density = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<i32>()
            .unwrap_or(-1);
    }
    if density <= 0 {
        density = native_density;
    }

    /// Returns the display feature dynamic_fps node path, trying known locations first
    /// then scanning for any mi_display device.
    fn display_feature_dynamic_fps_path() -> Option<PathBuf> {
        // Known paths from device tree init.rc
        let paths = [
            "/sys/devices/virtual/mi_display/disp_feature/disp-DSI-0/dynamic_fps",
            "/sys/class/mi_display/disp-DSI-0/dynamic_fps",
            "/sys/class/mi_display/disp_feature/disp-DSI-0/dynamic_fps",
        ];
        for path in paths {
            let p = PathBuf::from(path);
            if p.exists() {
                return Some(p);
            }
        }
        // Fallback: scan for mi_display devices
        if let Ok(entries) = fs::read_dir("/sys/class/mi_display") {
            for entry in entries.flatten() {
                let path = entry.path();
                let dyn_fps = path.join("dynamic_fps");
                if dyn_fps.exists() {
                    return Some(dyn_fps);
                }
                // Check disp_feature subdirectory
                let disp_feature = path.join("disp_feature");
                if let Ok(subentries) = fs::read_dir(&disp_feature) {
                    for sub in subentries.flatten() {
                        let dyn_fps = sub.path().join("dynamic_fps");
                        if dyn_fps.exists() {
                            return Some(dyn_fps);
                        }
                    }
                }
            }
        }
        // Check virtual/mi_display
        if let Ok(entries) = fs::read_dir("/sys/devices/virtual/mi_display") {
            for entry in entries.flatten() {
                let path = entry.path();
                let dyn_fps = path.join("dynamic_fps");
                if dyn_fps.exists() {
                    return Some(dyn_fps);
                }
            }
        }
        None
    }

    for path in [display_feature_dynamic_fps_path()].into_iter().flatten() {
        if let Ok(raw) = read_node_text(&path)
            && let Ok(rate) = raw.trim().parse::<f64>()
            && (1.0..=1000.0).contains(&rate)
        {
            current_x10 = (rate * 10.0).round() as i32;
            break;
        }
    }

    if let Ok(output) = run_process_with_timeout(
        "/system/bin/dumpsys",
        &["display"],
        Duration::from_millis(1500),
    ) {
        let text = String::from_utf8_lossy(&output.stdout);
        let mut active_id: Option<i32> = None;

        for line in text.lines() {
            if active_id.is_none()
                && let Some(v) = parse_number_after(line, "mActiveModeId")
            {
                active_id = Some(v as i32);
            }

            for key in ["fps=", "refreshRate=", "refreshRate:"] {
                if let Some(v) = parse_number_after(line, key)
                    && (1.0..=1000.0).contains(&v)
                {
                    let x10 = (v * 10.0).round() as i32;

                    if x10 > max_x10 {
                        max_x10 = x10;
                    }

                    if let Some(id) = active_id {
                        let id_a = format!("id={id}");
                        let id_b = format!("modeId={id}");

                        if (line.contains(&id_a) || line.contains(&id_b)) && current_x10 <= 0 {
                            current_x10 = x10;
                        }
                    }
                }
            }
        }
    }

    // Prefer the ROM's configured peak over the panel capability. This keeps
    // the UI truthful when adaptive refresh is currently idling below the
    // user's selected 90/120 Hz setting.
    for (namespace, key) in [
        ("system", "peak_refresh_rate"),
        ("secure", "user_refresh_rate"),
        ("system", "user_refresh_rate"),
    ] {
        if let Ok(output) = run_process_with_timeout(
            "/system/bin/cmd",
            &["settings", "get", namespace, key],
            Duration::from_millis(1500),
        ) && let Ok(rate) = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse::<f64>()
            && (1.0..=1000.0).contains(&rate)
        {
            max_x10 = (rate * 10.0).round() as i32;
            break;
        }
    }

    DISPLAY_WIDTH.store(width, Ordering::Release);
    DISPLAY_HEIGHT.store(height, Ordering::Release);
    DISPLAY_DENSITY.store(density, Ordering::Release);
    DISPLAY_NATIVE_DENSITY.store(native_density, Ordering::Release);
    DISPLAY_HZ_X10.store(current_x10, Ordering::Release);
    DISPLAY_MAX_HZ_X10.store(max_x10, Ordering::Release);
}

fn apply_display_resolution(
    width: i32,
    height: i32,
    density: i32,
    persist: bool,
) -> Result<(), String> {
    capture_window_originals()?;
    let native = width <= 0 || height <= 0 || (width == 1280 && height == 2772);
    let detected_density = DISPLAY_NATIVE_DENSITY.load(Ordering::Acquire);
    let native_density = if detected_density > 0 {
        detected_density
    } else {
        520
    };
    let target_density = if native {
        native_density
    } else if density > 0 {
        density
    } else {
        scaled_display_density(native_density, width)
    };

    let run_wm = |args: &[&str]| -> Result<(), String> {
        let mut command_args = Vec::with_capacity(args.len() + 1);
        command_args.push("window");
        command_args.extend_from_slice(args);
        let output =
            run_process_with_timeout("/system/bin/cmd", &command_args, Duration::from_secs(3))
                .map_err(|error| format!("wm {}: {error}", args.join(" ")))?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!(
                "wm {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr).trim()
            ))
        }
    };

    if native {
        run_wm(&["size", "reset"])?;
        run_wm(&["density", "reset"])?;
    } else {
        let size = format!("{width}x{height}");
        let density = target_density.to_string();
        run_wm(&["size", &size])?;
        run_wm(&["density", &density])?;
    }

    let expected_width = if native { 1280 } else { width };
    let expected_height = if native { 2772 } else { height };
    let mut verified = false;
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(35));
        refresh_display_info();
        verified = DISPLAY_WIDTH.load(Ordering::Acquire) == expected_width
            && DISPLAY_HEIGHT.load(Ordering::Acquire) == expected_height
            && DISPLAY_DENSITY.load(Ordering::Acquire) == target_density;
        if verified {
            break;
        }
    }
    if !verified {
        return Err(format!(
            "display resolution verify failed: requested {expected_width}x{expected_height} {target_density}dpi, live {}x{} {}dpi",
            DISPLAY_WIDTH.load(Ordering::Acquire),
            DISPLAY_HEIGHT.load(Ordering::Acquire),
            DISPLAY_DENSITY.load(Ordering::Acquire),
        ));
    }

    if persist {
        mutate_persisted_state(|state| {
            if native {
                state.display_width = 0;
                state.display_height = 0;
                state.display_density = 0;
            } else {
                state.display_width = width;
                state.display_height = height;
                state.display_density = target_density;
            }
        })
        .inspect_err(|_| {
            DISPLAY_APPLY_ACK.store(0, Ordering::Release);
        })?;
    }

    DISPLAY_APPLY_ACK.store(1, Ordering::Release);
    Ok(())
}

fn screen_is_on() -> Option<bool> {
    // Dash exposes its panel backlight as an LED named `lcd-backlight`; the
    // backlight class itself is empty on this vendor image, so the LED node
    // is the one that answers.
    for path in [
        "/sys/class/leds/lcd-backlight/brightness",
        "/sys/class/backlight/lcd-backlight/actual_brightness",
        "/sys/class/backlight/lcd-backlight/brightness",
    ] {
        if let Ok(raw) = read_node_text(path)
            && let Ok(value) = raw.trim().parse::<i64>()
        {
            return Some(value > 0);
        }
    }

    let output = run_process_with_timeout(
        "/system/bin/dumpsys",
        &["power"],
        Duration::from_millis(1500),
    )
    .ok()?;

    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);

    if text.contains("mWakefulness=Awake") || text.contains("Display Power: state=ON") {
        Some(true)
    } else if text.contains("mWakefulness=Asleep")
        || text.contains("mWakefulness=Dozing")
        || text.contains("Display Power: state=OFF")
    {
        Some(false)
    } else {
        None
    }
}

fn reassert_runtime_state(force_touch: bool) -> Result<(), String> {
    if !service_control::active() {
        return Ok(());
    }
    // NOTE: Refresh rate is NOT touched here. The system's own
    // DisplayModeDirector / PRIORITY_MIUI_REFRESH_RATE / thermal voter
    // handles refresh rate based on the user's choice in Settings.
    // Overriding it from the daemon caused a tug-of-war that made the
    // display oscillate between 60 Hz and 120 Hz.

    let state = persisted_state()
        .lock()
        .ok()
        .map(|guard| guard.clone())
        .unwrap_or_default();

    let mut attempted = 0i32;
    let mut applied = 0i32;

    // A per-app profile that holds the touch control keeps it: the global
    // touch profile is not re-applied over it.
    if (1..=3).contains(&state.touch) && !app_runtime::owns_touch() {
        attempted += 1;
        // Serialize with OEM release, then recheck ownership. A wake event
        // queued before the user's selection must not resurrect the old mode.
        let _touch_guard = touch_profile_apply_lock()
            .lock()
            .map_err(|_| "touch profile apply lock poisoned".to_string())?;
        let owned = persisted_state()
            .lock()
            .map_err(|_| "persisted state lock poisoned")?
            .touch
            == state.touch;
        let touch_matches = TOUCH_STATE.load(Ordering::Acquire) == state.touch
            && TOUCH_APPLY_ACK.load(Ordering::Acquire) == 1
            && touch_profile_is_live(state.touch);
        if !owned
            || (!force_touch && touch_matches)
            || apply_touch_profile_locked(state.touch).is_ok()
        {
            applied += 1;
        }
    }

    let ok = attempted > 0 && applied == attempted;

    KEEPALIVE_APPLY_ACK.store(if ok { 1 } else { 0 }, Ordering::Release);

    if ok {
        DISPLAY_APPLY_ACK.store(1, Ordering::Release);
        KEEPALIVE_APPLY_COUNT.fetch_add(1, Ordering::AcqRel);
        Ok(())
    } else {
        Err(format!(
            "runtime persistence verify failed: applied {applied} of {attempted} settings"
        ))
    }
}

fn restore_sunlight(state: &PersistedState) {
    // A per-app profile owns the backlight; restoring the global sunlight
    // intent would move it out from under the app that is in front.
    if app_runtime::owns_brightness() {
        return;
    }
    if state.sunlight == 1 {
        if vendor_binder::set_display_feature(12, 1, 255) {
            DISPLAY_SUNLIGHT_STATE.store(1, Ordering::Release);

            // A saved pre-reboot brightness must not be restored later as if
            // it belonged to the new boot/session. Keep the HAL state only.
            let _ = mutate_persisted_state(|s| s.brightness_prev = -1);
        }
    } else if state.sunlight == 0 && vendor_binder::set_display_feature(12, 0, 255) {
        DISPLAY_SUNLIGHT_STATE.store(0, Ordering::Release);
        let _ = mutate_persisted_state(|s| s.brightness_prev = -1);
    }
}

/// Whether the global profile has been restored.
///
/// The global restore and the per-app profile are two writers over the same
/// controls. The global one runs first, and the per-app one after it, so the
/// profile that is in effect at the end is the per-app one. Without the
/// order, a per-app profile is applied and then overwritten by the global
/// profile, which is what the user sees as a per-app profile that does not
/// work.
static GLOBAL_RESTORE_DONE: AtomicBool = AtomicBool::new(false);

/// Whether the global profile has been restored.
pub(crate) fn global_restore_done() -> bool {
    GLOBAL_RESTORE_DONE.load(Ordering::Acquire)
}

/// Whether the global profile may write the GPU controls.
///
/// A per-app profile that holds the GPU is in charge of it. The global
/// restore, the reassert guard, and the dynamic guard all act on the
/// profile of the device, so they have to stay out of the way while the
/// foreground app owns the GPU. Two writers over the same node mean the
/// profile of the app is applied and then immediately taken back by the
/// profile of the device, which is what a user sees as a per-app profile
/// that does not work.
pub(crate) fn global_may_write_gpu() -> bool {
    !app_runtime::owns_gpu()
}

fn restore_persisted_state() {
    if !service_control::active() {
        GLOBAL_RESTORE_DONE.store(true, Ordering::Release);
        return;
    }
    restore_cpu_state();

    let mut state = persisted_state()
        .lock()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();

    let legacy_state = state.gpu_profile_cpu_isolated != 1;
    let reset_legacy_cpu = migrate_legacy_gpu_profile_cpu_state(&mut state);
    if legacy_state {
        if let Ok(mut guard) = persisted_state().lock() {
            *guard = state.clone();
        }
        let _ = save_persisted_state(&state);
    }
    if reset_legacy_cpu {
        // Undo only the exact CPU signature written by an older GPU profile.
        // Custom CPU settings that do not match that signature are preserved.
        restore_vendor_cpu_defaults();
    }

    PERSISTENCE_LOADED.store(1, Ordering::Release);

    if state.bypass_charging != 1
        && valid_charging_profile(state.charging)
        && CHARGING_BOOT_RESTORE_DONE
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    {
        let _ = apply_charging_profile(state.charging);
    }

    if state.bypass_charging == 1 {
        maintain_bypass_policy();
        wake_bypass_monitor();
    }

    if (1..=3).contains(&state.touch)
        && let Ok(_guard) = touch_profile_apply_lock().lock()
    {
        let owned = persisted_state()
            .lock()
            .is_ok_and(|s| s.touch == state.touch);
        // A per-app profile that holds the touch control keeps it.
        if owned && !app_runtime::owns_touch() {
            let _ = apply_touch_profile_locked(state.touch);
        }
    }

    if let Ok(_guard) = display_mode_apply_lock().lock() {
        if (0..=2).contains(&state.display_color)
            && persisted_state()
                .lock()
                .is_ok_and(|s| s.display_color == state.display_color)
        {
            let _ = apply_display_color_locked(state.display_color);
        }
        if (1..=3).contains(&state.display_temp)
            && persisted_state()
                .lock()
                .is_ok_and(|s| s.display_temp == state.display_temp)
        {
            let _ = apply_display_temp_locked(state.display_temp);
        }
    }

    restore_sunlight(&state);
    // A pre-reboot brightness value belongs to the previous Android session.
    // Keep the saved hardware intent, but never resurrect that stale value
    // after the profile restore below replaces the in-memory state.
    state.brightness_prev = -1;

    if matches!(state.silky, 0 | 1) {
        let _ = set_display_toggle(57, state.silky == 1, &DISPLAY_SILKY_STATE);
    }

    if matches!(state.video, 0 | 1) {
        let _ = set_display_toggle(27, state.video == 1, &DISPLAY_VIDEO_STATE);
    }

    if matches!(state.dolby, 0 | 1) {
        let _ = set_display_toggle(44, state.dolby == 1, &DISPLAY_DOLBY_STATE);
    }

    let display_guard = display_mode_apply_lock().lock();
    if display_guard.is_ok()
        && state.display_color == 0
        && persisted_state().lock().is_ok_and(|s| s.display_color == 0)
    {
        if matches!(state.expert_gamut, 1..=3) {
            let _ = vendor_binder::set_display_feature(26, state.expert_gamut, 0);
        }

        for channel in 1..=8 {
            let value = state.expert[(channel - 1) as usize];

            if let Some((min, max)) = expert_value_range(channel)
                && (min..=max).contains(&value)
            {
                let _ = vendor_binder::set_display_feature(26, value, channel);
            }
        }
    }

    drop(display_guard);

    if (0..=3).contains(&state.perf) && global_may_write_gpu() {
        // GPU profiles are isolated from CPU controls. Preserve the exact
        // persisted selection while restoring the requested Mali state.
        //
        // A per-app profile that holds the GPU keeps it: restoring the
        // global profile over it would undo the profile that is in effect.
        let persisted = state.clone();
        let _ = apply_performance_profile(state.perf);
        // Restore only profile-owned preferences. Replacing the whole old
        // snapshot here could undo a concurrent touch/colour OEM selection.
        let _ = mutate_persisted_state(|current| {
            if current.perf == persisted.perf {
                current.gpu_uncap = persisted.gpu_uncap;
                current.gpu_min_freq_mhz = persisted.gpu_min_freq_mhz;
                current.gpu_max_freq_mhz = persisted.gpu_max_freq_mhz;
                current.gpu_ged_boost = persisted.gpu_ged_boost;
                current.gpu = persisted.gpu.clone();
                current.gpu_governor = persisted.gpu_governor.clone();
                current.gpu_power_policy = persisted.gpu_power_policy.clone();
                current.gpu_profile_cpu_isolated = persisted.gpu_profile_cpu_isolated;
            }
        });
        state = persisted;
    }

    // A per-app profile owns the controls it applied while it is in effect.
    // The global restore must not write over them, or the profile of the
    // app is applied and then immediately taken back by the profile of the
    // device.
    let per_app_gpu = !global_may_write_gpu();
    let per_app_cpu_governor = app_runtime::owns_cpu_governor();
    let per_app_cpu_range = app_runtime::owns_cpu_range();

    if !state.cpu0.is_empty() && !per_app_cpu_governor {
        let _ = set_cpu_governor(0, &state.cpu0);
    }

    if !state.cpu4.is_empty() && !per_app_cpu_governor {
        let _ = set_cpu_governor(4, &state.cpu4);
    }

    if !state.cpu7.is_empty() && !per_app_cpu_governor {
        let _ = set_cpu_governor(7, &state.cpu7);
    }

    // A per-app profile that holds the GPU keeps it. The global restore
    // must not write over a control that the foreground app owns, or the
    // profile of the app is applied and then taken back by the device's
    // own profile.
    let target_gpu = if !state.gpu_governor.is_empty() {
        &state.gpu_governor
    } else if !state.gpu.is_empty() {
        &state.gpu
    } else {
        ""
    };
    if !target_gpu.is_empty() && !per_app_gpu {
        let _ = set_gpu_governor(target_gpu);
    }

    if !state.io.is_empty() {
        let _ = set_io_scheduler(&state.io);
    }

    // A per-app profile owns swappiness while it is in effect: the global
    // restore must not write over it, or the profile is applied and then
    // immediately taken back by the device profile.
    if state.zram_swappiness >= 0
        && !app_runtime::owns_swappiness()
        && zram_get_swappiness() != state.zram_swappiness
    {
        let _ = set_zram_swappiness(state.zram_swappiness);
    }

    // A per-app profile owns the ZRAM compression and size too while it is
    // in effect: rewriting either resets the swap device, which would drop
    // the foreground app's ZRAM profile (and its swapped pages).
    let per_app_zram = app_runtime::owns_swappiness();

    if !state.zram_algorithm.is_empty()
        && !per_app_zram
        && zram_get_algorithm() != state.zram_algorithm
    {
        let _ = set_zram_algorithm(&state.zram_algorithm);
    }

    // Changing either compression or disksize resets the live swap device.
    // Repeated late-boot restores must therefore be idempotent: a matching
    // saved ZRAM configuration is left completely untouched.
    if state.zram_size_mb >= 0 && !per_app_zram && zram_get_disksize_mb() != state.zram_size_mb {
        let _ = set_zram_size(state.zram_size_mb);
    }

    let has_persisted_cpu_ranges = persisted_cpu_ranges_active(&state);
    let cpu_mode_ready = if has_persisted_cpu_ranges {
        ensure_cpu_unrestricted_mode().is_ok()
    } else {
        let _ = restore_cpu_thermal_mode();
        true
    };

    if cpu_mode_ready && !per_app_cpu_range {
        if state.cpu_min_freq0 > 0 || state.cpu_max_freq0 > 0 {
            let min = if state.cpu_min_freq0 > 0 {
                state.cpu_min_freq0
            } else {
                300
            };
            let max = if state.cpu_max_freq0 > 0 {
                state.cpu_max_freq0
            } else {
                2100
            };
            let _ = apply_cluster_freq_controls(0, min, max);
        }
        if state.cpu_min_freq4 > 0 || state.cpu_max_freq4 > 0 {
            let min = if state.cpu_min_freq4 > 0 {
                state.cpu_min_freq4
            } else {
                400
            };
            let max = if state.cpu_max_freq4 > 0 {
                state.cpu_max_freq4
            } else {
                3000
            };
            let _ = apply_cluster_freq_controls(4, min, max);
        }
        if state.cpu_min_freq7 > 0 || state.cpu_max_freq7 > 0 {
            let min = if state.cpu_min_freq7 > 0 {
                state.cpu_min_freq7
            } else {
                1000
            };
            let max = if state.cpu_max_freq7 > 0 {
                state.cpu_max_freq7
            } else {
                3250
            };
            let _ = apply_cluster_freq_controls(7, min, max);
        }
    } else {
        CPU_FREQ_WRITE_ACK.store(0, Ordering::Release);
    }

    if !per_app_gpu {
        if state.gpu_uncap == 1 {
            let _ = set_gpu_uncap(true);
        } else {
            if !state.gpu_power_policy.is_empty() {
                let _ = set_gpu_power_policy(&state.gpu_power_policy);
            }
            if state.gpu_min_freq_mhz > 0 {
                let _ = set_gpu_min_freq(state.gpu_min_freq_mhz);
            }
            if state.gpu_max_freq_mhz > 0 {
                let _ = set_gpu_max_freq(state.gpu_max_freq_mhz);
            }
            if !state.gpu_governor.is_empty() {
                let _ = set_gpu_governor(&state.gpu_governor);
            }
            if state.gpu_ged_boost >= 0 {
                let _ = set_gpu_ged_boost(state.gpu_ged_boost == 1);
            }
        }
    }

    // Framework CLI clients can be delayed by a vendor system_server during
    // early boot. Restore the direct kernel/HAL controls first so a blocked
    // display transaction cannot prevent CPU, GPU, touch, charging, UFS, or
    // ZRAM persistence from being applied.
    if state.display_width >= 0 && state.display_height >= 0 {
        let _ = apply_display_resolution(
            state.display_width,
            state.display_height,
            state.display_density,
            false,
        );
    }

    GLOBAL_RESTORE_DONE.store(true, Ordering::Release);
}

fn late_boot_restore_loop() {
    // Framework and vendor power services can publish defaults after a root
    // module starts. Repeat controls that those services may overwrite across
    // that settling window, including the selected v1.18.0 touch timing
    // profile. Charging is intentionally restored only once: subsequent
    // fixed-profile reapplication is driven by actual charger reconnect
    // events, never by this timer.
    for (attempt, delay_seconds) in [2u64, 4, 8].into_iter().enumerate() {
        std::thread::sleep(Duration::from_secs(delay_seconds));
        let Some(_gate) = service_control::GATE.read().ok() else {
            continue;
        };
        if !service_control::active() {
            continue;
        }
        restore_persisted_state();
        let runtime_result = reassert_runtime_state(true);
        reassert_persisted_governors();
        eprintln!(
            "DASH_BOOT_RESTORE attempt={} runtime_ack={} runtime_ok={}",
            attempt + 1,
            KEEPALIVE_APPLY_ACK.load(Ordering::Acquire),
            i32::from(runtime_result.is_ok()),
        );
    }
}

fn reassert_persisted_governors() {
    if !service_control::active() {
        return;
    }
    let Ok(_profile_guard) = gpu_profile_apply_lock().try_lock() else {
        return;
    };

    let state = persisted_state()
        .lock()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();

    // A per-app profile owns the controls it applied while it is in effect.
    // The guard restores the global profile, so it must leave those controls
    // alone: two writers over the same node means the per-app profile is
    // applied and then immediately overwritten, which is what a user sees
    // as the profile not working.
    let per_app_gpu = !global_may_write_gpu();
    let per_app_cpu_cores = app_runtime::owns_cpu_cores();
    let per_app_cpu_governor = app_runtime::owns_cpu_governor();

    if state.cpu_manual == 1 && !per_app_cpu_cores {
        let desired_mask = (state.cpu_online_mask | 0x01) & 0xFF;
        if live_cpu_mask() != desired_mask {
            let _ = set_core_ctl_enabled(false).and_then(|_| apply_saved_cpu_mask(desired_mask));
        }
    }

    if !per_app_cpu_governor {
        for (policy, desired) in [
            (0, state.cpu0.as_str()),
            (4, state.cpu4.as_str()),
            (7, state.cpu7.as_str()),
        ] {
            if desired.is_empty() {
                continue;
            }

            let actual = policy_governor(policy);

            if actual != desired {
                let _ = set_cpu_governor(policy, desired);
            }
        }
    }

    // Stock mode is owned by MediaTek's power HAL. Tuned profiles use the
    // persisted desired state as their single source of truth, so the guard
    // cannot fight a second hard-coded profile writer.
    if state.perf > 0 && !per_app_gpu {
        let target_gpu = if !state.gpu_governor.is_empty() {
            state.gpu_governor.as_str()
        } else if !state.gpu.is_empty() {
            state.gpu.as_str()
        } else {
            "simple_ondemand"
        };

        // The guard only writes what has actually drifted, and it says so.
        // A silent re-assert every tick is indistinguishable from a profile
        // that is being fought, which is the opposite of what is wanted.
        if gpu_get_governor() != target_gpu {
            let _ = set_gpu_governor(target_gpu);
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "guard.reassert",
                &format!("governor -> {target_gpu}"),
            );
        }
        if state.gpu_min_freq_mhz > 0 && gpu_get_min_freq_mhz() != state.gpu_min_freq_mhz {
            let _ = set_gpu_min_freq(state.gpu_min_freq_mhz);
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "guard.reassert",
                &format!("min -> {} MHz", state.gpu_min_freq_mhz),
            );
        }
        if state.gpu_max_freq_mhz > 0 && gpu_get_max_freq_mhz() != state.gpu_max_freq_mhz {
            let _ = set_gpu_max_freq(state.gpu_max_freq_mhz);
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "guard.reassert",
                &format!("max -> {} MHz", state.gpu_max_freq_mhz),
            );
        }
        if !state.gpu_power_policy.is_empty() && gpu_get_power_policy() != state.gpu_power_policy {
            let _ = set_gpu_power_policy(&state.gpu_power_policy);
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "guard.reassert",
                &format!("power policy -> {}", state.gpu_power_policy),
            );
        }

        if state.gpu_uncap == 1 {
            // Do not freeze a lower boot OPP. This step leaves DVFS enabled
            // until the live frequency reaches the ladder's top operating
            // point, then locks it.
            //
            // A vendor ceiling below the target means that point can never
            // be reached, so the lock is not attempted and the profile is
            // reported as armed and capped instead of being fought over.
            if gpu_profile_capped(state.perf).is_none() {
                let _ = arm_or_lock_beast_gpu();
            }
        } else if gpu_get_dvfs_enabled() != 1 {
            let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
        }
    }

    // GED boost is profile-owned. Keep all three MediaTek boost flags enabled
    // only for Gaming Dynamic and Extreme Beast, including while Stock is
    // otherwise left under the vendor power HAL.
    let desired_ged_boost = profile_uses_ged_boost(state.perf);
    if state.perf >= 0 && !per_app_gpu && !gpu_boost_pipeline_matches(desired_ged_boost) {
        let _ = set_gpu_ged_boost(desired_ged_boost);
    }

    PERFORMANCE_PROFILE_VERIFIED.store(1, Ordering::Release);
    PERFORMANCE_PROFILE_OK.store(
        if gpu_profile_verified(state.perf) {
            1
        } else {
            0
        },
        Ordering::Release,
    );

    if !state.io.is_empty() && io_scheduler() != state.io {
        let _ = set_io_scheduler(&state.io);
    }

    let per_app_zram = app_runtime::owns_swappiness();
    let desired_zram_alg = if !state.zram_algorithm.is_empty() {
        state.zram_algorithm.as_str()
    } else {
        "lz4"
    };
    if !per_app_zram && !state.zram_algorithm.is_empty() && zram_get_algorithm() != desired_zram_alg
    {
        let _ = set_zram_algorithm(desired_zram_alg);
    }

    if state.zram_swappiness >= 0 && !per_app_zram && zram_get_swappiness() != state.zram_swappiness
    {
        let _ = set_zram_swappiness(state.zram_swappiness);
    }

    if state.zram_size_mb > 0 && !per_app_zram && zram_get_disksize_mb() != state.zram_size_mb {
        let _ = set_zram_size(state.zram_size_mb);
    }
}

fn cpu_frequency_guard() {
    loop {
        let Some(service_gate) = service_control::GATE.read().ok() else {
            continue;
        };
        if !service_control::active() {
            drop(service_gate);
            service_control::wait_until_active();
            continue;
        }
        let has_saved_range = if let Ok(_guard) = cpu_freq_apply_lock().try_lock() {
            let state = persisted_state()
                .lock()
                .ok()
                .map(|state| state.clone())
                .unwrap_or_default();

            let has_saved_range = persisted_cpu_ranges_active(&state);
            // Also check if a per-app profile currently owns the CPU range.
            // If a per-app profile owns the CPU range, we should not re-apply
            // global CPU ranges as that would overwrite the per-app settings.
            let per_app_cpu_range = app_runtime::owns_cpu_range();
            if has_saved_range && !per_app_cpu_range {
                if ensure_cpu_unrestricted_mode_unlocked().is_ok() {
                    for (policy, min_mhz, max_mhz) in [
                        (0, state.cpu_min_freq0, state.cpu_max_freq0),
                        (4, state.cpu_min_freq4, state.cpu_max_freq4),
                        (7, state.cpu_min_freq7, state.cpu_max_freq7),
                    ] {
                        if min_mhz <= 0 || max_mhz <= 0 {
                            continue;
                        }

                        if get_cpu_cluster_live_min_freq(policy) != min_mhz
                            || get_cpu_cluster_live_max_freq(policy) != max_mhz
                        {
                            let _ = apply_cluster_freq_controls_unlocked(policy, min_mhz, max_mhz);
                        }
                    }
                } else {
                    CPU_FREQ_WRITE_ACK.store(0, Ordering::Release);
                }
            } else if state.cpu_thermal_mode_prev >= 0
                && restore_cpu_thermal_mode_unlocked().is_err()
            {
                CPU_THERMAL_MODE_ACK.store(0, Ordering::Release);
            } else if read_mi_thermal_config_mode() == Ok(MI_THERMAL_NO_LIMITS_MODE) {
                // No owner holds mode 6: a daemon restart or a lost save left it live.
                let _ = write_mi_thermal_config_mode(0);
                diagnostics::record(
                    diagnostics::AREA_GPU,
                    "warn",
                    "thermal.sconfig.stuck",
                    "restored mode 0",
                );
            }

            has_saved_range
        } else {
            // A foreground apply is already in progress. Check again quickly
            // after that transaction releases the shared CPU control lock.
            true
        };

        drop(service_gate);
        std::thread::sleep(Duration::from_millis(if has_saved_range {
            100
        } else {
            500
        }));
    }
}

/// The GPU temperature above which the vendor watchdog stops re-arming.
///
/// Below this point a vendor ceiling is a power-management decision the
/// per-app profile is allowed to contest; at or above it the cap is the
/// silicon protecting itself and the watchdog stands down.
const GPU_WATCHDOG_TEMP_CEILING_MC: i64 = 47_000;

/// Re-publish the per-app GPU bounds a vendor service has taken back.
///
/// While a per-app profile owns the GPU, the vendor thermal service may
/// narrow the ceiling this daemon published, and the profile's whole point
/// is that the user's request wins while its app is in front. This thread
/// only re-publishes bounds the active profile already asked for; it never
/// invents a target, and it stays silent while no per-app profile holds the
/// GPU, so the global guards keep their sole authority there. The lock order
/// is deliberately lock-free on the service gate: the target is read under
/// the runtime lock alone, and the re-arm writes follow the same writers the
/// apply path uses.
fn gpu_vendor_watchdog() {
    static HOT: AtomicBool = AtomicBool::new(false);

    loop {
        std::thread::sleep(Duration::from_secs(5));
        if !service_control::active() || !app_runtime::owns_gpu() {
            HOT.store(false, Ordering::Relaxed);
            continue;
        }
        let Some((min_mhz, max_mhz)) = app_runtime::owned_gpu_target() else {
            continue;
        };
        let temp_mc = diagnostics::gpu_thermal_temp_mc().unwrap_or(0);
        if temp_mc >= GPU_WATCHDOG_TEMP_CEILING_MC {
            if !HOT.swap(true, Ordering::Relaxed) {
                diagnostics::record(
                    diagnostics::AREA_GPU,
                    "warn",
                    "watchdog.hot",
                    &format!("temp={} C target={} MHz", temp_mc / 1000, max_mhz),
                );
            }
            continue;
        }
        if HOT.swap(false, Ordering::Relaxed) {
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "watchdog.cool",
                &format!(
                    "temp={} C resuming defense of {} MHz",
                    temp_mc / 1000,
                    max_mhz
                ),
            );
        }
        let target_hz = max_mhz as u64 * 1_000_000;
        if let Some(limiter) = gpu_vendor_ceiling_below(target_hz) {
            let _ = disable_eb_dvfs_policy();
            clear_gpu_cooling_cap();
            let _ = ensure_gpu_thermal_mode();
            let floor_hz = min_mhz as u64 * 1_000_000;
            let _ = write_gpu_bounds(floor_hz, target_hz);
            let _ = gpu_write_devfreq("max_freq", &target_hz.to_string());
            let _ = gpu_write_devfreq("min_freq", &floor_hz.to_string());
            diagnostics::record(
                diagnostics::AREA_GPU,
                "info",
                "watchdog.rearmed",
                &format!("by={limiter} floor={min_mhz} MHz ceiling={max_mhz} MHz"),
            );
        }
    }
}

fn gaming_dynamic_guard() {
    let mut last_written_opp = -1;
    let mut smoothed_load = 0;
    let mut boost_until = Instant::now();

    loop {
        let Some(service_gate) = service_control::GATE.read().ok() else {
            continue;
        };
        if !service_control::active() {
            drop(service_gate);
            service_control::wait_until_active();
            continue;
        }
        let Ok(profile_guard) = gpu_profile_apply_lock().try_lock() else {
            drop(service_gate);
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };

        let profile = persisted_state()
            .lock()
            .ok()
            .map(|state| state.perf)
            .unwrap_or(0);

        // A per-app profile that holds the GPU is in charge of it. The guard
        // acts on the profile of the device, so it must stay out of the way
        // while the foreground app owns the GPU, or the app's profile is
        // written and then immediately overwritten by the device's own.
        if !global_may_write_gpu() {
            last_written_opp = -1;
            smoothed_load = 0;
            boost_until = Instant::now();
            drop(profile_guard);
            drop(service_gate);
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }

        let desired_ged_boost = profile_uses_ged_boost(profile);
        if profile >= 0 && !gpu_boost_pipeline_matches(desired_ged_boost) {
            let _ = set_gpu_ged_boost(desired_ged_boost);
        }

        if !desired_ged_boost {
            last_written_opp = -1;
            smoothed_load = 0;
            boost_until = Instant::now();
            drop(profile_guard);
            drop(service_gate);
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }

        // Gaming and Beast own only the Mali cooling device. The vendor thermal
        // services remain running for CPU and platform management while this
        // guard prevents a GPU cooling cap from replacing their target.
        // Reassert the GPU thermal borrow since mi_thermald republishes its
        // own config periodically.
        clear_gpu_cooling_cap();
        let _ = ensure_gpu_thermal_mode();

        if profile == 3 {
            // MediaTek's power HAL can publish its own stock target after boot
            // completion. Reassert every Beast-owned node and lock DVFS only
            // after GED confirms that the top operating point is live.
            let _ = arm_or_lock_beast_gpu();
            drop(profile_guard);
            drop(service_gate);
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }

        let load = gpu_get_loading();
        smoothed_load = ((smoothed_load * 3) + load) / 4;
        let now = Instant::now();

        // The MT6991 accepts the generic simple_ondemand governor name but
        // does not drive the MediaTek GED OPP policy from it. GED's custom
        // boost node is an OPP floor (0 = fastest, last = slowest), so use it
        // as the real on-demand actuator while retaining the requested
        // governor and the full unrestricted frequency table.
        if load >= 85 {
            boost_until = now + Duration::from_millis(500);
        }

        let lowest_opp = gpu_get_lowest_opp_index();
        let current_opp = gpu_get_cur_opp_index();
        let target_opp = if now < boost_until {
            0
        } else {
            gaming_dynamic_target_opp(smoothed_load, current_opp, lowest_opp)
        };

        if target_opp != last_written_opp
            && service_control::write(
                "/sys/kernel/ged/hal/custom_boost_gpu_freq",
                target_opp.to_string(),
            )
            .is_ok()
        {
            last_written_opp = target_opp;
        }

        drop(profile_guard);
        drop(service_gate);
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(target_os = "android")]
fn observe_bypass_telemetry() {
    maintain_bypass_policy();
    let enabled = persisted_state()
        .lock()
        .ok()
        .is_some_and(|state| state.bypass_charging == 1);
    if !enabled {
        return;
    }
    if read_trimmed(Path::new("/sys/class/power_supply/usb/online")).as_deref() != Ok("1") {
        return;
    }
    // Keep the kernel's measured confirmation independent of UI readers.
    // This is observation only: no SET command, sysfs write, or reapplication.
    let _ = read_trimmed(Path::new(
        "/sys/class/power_supply/battery/bypass_charging_active",
    ));
}

#[cfg(target_os = "android")]
fn bypass_monitor_loop() {
    let mut interval = Duration::from_secs(60);
    loop {
        let Some(dirty) = BYPASS_MONITOR_DIRTY.lock().ok() else {
            continue;
        };
        let Ok((mut dirty, _)) =
            BYPASS_MONITOR_WAKE.wait_timeout_while(dirty, interval, |dirty| !*dirty)
        else {
            continue;
        };
        *dirty = false;
        drop(dirty);
        let Some(_gate) = service_control::GATE.read().ok() else {
            continue;
        };
        let enabled = persisted_state()
            .lock()
            .ok()
            .is_some_and(|state| state.bypass_charging == 1);
        interval = if enabled && usb("online") == "1" {
            Duration::from_secs(1)
        } else {
            Duration::from_secs(60)
        };
        if service_control::active() && enabled {
            // This independent reader cannot be delayed by unrelated display,
            // touch, or GPU restoration work. Reads never rewrite the request.
            observe_bypass_telemetry();
        }
    }
}

fn maintenance_loop() {
    let mut last_guard = Instant::now()
        .checked_sub(Duration::from_secs(10))
        .unwrap_or_else(Instant::now);

    let mut last_screen_check = Instant::now()
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now);

    let mut last_keepalive = Instant::now()
        .checked_sub(Duration::from_secs(65))
        .unwrap_or_else(Instant::now);

    let mut last_display_refresh = Instant::now()
        .checked_sub(Duration::from_secs(12))
        .unwrap_or_else(Instant::now);

    let mut screen_was_on: Option<bool> = None;

    loop {
        let Some(gate) = service_control::GATE.read().ok() else {
            continue;
        };
        if !service_control::active() {
            drop(gate);
            service_control::wait_until_active();
            continue;
        }

        if last_guard.elapsed() >= Duration::from_millis(500) {
            reassert_persisted_governors();
            last_guard = Instant::now();
        }

        if last_display_refresh.elapsed() >= Duration::from_secs(10) {
            refresh_display_info();
            last_display_refresh = Instant::now();
        }

        if last_screen_check.elapsed() >= Duration::from_secs(3) {
            if let Some(screen_on) = screen_is_on() {
                let woke = screen_was_on == Some(false) && screen_on;

                if woke {
                    std::thread::sleep(Duration::from_millis(300));
                    let _ = reassert_runtime_state(true);
                    last_keepalive = Instant::now();
                } else if screen_on && last_keepalive.elapsed() >= Duration::from_secs(60) {
                    let _ = reassert_runtime_state(false);
                    last_keepalive = Instant::now();
                }

                screen_was_on = Some(screen_on);
            }

            last_screen_check = Instant::now();
        }

        drop(gate);
        std::thread::sleep(Duration::from_millis(1500));
    }
}

#[cfg(target_os = "android")]
fn charging_power_supply_event_loop() {
    loop {
        let fd = unsafe {
            socket(
                AF_NETLINK,
                SOCK_DGRAM | SOCK_CLOEXEC,
                NETLINK_KOBJECT_UEVENT,
            )
        };
        if fd < 0 {
            eprintln!(
                "DASH_CHARGING_UEVENT_SOCKET_FAIL {}",
                std::io::Error::last_os_error()
            );
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }

        let address = SockAddrNl {
            nl_family: AF_NETLINK as u16,
            nl_pad: 0,
            nl_pid: 0,
            nl_groups: 1,
        };
        let bound = unsafe {
            bind(
                fd,
                &address as *const _ as *const c_void,
                std::mem::size_of::<SockAddrNl>() as u32,
            )
        } == 0;
        if !bound {
            eprintln!(
                "DASH_CHARGING_UEVENT_BIND_FAIL {}",
                std::io::Error::last_os_error()
            );
            unsafe { close(fd) };
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }

        let mut message = [0u8; 4096];
        loop {
            let count = unsafe { recv(fd, message.as_mut_ptr().cast(), message.len(), 0) };
            if count <= 0 {
                break;
            }

            let payload = &message[..count as usize];
            let is_power_supply = payload
                .split(|byte| *byte == 0)
                .any(|field| field == b"SUBSYSTEM=power_supply");
            if !is_power_supply {
                continue;
            }

            let Some(_gate) = service_control::GATE.read().ok() else {
                continue;
            };
            if !service_control::active() {
                continue;
            }
            let (profile, bypass_charging) = persisted_state()
                .lock()
                .ok()
                .map(|state| (state.charging, state.bypass_charging))
                .unwrap_or((0, 0));
            if let Err(error) = maintain_charging_state(profile, bypass_charging) {
                eprintln!("DASH_CHARGING_UEVENT_APPLY_FAIL {error}");
            }
        }

        unsafe { close(fd) };
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The file the crash report is written to.
///
/// It is opened before any fault can happen and kept open, because a fault
/// handler cannot open a file and cannot take a lock: a fault that happened
/// while the log was being written would deadlock in the handler.
static CRASH_FD: AtomicI32 = AtomicI32::new(-1);

/// The open crash log. It is kept open for the life of the daemon: a fault
/// handler cannot open a file, and a closed handle would be a report that
/// goes nowhere.
static CRASH_FILE: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

fn crash_log_path() -> std::path::PathBuf {
    state_dir().join("crash.log")
}

/// Open the crash log and keep it open.
fn open_crash_log() {
    use std::os::unix::io::AsRawFd;

    let path = crash_log_path();
    if let Some(parent) = path.parent()
        && let Err(error) = fs::create_dir_all(parent)
    {
        eprintln!("DASH_CRASH_LOG_DIR_FAIL {error}");
    }
    let file = fs::OpenOptions::new().create(true).append(true).open(&path);
    match file {
        Ok(file) => {
            let fd = file.as_raw_fd();
            let _ = CRASH_FILE.set(file);
            CRASH_FD.store(fd, Ordering::Release);
        }
        Err(error) => eprintln!("DASH_CRASH_LOG_OPEN_FAIL {path:?} {error}"),
    }
}

/// The signals a crash report is made for.
///
/// These are the signals that end the daemon. The report is written
/// first and the signal is then given back to the disposition that was
/// there before, so the system still records the crash the way it always
/// did.
const CRASH_SIGNALS: [libc::c_int; 6] = [
    libc::SIGSEGV,
    libc::SIGABRT,
    libc::SIGBUS,
    libc::SIGILL,
    libc::SIGFPE,
    libc::SIGTRAP,
];

/// How many signals a crash report is made for.
const CRASH_SIGNAL_COUNT: usize = CRASH_SIGNALS.len();

/// The dispositions that were in place before the daemon took the signals.
///
/// A fault handler cannot take a lock: a fault that happened while the
/// lock was held would deadlock in the handler, and a daemon that never
/// dies is a device with no controls at all. The dispositions are written
/// once, when the reporter is installed, and only read afterwards.
static mut CRASH_PREVIOUS: [core::mem::MaybeUninit<libc::sigaction>; CRASH_SIGNAL_COUNT] =
    [const { core::mem::MaybeUninit::uninit() }; CRASH_SIGNAL_COUNT];

/// Whether a report is being written right now.
///
/// A fault inside the report must not start another report: the daemon
/// would write over its own record and never end.
static CRASH_REPORTING: AtomicBool = AtomicBool::new(false);

/// Report a fatal signal with the place it happened.
///
/// A fault in the daemon used to show up only as the module restarting it,
/// which says nothing about where the fault was. The report is written to
/// the log that is kept open, and the previous disposition is put back
/// before the handler returns: the faulting instruction then runs again,
/// the signal is delivered again, and the system records the crash the way
/// it always did, with the fault address and the place it happened.
extern "C" fn report_crash(
    signal_number: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut c_void,
) {
    if !CRASH_REPORTING.swap(true, Ordering::AcqRel) {
        write_crash_record(signal_number, info, context);
    }
    // Whatever the report did, the signal belongs to the disposition that
    // was there before. The fault happens again and the daemon ends the
    // way it would have ended without a reporter.
    restore_previous_disposition(signal_number);
}

/// Put the disposition that was there before the daemon took the signal.
///
/// A signal that was ignored must not be ignored again: the fault would
/// run again and again with nothing to stop it.
fn restore_previous_disposition(signal_number: libc::c_int) {
    let Some(index) = CRASH_SIGNALS
        .iter()
        .position(|number| *number == signal_number)
    else {
        end_with_the_default_action(signal_number);
        return;
    };
    let previous = unsafe {
        core::ptr::addr_of!(CRASH_PREVIOUS[index])
            .read()
            .assume_init()
    };
    if previous.sa_sigaction == libc::SIG_IGN {
        end_with_the_default_action(signal_number);
        return;
    }
    if unsafe { libc::sigaction(signal_number, &previous, core::ptr::null_mut()) } != 0 {
        end_with_the_default_action(signal_number);
    }
}

/// End the daemon the way the system ends a process that has no handler.
fn end_with_the_default_action(signal_number: libc::c_int) {
    unsafe {
        let mut action: libc::sigaction = core::mem::zeroed();
        action.sa_sigaction = libc::SIG_DFL;
        action.sa_flags = 0;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(signal_number, &action, core::ptr::null_mut());
        libc::raise(signal_number);
    }
}

/// Write what is known about a fault to the crash log.
///
/// Everything in here has to be safe to run inside a signal handler: no
/// allocation, no lock, no formatting library. The record is built in a
/// buffer on the stack and written with the C library, one piece at a
/// time.
fn write_crash_record(
    signal_number: libc::c_int,
    info: *mut libc::siginfo_t,
    context: *mut c_void,
) {
    let fd = CRASH_FD.load(Ordering::Acquire);
    if fd < 0 {
        return;
    }
    let code = if info.is_null() {
        0
    } else {
        unsafe { (*info).si_code }
    };
    // The address is only the place of a fault for the signals that fault.
    // For the others the same field holds something else entirely, and a
    // report that says "addr" for it is a report that lies.
    let address = if info.is_null() || !fault_signal(signal_number) {
        0
    } else {
        (unsafe { (*info).si_addr() }) as usize
    };
    let (program_counter, link_register, stack_pointer) = fault_place(context);

    let mut buffer = [0u8; 192];
    let mut length = 0usize;
    length = put_bytes(&mut buffer, length, b"DASH_CRASH signal=");
    length = put_number(&mut buffer, length, signal_number as i64);
    length = put_bytes(&mut buffer, length, b" code=");
    length = put_number(&mut buffer, length, code as i64);
    length = put_bytes(&mut buffer, length, b" addr=0x");
    length = put_hex(&mut buffer, length, address as u64);
    length = put_bytes(&mut buffer, length, b" pc=0x");
    length = put_hex(&mut buffer, length, program_counter as u64);
    length = put_bytes(&mut buffer, length, b" lr=0x");
    length = put_hex(&mut buffer, length, link_register as u64);
    length = put_bytes(&mut buffer, length, b" sp=0x");
    length = put_hex(&mut buffer, length, stack_pointer as u64);
    length = put_bytes(&mut buffer, length, b"\n");
    write_bytes(fd, &buffer[..length]);
}

/// Whether a signal is a fault, and the place of the fault is in the
/// signal information.
fn fault_signal(signal_number: libc::c_int) -> bool {
    matches!(
        signal_number,
        libc::SIGSEGV | libc::SIGBUS | libc::SIGILL | libc::SIGFPE
    )
}

/// The place a fault happened, taken from the machine context of the signal.
///
/// The daemon runs on arm64, and the context of a signal is the same
/// layout there on the device and on the build machine. The offsets are
/// checked when the code is compiled, so a change in the C library that
/// moved them is a build failure and not a wrong address in a report.
fn fault_place(context: *mut c_void) -> (usize, usize, usize) {
    if context.is_null() {
        return (0, 0, 0);
    }
    #[cfg_attr(not(target_arch = "aarch64"), allow(unused_variables))]
    let context = unsafe { &*context.cast::<libc::ucontext_t>() };
    #[cfg(target_arch = "aarch64")]
    {
        const _: () = assert!(core::mem::offset_of!(libc::ucontext_t, uc_mcontext) == 176);
        const _: () = assert!(core::mem::offset_of!(libc::mcontext_t, pc) == 264);
        (
            context.uc_mcontext.pc as usize,
            context.uc_mcontext.regs[30] as usize,
            context.uc_mcontext.sp as usize,
        )
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        (0, 0, 0)
    }
}

/// Put a piece of text into the record.
fn put_bytes(buffer: &mut [u8], length: usize, bytes: &[u8]) -> usize {
    let mut length = length;
    for byte in bytes {
        if length >= buffer.len() {
            break;
        }
        buffer[length] = *byte;
        length += 1;
    }
    length
}

/// Put a number into the record.
fn put_number(buffer: &mut [u8], length: usize, value: i64) -> usize {
    let mut digits = [0u8; 20];
    let mut count = 0usize;
    let mut magnitude = value.unsigned_abs();
    if value < 0 {
        digits[count] = b'-';
        count += 1;
    }
    loop {
        digits[count] = b'0' + (magnitude % 10) as u8;
        count += 1;
        magnitude /= 10;
        if magnitude == 0 {
            break;
        }
    }
    let mut length = length;
    for index in (0..count).rev() {
        if length >= buffer.len() {
            break;
        }
        buffer[length] = digits[index];
        length += 1;
    }
    length
}

/// Put a number in the record as a hexadecimal address.
fn put_hex(buffer: &mut [u8], length: usize, value: u64) -> usize {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut digits = [0u8; 16];
    let mut count = 0usize;
    let mut magnitude = value;
    loop {
        digits[count] = DIGITS[(magnitude % 16) as usize];
        count += 1;
        magnitude /= 16;
        if magnitude == 0 {
            break;
        }
    }
    let mut length = length;
    for index in (0..count).rev() {
        if length >= buffer.len() {
            break;
        }
        buffer[length] = digits[index];
        length += 1;
    }
    length
}

/// Write the whole record to the open crash log.
fn write_bytes(fd: libc::c_int, bytes: &[u8]) {
    let mut written = 0usize;
    while written < bytes.len() {
        let result = unsafe {
            libc::write(
                fd,
                bytes[written..].as_ptr().cast::<libc::c_void>(),
                bytes.len() - written,
            )
        };
        if result > 0 {
            written += result as usize;
            continue;
        }
        if result == 0 {
            break;
        }
        // The write was cut short by a signal: try again.
        if std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) {
            continue;
        }
        break;
    }
}

/// Take the fatal signals over, and keep the disposition that was there.
///
/// The old reporter replaced the disposition with its own and threw the
/// previous one away, so the system no longer saw the crash: a daemon
/// that died produced no record anywhere but in the log of this daemon.
/// The disposition is kept instead, and put back when a fault happens.
fn install_crash_reporter() {
    for (index, signal_number) in CRASH_SIGNALS.iter().copied().enumerate() {
        let mut current: libc::sigaction = unsafe { core::mem::zeroed() };
        if unsafe { libc::sigaction(signal_number, core::ptr::null(), &mut current) } != 0 {
            eprintln!("DASH_CRASH_SIGNAL_QUERY_FAIL signal={signal_number}");
            continue;
        }
        if current.sa_sigaction == (report_crash as *const () as libc::sighandler_t) {
            // The reporter is already in place for this signal.
            continue;
        }

        let mut action: libc::sigaction = unsafe { core::mem::zeroed() };
        action.sa_sigaction = report_crash as *const () as libc::sighandler_t;
        // The report needs the signal information and the machine context,
        // and it has to run on the alternate stack: a fault that happened
        // on an exhausted stack cannot be reported from that stack.
        action.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
        unsafe { libc::sigemptyset(&mut action.sa_mask) };

        let mut previous: libc::sigaction = unsafe { core::mem::zeroed() };
        if unsafe { libc::sigaction(signal_number, &action, &mut previous) } != 0 {
            eprintln!("DASH_CRASH_SIGNAL_INSTALL_FAIL signal={signal_number}");
            continue;
        }
        unsafe {
            core::ptr::addr_of_mut!(CRASH_PREVIOUS[index])
                .write(core::mem::MaybeUninit::new(previous));
        }
    }
}

pub fn start_background_services() {
    open_crash_log();
    install_crash_reporter();
    #[cfg(target_os = "android")]
    std::thread::spawn(bypass_monitor_loop);
    if std::env::var("DASH_REVERSE_IPC").as_deref() == Ok("1") {
        std::thread::spawn(reverse_ipc_loop);
    }
    if std::env::var("DASH_LOOPBACK_IPC").as_deref() == Ok("1") {
        std::thread::spawn(loopback_ipc_loop);
    }
    let _ = persisted_state();
    subsystem_clocks::start();
    app_runtime::start();
    fps_record::start();
    // The v1.18.0 1000 Hz profile waits for this worker to attach to the
    // TouchFeature event stream, so it must be ready before state restoration.
    touch_resampler::start_background();

    // Start every independent guard before invoking Android framework CLI
    // clients. On some vendor ROMs `wm`/`cmd` can wait indefinitely during
    // early boot; IPC and direct kernel/HAL persistence must remain available
    // even when that framework query is unhealthy.
    std::thread::spawn(late_boot_restore_loop);
    std::thread::spawn(maintenance_loop);
    std::thread::spawn(cpu_frequency_guard);
    std::thread::spawn(dexopt::start);
    std::thread::spawn(gaming_dynamic_guard);
    std::thread::spawn(gpu_vendor_watchdog);
    #[cfg(target_os = "android")]
    std::thread::spawn(charging_power_supply_event_loop);
    std::thread::spawn(|| {
        let Some(_gate) = service_control::GATE.read().ok() else {
            return;
        };
        if service_control::release_pending()
            && !service_control::enabled()
            && restore_released_controls().is_ok()
        {
            let _ = service_control::set_release_pending(false);
        }
        restore_persisted_state();
    });
    std::thread::spawn(refresh_display_info);
}

fn reverse_ipc_loop() {
    loop {
        match connect_stream(REVERSE_SOCKET_NAME) {
            Ok(stream) => serve_client_with_transport(stream, 2),
            Err(_) => std::thread::sleep(Duration::from_millis(250)),
        }
    }
}

fn loopback_ipc_loop() {
    loop {
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, LOOPBACK_PORT)) {
            Ok(listener) => listener,
            Err(error) => {
                // A previous daemon can leave the fixed local port transiently
                // unavailable. Keep the authenticated Unix transports alive
                // and recover this compatibility listener without a reboot.
                eprintln!("DASH_ESSENTIALD_LOOPBACK_BIND_FAIL {error}");
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        for incoming in listener.incoming() {
            match incoming {
                Ok(stream) => {
                    let _ = stream.set_nodelay(true);
                    std::thread::spawn(move || serve_loopback_client(stream));
                }
                Err(error) => {
                    eprintln!("DASH_ESSENTIALD_LOOPBACK_ACCEPT_FAIL {error}");
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
    }
}

// ZRAM & MEMORY TUNING HELPERS

fn zram_get_disksize_mb() -> i32 {
    if let Ok(raw) = read_node_text("/sys/block/zram0/disksize")
        && let Ok(bytes) = raw.trim().parse::<u64>()
    {
        return (bytes / (1024 * 1024)) as i32;
    }
    0
}

fn zram_get_swappiness() -> i32 {
    if let Ok(raw) = read_node_text("/proc/sys/vm/swappiness")
        && let Ok(v) = raw.trim().parse::<i32>()
    {
        return v;
    }
    100
}

fn zram_get_algorithm() -> String {
    if let Ok(raw) = read_node_text("/sys/block/zram0/comp_algorithm") {
        for token in raw.split_whitespace() {
            if token.starts_with('[') && token.ends_with(']') {
                return token[1..token.len() - 1].to_string();
            }
        }
    }
    "lz4".to_string()
}

struct ZramMmStat {
    orig_data_mb: i32,
    compr_data_mb: i32,
    mem_used_mb: i32,
}

fn zram_get_mm_stat() -> ZramMmStat {
    if let Ok(raw) = read_node_text("/sys/block/zram0/mm_stat") {
        let parts: Vec<&str> = raw.split_whitespace().collect();
        if parts.len() >= 3 {
            let orig = parts[0].parse::<u64>().unwrap_or(0) / (1024 * 1024);
            let compr = parts[1].parse::<u64>().unwrap_or(0) / (1024 * 1024);
            let used = parts[2].parse::<u64>().unwrap_or(0) / (1024 * 1024);
            return ZramMmStat {
                orig_data_mb: orig as i32,
                compr_data_mb: compr as i32,
                mem_used_mb: used as i32,
            };
        }
    }
    ZramMmStat {
        orig_data_mb: 0,
        compr_data_mb: 0,
        mem_used_mb: 0,
    }
}

fn set_zram_size(size_mb: i32) -> Result<(), String> {
    capture_zram_originals()?;
    if !(0..=32768).contains(&size_mb) {
        return Err("invalid ZRAM size".to_string());
    }

    // 1. Drop pagecache to relieve RAM before swapoff
    let _ = service_control::write("/proc/sys/vm/drop_caches", "3");

    // 2. swapoff /dev/block/zram0
    let _ = ProcessCommand::new("/system/bin/swapoff")
        .arg("/dev/block/zram0")
        .output();

    // 3. Reset zram
    service_control::write("/sys/block/zram0/reset", "1")
        .map_err(|e| format!("zram reset failed: {e}"))?;

    // 3.5. Reapply configured compression algorithm before setting disksize!
    let target_alg = persisted_state()
        .lock()
        .ok()
        .map(|s| {
            if !s.zram_algorithm.is_empty() {
                s.zram_algorithm.clone()
            } else {
                "lz4".to_string()
            }
        })
        .unwrap_or_else(|| "lz4".to_string());
    service_control::write("/sys/block/zram0/comp_algorithm", &target_alg)
        .map_err(|e| format!("zram compression restore failed: {e}"))?;
    if zram_get_algorithm() != target_alg {
        return Err(format!(
            "zram compression verify failed: requested {target_alg}, live {}",
            zram_get_algorithm()
        ));
    }

    if size_mb == 0 {
        mutate_persisted_state(|state| {
            state.zram_size_mb = 0;
        })?;
        return Ok(());
    }

    // 4. Write new disksize
    let bytes = (size_mb as u64) * 1024 * 1024;
    service_control::write("/sys/block/zram0/disksize", bytes.to_string())
        .map_err(|e| format!("zram disksize failed: {e}"))?;
    if zram_get_disksize_mb() != size_mb {
        return Err(format!(
            "zram disksize verify failed: requested {size_mb} MiB, live {} MiB",
            zram_get_disksize_mb()
        ));
    }

    // 5. mkswap
    let mkswap_res = ProcessCommand::new("/system/bin/mkswap")
        .arg("/dev/block/zram0")
        .output()
        .map_err(|e| format!("mkswap failed: {e}"))?;

    if !mkswap_res.status.success() {
        return Err("mkswap failed".to_string());
    }

    // 6. swapon
    let swapon_res = ProcessCommand::new("/system/bin/swapon")
        .args(["-p", "32758", "/dev/block/zram0"])
        .output()
        .map_err(|e| format!("swapon failed to start: {e}"))?;

    if !swapon_res.status.success() {
        let fallback = ProcessCommand::new("/system/bin/swapon")
            .arg("/dev/block/zram0")
            .output()
            .map_err(|e| format!("swapon fallback failed to start: {e}"))?;
        if !fallback.status.success() {
            return Err(format!(
                "swapon failed: {}",
                String::from_utf8_lossy(&fallback.stderr).trim()
            ));
        }
    }

    mutate_persisted_state(|state| {
        state.zram_size_mb = size_mb;
    })?;

    Ok(())
}

fn set_zram_algorithm(alg: &str) -> Result<(), String> {
    capture_zram_originals()?;
    let alg = alg.trim();
    if !matches!(alg, "lz4" | "zstd" | "lzo-rle" | "lzo") {
        return Err("unsupported compression algorithm".to_string());
    }

    let current_size_mb = zram_get_disksize_mb();

    let _ = service_control::write("/proc/sys/vm/drop_caches", "3");
    let _ = ProcessCommand::new("/system/bin/swapoff")
        .arg("/dev/block/zram0")
        .output();

    service_control::write("/sys/block/zram0/reset", "1")
        .map_err(|e| format!("zram reset failed: {e}"))?;

    service_control::write("/sys/block/zram0/comp_algorithm", alg)
        .map_err(|e| format!("comp_algorithm failed: {e}"))?;
    if zram_get_algorithm() != alg {
        return Err(format!(
            "comp_algorithm verify failed: requested {alg}, live {}",
            zram_get_algorithm()
        ));
    }

    if current_size_mb > 0 {
        let bytes = (current_size_mb as u64) * 1024 * 1024;
        service_control::write("/sys/block/zram0/disksize", bytes.to_string())
            .map_err(|e| format!("zram disksize restore failed: {e}"))?;
        if zram_get_disksize_mb() != current_size_mb {
            return Err(format!(
                "zram disksize restore verify failed: requested {current_size_mb} MiB, live {} MiB",
                zram_get_disksize_mb()
            ));
        }
        let mkswap = ProcessCommand::new("/system/bin/mkswap")
            .arg("/dev/block/zram0")
            .output()
            .map_err(|e| format!("mkswap failed to start: {e}"))?;
        if !mkswap.status.success() {
            return Err(format!(
                "mkswap failed: {}",
                String::from_utf8_lossy(&mkswap.stderr).trim()
            ));
        }
        let swapon = ProcessCommand::new("/system/bin/swapon")
            .args(["-p", "32758", "/dev/block/zram0"])
            .output()
            .map_err(|e| format!("swapon failed to start: {e}"))?;
        if !swapon.status.success() {
            return Err(format!(
                "swapon failed: {}",
                String::from_utf8_lossy(&swapon.stderr).trim()
            ));
        }
    }

    mutate_persisted_state(|state| {
        state.zram_algorithm = alg.to_string();
    })?;

    Ok(())
}

fn set_zram_swappiness(val: i32) -> Result<(), String> {
    if !(0..=200).contains(&val) {
        return Err("invalid swappiness value (0-200)".to_string());
    }

    service_control::write("/proc/sys/vm/swappiness", val.to_string())
        .map_err(|e| format!("swappiness write failed: {e}"))?;
    if zram_get_swappiness() != val {
        return Err(format!(
            "swappiness verify failed: requested {val}, live {}",
            zram_get_swappiness()
        ));
    }

    mutate_persisted_state(|state| {
        state.zram_swappiness = val;
    })?;

    Ok(())
}

fn compact_zram() -> Result<(), String> {
    service_control::write("/sys/block/zram0/compact", "1")
        .map_err(|e| format!("compact failed: {e}"))?;
    Ok(())
}

// MALI GPU & MEDIATEK GED HELPERS
//
// Dash carries the Arm Immortalis-G925 at mali@48000000, so every devfreq node
// is 48000000.mali rather than the 13000000.mali of the upstream target.
//
// The DVFS ladder is also a different shape. Rodin's ladder was uniformly
// spaced by 26 MHz, so an operating-point index could be computed from a
// frequency. Dash publishes 52 operating points that are nearly, but not
// exactly, 26 MHz apart, and its three lowest entries all report the same
// 338 MHz. An index is therefore always resolved against the ladder the
// driver publishes, never computed from a formula.

// GPU devfreq paths — try the known MT6991/Immortalis-G925 address first,
// then fall back to dynamic discovery by matching the Mali devfreq name.
const DASH_GPU_DEVFREQ_PRIMARY: &str = "/sys/class/devfreq/48000000.mali";
const DASH_GPU_DEVFREQ_MISC_PRIMARY: &str = "/sys/class/misc/mali0/device/devfreq/48000000.mali";
const DASH_GPU_GED_LADDER: &str = "/proc/gpufreqv2/gpu_working_opp_table";

/// Returns the GPU devfreq sysfs path, trying known locations first then
/// scanning /sys/class/devfreq for a Mali device.
fn gpu_devfreq_sysfs_path() -> Option<PathBuf> {
    // Primary known path for MT6991/Immortalis-G925
    let primary = PathBuf::from(DASH_GPU_DEVFREQ_PRIMARY);
    if primary.exists() {
        return Some(primary);
    }
    // Secondary path via misc class
    let misc = PathBuf::from(DASH_GPU_DEVFREQ_MISC_PRIMARY);
    if misc.exists() {
        return Some(misc);
    }
    // Fallback: scan for any Mali devfreq node
    if let Ok(entries) = fs::read_dir("/sys/class/devfreq") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.contains("mali") || name.contains("gpu") {
                let path = entry.path();
                if path.join("available_frequencies").exists() {
                    return Some(path);
                }
            }
        }
    }
    None
}

/// Returns the GPU devfreq misc path, trying known locations first.
fn gpu_devfreq_misc_path() -> Option<PathBuf> {
    let primary = PathBuf::from(DASH_GPU_DEVFREQ_MISC_PRIMARY);
    if primary.exists() {
        return Some(primary);
    }
    // Try to find via misc class
    if let Ok(entries) = fs::read_dir("/sys/class/misc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.contains("mali") {
                let path = entry.path().join("device/devfreq");
                if let Ok(subentries) = fs::read_dir(&path) {
                    for sub in subentries.flatten() {
                        let subname = sub.file_name();
                        let subname = subname.to_string_lossy();
                        if subname.contains("mali") || subname.contains("gpu") {
                            let devfreq_path = sub.path();
                            if devfreq_path.join("available_frequencies").exists() {
                                return Some(devfreq_path);
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// The top of Dash's GPU ladder, in MHz. The device tree's first operating
/// point is 1612000000 Hz, which the driver publishes as 1612 MHz.
const DASH_GPU_TOP_MHZ: i32 = 1612;

/// The bottom of Dash's GPU ladder, in MHz. Three operating points report
/// this frequency, so it is a floor rather than a single step.
const DASH_GPU_FLOOR_MHZ: i32 = 338;

/// The Battery Saver ceiling, in MHz. It names an operating point exactly.
const DASH_GPU_SAVER_CEILING_MHZ: i32 = 598;

/// Dash's GPU operating points, in Hz, highest first, as published by
/// /soc/opp-table0 in the device tree. This is the fallback used when the
/// live driver tables cannot be read; it is never used to derive an index
/// while the driver is publishing its own ladder.
const DASH_GPU_OPP_TABLE_HZ: [u64; 52] = [
    1612000000, 1586000000, 1560000000, 1534000000, 1508000000, 1482000000, 1456000000, 1430000000,
    1404000000, 1378000000, 1352000000, 1326000000, 1300000000, 1274000000, 1248000000, 1222000000,
    1196000000, 1170000000, 1144000000, 1118000000, 1092000000, 1066000000, 1040000000, 1014000000,
    988000000, 962000000, 936000000, 910000000, 884000000, 858000000, 832000000, 806000000,
    780000000, 754000000, 728000000, 702000000, 676000000, 650000000, 624000000, 598000000,
    572000000, 546000000, 520000000, 494000000, 468000000, 442000000, 416000000, 390000000,
    365000000, 338000000, 338000000, 338000000,
];

/// Round a frequency in Hz to the nearest MHz. The ladder's frequencies are
/// not exact multiples of a megahertz, so truncation would report a ladder
/// entry as one megahertz below what the driver actually publishes.
fn gpu_hz_to_mhz(hz: u64) -> i32 {
    ((hz + 500_000) / 1_000_000) as i32
}

/// The GPU's devfreq operating points, in Hz, ascending.
///
/// The devfreq node advertises exactly the frequencies the driver can hold,
/// so a ceiling or floor written to it always names a real operating point.
fn gpu_devfreq_table_hz() -> Vec<u64> {
    let mut table: Vec<u64> = gpu_read("available_frequencies")
        .map(|raw| {
            raw.split_whitespace()
                .filter_map(|part| part.parse::<u64>().ok())
                .filter(|hz| *hz > 0)
                .collect()
        })
        .unwrap_or_default();

    if table.is_empty() {
        table = DASH_GPU_OPP_TABLE_HZ.to_vec();
        table.sort_unstable();
        table.dedup();
    }

    table
}

/// The GPUEB DVFS ladder, in Hz, in the driver's own index order.
///
/// This is the ladder the GED nodes `custom_boost_gpu_freq` and
/// `custom_upbound_gpu_freq` index into. It is not the Mali devfreq table:
/// Dash's devfreq node advertises 50 frequencies while the GED ladder has 52
/// slots, so the same frequency sits at a different index in each. On this
/// device 598 MHz is devfreq index 39 but GED index 49, and 338 MHz is
/// devfreq index 49 but GED index 51.
///
/// The ladder therefore has to come from the driver. There is no safe
/// fallback: the device tree describes the devfreq table, not this one, and
/// an index derived from the wrong table moves the floor to an unrelated
/// frequency.
fn gpu_ged_ladder_hz() -> Option<Vec<u64>> {
    let raw = read_node_text(DASH_GPU_GED_LADDER).ok()?;
    let ladder = parse_gpu_ged_ladder(&raw)?;
    if ladder.is_empty() {
        None
    } else {
        Some(ladder)
    }
}

/// Parse the GPUEB working operating-point table.
///
/// Each line names its own index and frequency, for example
/// `[07] freq: 1430000000, volt: 823000, vsram: 750000`. The frequency unit
/// differs between driver revisions, so the value is normalised to hertz.
fn parse_gpu_ged_ladder(raw: &str) -> Option<Vec<u64>> {
    let mut ladder = Vec::new();

    for line in raw.lines() {
        let Some((_, tail)) = line.split_once("freq:") else {
            continue;
        };
        let Some(value) = tail
            .split(|c: char| !c.is_ascii_digit())
            .find(|part| !part.is_empty())
        else {
            continue;
        };
        let Ok(raw) = value.parse::<u64>() else {
            continue;
        };
        let hz = match raw {
            0 => continue,
            hz if hz > 10_000_000 => hz,
            hz if hz > 10_000 => hz * 1_000,
            hz => hz * 1_000_000,
        };
        ladder.push(hz);
    }

    if ladder.is_empty() {
        None
    } else {
        Some(ladder)
    }
}

/// The operating point that publishes a floor.
///
/// A floor names the slowest step the GPU may still run at. The index is the
/// ladder position of that step, which for Dash's three equal 338 MHz entries
/// is the last of them.
fn gpu_ged_index_for_floor(hz: u64, ladder: &[u64]) -> Option<u32> {
    ladder
        .iter()
        .rposition(|entry| *entry >= hz)
        .map(|i| i as u32)
}

/// The operating point that publishes a ceiling.
///
/// A ceiling names the fastest step the GPU may still reach.
fn gpu_ged_index_for_ceiling(hz: u64, ladder: &[u64]) -> Option<u32> {
    ladder
        .iter()
        .position(|entry| *entry <= hz)
        .map(|i| i as u32)
}

/// The fastest operating point at or below `hz` that the devfreq node
/// publishes, in hertz.
fn gpu_devfreq_ceiling_hz(hz: u64) -> Option<u64> {
    gpu_devfreq_table_hz()
        .into_iter()
        .filter(|entry| *entry <= hz)
        .max()
}

/// The slowest operating point at or above `hz` that the devfreq node
/// publishes, in hertz.
fn gpu_devfreq_floor_hz(hz: u64) -> Option<u64> {
    gpu_devfreq_table_hz()
        .into_iter()
        .filter(|entry| *entry >= hz)
        .min()
}

fn gpu_read_raw(path: &str) -> Option<String> {
    use std::io::Read;
    let mut f = fs::File::open(path).ok()?;
    let mut buf = [0u8; 256];
    let n = f.read(&mut buf).ok()?;
    if n == 0 {
        return None;
    }
    String::from_utf8(buf[..n].to_vec()).ok()
}

fn gpu_get_loading() -> i32 {
    if let Some(s) = gpu_read_raw("/sys/kernel/ged/hal/gpu_utilization")
        && let Some(first) = s.split_whitespace().next()
        && let Ok(val) = first.parse::<i32>()
    {
        return val.clamp(0, 100);
    }
    gpu_read_raw("/sys/module/ged/parameters/gpu_loading")
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn gpu_get_cur_opp_index() -> i32 {
    gpu_read_raw("/sys/kernel/ged/hal/current_freqency")
        .and_then(|value| {
            value
                .split_whitespace()
                .next()
                .and_then(|part| part.parse::<i32>().ok())
        })
        .unwrap_or(40)
}

fn gpu_get_lowest_opp_index() -> i32 {
    gpu_read_raw("/sys/kernel/ged/hal/total_gpu_freq_level_count")
        .and_then(|value| {
            value
                .split_whitespace()
                .next()
                .and_then(|part| part.parse::<i32>().ok())
        })
        .map(|count| count.saturating_sub(1))
        .or_else(|| {
            gpu_read("available_frequencies")
                .map(|value| value.split_whitespace().count().saturating_sub(1) as i32)
        })
        .unwrap_or(DASH_GPU_OPP_TABLE_HZ.len() as i32 - 1)
        .clamp(0, 255)
}

fn gaming_dynamic_target_opp(load: i32, current_opp: i32, lowest_opp: i32) -> i32 {
    let load = load.clamp(0, 100);
    let current_opp = current_opp.clamp(0, lowest_opp);

    if load >= 85 {
        0
    } else if load >= 70 {
        current_opp.saturating_sub(8)
    } else if load >= 55 {
        current_opp.saturating_sub(4)
    } else if load >= 40 {
        current_opp.saturating_sub(2)
    } else if load <= 10 {
        lowest_opp
    } else if load <= 20 {
        (current_opp + 8).min(lowest_opp)
    } else if load <= 30 {
        (current_opp + 4).min(lowest_opp)
    } else {
        current_opp
    }
}

fn parse_ged_current_frequency_mhz(raw: &str) -> Option<i32> {
    let value = raw
        .split_whitespace()
        .filter_map(|part| part.parse::<i64>().ok())
        .next_back()?;

    if value <= 0 {
        None
    } else if value > 10_000_000 {
        Some((value / 1_000_000) as i32)
    } else if value > 10_000 {
        // Dash's ladder reports kilohertz, for example `51 338000`.
        Some((value / 1_000) as i32)
    } else {
        Some(value as i32)
    }
}

fn gpu_get_cur_freq_mhz() -> i32 {
    // MediaTek GED reports the active OPP as an index and a frequency, for
    // example `51 338000`. The generic devfreq node can expose a deep-idle
    // clock instead, which is useful for power debugging but not the live OPP
    // selected by GED.
    if let Some(mhz) = gpu_read_raw("/sys/kernel/ged/hal/current_freqency")
        .as_deref()
        .and_then(parse_ged_current_frequency_mhz)
    {
        return mhz;
    }

    gpu_read("cur_freq")
        .and_then(|s| s.trim().parse::<i64>().ok())
        .filter(|hz| *hz > 0)
        .map(|hz| gpu_hz_to_mhz(hz as u64))
        .unwrap_or(0)
}

fn gpu_get_min_freq_mhz() -> i32 {
    gpu_read_devfreq("min_freq")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(gpu_hz_to_mhz)
        .unwrap_or(DASH_GPU_FLOOR_MHZ)
}

fn gpu_get_max_freq_mhz() -> i32 {
    gpu_read_devfreq("max_freq")
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(gpu_hz_to_mhz)
        .unwrap_or(DASH_GPU_TOP_MHZ)
}

fn gpu_get_governor() -> String {
    gpu_read_devfreq("governor")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "simple_ondemand".to_string())
}

fn gpu_get_ged_master_flag() -> i32 {
    read_node_text("/sys/module/ged/parameters/ged_boost_enable")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
}

fn gpu_flag(path: &str) -> i32 {
    read_node_text(path)
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(-1)
}

fn gpu_get_ged_boost() -> i32 {
    if gpu_get_ged_master_flag() == 1
        && gpu_flag("/sys/module/ged/parameters/boost_gpu_enable") == 1
        && gpu_flag("/sys/module/ged/parameters/ged_smart_boost") == 1
    {
        1
    } else {
        0
    }
}

fn gpu_boost_pipeline_matches(enabled: bool) -> bool {
    let expected = if enabled { 1 } else { 0 };
    gpu_get_ged_master_flag() == expected
        && gpu_flag("/sys/module/ged/parameters/boost_gpu_enable") == expected
        && gpu_flag("/sys/module/ged/parameters/ged_smart_boost") == expected
}

fn gpu_get_thermal_state() -> i32 {
    gpu_cooling_device_path()
        .and_then(|path| read_node_text(path).ok())
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(-1)
}

fn gpu_get_dvfs_enabled() -> i32 {
    read_node_text("/sys/module/ged/parameters/gpu_dvfs_enable")
        .ok()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(-1)
}

fn gpu_get_uncap_active() -> i32 {
    let top = gpu_hz_to_mhz(gpu_top_hz());
    if gpu_get_min_freq_mhz() == top
        && gpu_get_max_freq_mhz() == top
        && gpu_get_cur_freq_mhz() == top
        && gpu_get_governor() == "performance"
        && gpu_get_dvfs_enabled() == 0
        && gpu_get_power_policy() == "always_on"
    {
        1
    } else {
        0
    }
}

fn gpu_profile_verified(profile: i32) -> bool {
    let min = gpu_get_min_freq_mhz();
    let max = gpu_get_max_freq_mhz();
    let governor = gpu_get_governor();
    let dvfs = gpu_get_dvfs_enabled();
    let power_policy = gpu_get_power_policy();
    let top = gpu_hz_to_mhz(gpu_top_hz());
    let floor = gpu_hz_to_mhz(gpu_floor_hz());
    let saver = gpu_hz_to_mhz(gpu_saver_ceiling_hz());

    match profile {
        3 => {
            min == top
                && max == top
                && gpu_get_cur_freq_mhz() == top
                && governor == "performance"
                && gpu_boost_pipeline_matches(true)
                && dvfs == 0
                && power_policy == "always_on"
        }
        1 => {
            min == floor
                && max == top
                && governor == "simple_ondemand"
                && gpu_boost_pipeline_matches(true)
                && dvfs == 1
                && power_policy == "always_on"
        }
        2 => {
            min == floor
                && max == saver
                && governor == "powersave"
                && gpu_boost_pipeline_matches(false)
                && dvfs == 1
                && power_policy == "coarse_demand"
        }
        _ => {
            governor == "dummy"
                && gpu_boost_pipeline_matches(false)
                && dvfs == 1
                && power_policy == "coarse_demand"
        }
    }
}

fn gpu_profile_configured(profile: i32) -> bool {
    let min = gpu_get_min_freq_mhz();
    let max = gpu_get_max_freq_mhz();
    let governor = gpu_get_governor();
    let dvfs = gpu_get_dvfs_enabled();
    let power_policy = gpu_get_power_policy();
    let top = gpu_hz_to_mhz(gpu_top_hz());
    let floor = gpu_hz_to_mhz(gpu_floor_hz());
    let saver = gpu_hz_to_mhz(gpu_saver_ceiling_hz());

    match profile {
        3 => {
            min == top
                && max == top
                && governor == "performance"
                && gpu_boost_pipeline_matches(true)
                // DVFS is only frozen once the GPU actually reaches the
                // target. When a vendor ceiling holds the GPU below it, the
                // clock can never be reached, and freezing DVFS would lock the
                // GPU at a speed the platform has already ruled out.
                && (dvfs == 0 || gpu_profile_capped(3).is_some())
                && power_policy == "always_on"
        }
        1 => {
            min == floor
                && (max == top || (gpu_profile_capped(1).is_some() && (floor..top).contains(&max)))
                && governor == "simple_ondemand"
                && gpu_boost_pipeline_matches(true)
                && dvfs == 1
                && power_policy == "always_on"
        }
        2 => {
            min == floor
                && (max == saver || (gpu_profile_capped(2).is_some() && max < saver))
                && governor == "powersave"
                && gpu_boost_pipeline_matches(false)
                && dvfs == 1
                && power_policy == "coarse_demand"
        }
        _ => {
            governor == "dummy"
                && gpu_boost_pipeline_matches(false)
                && dvfs == 1
                && power_policy == "coarse_demand"
        }
    }
}

/// The service that holds the GPU below the target a profile asked for.
///
/// A ceiling published by the vendor's thermal or power service is not a
/// failed request: the daemon's own writes landed, and the platform then
/// decided the GPU must run slower. Reporting that as a failure makes a
/// profile that is armed look broken, and makes the per-app path fall back
/// to the global profile for no reason.
///
/// The ladder is ordered fastest first, so a vendor ceiling with a larger
/// index than the target is a limit below the target.
fn gpu_vendor_ceiling_below(target_hz: u64) -> Option<String> {
    let limits = diagnostics::gpu_vendor_limits();

    // The thermal framework publishes the effective ceiling directly, in
    // hertz, which is simpler than reading an index out of the status dump
    // and mapping it through the ladder. The dump is still read, because it
    // names the service that set the ceiling.
    if let Some(ceiling) = diagnostics::gpu_thermal_ceiling_hz(gpu_floor_hz())
        && ceiling < target_hz
    {
        return Some(limits.ceiling_name().to_string());
    }

    let ceiling = limits.ceiling_index?;
    let ladder = gpu_ged_ladder_hz()?;
    // Without the ladder the index cannot be compared, so nothing is claimed.
    let target_index = gpu_ged_index_for_ceiling(target_hz, &ladder)?;
    if vendor_ceiling_caps_target(ceiling, target_index as i32) {
        Some(limits.ceiling_name().to_string())
    } else {
        None
    }
}

/// Whether a vendor ceiling holds the GPU below a target.
///
/// The ladder is ordered fastest first, so a larger index is a lower clock.
fn vendor_ceiling_caps_target(ceiling_index: i32, target_index: i32) -> bool {
    ceiling_index > target_index
}

/// The vendor service holding this profile's target, if any.
fn gpu_profile_capped(profile: i32) -> Option<String> {
    gpu_vendor_ceiling_below(gpu_profile_target_hz(profile))
}

/// The target a profile asks the GPU to reach.
fn gpu_profile_target_hz(profile: i32) -> u64 {
    match profile {
        2 => gpu_saver_ceiling_hz(),
        _ => gpu_top_hz(),
    }
}

fn set_gpu_min_freq(mhz: i32) -> Result<(), String> {
    if !(DASH_GPU_FLOOR_MHZ..=DASH_GPU_TOP_MHZ).contains(&mhz) {
        return Err(format!(
            "GPU minimum frequency must be {DASH_GPU_FLOOR_MHZ}-{DASH_GPU_TOP_MHZ} MHz"
        ));
    }

    // The request is resolved against the ladder so the published floor is
    // always an operating point the driver actually holds.
    let request_hz = (mhz as u64) * 1_000_000;
    let Some(hz) = gpu_devfreq_floor_hz(request_hz) else {
        return Err(format!(
            "GPU ladder has no operating point at or above {mhz} MHz"
        ));
    };
    let Some(ladder) = gpu_ged_ladder_hz() else {
        return Err(format!(
            "GPU ladder is unavailable at {DASH_GPU_GED_LADDER}"
        ));
    };
    let Some(opp_boost) = gpu_ged_index_for_floor(hz, &ladder) else {
        return Err(format!(
            "GPU ladder has no operating point at or above {mhz} MHz"
        ));
    };

    let _ = service_control::write(
        "/sys/kernel/ged/hal/custom_boost_gpu_freq",
        opp_boost.to_string(),
    );
    gpu_write_devfreq("min_freq", &hz.to_string())?;
    let khz = hz / 1_000;
    let _ = service_control::write(
        "/sys/module/ged/parameters/gpu_cust_boost_freq",
        khz.to_string(),
    );

    let resolved = gpu_hz_to_mhz(hz);
    let live = gpu_get_min_freq_mhz();
    // The vendor may run the floor above what was asked for. Accept the
    // higher floor, but never one above the top or below the request.
    if !(mhz..=DASH_GPU_TOP_MHZ).contains(&live) {
        return Err(format!(
            "GPU minimum frequency verify failed: requested {mhz} MHz, live {live} MHz"
        ));
    }
    if live != resolved {
        diagnostics::record(
            diagnostics::AREA_GPU,
            "warn",
            "min_freq.clamped",
            &format!("requested {resolved} MHz, accepted {live} MHz"),
        );
    }
    mutate_persisted_state(|state| {
        state.gpu_min_freq_mhz = live;
        if live < DASH_GPU_TOP_MHZ {
            state.gpu_uncap = 0;
        }
    })?;
    Ok(())
}

fn set_gpu_max_freq(mhz: i32) -> Result<(), String> {
    if !(DASH_GPU_FLOOR_MHZ..=DASH_GPU_TOP_MHZ).contains(&mhz) {
        return Err(format!(
            "GPU maximum frequency must be {DASH_GPU_FLOOR_MHZ}-{DASH_GPU_TOP_MHZ} MHz"
        ));
    }

    let request_hz = (mhz as u64) * 1_000_000;
    let Some(hz) = gpu_devfreq_ceiling_hz(request_hz) else {
        return Err(format!(
            "GPU ladder has no operating point at or below {mhz} MHz"
        ));
    };
    let Some(ladder) = gpu_ged_ladder_hz() else {
        return Err(format!(
            "GPU ladder is unavailable at {DASH_GPU_GED_LADDER}"
        ));
    };
    let Some(opp_upbound) = gpu_ged_index_for_ceiling(hz, &ladder) else {
        return Err(format!(
            "GPU ladder has no operating point at or below {mhz} MHz"
        ));
    };

    let _ = service_control::write(
        "/sys/kernel/ged/hal/custom_upbound_gpu_freq",
        opp_upbound.to_string(),
    );
    gpu_write_devfreq("max_freq", &hz.to_string())?;
    let _ = service_control::write(
        "/sys/module/ged/parameters/gpu_cust_upbound_freq",
        (hz / 1_000).to_string(),
    );

    let resolved = gpu_hz_to_mhz(hz);
    let live = gpu_get_max_freq_mhz();
    // The vendor thermal service may keep the ceiling below what was asked
    // for. Accept the lower ceiling, but never one below the floor.
    if !(DASH_GPU_FLOOR_MHZ..=mhz).contains(&live) {
        return Err(format!(
            "GPU maximum frequency verify failed: requested {mhz} MHz, live {live} MHz"
        ));
    }
    if live != resolved {
        diagnostics::record(
            diagnostics::AREA_GPU,
            "warn",
            "max_freq.clamped",
            &format!("requested {resolved} MHz, accepted {live} MHz"),
        );
    }
    mutate_persisted_state(|state| {
        state.gpu_max_freq_mhz = live;
        if live < DASH_GPU_TOP_MHZ {
            state.gpu_uncap = 0;
        }
    })?;
    Ok(())
}

/// The GPU operating points the driver publishes, in megahertz.
///
/// The GED working OPP table is the authority on MediaTek silicon: every
/// bound the daemon writes is resolved as an index into it. Duplicate steps
/// are folded so the per-app picker offers each clock once.
fn gpu_available_frequencies_mhz() -> Vec<u32> {
    let Some(ladder) = gpu_ged_ladder_hz() else {
        return Vec::new();
    };
    let mut entries: Vec<u32> = ladder
        .into_iter()
        .map(|hz| gpu_hz_to_mhz(hz) as u32)
        .collect();
    entries.sort_unstable();
    entries.dedup();
    entries
}

/// Apply a per-app GPU operating-point range without touching preferences.
///
/// The per-app profile borrows the GPU: the ladder floor and ceiling are
/// pinned and the devfreq window is narrowed, but the persisted global
/// preferences stay untouched, so releasing the profile restores them. The
/// ceiling is published before the floor so the driver never sees a window
/// it would consider inverted.
fn apply_gpu_range_borrowed(min_mhz: i32, max_mhz: i32) -> Result<(), String> {
    if !(DASH_GPU_FLOOR_MHZ..=DASH_GPU_TOP_MHZ).contains(&min_mhz)
        || !(DASH_GPU_FLOOR_MHZ..=DASH_GPU_TOP_MHZ).contains(&max_mhz)
        || min_mhz > max_mhz
    {
        return Err(format!(
            "GPU range must be {DASH_GPU_FLOOR_MHZ}-{DASH_GPU_TOP_MHZ} MHz and ordered"
        ));
    }
    // A vendor power policy that would contest the window is disarmed first,
    // exactly as any non-saver GPU profile does.
    disable_eb_dvfs_policy()?;
    clear_gpu_cooling_cap();
    let _ = ensure_gpu_thermal_mode();

    let max_hz = gpu_devfreq_ceiling_hz(max_mhz as u64 * 1_000_000).ok_or(format!(
        "GPU ladder has no operating point at or below {max_mhz} MHz"
    ))?;
    let min_hz = gpu_devfreq_floor_hz(min_mhz as u64 * 1_000_000).ok_or(format!(
        "GPU ladder has no operating point at or above {min_mhz} MHz"
    ))?;
    gpu_write_devfreq("max_freq", &max_hz.to_string())?;
    gpu_write_devfreq("min_freq", &min_hz.to_string())?;
    write_gpu_bounds(min_hz, max_hz)?;
    Ok(())
}

/// Whether the devfreq window still publishes the requested range.
///
/// The vendor thermal service may narrow the window from above, which the
/// clamp tolerance of the apply path already accepts; only a floor that
/// slipped, or a window the vendor moved outside the request, counts as
/// drift and is written again.
fn gpu_range_configured(min_mhz: i32, max_mhz: i32) -> bool {
    let live_min = gpu_get_min_freq_mhz();
    let live_max = gpu_get_max_freq_mhz();
    live_min >= min_mhz && live_max <= max_mhz && live_max >= min_mhz
}

fn set_gpu_ged_boost(enable: bool) -> Result<(), String> {
    let active_profile = PERFORMANCE_STATE.load(Ordering::Acquire);
    let required = profile_uses_ged_boost(active_profile);
    if enable != required {
        return Err(format!(
            "GED boost is controlled by GPU profile {active_profile}: expected {}",
            if required { "on" } else { "off" }
        ));
    }

    let val = if enable { "1" } else { "0" };
    for path in [
        "/sys/module/ged/parameters/ged_boost_enable",
        "/sys/module/ged/parameters/boost_gpu_enable",
        "/sys/module/ged/parameters/ged_smart_boost",
    ] {
        let actual = write_verified(Path::new(path), val)?;
        if actual != val {
            return Err(format!(
                "GED boost verify {path}: expected {val}, live {actual}"
            ));
        }
    }
    if !gpu_boost_pipeline_matches(enable) {
        return Err("GED boost pipeline did not retain the requested state".into());
    }
    mutate_persisted_state(|state| {
        state.gpu_ged_boost = if enable { 1 } else { 0 };
    })?;
    Ok(())
}

fn set_gpu_uncap(enable: bool) -> Result<(), String> {
    let mut beast_locked = true;

    if enable {
        clear_gpu_cooling_cap();
        beast_locked = settle_beast_gpu_lock(60, Duration::from_millis(25));
    } else {
        service_control::write("/sys/class/misc/mali0/device/power_policy", "coarse_demand")
            .map_err(|error| format!("GPU power policy write failed: {error}"))?;
        let _ = service_control::write("/sys/kernel/ged/hal/gpu_boost_level", "0");
        let floor = gpu_floor_hz();
        let top = gpu_top_hz();
        let _ = write_gpu_bounds(floor, top);
        gpu_write_devfreq("min_freq", &floor.to_string())?;
        gpu_write_devfreq("max_freq", &top.to_string())?;
        let _ = service_control::write("/sys/module/ged/parameters/gpu_dvfs_enable", "1");
        let _ = service_control::write("/sys/module/ged/parameters/ged_boost_enable", "0");
        let _ = service_control::write("/sys/module/ged/parameters/boost_gpu_enable", "0");
        let _ = service_control::write("/sys/module/ged/parameters/ged_smart_boost", "0");
        gpu_write_devfreq("governor", "simple_ondemand")?;
        let floor_mhz = gpu_hz_to_mhz(floor);
        let top_mhz = gpu_hz_to_mhz(top);
        let live_min = gpu_get_min_freq_mhz();
        let live_max = gpu_get_max_freq_mhz();
        // Frequency limits may come back clamped by the vendor thermal
        // service. The reset still holds when both ends are inside the
        // operating range: the floor not above the top, the ceiling not below
        // the floor.
        if !(floor_mhz..=DASH_GPU_TOP_MHZ).contains(&live_min)
            || !(DASH_GPU_FLOOR_MHZ..=top_mhz).contains(&live_max)
            || gpu_get_governor() != "simple_ondemand"
            || gpu_get_power_policy() != "coarse_demand"
            || gpu_get_dvfs_enabled() != 1
            || !gpu_boost_pipeline_matches(false)
        {
            return Err("GPU dynamic-state reset did not verify".into());
        }
    }
    mutate_persisted_state(|state| {
        state.gpu_uncap = if enable { 1 } else { 0 };
        if enable {
            state.gpu_min_freq_mhz = gpu_hz_to_mhz(gpu_top_hz());
            state.gpu_max_freq_mhz = gpu_hz_to_mhz(gpu_top_hz());
            state.gpu_ged_boost = 1;
            state.gpu_power_policy = "always_on".to_string();
            state.gpu = "performance".to_string();
            state.gpu_governor = "performance".to_string();
        } else {
            state.gpu_min_freq_mhz = gpu_get_min_freq_mhz();
            state.gpu_max_freq_mhz = gpu_get_max_freq_mhz();
            state.gpu_ged_boost = 0;
            state.gpu_power_policy = "coarse_demand".to_string();
            state.gpu = "simple_ondemand".to_string();
            state.gpu_governor = "simple_ondemand".to_string();
        }
    })?;

    if enable && !beast_locked {
        // Armed, not locked: the GPU was idle, so the top operating point
        // could not be confirmed. The state is written and the background
        // guard locks it as soon as the GPU becomes active. The message is
        // informational, so it is reported through the diagnostics history
        // rather than as a failed command.
        diagnostics::record(
            diagnostics::AREA_GPU,
            "warn",
            "uncap.armed",
            "Beast OPP 0 is armed and will lock when the GPU becomes active",
        );
    }
    Ok(())
}

fn gpu_get_power_policy() -> String {
    read_node_text("/sys/class/misc/mali0/device/power_policy")
        .ok()
        .map(|s| {
            if s.contains("[always_on]") {
                "always_on".to_string()
            } else if s.contains("[coarse_demand]") {
                "coarse_demand".to_string()
            } else {
                s.trim().to_string()
            }
        })
        .unwrap_or_else(|| {
            persisted_state()
                .lock()
                .ok()
                .map(|s| s.gpu_power_policy.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "coarse_demand".to_string())
        })
}

fn set_gpu_power_policy(policy: &str) -> Result<(), String> {
    let valid = match policy.trim() {
        "always_on" | "1" => "always_on",
        _ => "coarse_demand",
    };
    service_control::write("/sys/class/misc/mali0/device/power_policy", valid)
        .map_err(|error| format!("GPU power policy write failed: {error}"))?;
    if gpu_get_power_policy() != valid {
        return Err(format!(
            "GPU power policy verify failed: requested {valid}, live {}",
            gpu_get_power_policy()
        ));
    }
    mutate_persisted_state(|state| {
        state.gpu_power_policy = valid.to_string();
    })?;
    Ok(())
}

fn snapshot_persistence_fields() -> Vec<String> {
    let state = persisted_state()
        .lock()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();

    let cpu0_drift = drift_status(&state.cpu0, &policy_governor(0));
    let cpu4_drift = drift_status(&state.cpu4, &policy_governor(4));
    let cpu7_drift = drift_status(&state.cpu7, &policy_governor(7));
    let desired_gpu_governor = if !state.gpu_governor.is_empty() {
        state.gpu_governor.as_str()
    } else {
        state.gpu.as_str()
    };
    let gpu_drift = drift_status(desired_gpu_governor, &gpu_governor());
    let io_drift = drift_status(&state.io, &io_scheduler());
    let cpu_live_min0 = get_cpu_cluster_live_min_freq(0);
    let cpu_live_max0 = get_cpu_cluster_live_max_freq(0);
    let cpu_live_min4 = get_cpu_cluster_live_min_freq(4);
    let cpu_live_max4 = get_cpu_cluster_live_max_freq(4);
    let cpu_live_min7 = get_cpu_cluster_live_min_freq(7);
    let cpu_live_max7 = get_cpu_cluster_live_max_freq(7);
    let cpu_freq_drift0 = cpu_frequency_drift_status(
        state.cpu_min_freq0,
        state.cpu_max_freq0,
        cpu_live_min0,
        cpu_live_max0,
    );
    let cpu_freq_drift4 = cpu_frequency_drift_status(
        state.cpu_min_freq4,
        state.cpu_max_freq4,
        cpu_live_min4,
        cpu_live_max4,
    );
    let cpu_freq_drift7 = cpu_frequency_drift_status(
        state.cpu_min_freq7,
        state.cpu_max_freq7,
        cpu_live_min7,
        cpu_live_max7,
    );
    let cpu_thermal_mode = read_mi_thermal_config_mode().unwrap_or(-1);
    let cpu_thermal_unrestricted = i32::from(
        persisted_cpu_ranges_active(&state) && cpu_thermal_mode == MI_THERMAL_NO_LIMITS_MODE,
    );

    let zram_stat = zram_get_mm_stat();
    let zram_disk_mb = zram_get_disksize_mb();
    let zram_swappiness = zram_get_swappiness();
    let zram_alg = zram_get_algorithm();

    vec![
        "phase=16".to_string(),
        format!("expert_gamut={}", state.expert_gamut),
        format!("expert_1={}", state.expert[0]),
        format!("expert_2={}", state.expert[1]),
        format!("expert_3={}", state.expert[2]),
        format!("expert_4={}", state.expert[3]),
        format!("expert_5={}", state.expert[4]),
        format!("expert_6={}", state.expert[5]),
        format!("expert_7={}", state.expert[6]),
        format!("expert_8={}", state.expert[7]),
        format!(
            "perf_supported={}",
            PERFORMANCE_PROFILE_SUPPORTED.load(Ordering::Acquire)
        ),
        format!(
            "perf_verified={}",
            PERFORMANCE_PROFILE_VERIFIED.load(Ordering::Acquire)
        ),
        format!(
            "perf_verify_ok={}",
            PERFORMANCE_PROFILE_OK.load(Ordering::Acquire)
        ),
        format!(
            "gpu_profile_cpu_isolated={}",
            state.gpu_profile_cpu_isolated
        ),
        format!("cpu_drift0={cpu0_drift}"),
        format!("cpu_drift4={cpu4_drift}"),
        format!("cpu_drift7={cpu7_drift}"),
        format!("gpu_drift={gpu_drift}"),
        format!("io_drift={io_drift}"),
        format!("display_width={}", DISPLAY_WIDTH.load(Ordering::Acquire)),
        format!("display_height={}", DISPLAY_HEIGHT.load(Ordering::Acquire)),
        format!(
            "display_density={}",
            DISPLAY_DENSITY.load(Ordering::Acquire)
        ),
        format!(
            "display_native_density={}",
            DISPLAY_NATIVE_DENSITY.load(Ordering::Acquire)
        ),
        format!("display_hz_x10={}", DISPLAY_HZ_X10.load(Ordering::Acquire)),
        format!(
            "display_max_hz_x10={}",
            DISPLAY_MAX_HZ_X10.load(Ordering::Acquire)
        ),
        format!(
            "persistence_loaded={}",
            PERSISTENCE_LOADED.load(Ordering::Acquire)
        ),
        format!(
            "sunlight_saved={}",
            if state.brightness_prev >= 1 { 1 } else { 0 }
        ),
        format!("display_ack={}", DISPLAY_APPLY_ACK.load(Ordering::Acquire)),
        format!("touch_ack={}", TOUCH_APPLY_ACK.load(Ordering::Acquire)),
        format!("cpu_manual={}", state.cpu_manual),
        format!("cpu_saved_mask={}", state.cpu_online_mask | 0x01),
        format!("cpu_write_ack={}", CPU_WRITE_ACK.load(Ordering::Acquire)),
        format!(
            "core_ctl_nodes={}",
            CORE_CTL_NODE_COUNT.load(Ordering::Acquire)
        ),
        format!(
            "runtime_keepalive_ack={}",
            KEEPALIVE_APPLY_ACK.load(Ordering::Acquire)
        ),
        format!(
            "runtime_keepalive_count={}",
            KEEPALIVE_APPLY_COUNT.load(Ordering::Acquire)
        ),
        format!("zram_size={zram_disk_mb}"),
        format!("zram_orig={}", zram_stat.orig_data_mb),
        format!("zram_compr={}", zram_stat.compr_data_mb),
        format!("zram_used={}", zram_stat.mem_used_mb),
        format!("zram_swappiness={zram_swappiness}"),
        format!("zram_alg={zram_alg}"),
        format!("gpu_load={}", gpu_get_loading()),
        format!("gpu_cur_freq={}", gpu_get_cur_freq_mhz()),
        format!("gpu_min_freq={}", gpu_get_min_freq_mhz()),
        format!("gpu_max_freq={}", gpu_get_max_freq_mhz()),
        format!("gpu_gov={}", gpu_get_governor()),
        format!("gpu_ged_boost={}", gpu_get_ged_boost()),
        format!("gpu_thermal_state={}", gpu_get_thermal_state()),
        format!("gpu_uncap_active={}", gpu_get_uncap_active()),
        format!(
            "gpu_power_policy={}",
            if gpu_get_power_policy() == "always_on" {
                1
            } else {
                0
            }
        ),
        format!("gpu_power_policy_str={}", gpu_get_power_policy()),
        format!("cpu_min0={}", state.cpu_min_freq0),
        format!("cpu_max0={}", state.cpu_max_freq0),
        format!("cpu_min4={}", state.cpu_min_freq4),
        format!("cpu_max4={}", state.cpu_max_freq4),
        format!("cpu_min7={}", state.cpu_min_freq7),
        format!("cpu_max7={}", state.cpu_max_freq7),
        format!("cpu_live_min0={cpu_live_min0}"),
        format!("cpu_live_max0={cpu_live_max0}"),
        format!("cpu_live_min4={cpu_live_min4}"),
        format!("cpu_live_max4={cpu_live_max4}"),
        format!("cpu_live_min7={cpu_live_min7}"),
        format!("cpu_live_max7={cpu_live_max7}"),
        format!(
            "cpu_freq_ack={}",
            CPU_FREQ_WRITE_ACK.load(Ordering::Acquire)
        ),
        format!("cpu_freq_drift0={cpu_freq_drift0}"),
        format!("cpu_freq_drift4={cpu_freq_drift4}"),
        format!("cpu_freq_drift7={cpu_freq_drift7}"),
        format!("cpu_thermal_mode={cpu_thermal_mode}"),
        format!("cpu_thermal_mode_prev={}", state.cpu_thermal_mode_prev),
        format!("cpu_thermal_unrestricted={cpu_thermal_unrestricted}"),
        format!(
            "cpu_thermal_mode_ack={}",
            CPU_THERMAL_MODE_ACK.load(Ordering::Acquire)
        ),
        format!("cpu_avail0={}", cpu_frequency_table_csv(0)),
        format!("cpu_avail4={}", cpu_frequency_table_csv(4)),
        format!("cpu_avail7={}", cpu_frequency_table_csv(7)),
        format!(
            "touch_sustained_rate={}",
            TOUCH_SUSTAINED_RATE.load(Ordering::Acquire)
        ),
        format!(
            "touch_instant_rate={}",
            TOUCH_INSTANT_RATE.load(Ordering::Acquire)
        ),
        format!("touch_panel={}", TOUCH_PANEL.load(Ordering::Acquire)),
        format!(
            "touch_control_path={}",
            TOUCH_CONTROL_PATH.load(Ordering::Acquire)
        ),
        format!(
            "touch_measured_rate_x10={}",
            touch_resampler::measured_hz_x10()
        ),
        format!(
            "touch_source_rate_x10={}",
            touch_resampler::source_measured_hz_x10()
        ),
        format!(
            "touch_measurement_active={}",
            touch_resampler::measurement_active()
        ),
        format!("touch_resampler_ready={}", touch_resampler::ready_hz()),
        format!(
            "touch_resampler_path={}",
            touch_resampler::attachment_path()
        ),
        format!("touch_resampler_error={}", touch_resampler::last_error()),
        format!(
            "touch_physical_frames={}",
            touch_resampler::physical_frames()
        ),
        format!(
            "touch_injected_frames={}",
            touch_resampler::injected_frames()
        ),
    ]
}

// ---------------------------------------------------------------------------
// Power statistics for the status notification: deep sleep and battery drain.
//
// Deep sleep is the boottime-minus-monotonic gap. CLOCK_BOOTTIME advances
// through suspend, CLOCK_MONOTONIC does not, so their difference is exactly
// the time the kernel spent suspended — the same number Android reports as
// elapsedRealtime() minus uptimeMillis(), without needing the framework.
//
// Drain is derived from a ring of battery capacity samples that snapshot()
// folds in. The slope only spans a run where the level never rises, so a
// charging session splits the history and the reported rate stays a
// discharge rate.
// ---------------------------------------------------------------------------

static DRAIN_SAMPLES: Mutex<VecDeque<(u64, i32)>> = Mutex::new(VecDeque::new());

const DRAIN_MIN_SPAN_MS: u64 = 600_000;
const DRAIN_MAX_WINDOW_MS: u64 = 7_200_000;

fn boottime_ms() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Only a bad clock id fails, and both ids are compile-time constants.
    if unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) } != 0 {
        return 0;
    }
    (ts.tv_sec as u64)
        .saturating_mul(1_000)
        .saturating_add((ts.tv_nsec as u64) / 1_000_000)
}

fn deep_sleep_totals() -> (u64, i32) {
    let mut boot = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let mut mono = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    let ok = unsafe {
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut boot) == 0
            && libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut mono) == 0
    };
    if !ok {
        return (0, -1);
    }
    let boottime_ms =
        (boot.tv_sec as u64).saturating_mul(1_000) + (boot.tv_nsec as u64) / 1_000_000;
    let monotonic_ms =
        (mono.tv_sec as u64).saturating_mul(1_000) + (mono.tv_nsec as u64) / 1_000_000;
    let deep_sleep_ms = boottime_ms.saturating_sub(monotonic_ms);
    let percent = if boottime_ms > 0 {
        (deep_sleep_ms as f64 * 100.0 / boottime_ms as f64).round() as i32
    } else {
        0
    };
    (deep_sleep_ms, percent.clamp(0, 100))
}

/// Records one capacity sample, debounced to at most one per minute so an
/// aggressively polled snapshot cannot grow the ring without bound.
fn fold_drain_sample(level: i32) {
    if !(0..=100).contains(&level) {
        return;
    }
    let now = boottime_ms();
    if now == 0 {
        return;
    }
    let mut samples = DRAIN_SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&(last_ms, last_level)) = samples.back() {
        if now <= last_ms || now - last_ms < 60_000 {
            return;
        }
        // Equal levels only extend time; push them so a long flat period
        // still counts toward the span of the current run.
        if level != last_level || now - last_ms >= DRAIN_MIN_SPAN_MS {
            samples.push_back((now, level));
        }
    } else {
        samples.push_back((now, level));
    }
    while samples
        .front()
        .is_some_and(|&(ms, _)| now.saturating_sub(ms) > DRAIN_MAX_WINDOW_MS)
    {
        samples.pop_front();
    }
    if samples.len() > 128 {
        samples.pop_front();
    }
}

/// Pure slope over one non-rising (discharge) run, newest sample last.
/// Returns percent per hour, or -1 when the history is too short or flat.
fn drain_from_samples(samples: &[(u64, i32)]) -> i32 {
    let Some(&(newest_ms, newest_level)) = samples.last() else {
        return -1;
    };
    let mut oldest = (newest_ms, newest_level);
    for &(ms, level) in samples.iter().rev().skip(1) {
        // Going back in time through a discharge, levels only rise. A sample
        // below the newest level means a charge happened in between.
        if level < newest_level {
            break;
        }
        oldest = (ms, level);
    }
    let span = newest_ms.saturating_sub(oldest.0);
    let drop = oldest.1.saturating_sub(newest_level);
    if span < DRAIN_MIN_SPAN_MS || drop == 0 {
        return -1;
    }
    ((drop as f64) * 3_600_000.0 / span as f64)
        .round()
        .clamp(0.0, 999.0) as i32
}

fn drain_pct_per_hour() -> i32 {
    let samples = DRAIN_SAMPLES.lock().unwrap_or_else(|e| e.into_inner());
    drain_from_samples(samples.as_slices().0)
}

fn snapshot() -> String {
    let (charging, bypass_saved, bypass_threshold) = persisted_state()
        .lock()
        .ok()
        .map(|state| {
            (
                normalize_charging_profile(state.charging),
                state.bypass_charging,
                state.bypass_threshold,
            )
        })
        .unwrap_or((0, 0, 0));
    let charging_fcc_ua = charging_fcc_path()
        .as_deref()
        .and_then(read_i64)
        .unwrap_or(-1);
    let charging_supported = i32::from(charging_fcc_path().is_some());
    let charging_sic = read_trimmed(charging_path())
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(-1);
    let battery_voltage_uv = battery("voltage_now");
    let battery_current_ua = battery("current_now");
    let bypass_live = bypass_charging_state();
    let bypass_verified = read_trimmed("/sys/class/power_supply/battery/bypass_charging_active")
        .ok()
        .and_then(|value| parse_kernel_bool(&value))
        .map(i32::from)
        .unwrap_or(-1);
    let bypass_phase = bypass_policy::phase(bypass_policy::PhaseInput {
        enabled: bypass_saved == 1,
        threshold: bypass_threshold,
        capacity: battery("capacity").parse().ok(),
        online: usb("online").parse().unwrap_or(-1),
        requested: bypass_live,
        verified: bypass_verified,
        current_ua: battery_current_ua.parse().ok(),
        error: BYPASS_POLICY_ERROR.load(Ordering::Acquire) == 1,
    });
    let charging_live_mw = battery_voltage_uv
        .parse::<i64>()
        .ok()
        .zip(battery_current_ua.parse::<i64>().ok())
        .map(|(voltage, current)| {
            ((voltage as i128 * (current as i128).abs()) / 1_000_000_000) as i64
        })
        .unwrap_or(-1);
    // Battery statistics for the status notification. The drain ring is fed
    // here so the rate advances as long as anything polls the snapshot,
    // including the app's background worker.
    let capacity_level: i32 = battery("capacity").parse().unwrap_or(-1);
    fold_drain_sample(capacity_level);
    let (deep_sleep_ms, deep_sleep_pct) = deep_sleep_totals();
    let drain_pct_per_h = drain_pct_per_hour();
    let touch_hal = if vendor_binder::touch_available() || touch_report_rate_path().is_some() {
        1
    } else {
        0
    };
    let display_hal = if vendor_binder::display_available() {
        1
    } else {
        0
    };
    let fields = [
        format!("protocol={PROTOCOL_VERSION}"),
        format!(
            "app_client_seen={}",
            APP_CLIENT_SEEN.load(Ordering::Acquire)
        ),
        format!(
            "app_client_transport={}",
            APP_CLIENT_TRANSPORT.load(Ordering::Acquire)
        ),
        format!("charging={charging}"),
        format!("charging_supported={charging_supported}"),
        format!("charging_fcc_ua={charging_fcc_ua}"),
        format!("charging_adapter_w={}", charging_adapter_watts()),
        format!(
            "charging_pd_auth={}",
            usb("pd_authentication").parse::<i32>().unwrap_or(-1)
        ),
        format!(
            "charging_quick_type={}",
            usb("quick_charge_type").parse::<i32>().unwrap_or(-1)
        ),
        format!("charging_sic={charging_sic}"),
        format!("charging_live_mw={charging_live_mw}"),
        format!(
            "bypass_charging_supported={}",
            i32::from(bypass_charging_path().is_some())
        ),
        format!("bypass_charging_state={bypass_live}"),
        format!("bypass_charging_saved={bypass_saved}"),
        format!("bypass_charging_verified={bypass_verified}"),
        format!("bypass_threshold={bypass_threshold}"),
        format!("bypass_phase={bypass_phase}"),
        format!(
            "bypass_error={}",
            BYPASS_POLICY_ERROR.load(Ordering::Acquire)
        ),
        format!("cap={}", sanitize(battery("capacity"))),
        format!("temp={}", sanitize(battery("temp"))),
        format!("voltage={}", sanitize(battery_voltage_uv)),
        format!("current={}", sanitize(battery_current_ua)),
        format!("power_mw={charging_live_mw}"),
        format!("deep_sleep_ms={deep_sleep_ms}"),
        format!("deep_sleep_pct={deep_sleep_pct}"),
        format!("drain_pct_per_h={drain_pct_per_h}"),
        format!("status={}", sanitize(battery("status"))),
        format!("health={}", sanitize(battery("health"))),
        format!(
            "usb_type={}",
            sanitize({
                let real_type = usb("real_type");
                if real_type != "NA" && !real_type.is_empty() {
                    real_type
                } else {
                    usb("usb_type")
                }
            })
        ),
        format!("service_enabled={}", i32::from(service_control::enabled())),
        format!(
            "service_configured={}",
            i32::from(service_control::configured())
        ),
        format!("usb_online={}", sanitize(usb("online"))),
        format!("cpu_online={}", sanitize(read_cpu_online_mask_string())),
        format!("cpu0={}", sanitize(cpu_freq(0))),
        format!("cpu1={}", sanitize(cpu_freq(1))),
        format!("cpu2={}", sanitize(cpu_freq(2))),
        format!("cpu3={}", sanitize(cpu_freq(3))),
        format!("cpu4={}", sanitize(cpu_freq(4))),
        format!("cpu5={}", sanitize(cpu_freq(5))),
        format!("cpu6={}", sanitize(cpu_freq(6))),
        format!("cpu7={}", sanitize(cpu_freq(7))),
        format!("gov0={}", sanitize(policy_governor(0))),
        format!("gov4={}", sanitize(policy_governor(4))),
        format!("gov7={}", sanitize(policy_governor(7))),
        format!("gpu_gov={}", sanitize(gpu_governor())),
        format!("io={}", sanitize(io_scheduler())),
        format!("touch_hal={touch_hal}"),
        format!("display_hal={display_hal}"),
        format!(
            "display_route={}",
            if display_hal == 1 {
                "vendor"
            } else {
                "unavailable"
            }
        ),
        format!("touch={}", TOUCH_STATE.load(Ordering::Acquire)),
        format!(
            "display_color={}",
            DISPLAY_COLOR_STATE.load(Ordering::Acquire)
        ),
        format!(
            "display_temp={}",
            DISPLAY_TEMP_STATE.load(Ordering::Acquire)
        ),
        format!(
            "sunlight={}",
            DISPLAY_SUNLIGHT_STATE.load(Ordering::Acquire)
        ),
        format!("silky={}", DISPLAY_SILKY_STATE.load(Ordering::Acquire)),
        format!("video={}", DISPLAY_VIDEO_STATE.load(Ordering::Acquire)),
        format!("dolby={}", DISPLAY_DOLBY_STATE.load(Ordering::Acquire)),
        format!("perf={}", PERFORMANCE_STATE.load(Ordering::Acquire)),
    ];
    format!(
        "{};{}",
        fields.join(";"),
        snapshot_persistence_fields().join(";")
    )
}

fn capture_zram_originals() -> Result<(), String> {
    service_control::remember(
        "zram.original",
        serde_json::json!({
            "size": zram_get_disksize_mb(), "algorithm": zram_get_algorithm(),
            "swappiness": zram_get_swappiness()
        }),
    )
}

fn window_override(kind: &str) -> Result<String, String> {
    let output =
        run_process_with_timeout("/system/bin/cmd", &["window", kind], Duration::from_secs(3))?;
    if !output.status.success() {
        return Err(format!("cannot capture original display {kind}"));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(text
        .lines()
        .find_map(|line| {
            line.trim()
                .strip_prefix("Override ")
                .and_then(|line| line.split_once(':'))
                .map(|(_, value)| value.trim().to_string())
        })
        .unwrap_or_else(|| "reset".into()))
}

fn capture_window_originals() -> Result<(), String> {
    if service_control::original("window.original").is_some() {
        return Ok(());
    }
    service_control::remember(
        "window.original",
        serde_json::json!({"size": window_override("size")?, "density": window_override("density")?}),
    )
}

fn capture_feature_original(cmd: &str) -> Result<(), String> {
    if cmd.starts_with("SET system.colors") {
        system_colors::capture_original()?;
    }
    Ok(())
}

fn restore_released_controls() -> Result<(), String> {
    let _restoring = service_control::Restoration::begin();
    let saved = persisted_state()
        .lock()
        .map_err(|_| "settings lock poisoned")?
        .clone();
    let mut errors = Vec::new();
    let mut run = |name: &str, result: Result<(), String>| {
        if let Err(error) = result {
            errors.push(format!("{name}: {error}"));
        }
    };
    // Never leave an adapter charge-pause request behind when control is disabled.
    if bypass_charging_path().is_some()
        && (saved.bypass_charging == 1 || bypass_charging_state() == 1)
    {
        run("bypass", apply_bypass_charging(false));
    }
    run("touch output", touch_resampler::set_target_hz(0));
    run("EB DVFS policy", restore_eb_dvfs_policy());
    run("GPU thermal mode", restore_gpu_thermal_mode());
    if service_control::original("touch.hal").is_some() {
        if vendor_binder::touch_available() {
            run("OEM touch", apply_touch_hal_profile(0));
        }
        if let Some(rate) = service_control::original("touch.thp_rate").and_then(|v| v.as_u64()) {
            // Restore the saved timing, including OEM values outside fixed-rate presets.
            run(
                "touch timing",
                (|| {
                    let layout = locate_touch_thp_layout()?;
                    let mut memory = OpenOptions::new()
                        .read(true)
                        .write(true)
                        .open(format!("/proc/{}/mem", layout.pid))
                        .map_err(|e| e.to_string())?;
                    memory
                        .seek(SeekFrom::Start(layout.configured_rate_addr))
                        .map_err(|e| e.to_string())?;
                    memory
                        .write_all(&(rate as u16).to_le_bytes())
                        .map_err(|e| e.to_string())?;
                    if read_touch_thp_rate(layout, layout.configured_rate_addr)? != rate as u16 {
                        return Err("original timing readback mismatch".into());
                    }
                    Ok(())
                })(),
            );
        }
    }
    // Release write-only vendor policy requests before restoring readable cpufreq nodes.
    if persisted_cpu_ranges_active(&saved) {
        for policy in [0, 4, 7] {
            run(
                "PowerHAL CPU request",
                write_optional_cpu_control(
                    MTK_POWERHAL_CPU_FREQ,
                    &format!("{policy} -1 -1"),
                    "release",
                ),
            );
            run(
                "thermal CPU request",
                write_optional_cpu_control(
                    MI_THERMAL_CPU_LIMITS,
                    &format!("cpu{policy} -1"),
                    "release",
                ),
            );
        }
        run("CPU thermal mode", restore_cpu_thermal_mode());
    }
    if service_control::original("display.hal").is_some() {
        // The vendor HAL provides setters but no reliable cross-ROM getters.
        // Use its neutral/default modes rather than inventing a captured value.
        if vendor_binder::display_available() {
            run("display defaults", reset_expert_display());
            run("display color", set_display_color(1));
            run("display temperature", set_display_temp(2));
            run("sunlight", set_sunlight(false));
            for (case, state) in [
                (57, &DISPLAY_SILKY_STATE),
                (27, &DISPLAY_VIDEO_STATE),
                (44, &DISPLAY_DOLBY_STATE),
            ] {
                run(
                    "display enhancement",
                    set_display_toggle(case, false, state),
                );
            }
        } else {
            run(
                "display defaults",
                Err("display HAL unavailable; defaults were not verified".into()),
            );
        }
    }
    if let Some(original) = service_control::original("zram.original") {
        let size = original["size"].as_i64().unwrap_or(-1) as i32;
        let algorithm = original["algorithm"].as_str().unwrap_or("");
        if size >= 0
            && !algorithm.is_empty()
            && (zram_get_disksize_mb() != size || zram_get_algorithm() != algorithm)
        {
            let result = mutate_persisted_state(|s| s.zram_algorithm = algorithm.into())
                .and_then(|_| set_zram_size(size));
            run("ZRAM", result);
        }
    }
    // Open the range before restoring either end. A prior exact lock can
    // reject the original minimum when it lies above the current maximum.
    for (path, value) in service_control::originals() {
        if (path.ends_with("/scaling_min_freq")
            || (path.contains("/devfreq/") && path.ends_with("/min_freq")))
            && let Some(value) = value.as_str()
        {
            let max_path = if path.ends_with("/scaling_min_freq") {
                path.replace("/scaling_min_freq", "/scaling_max_freq")
            } else {
                path.replace("/min_freq", "/max_freq")
            };
            if let (Ok(minimum), Ok(maximum)) = (
                value.trim().parse::<i64>(),
                read_trimmed(&max_path).and_then(|v| v.parse::<i64>().map_err(|e| e.to_string())),
            ) && minimum > maximum
            {
                run(
                    &max_path,
                    fs::write(&max_path, minimum.to_string()).map_err(|e| e.to_string()),
                );
            }
            run(&path, fs::write(&path, value).map_err(|e| e.to_string()));
        }
    }
    let mut original_nodes = service_control::originals();
    // Restore manual core states while core_ctl is still paused, then hand
    // automatic topology management back to the kernel last.
    original_nodes
        .sort_by_key(|(path, _)| path.contains("/core_ctl/") && path.ends_with("/enable"));
    for (path, value) in original_nodes {
        if !(path.starts_with("/sys/") || path.starts_with("/proc/")) {
            continue;
        }
        let Some(value) = value.as_str() else {
            continue;
        };
        // A kernel that refuses the F/V fix node fails every write to it;
        // replaying its journal entry would fail the whole release.
        if path == mtk_control::MTK_FIX_FREQ_VOLT && mtk_control::fix_freq_volt_unsupported() {
            continue;
        }
        run(
            &path,
            (|| {
                fs::write(&path, value).map_err(|e| e.to_string())?;
                let actual = read_trimmed(&path)?;
                if service_control::normalized_original(Path::new(&path), &actual) != value {
                    return Err(format!("readback differs: {actual}"));
                }
                Ok(())
            })(),
        );
    }
    if let Some(original) = service_control::original("window.original") {
        for kind in ["size", "density"] {
            if let Some(value) = original[kind].as_str() {
                run(
                    "display canvas",
                    run_process_with_timeout(
                        "/system/bin/cmd",
                        &["window", kind, value],
                        Duration::from_secs(3),
                    )
                    .and_then(|output| {
                        if output.status.success() {
                            let actual = window_override(kind)?;
                            if actual == value {
                                Ok(())
                            } else {
                                Err(format!(
                                    "{kind} restoration mismatch: expected {value}, actual {actual}"
                                ))
                            }
                        } else {
                            Err(String::from_utf8_lossy(&output.stderr).into())
                        }
                    }),
                );
            }
        }
        refresh_display_info();
    }
    run("system colors", system_colors::restore_original());
    // Restoring helpers must not erase preferences retained by a disable action.
    run(
        "saved preferences",
        mutate_persisted_state(|state| *state = saved),
    );
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("restoration incomplete: {}", errors.join(" | ")))
    }
}

fn cleared_device_state() -> PersistedState {
    PersistedState {
        charging: -1,
        touch: -1,
        display_color: -1,
        display_temp: -1,
        sunlight: -1,
        silky: -1,
        video: -1,
        dolby: -1,
        perf: -1,
        cpu_manual: -1,
        gpu_min_freq_mhz: -1,
        gpu_max_freq_mhz: -1,
        gpu_governor: String::new(),
        gpu_ged_boost: -1,
        gpu_power_policy: String::new(),
        zram_size_mb: -1,
        zram_algorithm: String::new(),
        zram_swappiness: -1,
        ..PersistedState::default()
    }
}

fn clear_released_control_status() {
    // These are applied-selection caches, not live hardware measurements.
    // Never leave a released profile looking active after reset or disable.
    for state in [
        &PERFORMANCE_STATE,
        &PERFORMANCE_PROFILE_VERIFIED,
        &PERFORMANCE_PROFILE_OK,
        &TOUCH_STATE,
        &TOUCH_SUSTAINED_RATE,
        &TOUCH_INSTANT_RATE,
        &TOUCH_APPLY_ACK,
        &DISPLAY_COLOR_STATE,
        &DISPLAY_TEMP_STATE,
        &DISPLAY_SUNLIGHT_STATE,
        &DISPLAY_SILKY_STATE,
        &DISPLAY_VIDEO_STATE,
        &DISPLAY_DOLBY_STATE,
        &DISPLAY_APPLY_ACK,
        &CPU_WRITE_ACK,
        &CPU_FREQ_WRITE_ACK,
    ] {
        state.store(-1, Ordering::Release);
    }
}

fn transition_service(cmd: &str) -> Result<(), String> {
    if cmd != "SET service.enabled 1" {
        subsystem_clocks::restore_all()?;
        mtk_control::restore_all()?;
        app_runtime::release()?;
        if cmd == "ACTION service.reset" {
            app_runtime::reset_all()?;
        }
    }
    if cmd == "SET service.enabled 1" {
        system_colors::restore_resume()?;
        service_control::set_release_pending(false)?;
        service_control::set_intent(true, service_control::configured())?;
        restore_persisted_state();
        app_runtime::wake(app_runtime::Wake::Changed);
        return Ok(());
    }
    // Persist inactive intent first: a process crash/reboot cannot resume guards
    // halfway through release. Original journal/preferences remain for retries.
    if service_control::enabled() {
        system_colors::capture_resume()?;
    }
    service_control::set_release_pending(true)?;
    service_control::set_intent(false, service_control::configured())?;
    restore_released_controls()?;
    clear_released_control_status();
    service_control::set_release_pending(false)?;
    if cmd == "ACTION service.reset" {
        mutate_persisted_state(|state| *state = cleared_device_state())?;
        service_control::set_intent(false, false)?;
        service_control::clear_originals()?;
        service_control::set_intent(true, false)?;
    }
    Ok(())
}

/// The recorded diagnostic history, as the application sees it.
fn diagnostics_events_json() -> serde_json::Value {
    let events = diagnostics::recent(200);
    serde_json::json!({
        "events": events
            .iter()
            .map(|event| serde_json::json!({
                "seq": event.seq,
                "at": event.at_ms,
                "area": event.area,
                "level": event.level,
                "what": event.what,
                "detail": event.detail,
            }))
            .collect::<Vec<_>>(),
    })
}

/// A per-feature health summary.
///
/// The point of this is that a user who cannot tell which feature is broken
/// can be told, and why, without a cable and a logcat.
fn diagnostics_health_json() -> serde_json::Value {
    let limits = diagnostics::gpu_vendor_limits();
    let games = diagnostics::game_services();
    let profile = PERFORMANCE_STATE.load(Ordering::Acquire);
    let target = gpu_profile_target_hz(profile.max(0));
    let capped = gpu_vendor_ceiling_below(target);

    let gpu = serde_json::json!({
        "profile": profile,
        "verified": gpu_profile_verified(profile.max(0)),
        "armed": gpu_profile_configured(profile.max(0)),
        "cappedBy": capped,
        "targetMHz": gpu_hz_to_mhz(target),
        "liveMHz": gpu_get_cur_freq_mhz(),
        "utilization": gpu_get_loading(),
        "minMHz": gpu_get_min_freq_mhz(),
        "maxMHz": gpu_get_max_freq_mhz(),
        "governor": gpu_get_governor(),
        "powerPolicy": gpu_get_power_policy(),
        "gedBoost": gpu_get_ged_boost(),
        "dvfsEnabled": gpu_get_dvfs_enabled(),
        "ladderTopMHz": gpu_hz_to_mhz(gpu_top_hz()),
        "ladderFloorMHz": gpu_hz_to_mhz(gpu_floor_hz()),
        "vendorCeilingIndex": limits.ceiling_index,
        "vendorCeilingBy": limits.ceiling_limiter,
        "vendorCeilingHz": diagnostics::gpu_thermal_ceiling_hz(gpu_floor_hz()),
        "vendorFloorIndex": limits.floor_index,
        "vendorFloorBy": limits.floor_limiter,
        "vendorFloorName": limits.floor_name(),
        "vendorEbDvfs": if eb_dvfs_enabled() { "enabled" } else { "disabled" },
    });

    let game = serde_json::json!({
        "active": games.active(),
        "summary": games.summary(),
        "gpuMaxLimitKHz": games.gpu_max_limit_khz,
        "gpuMinLimitKHz": games.gpu_min_limit_khz,
        "expectedFps": games.expected_fps,
        "turboPid": games.turbo_pid,
        "schedulerTasks": games.loom_tasks,
    });

    let per_app = app_runtime::health_json();

    let display = serde_json::json!({
        "route": if vendor_binder::display_available() { "vendor" } else { "unavailable" },
        "color": DISPLAY_COLOR_STATE.load(Ordering::Acquire),
        "temperature": DISPLAY_TEMP_STATE.load(Ordering::Acquire),
        "sunlight": DISPLAY_SUNLIGHT_STATE.load(Ordering::Acquire),
        "silky": DISPLAY_SILKY_STATE.load(Ordering::Acquire),
        "video": DISPLAY_VIDEO_STATE.load(Ordering::Acquire),
        "dolby": DISPLAY_DOLBY_STATE.load(Ordering::Acquire),
        "applyAck": DISPLAY_APPLY_ACK.load(Ordering::Acquire),
    });

    serde_json::json!({
        "gpu": gpu,
        "fps": foreground_fps::overlay_json(),
        "gameServices": game,
        "perApp": per_app,
        "display": display,
        "serviceEnabled": service_control::enabled(),
        "events": diagnostics::history().len(),
    })
}

/// Where an exported report is written. The user's own Downloads folder is
/// tried first, because that is where a report can be found without a root
/// shell, and the daemon's own state directory is the fallback.
fn diagnostics_report_paths() -> Vec<PathBuf> {
    let stamp = diagnostics_report_stamp();
    let name = format!("dash-essential-report-{stamp}.txt");
    vec![
        PathBuf::from("/sdcard/Download/Dash-Essential").join(&name),
        state_dir().join("reports").join(&name),
    ]
}

fn diagnostics_report_stamp() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    // A local date and time is what a person reads in a file list, so it is
    // built from the seconds rather than printed in UTC.
    let mut days = (seconds / 86_400) as i64;
    let mut rest = (seconds % 86_400) as u32;
    let hour = rest / 3_600;
    rest %= 3_600;
    let minute = rest / 60;
    let second = rest % 60;
    // Days since the epoch to a civil date, the standard arithmetic.
    days += 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The current local hour (0..=23), used by conditional profiles' time
/// windows. The offset comes from libc so DST and the device's zone apply.
fn local_hour() -> Option<u8> {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let time = seconds as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    let converted = unsafe { libc::localtime_r(&time, &mut local) };
    if converted.is_null() || !(0..=23).contains(&local.tm_hour) {
        return None;
    }
    Some(local.tm_hour as u8)
}

/// The report as plain text: what the device is, what the daemon is doing,
/// and every recorded event, newest first.
fn diagnostics_report_text() -> String {
    let mut out = String::new();
    let health = diagnostics_health_json();
    out.push_str("Dash Essential - diagnostics report\n");
    out.push_str(&format!("generated: {}\n", diagnostics_report_stamp()));
    out.push_str(&format!("state directory: {}\n", state_dir().display()));
    out.push_str("\n== HEALTH ==\n");
    if let Some(health) = health.as_object() {
        for (key, value) in health {
            out.push_str(&format!("{key}: {value}\n"));
        }
    }
    out.push_str("\n== LOG ==\n");
    for event in diagnostics::history() {
        out.push_str(&format!(
            "[{}] {}/{}/{}: {}\n",
            event.seq, event.area, event.level, event.what, event.detail
        ));
    }
    // The crash log is the answer to "where did it crash", and it is the
    // only place that answer exists.
    if let Ok(crash) = fs::read_to_string(crash_log_path())
        && !crash.trim().is_empty()
    {
        out.push_str("\n== CRASH ==\n");
        out.push_str(&crash);
    }
    out
}

fn diagnostics_report_export() -> Result<serde_json::Value, String> {
    let text = diagnostics_report_text();
    let mut tried = Vec::new();
    for path in diagnostics_report_paths() {
        if let Some(parent) = path.parent()
            && let Err(error) = fs::create_dir_all(parent)
        {
            tried.push(format!("{}: {error}", parent.display()));
            continue;
        }
        match fs::write(&path, text.as_bytes()) {
            Ok(()) => {
                diagnostics::record(
                    diagnostics::AREA_SERVICE,
                    "info",
                    "report.exported",
                    &format!("path={}", path.display()),
                );
                return Ok(serde_json::json!({
                    "path": path.to_string_lossy(),
                    "bytes": text.len(),
                }));
            }
            Err(error) => tried.push(format!("{}: {error}", path.display())),
        }
    }
    Err(format!("could not write the report: {}", tried.join("; ")))
}

/// One entry of the self-test: what was checked, whether the device has it,
/// and what was actually read.
fn selftest_entry(name: &str, state: &str, detail: String) -> serde_json::Value {
    serde_json::json!({"name": name, "state": state, "detail": detail})
}

/// Counts entries by state so the UI can show a single line. States outside
/// the known vocabulary are counted as `other` instead of being dropped.
fn selftest_summary(checks: &[serde_json::Value]) -> serde_json::Value {
    let mut summary =
        serde_json::json!({"ok": 0, "drift": 0, "unsupported": 0, "idle": 0, "other": 0});
    for check in checks {
        let state = check["state"].as_str().unwrap_or("other");
        let key = if matches!(state, "ok" | "drift" | "unsupported" | "idle") {
            state
        } else {
            "other"
        };
        let current = summary[key].as_u64().unwrap_or(0);
        summary[key] = serde_json::json!(current + 1);
    }
    summary
}

/// A read-only pass over every subsystem the daemon drives: does this device
/// have it, and is what it holds what the daemon asked it to hold. Nothing is
/// written and no control is touched, so it is safe to run at any time.
fn diagnostics_selftest_json() -> serde_json::Value {
    let mut checks = Vec::new();
    let service = if !service_control::enabled() {
        ("off", "disabled by the user")
    } else if service_control::active() {
        ("ok", "running")
    } else {
        ("drift", "enabled but not running")
    };
    checks.push(selftest_entry(
        "service",
        service.0,
        format!(
            "configured={} enabled={} active={} ({})",
            service_control::configured(),
            service_control::enabled(),
            service_control::active(),
            service.1
        ),
    ));
    // Each CPU cluster: a frequency table means the cluster exists, and its
    // current limits must be ordered.
    for policy in [0, 4, 7] {
        let table = cpu_available_frequencies(policy);
        let name = format!("cpu-policy-{policy}");
        if table.is_empty() {
            checks.push(selftest_entry(
                &name,
                "unsupported",
                format!("policy {policy}: no frequency table"),
            ));
            continue;
        }
        let (state, detail) = match (
            read_cpu_cluster_limit(policy, "scaling_min_freq"),
            read_cpu_cluster_limit(policy, "scaling_max_freq"),
        ) {
            (Ok(min), Ok(max)) if min <= max => (
                "ok",
                format!("policy {policy}: {min}-{max} kHz, {} steps", table.len()),
            ),
            (Ok(min), Ok(max)) => (
                "drift",
                format!("policy {policy}: min {min} kHz exceeds max {max} kHz"),
            ),
            (min, max) => (
                "drift",
                format!("policy {policy}: limits unreadable min={min:?} max={max:?}"),
            ),
        };
        checks.push(selftest_entry(&name, state, detail));
    }
    let profile = PERFORMANCE_STATE.load(Ordering::Acquire);
    if gpu_top_hz() == 0 || gpu_floor_hz() == 0 {
        checks.push(selftest_entry(
            "gpu",
            "unsupported",
            "no GPU operating-point table".into(),
        ));
    } else {
        let armed = gpu_profile_configured(profile.max(0));
        let verified = gpu_profile_verified(profile.max(0));
        let target = gpu_hz_to_mhz(gpu_profile_target_hz(profile.max(0)));
        let (state, detail) = if !armed {
            ("idle", format!("profile {profile}: no target armed"))
        } else if verified {
            (
                "ok",
                format!(
                    "profile {profile}: {target} MHz target, live {} MHz",
                    gpu_get_cur_freq_mhz()
                ),
            )
        } else {
            (
                "drift",
                format!(
                    "profile {profile}: {target} MHz target, live {} MHz",
                    gpu_get_cur_freq_mhz()
                ),
            )
        };
        checks.push(selftest_entry("gpu", state, detail));
    }
    let touch = persisted_state()
        .lock()
        .map(|state| state.touch)
        .unwrap_or(0);
    if dash_htsr_present() || touch_panel_code() != 0 {
        let live = touch_profile_is_live(touch);
        checks.push(selftest_entry(
            "touch",
            if live { "ok" } else { "drift" },
            format!(
                "profile {touch}: {}",
                if live { "in effect" } else { "not in effect" }
            ),
        ));
    } else {
        checks.push(selftest_entry(
            "touch",
            "unsupported",
            "no touch panel".into(),
        ));
    }
    let backlight = [
        "/sys/class/leds/lcd-backlight/brightness",
        "/sys/class/backlight/lcd-backlight/actual_brightness",
        "/sys/class/backlight/lcd-backlight/brightness",
    ]
    .iter()
    .find_map(|path| read_node_text(path).ok().map(|value| (*path, value)));
    match backlight {
        Some((path, value)) => checks.push(selftest_entry(
            "display",
            "ok",
            format!("{} = {}", path, value.trim()),
        )),
        None => checks.push(selftest_entry(
            "display",
            "unsupported",
            "no backlight node".into(),
        )),
    }
    checks.push(match charging_fcc_path() {
        Some(path) => selftest_entry("charging", "ok", format!("{}", path.display())),
        None => selftest_entry("charging", "unsupported", "no charge limit node".into()),
    });
    let zram = zram_get_disksize_mb();
    checks.push(if zram > 0 {
        selftest_entry(
            "zram",
            "ok",
            format!(
                "{zram} MB, {}, swappiness {}",
                zram_get_algorithm(),
                zram_get_swappiness()
            ),
        )
    } else {
        selftest_entry("zram", "unsupported", "zram0 has no disk size".into())
    });
    checks.push(match app_runtime::command("GET app.capabilities") {
        Ok(caps) => selftest_entry(
            "per-app",
            "ok",
            format!(
                "uclamp={} fpsgo={} refresh={} brightness={} swappiness={}",
                caps["uclamp"],
                caps["fpsgo"],
                caps["refresh"],
                caps["brightness"],
                caps["swappiness"]
            ),
        ),
        Err(error) => selftest_entry("per-app", "drift", error),
    });
    let hour = local_hour();
    let battery = battery("capacity").trim().parse::<u8>().ok();
    checks.push(selftest_entry(
        "conditions",
        if hour.is_some() { "ok" } else { "drift" },
        format!(
            "hour={:?} battery={:?} charging={} screenOn={}",
            hour,
            battery,
            usb("online") == "1",
            screen_is_on() == Some(true)
        ),
    ));
    let summary = selftest_summary(&checks);
    diagnostics::record(
        diagnostics::AREA_SERVICE,
        if summary["drift"].as_u64().unwrap_or(0) == 0 {
            "info"
        } else {
            "warn"
        },
        "selftest",
        &summary.to_string(),
    );
    serde_json::json!({"checks": checks, "summary": summary})
}

fn diagnostics_command(cmd: &str) -> Result<serde_json::Value, String> {
    match cmd {
        "GET logs" => Ok(diagnostics_events_json()),
        "ACTION diag.selftest" => Ok(diagnostics_selftest_json()),
        "GET health" => Ok(diagnostics_health_json()),
        "ACTION logs.export" => diagnostics_report_export(),
        "ACTION logs.clear" => {
            diagnostics::clear();
            Ok(serde_json::json!({"cleared": true}))
        }
        _ => Err("unknown diagnostics command".into()),
    }
}

/// The feature a command belongs to, for the diagnostic history.
fn diagnostics_area(cmd: &str) -> &'static str {
    if cmd.starts_with("SET touch ") || cmd.starts_with("ACTION touch") {
        diagnostics::AREA_TOUCH
    } else if cmd.starts_with("SET display.") || cmd.starts_with("SET system.colors") {
        diagnostics::AREA_DISPLAY
    } else if cmd.starts_with("SET charging") || cmd.starts_with("SET bypass") {
        diagnostics::AREA_CHARGING
    } else if cmd.starts_with("SET cpu.") || cmd.starts_with("ACTION cpu.") {
        diagnostics::AREA_CPU
    } else if cmd.starts_with("SET service.") || cmd.starts_with("ACTION service.") {
        diagnostics::AREA_SERVICE
    } else if cmd.starts_with("SET app.") || cmd.starts_with("ACTION app.") {
        diagnostics::AREA_PER_APP
    } else if cmd.starts_with("SET perf")
        || cmd.starts_with("SET gpu.")
        || cmd.starts_with("ACTION gpu.")
    {
        diagnostics::AREA_GPU
    } else {
        diagnostics::AREA_SERVICE
    }
}

pub fn handle_command(line: &str) -> String {
    let response = handle_command_inner(line);
    let cmd = line.trim();
    // Every control the app owns is recorded with its outcome, so a user who
    // cannot tell which feature is broken can see which command failed and
    // what the daemon answered.
    if (cmd.starts_with("SET ") || cmd.starts_with("ACTION "))
        && !cmd.starts_with("ACTION logs.")
        && !cmd.starts_with("ACTION diag.")
    {
        let ok = response.starts_with("OK");
        diagnostics::record(
            diagnostics_area(cmd),
            if ok { "info" } else { "error" },
            if ok { "command" } else { "command.failed" },
            &format!("{cmd} -> {}", response.trim()),
        );

        // The platform's game services publish their own GPU limits and
        // change the scheduling of the foreground app. A control issued while
        // they are active competes with them, so the conflict is recorded.
        let area = diagnostics_area(cmd);
        if matches!(area, diagnostics::AREA_GPU | diagnostics::AREA_CPU) {
            let games = diagnostics::game_services();
            if games.active() {
                diagnostics::record(
                    diagnostics::AREA_CONFLICT,
                    "warn",
                    "game_services.active",
                    &format!("{cmd} while the game services hold {}", games.summary()),
                );
            }
        }
    }
    response
}

fn handle_command_inner(line: &str) -> String {
    let cmd = line.trim();
    if cmd == "GET logs"
        || cmd == "GET health"
        || cmd == "ACTION logs.export"
        || cmd == "ACTION logs.clear"
        || cmd == "ACTION diag.selftest"
    {
        return match diagnostics_command(cmd) {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if let Some(raw) = cmd.strip_prefix("SET import.chunk ") {
        // Buffering only: no gate, no enabled check, and no hardware side
        // effect belongs around bytes that have not been validated yet.
        return match import_chunk(raw) {
            Ok(()) => "OK buffered".into(),
            Err(error) => format!("ERR {error}"),
        };
    }
    if subsystem_clocks::is_command(cmd) {
        let _gate = match service_control::GATE.write() {
            Ok(gate) => gate,
            Err(_) => return "ERR service transition lock poisoned".into(),
        };
        return match subsystem_clocks::command(cmd) {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if mtk_control::is_command(cmd) {
        let _gate = match service_control::GATE.write() {
            Ok(gate) => gate,
            Err(_) => return "ERR service transition lock poisoned".into(),
        };
        return match mtk_control::command(cmd) {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if app_runtime::is_command(cmd) {
        if cmd.starts_with("GET ") {
            return match app_runtime::command(cmd) {
                Ok(value) => format!("OK {value}"),
                Err(error) => format!("ERR {error}"),
            };
        }
        let _gate = match service_control::GATE.write() {
            Ok(gate) => gate,
            Err(_) => return "ERR service transition lock poisoned".into(),
        };
        return match app_runtime::command(cmd) {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "SET service.enabled 0"
        || cmd == "SET service.enabled 1"
        || cmd == "ACTION service.reset"
    {
        let _gate = match service_control::GATE.write() {
            Ok(gate) => gate,
            Err(_) => return "ERR service transition lock poisoned".into(),
        };
        let result = transition_service(cmd);
        return match result {
            Ok(()) => "OK applied".into(),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "ACTION import.apply" {
        // A top-level branch, never an arm of `handle_enabled_command`: that
        // function runs under a held `GATE.read`, and applying an import
        // needs the write lock.
        let _gate = match service_control::GATE.write() {
            Ok(gate) => gate,
            Err(_) => return "ERR service transition lock poisoned".into(),
        };
        return match import_apply() {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    let _gate = match service_control::GATE.read() {
        Ok(gate) => gate,
        Err(_) => return "ERR service transition lock poisoned".into(),
    };
    if cmd.starts_with("SET ") || cmd.starts_with("ACTION ") {
        if let Err(error) = app_runtime::check_global_command(cmd) {
            return format!("ERR {error}");
        }
        if !service_control::enabled() {
            return "ERR Dash Essential is disabled; enable it in Settings".into();
        }
        if let Err(error) = capture_feature_original(cmd) {
            return format!("ERR {error}");
        }
        if !service_control::configured()
            && let Err(error) = service_control::set_intent(true, true)
        {
            return format!("ERR {error}");
        }
    }
    handle_enabled_command(line)
}

fn handle_enabled_command(line: &str) -> String {
    let cmd = line.trim();
    if cmd == "PING" {
        return format!("OK PONG {PROTOCOL_VERSION}");
    }
    if cmd == "GET snapshot" {
        return format!("OK {}", snapshot());
    }
    if cmd == "GET save.bundle" {
        return match save_bundle() {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "GET dexopt.status" {
        return match dexopt::status_json() {
            Ok(value) => format!("OK {value}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if let Some(raw) = cmd.strip_prefix("SET dexopt.schedule ") {
        return match dexopt::set_schedule(raw) {
            Ok(()) => "OK applied".into(),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "GET profile.scaling" {
        let telemetry = telemetry::sample(None);
        let profile = PERFORMANCE_STATE.load(Ordering::Acquire);
        let (low_c, high_c) = crate::profile_manager::hysteresis_band();
        let (bias, adaptive) = if profile == 3 {
            (crate::profile_manager::BIAS_EXTREME_BEAST, true)
        } else if profile == 1 {
            (crate::profile_manager::BIAS_DYNAMIC_GAMING, true)
        } else {
            (1.0, false)
        };
        let config = crate::profile_manager::compute_profile(&telemetry, bias, None);
        let value = serde_json::json!({
            "profile": profile,
            "adaptive": adaptive,
            "cpu_target_khz": config.cpu_target_khz,
            "mode": format!("{:?}", config.mode),
            "headroom": config.headroom,
            "bias": bias,
            "hysteresis_low_c": low_c,
            "hysteresis_high_c": high_c,
            "cpu_temp_dc": telemetry.cpu_temp_dc,
            "cpu_max_freq_khz": telemetry.cpu_max_freq_khz,
            "cpu_core_count": telemetry.cpu_core_count,
        });
        return format!("OK {value}");
    }
    if let Some(args) = cmd.strip_prefix("SET perf.hysteresis ") {
        let mut parts = args.split_whitespace();
        let parsed = (|| {
            let low = parts.next()?.parse::<i32>().ok()?;
            let high = parts.next()?.parse::<i32>().ok()?;
            if parts.next().is_some() {
                return None;
            }
            Some((low, high))
        })();
        return match parsed {
            Some((low, high)) => match crate::profile_manager::set_hysteresis(low, high) {
                Ok(()) => "OK applied".into(),
                Err(error) => format!("ERR {error}"),
            },
            None => "ERR bad hysteresis arguments".into(),
        };
    }
    // SettingsProvider owns palette persistence. These commands deliberately
    // bypass hardware state recording and all background reassertion guards.
    if cmd == "GET system.colors" {
        return match system_colors::read() {
            Ok(state) => format!("OK {state}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "SET system.colors.wallpaper" {
        return match system_colors::apply_wallpaper() {
            Ok(state) => format!("OK {state}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if cmd == "GET system.colors.contrast" {
        return match system_colors::read_contrast() {
            Ok(state) => format!("OK {state}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if let Some(args) = cmd.strip_prefix("SET system.colors.contrast ") {
        return match system_colors::apply_contrast(args) {
            Ok(state) => format!("OK {state}"),
            Err(error) => format!("ERR {error}"),
        };
    }
    if let Some(args) = cmd.strip_prefix("SET system.colors ") {
        return match system_colors::apply_custom(args) {
            Ok(state) => format!("OK {state}"),
            Err(error) => format!("ERR {error}"),
        };
    }

    let result: Result<(), String> = if let Some(arg) = cmd.strip_prefix("SET charging ") {
        let value = match arg.trim() {
            "standard" | "adaptive" => 0,
            "boost" => 90,
            raw => match raw.parse::<i32>() {
                Ok(value) => value,
                Err(_) => return "ERR invalid charging profile".into(),
            },
        };
        let bypass_enabled = persisted_state()
            .lock()
            .ok()
            .is_some_and(|state| state.bypass_charging == 1);
        if bypass_enabled {
            Err("disable bypass charging before changing the charging profile".into())
        } else {
            apply_charging_profile(value)
        }
    } else if let Some(arg) = cmd.strip_prefix("SET charging.bypass_threshold ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "invalid bypass threshold".to_string())
            .and_then(|threshold| configure_bypass(None, Some(threshold)))
    } else if let Some(arg) = cmd.strip_prefix("SET charging.bypass ") {
        match arg.trim() {
            "1" => configure_bypass(Some(true), None),
            "0" => configure_bypass(Some(false), None),
            _ => Err("invalid bypass charging state".into()),
        }
    } else if let Some(arg) = cmd.strip_prefix("SET touch ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "invalid touch profile".to_string())
            .and_then(set_touch_profile)
    } else if let Some(arg) = cmd.strip_prefix("SET display.expert.gamut ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad expert gamut".to_string())
            .and_then(set_expert_gamut)
    } else if let Some(rest) = cmd.strip_prefix("SET display.expert.channel ") {
        let mut parts = rest.split_whitespace();
        let channel = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1);
        let value = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(i32::MIN);
        set_expert_channel(channel, value)
    } else if cmd == "SET display.expert.reset" {
        reset_expert_display()
    } else if let Some(arg) = cmd.strip_prefix("SET display.color ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad display color".to_string())
            .and_then(set_display_color)
    } else if let Some(arg) = cmd.strip_prefix("SET display.temp ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad display temp".to_string())
            .and_then(set_display_temp)
    } else if let Some(arg) = cmd.strip_prefix("SET display.sunlight ") {
        match arg.trim() {
            "1" => set_sunlight(true),
            "0" => set_sunlight(false),
            _ => Err("invalid sunlight state".into()),
        }
    } else if let Some(arg) = cmd.strip_prefix("SET display.silky ") {
        match arg.trim() {
            "1" => set_display_toggle(57, true, &DISPLAY_SILKY_STATE),
            "0" => set_display_toggle(57, false, &DISPLAY_SILKY_STATE),
            _ => Err("invalid silky state".into()),
        }
    } else if let Some(arg) = cmd.strip_prefix("SET display.video ") {
        match arg.trim() {
            "1" => set_display_toggle(27, true, &DISPLAY_VIDEO_STATE),
            "0" => set_display_toggle(27, false, &DISPLAY_VIDEO_STATE),
            _ => Err("invalid video state".into()),
        }
    } else if let Some(arg) = cmd.strip_prefix("SET display.dolby ") {
        match arg.trim() {
            "1" => set_display_toggle(44, true, &DISPLAY_DOLBY_STATE),
            "0" => set_display_toggle(44, false, &DISPLAY_DOLBY_STATE),
            _ => Err("invalid dolby state".into()),
        }
    } else if let Some(arg) = cmd.strip_prefix("SET perf ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad profile".to_string())
            .and_then(apply_performance_profile)
    } else if let Some(arg) = cmd.strip_prefix("SET cpu.manual ") {
        match arg.trim() {
            "1" => set_cpu_manual(true),
            "0" => set_cpu_manual(false),
            _ => Err("invalid CPU manual state".into()),
        }
    } else if let Some(rest) = cmd.strip_prefix("SET cpu.core ") {
        let mut parts = rest.split_whitespace();
        let cpu = parts
            .next()
            .and_then(|value| value.parse::<usize>().ok())
            .unwrap_or(usize::MAX);
        let online = parts.next().unwrap_or("");

        if parts.next().is_some() {
            Err("too many CPU core arguments".into())
        } else {
            match online {
                "1" => set_cpu_core(cpu, true),
                "0" => set_cpu_core(cpu, false),
                _ => Err("invalid CPU core state".into()),
            }
        }
    } else if let Some(rest) = cmd.strip_prefix("SET cpu.gov ") {
        let mut parts = rest.split_whitespace();
        let policy = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1);
        let governor = parts.next().unwrap_or("");
        set_cpu_governor(policy, governor)
    } else if let Some(rest) = cmd.strip_prefix("SET cpu.min_freq ") {
        let mut parts = rest.split_whitespace();
        let policy = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1);
        let mhz = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        set_cpu_cluster_min_freq(policy, mhz)
    } else if let Some(rest) = cmd.strip_prefix("SET cpu.max_freq ") {
        let mut parts = rest.split_whitespace();
        let policy = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1);
        let mhz = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        set_cpu_cluster_max_freq(policy, mhz)
    } else if let Some(rest) = cmd.strip_prefix("SET cpu.freq_range ") {
        let mut parts = rest.split_whitespace();
        let policy = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(-1);
        let min_mhz = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let max_mhz = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        set_cpu_cluster_freq_range(policy, min_mhz, max_mhz)
    } else if let Some(arg) = cmd.strip_prefix("SET cpu.freq_reset ") {
        let policy = arg.trim().parse::<i32>().unwrap_or(-1);
        reset_cpu_cluster_freq_range(policy)
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.gov ") {
        set_gpu_governor(arg.trim())
    } else if let Some(arg) = cmd.strip_prefix("SET io.scheduler ") {
        set_io_scheduler(arg.trim())
    } else if let Some(rest) = cmd.strip_prefix("SET display.res ") {
        let mut parts = rest.split_whitespace();
        let width = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let height = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);
        let density = parts
            .next()
            .and_then(|v| v.parse::<i32>().ok())
            .unwrap_or(0);

        apply_display_resolution(width, height, density, true)
    } else if let Some(arg) = cmd.strip_prefix("SET zram.size ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad zram size".to_string())
            .and_then(set_zram_size)
    } else if let Some(arg) = cmd.strip_prefix("SET zram.algorithm ") {
        set_zram_algorithm(arg.trim())
    } else if let Some(arg) = cmd.strip_prefix("SET zram.swappiness ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad swappiness".to_string())
            .and_then(set_zram_swappiness)
    } else if cmd == "ACTION zram.compact" {
        compact_zram()
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.min_freq ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad gpu min freq".to_string())
            .and_then(set_gpu_min_freq)
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.max_freq ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad gpu max freq".to_string())
            .and_then(set_gpu_max_freq)
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.governor ") {
        set_gpu_governor(arg.trim())
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.ged_boost ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad ged boost flag".to_string())
            .and_then(|v| set_gpu_ged_boost(v == 1))
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.power_policy ") {
        set_gpu_power_policy(arg.trim())
    } else if let Some(arg) = cmd.strip_prefix("SET gpu.uncap ") {
        arg.trim()
            .parse::<i32>()
            .map_err(|_| "bad uncap flag".to_string())
            .and_then(|v| set_gpu_uncap(v == 1))
    } else if cmd == "ACTION gpu.uncap_full_speed" {
        set_gpu_uncap(true)
    } else {
        return "ERR unknown command".into();
    };

    match result {
        Ok(()) => match record_successful_command(cmd) {
            Ok(()) => "OK applied".into(),
            Err(error) => format!("ERR applied but persistence failed: {error}"),
        },
        Err(e) => format!("ERR {e}"),
    }
}

fn serve_authenticated_client<S: Read + Write>(mut stream: S, peer: u32, transport: i32) {
    if !client_uid_allowed(peer, configured_app_uid_policy()) {
        eprintln!("DASH_ESSENTIALD_PEER_REJECT unauthorized_uid");
        let _ = stream.write_all(b"ERR unauthorized peer\n");
        return;
    }
    record_app_client(peer, transport);

    // New profile RPC uses a bounded length frame. JSON must never be parsed
    // from one arbitrary Unix/TCP packet; legacy commands remain compatible.
    let mut first = [0u8; 1];
    if stream.read_exact(&mut first).is_err() {
        return;
    }
    let bytes = if first[0] == b'@' {
        let mut header = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            if header.len() > 8 || stream.read_exact(&mut byte).is_err() {
                return;
            }
            if byte[0] == b'\n' {
                break;
            }
            header.push(byte[0]);
        }
        let Some(len) = std::str::from_utf8(&header)
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|v| *v > 0 && *v <= 4096)
        else {
            return;
        };
        let mut body = vec![0u8; len];
        if stream.read_exact(&mut body).is_err() {
            return;
        }
        body
    } else {
        let mut buf = [0u8; 4095];
        let Ok(n) = stream.read(&mut buf) else {
            return;
        };
        let mut body = vec![first[0]];
        body.extend_from_slice(&buf[..n]);
        body
    };
    let req = String::from_utf8_lossy(&bytes);
    let response = handle_command(&req);
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

fn serve_client_with_transport(mut stream: UnixStream, transport: i32) {
    match peer_uid(&stream) {
        Ok(peer) => serve_authenticated_client(stream, peer, transport),
        Err(error) => {
            eprintln!("DASH_ESSENTIALD_PEER_REJECT {error}");
            let _ = stream.write_all(b"ERR peer credentials unavailable\n");
        }
    }
}

fn serve_loopback_client(mut stream: TcpStream) {
    match tcp_peer_uid(&stream) {
        Ok(peer) => serve_authenticated_client(stream, peer, 3),
        Err(error) => {
            eprintln!("DASH_ESSENTIALD_LOOPBACK_PEER_REJECT {error}");
            let _ = stream.write_all(b"ERR peer credentials unavailable\n");
        }
    }
}

pub fn serve_client(stream: UnixStream) {
    serve_client_with_transport(stream, 1);
}

#[cfg(test)]
mod selftest_tests {
    use super::*;

    #[test]
    fn the_summary_counts_every_state_and_never_drops_one() {
        let checks = vec![
            selftest_entry("a", "ok", String::new()),
            selftest_entry("b", "ok", String::new()),
            selftest_entry("c", "drift", String::new()),
            selftest_entry("d", "unsupported", String::new()),
            selftest_entry("e", "idle", String::new()),
            selftest_entry("f", "invented", String::new()),
        ];
        let summary = selftest_summary(&checks);
        assert_eq!(summary["ok"], 2);
        assert_eq!(summary["drift"], 1);
        assert_eq!(summary["unsupported"], 1);
        assert_eq!(summary["idle"], 1);
        assert_eq!(summary["other"], 1);
    }

    #[test]
    fn an_entry_keeps_its_name_state_and_detail() {
        let entry = selftest_entry("gpu", "drift", "target 1 GHz".into());
        assert_eq!(entry["name"], "gpu");
        assert_eq!(entry["state"], "drift");
        assert_eq!(entry["detail"], "target 1 GHz");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn report_stamp_is_a_readable_local_date() {
        // The name of an exported report is what a person reads in a file
        // list, so it has to be a real date and not a raw number of seconds.
        let stamp = super::diagnostics_report_stamp();
        assert_eq!(stamp.len(), 17, "unexpected stamp {stamp}");
        let parts: Vec<&str> = stamp.split('-').collect();
        assert_eq!(parts.len(), 4, "unexpected stamp {stamp}");
        assert_eq!(parts[0].len(), 4);
        assert_eq!(parts[1].len(), 2);
        assert_eq!(parts[2].len(), 2);
        assert_eq!(parts[3].len(), 6);
        for part in &parts {
            assert!(
                part.chars().all(|c| c.is_ascii_digit()),
                "unexpected stamp {stamp}"
            );
        }
        let month: u32 = parts[1].parse().unwrap();
        let day: u32 = parts[2].parse().unwrap();
        assert!((1..=12).contains(&month), "unexpected stamp {stamp}");
        assert!((1..=31).contains(&day), "unexpected stamp {stamp}");
        let time: u32 = parts[3].parse().unwrap();
        assert!(time < 24_000_000, "unexpected stamp {stamp}");
    }

    #[test]
    fn fresh_and_partial_settings_leave_touch_and_display_to_rom() {
        for raw in ["", "charging=0\n", "touch=0\ndisplay_temp=0\ndolby=7\n"] {
            let state = super::parse_persisted_state(raw);
            assert_eq!(state.touch, -1);
            assert_eq!(state.display_color, -1);
            assert_eq!(state.display_temp, -1);
            assert_eq!(state.sunlight, -1);
            assert_eq!(state.silky, -1);
            assert_eq!(state.video, -1);
            assert_eq!(state.dolby, -1);
        }
    }

    #[test]
    fn drain_slope_spans_only_the_discharge_run() {
        // 40% -> 30% across one hour is a 10%/h discharge.
        assert_eq!(
            super::drain_from_samples(&[(0, 40), (1_800_000, 35), (3_600_000, 30)]),
            10
        );
        // A charge in the middle splits the runs: only the last one counts.
        assert_eq!(
            super::drain_from_samples(&[(0, 40), (600_000, 80), (4_200_000, 75)]),
            5
        );
        // Flat or too-short history reports unknown.
        assert_eq!(super::drain_from_samples(&[(0, 40), (1_800_000, 40)]), -1);
        assert_eq!(super::drain_from_samples(&[(0, 40), (60_000, 39)]), -1);
        assert_eq!(super::drain_from_samples(&[]), -1);
    }

    #[test]
    fn explicit_touch_and_colour_choices_survive_loading() {
        for profile in 1..=3 {
            let state = super::parse_persisted_state(&format!(
                "touch={profile}\ndisplay_color=2\ndisplay_temp=3\nsilky=1\n"
            ));
            assert_eq!(state.touch, profile);
            assert_eq!(state.display_color, 2);
            assert_eq!(state.display_temp, 3);
            assert_eq!(state.silky, 1);
        }
    }
    #[test]
    fn bypass_threshold_migrates_and_validates_without_losing_saved_intent() {
        let legacy = super::parse_persisted_state("bypass_charging=1\n");
        assert_eq!(legacy.bypass_threshold, 0);
        assert_eq!(legacy.bypass_charging, 1);
        for threshold in [0, 20, 40, 80, 90] {
            let saved = super::parse_persisted_state(&format!(
                "bypass_charging=1\nbypass_threshold={threshold}\n"
            ));
            assert_eq!(saved.bypass_threshold, threshold);
            assert_eq!(saved.bypass_charging, 1);
        }
        assert_eq!(
            super::parse_persisted_state("bypass_threshold=50\n").bypass_threshold,
            0
        );
        let reset = super::cleared_device_state();
        assert_eq!(reset.bypass_charging, 0);
        assert_eq!(reset.bypass_threshold, 0);
    }
    #[test]
    fn reset_sentinels_survive_state_loading() {
        let state = super::parse_persisted_state(
            "charging=-1\ntouch=-1\ndisplay_color=-1\ndisplay_temp=-1\nsunlight=-1\nsilky=-1\nvideo=-1\ndolby=-1\ncpu_manual=-1\nperf=-1\ngpu_profile_cpu_isolated=1\n",
        );
        assert_eq!(state.touch, -1);
        assert_eq!(state.charging, -1);
        assert_eq!(state.cpu_manual, -1);
        assert_eq!(state.display_color, -1);
        assert_eq!(state.perf, -1);
    }
    #[test]
    #[allow(clippy::needless_update)]
    fn every_persisted_field_survives_a_write_and_read() {
        let state = super::PersistedState {
            charging: 65,
            bypass_charging: 1,
            bypass_threshold: 80,
            touch: 2,
            display_color: 0,
            display_temp: 3,
            display_width: 1080,
            display_height: 2400,
            display_density: 440,
            sunlight: 1,
            silky: 1,
            video: 0,
            dolby: 1,
            expert_gamut: 3,
            expert: [1, 2, 3, 4, -5, 6, 7, 260],
            perf: 2,
            gpu_profile_cpu_isolated: 1,
            cpu_manual: -1,
            cpu_online_mask: 0xFF,
            cpu0: "performance".into(),
            cpu4: "schedutil".into(),
            cpu7: "sugov_ext".into(),
            gpu: "performance".into(),
            io: "bfq".into(),
            brightness_prev: 123,
            zram_size_mb: 4096,
            zram_algorithm: "zstd".into(),
            zram_swappiness: 60,
            gpu_min_freq_mhz: 200,
            gpu_max_freq_mhz: 800,
            gpu_governor: "performance".into(),
            gpu_ged_boost: 2,
            gpu_uncap: 1,
            gpu_power_policy: "always_on".into(),
            cpu_min_freq0: 300,
            cpu_max_freq0: 2100,
            cpu_min_freq4: 400,
            cpu_max_freq4: 3000,
            cpu_min_freq7: 1000,
            cpu_max_freq7: 3250,
            cpu_thermal_mode_prev: 6,
            ..super::cleared_device_state()
        };
        let raw = super::persisted_state_text(&state);
        let keys: Vec<&str> = raw
            .lines()
            .map(|line| line.split_once('=').unwrap().0)
            .collect();
        let mut unique = keys.clone();
        unique.dedup();
        assert_eq!(unique, keys, "duplicate key in {raw}");
        let loaded = super::parse_persisted_state(&raw);
        for field in super::PERSISTED_FIELDS {
            assert!(keys.contains(&field.key), "{} is never written", field.key);
            if field.text {
                assert_eq!(
                    (field.read_text)(&loaded),
                    (field.read_text)(&state),
                    "{} was not parsed",
                    field.key
                );
            } else {
                assert_eq!(
                    (field.read)(&loaded),
                    (field.read)(&state),
                    "{} was not parsed",
                    field.key
                );
            }
        }
    }
    #[test]
    fn rejected_state_lines_are_reported_and_isolated() {
        let raw = "gpu_max_freq_mhz=abc\nunknown_key=1\ncharging=65\ntouch=2\n";
        let (state, rejected) = super::parse_persisted_state_reported(raw);
        assert_eq!(rejected, vec!["gpu_max_freq_mhz=abc", "unknown_key=1"]);
        assert_eq!(state.charging, 65);
        assert_eq!(state.touch, 2);
    }

    #[test]
    fn comments_and_blank_lines_are_not_rejections() {
        let (_state, rejected) = super::parse_persisted_state_reported("# comment\n\n   \n");
        assert!(rejected.is_empty());
    }

    /// `state_dir()` resolves once per process, so every test that needs a
    /// state directory runs as a child process that sees only its own
    /// `DASH_STATE_DIR`, exactly the way the crash tests do.
    fn state_dir_child(test: &str, directory: &std::path::Path) -> std::process::Output {
        std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test])
            .env(super::STATE_DIR_ENV, directory)
            .env("DASH_BUNDLE_TEST_CHILD", directory)
            .output()
            .expect("spawn the state-directory child")
    }

    fn assert_child(output: &std::process::Output) {
        assert!(
            output.status.success(),
            "state-directory child failed: {} | stdout: {} | stderr: {}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn save_bundle_round_trips_the_durable_state() {
        if std::env::var_os("DASH_BUNDLE_TEST_CHILD").is_some() {
            let bundle = super::save_bundle().unwrap();
            let state: Vec<String> = bundle["state"]
                .as_array()
                .unwrap()
                .iter()
                .map(|line| line.as_str().unwrap().to_string())
                .collect();
            assert!(state.iter().any(|line| line == "charging=65"));
            assert!(state.iter().any(|line| line == "touch=2"));
            let (parsed, rejected) = super::parse_persisted_state_reported(&state.join("\n"));
            assert!(
                rejected.is_empty(),
                "re-exported lines were rejected: {rejected:?}"
            );
            assert_eq!(parsed.charging, 65);
            assert_eq!(parsed.touch, 2);
            assert_eq!(bundle["conditionals"], serde_json::Value::Null);
            assert_eq!(bundle["dexopt"], serde_json::Value::Null);
            assert_eq!(
                bundle["profiles"]["enabled"],
                serde_json::Value::Bool(false)
            );
            assert_eq!(
                bundle["profiles"]["profiles"],
                serde_json::Value::Array(vec![])
            );
            let config =
                super::app_controls::Config::parse(&bundle["profiles"].to_string()).unwrap();
            assert_eq!(config.profiles.len(), 0);
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-bundle-{}-round-trip", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("state.conf"), "charging=65\ntouch=2\n").unwrap();
        std::fs::write(
            directory.join("app-profiles.json"),
            "{\"schema\":1,\"enabled\":false,\"notify\":false,\"profiles\":[]}",
        )
        .unwrap();
        let output = state_dir_child(
            "tests::save_bundle_round_trips_the_durable_state",
            &directory,
        );
        assert_child(&output);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn save_bundle_refuses_an_oversized_store() {
        if let Some(_directory) = std::env::var_os("DASH_BUNDLE_TEST_CHILD") {
            let error = super::save_bundle().unwrap_err();
            assert_eq!(error, "export bundle too large");
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-bundle-{}-oversized", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("state.conf"), "charging=65\n").unwrap();
        // Valid JSON that round-trips large: the budget is measured on the
        // re-serialized bundle, so whitespace padding would vanish in the
        // parser and the refusal would never happen.
        let padding = "0,".repeat(400_000);
        std::fs::write(
            directory.join("conditionals.json"),
            format!("{{\"conditionals\": [{}0]}}", padding),
        )
        .unwrap();
        let output = state_dir_child("tests::save_bundle_refuses_an_oversized_store", &directory);
        assert_child(&output);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn chunks_accumulate_in_order() {
        let _serialized = import_upload_test_lock();
        reset_import_upload();
        super::import_chunk("0 AAAA").unwrap();
        super::import_chunk("1 BBBB").unwrap();
        let guard = super::IMPORT_UPLOAD.lock().unwrap();
        let upload = guard.as_ref().expect("an upload is in progress");
        assert_eq!(upload.bytes, b"AAAABBBB");
        assert_eq!(upload.next_index, 2);
    }

    #[test]
    fn a_new_upload_drops_an_abandoned_one() {
        let _serialized = import_upload_test_lock();
        reset_import_upload();
        super::import_chunk("0 AAAA").unwrap();
        super::import_chunk("2 BBBB").unwrap_err();
        super::import_chunk("0 CCC").unwrap();
        let guard = super::IMPORT_UPLOAD.lock().unwrap();
        assert_eq!(guard.as_ref().unwrap().bytes, b"CCC");
    }

    #[test]
    fn an_oversized_upload_is_refused_and_reset() {
        let _serialized = import_upload_test_lock();
        reset_import_upload();
        super::import_chunk("0 AAAA").unwrap();
        let oversized = "B".repeat(super::IMPORT_UPLOAD_LIMIT);
        super::import_chunk(&format!("1 {oversized}")).unwrap_err();
        assert!(super::IMPORT_UPLOAD.lock().unwrap().is_none());
    }

    /// These tests share one accumulator static and the harness runs them in
    /// parallel, so each takes this lock for its whole body.
    fn import_upload_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static IMPORT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        IMPORT_TEST_LOCK
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn reset_import_upload() {
        *super::IMPORT_UPLOAD.lock().unwrap() = None;
    }

    #[test]
    fn import_refuses_a_foreign_platform_before_touching_state() {
        if let Some(directory) = std::env::var_os("DASH_BUNDLE_TEST_CHILD") {
            let directory = std::path::PathBuf::from(directory);
            let bundle = serde_json::json!({
                "schema": 1,
                "app": {"platform": "rodin"},
                "hardware": {
                    "state": ["charging=65"],
                    "profiles": serde_json::Value::Null,
                    "conditionals": serde_json::Value::Null,
                    "dexopt": serde_json::Value::Null,
                },
            });
            super::import_chunk(&format!("0 {}", bundle)).unwrap();
            let error = super::import_apply().unwrap_err();
            assert_eq!(error, "bundle is not from this platform");
            assert!(super::IMPORT_UPLOAD.lock().unwrap().is_none());
            assert!(!directory.join("state.conf").exists());
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-import-{}-platform", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let output = state_dir_child(
            "tests::import_refuses_a_foreign_platform_before_touching_state",
            &directory,
        );
        assert_child(&output);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn import_applies_state_and_names_rejected_lines() {
        if let Some(directory) = std::env::var_os("DASH_BUNDLE_TEST_CHILD") {
            let directory = std::path::PathBuf::from(directory);
            let bundle = serde_json::json!({
                "schema": 1,
                "app": {"platform": "dash"},
                "hardware": {
                    "state": ["charging=65", "touch=2", "unknown_key=1"],
                    "profiles": serde_json::Value::Null,
                    "conditionals": serde_json::Value::Null,
                    "dexopt": serde_json::Value::Null,
                },
            });
            super::import_chunk(&format!("0 {}", bundle)).unwrap();
            let reply = super::import_apply().unwrap();
            assert_eq!(reply["state"]["ok"], serde_json::Value::Bool(true));
            assert_eq!(
                reply["state"]["rejected"],
                serde_json::json!(["unknown_key=1"])
            );
            assert_eq!(reply["profiles"]["ok"], serde_json::Value::Bool(true));
            assert_eq!(reply["conditionals"]["ok"], serde_json::Value::Bool(true));
            assert_eq!(reply["dexopt"]["ok"], serde_json::Value::Bool(true));
            let saved = std::fs::read_to_string(directory.join("state.conf")).unwrap();
            assert!(saved.contains("charging=65"), "state.conf: {saved}");
            assert!(!saved.contains("unknown_key"), "state.conf: {saved}");
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-import-{}-state", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("service.json"),
            "{\"enabled\":true,\"configured\":false}",
        )
        .unwrap();
        let output = state_dir_child(
            "tests::import_applies_state_and_names_rejected_lines",
            &directory,
        );
        assert_child(&output);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn import_reports_a_failed_domain_and_still_applies_the_rest() {
        if let Some(_directory) = std::env::var_os("DASH_BUNDLE_TEST_CHILD") {
            let bundle = serde_json::json!({
                "schema": 1,
                "app": {"platform": "dash"},
                "hardware": {
                    "state": ["charging=65"],
                    "profiles": serde_json::Value::Null,
                    "conditionals": serde_json::Value::Null,
                    "dexopt": {"cadence": "hourly", "day": 0, "opt_out": []},
                },
            });
            super::import_chunk(&format!("0 {}", bundle)).unwrap();
            let reply = super::import_apply().unwrap();
            assert_eq!(reply["dexopt"]["ok"], serde_json::Value::Bool(false));
            assert!(
                reply["dexopt"]["error"]
                    .as_str()
                    .unwrap()
                    .contains("cadence")
            );
            assert_eq!(reply["state"]["ok"], serde_json::Value::Bool(true));
            assert_eq!(reply["conditionals"]["ok"], serde_json::Value::Bool(true));
            return;
        }
        let directory =
            std::env::temp_dir().join(format!("dash-import-{}-partial", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join("service.json"),
            "{\"enabled\":true,\"configured\":false}",
        )
        .unwrap();
        let output = state_dir_child(
            "tests::import_reports_a_failed_domain_and_still_applies_the_rest",
            &directory,
        );
        assert_child(&output);
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn import_without_an_upload_is_refused() {
        let _serialized = import_upload_test_lock();
        reset_import_upload();
        let error = super::import_apply().unwrap_err();
        assert_eq!(error, "no import upload pending");
    }

    #[test]
    fn bypass_readback_accepts_explicit_kernel_booleans_only() {
        for value in ["1", " Y\n", "true", "ON", "enabled"] {
            assert_eq!(super::parse_kernel_bool(value), Some(true));
        }
        for value in ["0", " n\n", "false", "OFF", "disabled"] {
            assert_eq!(super::parse_kernel_bool(value), Some(false));
        }
        for value in ["", "2", "-1", "unsupported", "1 failed", "charging"] {
            assert_eq!(super::parse_kernel_bool(value), None);
        }
    }

    #[cfg(not(target_os = "android"))]
    use super::run_process_with_timeout;
    use super::{
        AppUidPolicy, DASH_GPU_FLOOR_MHZ, DASH_GPU_OPP_TABLE_HZ, DASH_GPU_SAVER_CEILING_MHZ,
        DASH_GPU_TOP_MHZ, MI_THERMAL_NO_LIMITS_MODE, PersistedState, charging_profile_fcc_ua,
        classify_touch_panel_version, client_uid_allowed, cpu_frequency_drift_status,
        find_touch_thp_config_offset, gaming_dynamic_target_opp, gpu_ged_index_for_ceiling,
        gpu_ged_index_for_floor, mi_thermal_cpu_limit_request,
        migrate_legacy_gpu_profile_cpu_state, mtk_powerhal_cpu_range_request,
        normalize_charging_profile, normalize_mi_thermal_config_mode, normalize_reported_power_w,
        package_app_id_from_packages_list, parse_cpu_frequency_table, parse_cpu_time_in_state,
        parse_eb_dvfs_mode, parse_ged_current_frequency_mhz, parse_gpu_ged_ladder,
        persisted_cpu_ranges_active, profile_uses_ged_boost, scaled_display_density,
        select_dash_htsr_rate, tcp_client_uid_from_table, touch_hal_profile_sequence,
        valid_charging_profile, valid_mi_thermal_config_mode, validate_cpu_frequency_range_against,
        vendor_ceiling_caps_target,
    };

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn module_socket_accepts_only_root_or_the_installed_app_uid() {
        let policy = AppUidPolicy::Enforce(10_321);
        assert!(client_uid_allowed(0, policy));
        assert!(client_uid_allowed(10_321, policy));
        assert!(!client_uid_allowed(10_322, policy));
        assert!(!client_uid_allowed(2_000, policy));
        assert!(!client_uid_allowed(10_321, AppUidPolicy::Reject));
    }

    #[test]
    fn native_socket_resolves_and_accepts_the_package_app_id_for_every_user() {
        let packages = "android 1000 0 /data/user/0/android platform 0 1 1 1 0\n\
io.github.neeschal.dashessential 10228 0 /data/user/0/io.github.neeschal.dashessential default 0 1 1 1 0\n";
        assert_eq!(
            package_app_id_from_packages_list(packages, "io.github.neeschal.dashessential"),
            Some(10_228)
        );
        let policy = AppUidPolicy::EnforceAppId(10_228);
        assert!(client_uid_allowed(10_228, policy));
        assert!(client_uid_allowed(110_228, policy));
        assert!(!client_uid_allowed(10_229, policy));
        assert_eq!(
            package_app_id_from_packages_list(packages, "missing.package"),
            None
        );
    }

    #[test]
    fn maps_every_charging_profile_to_dashs_verified_fcc_ceiling() {
        assert!(valid_charging_profile(0));
        assert!(valid_charging_profile(25));
        assert!(valid_charging_profile(33));
        assert!(valid_charging_profile(65));
        assert!(valid_charging_profile(85));
        assert!(valid_charging_profile(90));
        assert!(!valid_charging_profile(8));
        assert!(!valid_charging_profile(100));

        assert_eq!(charging_profile_fcc_ua(0), None);
        assert_eq!(charging_profile_fcc_ua(25), Some(6_111_000));
        assert_eq!(charging_profile_fcc_ua(33), Some(8_067_000));
        assert_eq!(charging_profile_fcc_ua(65), Some(15_889_000));
        assert_eq!(charging_profile_fcc_ua(85), Some(20_778_000));
        assert_eq!(charging_profile_fcc_ua(90), Some(22_000_000));
    }

    #[test]
    fn migrates_the_legacy_boost_switch_to_the_full_90_watt_profile() {
        assert_eq!(normalize_charging_profile(8), 90);
        assert_eq!(normalize_charging_profile(33), 33);
        assert_eq!(normalize_charging_profile(-1), 0);
    }

    #[test]
    fn normalizes_common_vendor_power_units_to_watts() {
        assert_eq!(normalize_reported_power_w(90), 90);
        assert_eq!(normalize_reported_power_w(90_000), 90);
        assert_eq!(normalize_reported_power_w(90_000_000), 90);
        assert_eq!(normalize_reported_power_w(0), -1);
    }

    #[test]
    fn resolves_the_loopback_client_uid_from_the_kernel_socket_table() {
        let table = concat!(
            "  sl  local_address rem_address   st tx_queue tr tm->when retrnsmt uid timeout inode\n",
            "   0: 0100007F:02DC 0100007F:C350 01 00000000:00000000 00:00000000 00000000 0 0 100\n",
            "   1: 0100007F:C350 0100007F:02DC 01 00000000:00000000 00:00000000 00000000 10321 0 101\n",
        );
        assert_eq!(tcp_client_uid_from_table(table, 732, 50_000), Some(10_321));
        assert_eq!(tcp_client_uid_from_table(table, 733, 50_000), None);
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn bounds_external_framework_commands() {
        let output = run_process_with_timeout(
            "/bin/sh",
            &["-c", "printf dash"],
            std::time::Duration::from_secs(1),
        )
        .unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"dash");

        let started = std::time::Instant::now();
        let error =
            run_process_with_timeout("/bin/sleep", &["1"], std::time::Duration::from_millis(25))
                .unwrap_err();
        assert!(error.contains("timed out"));
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn parses_cpu_frequency_table_as_sorted_unique_mhz_opps() {
        assert_eq!(
            parse_cpu_frequency_table("2100000 2000000 1000000 2000000 bad 3250500"),
            vec![1000, 2000, 2100]
        );
    }

    #[test]
    fn parses_only_the_frequency_column_from_time_in_state() {
        assert_eq!(
            parse_cpu_time_in_state("2100000 298\n2000000 15718\n2100000 12\ninvalid\n"),
            vec![2000, 2100]
        );
    }

    #[test]
    fn accepts_only_ordered_frequencies_exposed_by_the_policy() {
        let available = [300, 400, 500, 600, 2100];
        assert!(validate_cpu_frequency_range_against(0, 400, 2100, &available).is_ok());
        assert!(validate_cpu_frequency_range_against(0, 400, 400, &available).is_ok());
        assert!(validate_cpu_frequency_range_against(0, 350, 2100, &available).is_err());
        assert!(validate_cpu_frequency_range_against(0, 2100, 400, &available).is_err());
    }

    #[test]
    fn formats_dash_vendor_cpu_frequency_requests_per_policy() {
        assert_eq!(mi_thermal_cpu_limit_request(0, 2100), "cpu0 2100000");
        assert_eq!(mi_thermal_cpu_limit_request(4, 3000), "cpu4 3000000");
        assert_eq!(mi_thermal_cpu_limit_request(7, 3250), "cpu7 3250000");
        assert_eq!(
            mtk_powerhal_cpu_range_request(4, 400, 3000),
            "4 400000 3000000"
        );
    }

    #[test]
    fn distinguishes_saved_targets_from_live_frequency_drift() {
        assert_eq!(cpu_frequency_drift_status(-1, -1, 300, 2100), -1);
        assert_eq!(cpu_frequency_drift_status(1200, 1800, 1200, 1800), 0);
        assert_eq!(cpu_frequency_drift_status(1800, 1800, 1200, 1800), 1);
    }

    #[test]
    fn takes_the_touch_rate_only_when_the_node_repeats_itself() {
        let samples = vec![
            "report_rate: 240".to_string(),
            String::new(),
            "report_rate: 43".to_string(),
            "report_rate: 240".to_string(),
        ];
        assert_eq!(select_dash_htsr_rate(&samples), Some(240));
        // A node that never repeats itself has not said which rate it holds.
        let single = vec!["report_rate: 240".to_string()];
        assert_eq!(select_dash_htsr_rate(&single), None);
        // A rate no panel can run at is never taken.
        let nonsense = vec!["report_rate: 2".to_string(), "report_rate: 2".to_string()];
        assert_eq!(select_dash_htsr_rate(&nonsense), None);
    }

    #[test]
    fn detects_every_dash_touch_panel_family() {
        assert_eq!(classify_touch_panel_version("driver version: gt9916"), 1);
        assert_eq!(classify_touch_panel_version("Goodix GDIX algorithm"), 1);
        assert_eq!(classify_touch_panel_version("FocalTech FT3683G"), 2);
        // Dash's own panel is a Novatek NT38771.
        assert_eq!(
            classify_touch_panel_version("driver version: nvt_version_2025.04.27-001"),
            3
        );
        assert_eq!(
            classify_touch_panel_version("fw version: fw_ver:0x16 fw_type:0x01 nvt_pid:0x59C1"),
            3
        );
        assert_eq!(classify_touch_panel_version("unknown panel"), 0);
    }

    #[test]
    fn finds_dash_thp_timing_block_without_a_fixed_address() {
        let mut bytes = vec![0u8; 0x80];
        let offset = 0x10;
        put_u16(&mut bytes, offset, 135);
        put_u16(&mut bytes, offset + 0x04, 135);
        put_u16(&mut bytes, offset + 0x18, 240);
        put_u16(&mut bytes, offset + 0x1c, 240);
        put_u16(&mut bytes, offset + 0x24, 240);
        put_u16(&mut bytes, offset + 0x28, 650);

        assert_eq!(find_touch_thp_config_offset(&bytes), Some(offset));
    }

    #[test]
    fn keeps_native_touch_profiles_on_distinct_vendor_calibrations() {
        let native_240 = touch_hal_profile_sequence(1).unwrap();
        let native_480 = touch_hal_profile_sequence(2).unwrap();

        assert!(native_240.contains(&(2, 99, true)));
        assert!(!native_240.contains(&(2, 4, false)));
        assert!(native_480.contains(&(2, 4, false)));
        assert!(
            !native_480
                .iter()
                .any(|&(mode, value, _)| mode == 2 && value == 99)
        );
        assert!(native_240.contains(&(202, 1, true)));
        assert!(native_480.contains(&(202, 1, true)));
    }

    #[test]
    fn scales_resolution_density_from_the_rom_native_baseline() {
        assert_eq!(scaled_display_density(520, 1280), 520);
        assert_eq!(scaled_display_density(520, 1080), 439);
        assert_eq!(scaled_display_density(520, 720), 293);
        assert_eq!(scaled_display_density(520, 1440), 585);
        assert_eq!(scaled_display_density(440, 1080), 371);
    }

    #[test]
    fn parses_dash_ged_current_opp() {
        assert_eq!(parse_ged_current_frequency_mhz("51 338000\n"), Some(338));
        assert_eq!(parse_ged_current_frequency_mhz("0 1612000\n"), Some(1612));
    }

    #[test]
    fn accepts_single_value_frequency_units() {
        assert_eq!(parse_ged_current_frequency_mhz("338000000"), Some(338));
        assert_eq!(parse_ged_current_frequency_mhz("26"), Some(26));
        assert_eq!(parse_ged_current_frequency_mhz("unavailable"), None);
    }

    #[test]
    fn reads_the_gpueb_working_opp_table() {
        let raw = "\
[00] freq: 1612000000, volt: 880000, vsram: 750000
[01] freq: 1586000000, volt: 865000, vsram: 750000
[07] freq: 1430000000, volt: 823000, vsram: 750000
[51] freq:  338000000, volt: 500000, vsram: 750000
";
        let ladder = parse_gpu_ged_ladder(raw).expect("ladder");
        assert_eq!(ladder, vec![1612000000, 1586000000, 1430000000, 338000000]);
    }

    #[test]
    fn reads_a_gpueb_table_reported_in_kilohertz() {
        let raw = "[00] freq: 1612000, volt: 880000, vsram: 750000\n";
        let ladder = parse_gpu_ged_ladder(raw).expect("ladder");
        assert_eq!(ladder, vec![1612000000]);
    }

    #[test]
    fn reads_the_vendor_eb_dvfs_mode_from_the_node_report() {
        assert_eq!(
            parse_eb_dvfs_mode("EB DVFS enable,\ndts (1), EB_policy_mode(2),\n"),
            Some("2".to_string())
        );
        assert_eq!(
            parse_eb_dvfs_mode("EB DVFS disable,\ndts (0), EB_policy_mode(0),\n"),
            Some("0".to_string())
        );
        assert_eq!(parse_eb_dvfs_mode("EB DVFS enable,"), None);
    }

    #[test]
    fn resolves_a_floor_to_the_slowest_step_that_is_still_fast_enough() {
        let ladder = DASH_GPU_OPP_TABLE_HZ.to_vec();
        // The table's three lowest entries all report 338 MHz, so the floor
        // resolves to the last of them rather than to a computed index.
        assert_eq!(
            gpu_ged_index_for_floor(338_000_000, &ladder),
            Some(DASH_GPU_OPP_TABLE_HZ.len() as u32 - 1)
        );
        assert_eq!(gpu_ged_index_for_floor(598_000_000, &ladder), Some(39));
        assert_eq!(gpu_ged_index_for_floor(1_612_000_000, &ladder), Some(0));
        // A request below the whole ladder still resolves to its slowest step.
        assert_eq!(gpu_ged_index_for_floor(1, &ladder), Some(51));
    }

    #[test]
    fn resolves_a_ceiling_to_the_fastest_step_that_is_still_slow_enough() {
        let ladder = DASH_GPU_OPP_TABLE_HZ.to_vec();
        assert_eq!(gpu_ged_index_for_ceiling(1_612_000_000, &ladder), Some(0));
        assert_eq!(gpu_ged_index_for_ceiling(598_000_000, &ladder), Some(39));
        // Three entries publish 338 MHz; the first of them is the ceiling.
        assert_eq!(gpu_ged_index_for_ceiling(338_000_000, &ladder), Some(49));
        assert_eq!(gpu_ged_index_for_ceiling(1, &ladder), None);
    }

    #[test]
    fn a_devfreq_readback_inside_the_operating_range_was_clamped_not_rejected() {
        // The vendor thermal service keeps the value the node holds inside
        // the ladder, so such a readback is a clamp and not a write failure.
        assert!(super::gpu_devfreq_readback_is_clamped("520000000"));
        assert!(super::gpu_devfreq_readback_is_clamped(" 598000000\n"));
        assert!(super::gpu_devfreq_readback_is_clamped("338000000"));
        assert!(super::gpu_devfreq_readback_is_clamped("1612000000"));
        // Outside the operating range the readback is a genuine rejection.
        assert!(!super::gpu_devfreq_readback_is_clamped("0"));
        assert!(!super::gpu_devfreq_readback_is_clamped(""));
        assert!(!super::gpu_devfreq_readback_is_clamped("99999999999"));
        assert!(!super::gpu_devfreq_readback_is_clamped("not a number"));
    }

    #[test]
    fn a_clamped_cpu_range_is_narrowed_not_widened() {
        // A vendor clamp narrows the range: the ceiling comes down or the
        // floor goes up, and the live range stays inside what was requested.
        assert!(super::cpu_range_clamped(4, 300, 3000, 300, 2500));
        assert!(super::cpu_range_clamped(4, 300, 3000, 600, 3000));
        assert!(super::cpu_range_clamped(4, 300, 3000, 600, 2500));
        // Widening past the request is a genuine write failure.
        assert!(!super::cpu_range_clamped(4, 300, 3000, 200, 3000));
        assert!(!super::cpu_range_clamped(4, 300, 3000, 300, 3200));
        // Matching the request exactly is not a clamp, and an inverted range
        // is never one either.
        assert!(!super::cpu_range_clamped(4, 300, 3000, 300, 3000));
        assert!(!super::cpu_range_clamped(4, 300, 3000, 3000, 300));
    }

    #[test]
    fn reproduces_the_ladder_positions_the_device_publishes() {
        // The running device publishes the Battery Saver floor and ceiling as
        // a 338 MHz floor and a 598 MHz ceiling. Its GPUEB ladder has 52 slots
        // against the devfreq table's 50 frequencies, so the positions are
        // resolved against the ladder the driver publishes rather than
        // against the device tree's table.
        let ladder = vec![
            1_612_000_000u64,
            1_430_000_000,
            598_000_000,
            365_000_000,
            338_000_000,
            338_000_000,
        ];
        assert_eq!(gpu_ged_index_for_floor(338_000_000, &ladder), Some(5));
        assert_eq!(gpu_ged_index_for_ceiling(598_000_000, &ladder), Some(2));
    }

    #[test]
    fn dash_ladder_publishes_the_expected_endpoints() {
        assert_eq!(DASH_GPU_OPP_TABLE_HZ[0], 1_612_000_000);
        assert_eq!(*DASH_GPU_OPP_TABLE_HZ.last().unwrap(), 338_000_000);
        assert_eq!(DASH_GPU_TOP_MHZ, 1612);
        assert_eq!(DASH_GPU_FLOOR_MHZ, 338);
        assert_eq!(DASH_GPU_SAVER_CEILING_MHZ, 598);
    }

    #[test]
    fn a_vendor_ceiling_caps_only_a_lower_target() {
        // The ladder is ordered fastest first, so a larger index is a lower
        // clock. A ceiling below the target means the platform is holding the
        // GPU under the requested speed.
        assert!(vendor_ceiling_caps_target(49, 0));
        assert!(vendor_ceiling_caps_target(7, 0));
        assert!(!vendor_ceiling_caps_target(0, 0));
        assert!(!vendor_ceiling_caps_target(0, 49));
    }

    #[test]
    fn gaming_dynamic_policy_uses_the_full_opp_table() {
        assert_eq!(gaming_dynamic_target_opp(100, 51, 51), 0);
        assert_eq!(gaming_dynamic_target_opp(75, 30, 51), 22);
        assert_eq!(gaming_dynamic_target_opp(60, 30, 51), 26);
        assert_eq!(gaming_dynamic_target_opp(0, 0, 51), 51);
    }

    #[test]
    fn ged_boost_is_owned_only_by_gaming_and_beast() {
        assert!(!profile_uses_ged_boost(0));
        assert!(profile_uses_ged_boost(1));
        assert!(!profile_uses_ged_boost(2));
        assert!(profile_uses_ged_boost(3));
    }

    #[test]
    fn validates_xiaomi_thermal_config_mode_range() {
        assert!(valid_mi_thermal_config_mode(0));
        assert!(valid_mi_thermal_config_mode(MI_THERMAL_NO_LIMITS_MODE));
        assert!(valid_mi_thermal_config_mode(0x800));
        assert!(!valid_mi_thermal_config_mode(-1));
        assert!(!valid_mi_thermal_config_mode(0x801));

        assert_eq!(normalize_mi_thermal_config_mode(-1), Ok(0));
        assert_eq!(normalize_mi_thermal_config_mode(0), Ok(0));
        assert_eq!(
            normalize_mi_thermal_config_mode(MI_THERMAL_NO_LIMITS_MODE),
            Ok(MI_THERMAL_NO_LIMITS_MODE)
        );
        assert!(normalize_mi_thermal_config_mode(-2).is_err());
        assert!(normalize_mi_thermal_config_mode(0x801).is_err());
    }

    #[test]
    fn detects_only_complete_saved_cpu_ranges() {
        let stock = PersistedState::default();
        assert!(!persisted_cpu_ranges_active(&stock));

        let partial = PersistedState {
            cpu_min_freq4: 1200,
            ..PersistedState::default()
        };
        assert!(!persisted_cpu_ranges_active(&partial));

        let exact = PersistedState {
            cpu_min_freq7: 3250,
            cpu_max_freq7: 3250,
            ..PersistedState::default()
        };
        assert!(persisted_cpu_ranges_active(&exact));
    }

    #[test]
    fn migrates_only_the_cpu_signature_written_by_legacy_gpu_profiles() {
        let mut legacy = PersistedState {
            perf: 3,
            gpu_profile_cpu_isolated: 0,
            cpu0: "performance".into(),
            cpu4: "performance".into(),
            cpu7: "performance".into(),
            cpu_min_freq0: 2100,
            cpu_max_freq0: 2100,
            cpu_min_freq4: 3000,
            cpu_max_freq4: 3000,
            cpu_min_freq7: 3250,
            cpu_max_freq7: 3250,
            ..PersistedState::default()
        };

        assert!(migrate_legacy_gpu_profile_cpu_state(&mut legacy));
        assert_eq!(legacy.gpu_profile_cpu_isolated, 1);
        assert!(legacy.cpu0.is_empty());
        assert_eq!(legacy.cpu_min_freq0, -1);
        assert_eq!(legacy.cpu_max_freq7, -1);

        let mut custom = PersistedState {
            perf: 3,
            gpu_profile_cpu_isolated: 0,
            cpu0: "schedutil".into(),
            cpu4: "schedutil".into(),
            cpu7: "schedutil".into(),
            cpu_min_freq0: 600,
            cpu_max_freq0: 1800,
            cpu_min_freq4: 800,
            cpu_max_freq4: 2200,
            cpu_min_freq7: 1200,
            cpu_max_freq7: 2800,
            ..PersistedState::default()
        };

        assert!(!migrate_legacy_gpu_profile_cpu_state(&mut custom));
        assert_eq!(custom.gpu_profile_cpu_isolated, 1);
        assert_eq!(custom.cpu0, "schedutil");
        assert_eq!(custom.cpu_min_freq0, 600);
        assert_eq!(custom.cpu_max_freq7, 2800);
    }

    #[test]
    fn reads_a_node_without_the_standard_librarys_small_probe() {
        // A node whose size is zero is read by the standard library through a
        // 32-byte stack probe, and a driver that copies a fixed block of its
        // own over that probe overwrites the saved return address. The
        // daemon's own reader takes a large buffer instead, so the content
        // of a node comes back whole and the read leaves no trace on the
        // stack.
        let path =
            std::env::temp_dir().join(format!("dash-node-read-{}-{}", std::process::id(), line!()));
        std::fs::write(&path, "report_rate: 240\n").unwrap();
        let value = super::read_node_text(&path).unwrap();
        assert_eq!(value, "report_rate: 240\n");
        let value = super::read_trimmed(&path).unwrap();
        assert_eq!(value, "report_rate: 240");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_node_that_answers_with_nothing_is_read_again() {
        // The Novatek rate node answers every other read with nothing, so a
        // single empty answer is not evidence that the node is empty. The
        // retrying reader keeps asking until the node says something.
        let path = std::env::temp_dir().join(format!(
            "dash-node-empty-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::write(&path, "").unwrap();
        let value = super::read_node_text_retry(&path, 3).unwrap();
        assert_eq!(value.trim(), "");
        std::fs::write(&path, "report_rate: 120\n").unwrap();
        let value = super::read_node_text_retry(&path, 3).unwrap();
        assert_eq!(value.trim(), "report_rate: 120");
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_node_that_repeats_its_answer_is_not_read_twice() {
        // A driver that answers with the same block on every read must not
        // fill the value with that block twice.
        let path = std::env::temp_dir().join(format!(
            "dash-node-repeat-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::write(&path, "report_rate: 240\n").unwrap();
        let value = super::read_node_text(&path).unwrap();
        assert_eq!(value, "report_rate: 240\n");
        assert_eq!(value.matches("report_rate").count(), 1);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn the_rate_node_original_is_a_bare_rate_the_driver_accepts() {
        // The node reads back in the labelled form, but it only accepts a
        // bare rate of at most six bytes, so an original that is put back
        // has to be the number alone. The node is named after the real
        // sysfs node because the label is dropped by node name.
        let dir = std::env::temp_dir().join(format!("dash-rate-node-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("xm_htc_report_rate");
        std::fs::write(&path, "report_rate: 240\n").unwrap();
        let original = super::service_control::normalized_original(&path, "report_rate: 240\n");
        assert_eq!(original, "240");
        assert!(original.len() <= 6, "original {original} is too long");
        let original = super::service_control::normalized_original(&path, "report_rate: 120\n");
        assert_eq!(original, "120");
        // An answer that carries no rate has no original to put back.
        let original = super::service_control::normalized_original(&path, "");
        assert_eq!(original, "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The environment variable that turns the crash test into the child.
    const CRASH_TEST_CHILD_ENV: &str = "DASH_CRASH_TEST_CHILD";

    /// The file the previous handler writes to when it is called.
    static CRASH_TEST_MARKER_FD: std::sync::atomic::AtomicI32 =
        std::sync::atomic::AtomicI32::new(-1);

    /// The handler that was in place before the daemon took the signal over.
    ///
    /// It leaves a mark so the test can see that the signal was given back,
    /// and then it ends the process the way the system ends a process that
    /// has no handler of its own.
    extern "C" fn crash_test_previous_handler(
        _signal_number: libc::c_int,
        _info: *mut libc::siginfo_t,
        _context: *mut std::ffi::c_void,
    ) {
        let fd = CRASH_TEST_MARKER_FD.load(std::sync::atomic::Ordering::Acquire);
        if fd >= 0 {
            unsafe {
                libc::write(fd, b"previous\n".as_ptr().cast::<libc::c_void>(), 9);
            }
        }
        unsafe {
            let mut action: libc::sigaction = core::mem::zeroed();
            action.sa_sigaction = libc::SIG_DFL;
            action.sa_flags = 0;
            libc::sigemptyset(&mut action.sa_mask);
            libc::sigaction(libc::SIGSEGV, &action, core::ptr::null_mut());
            libc::raise(libc::SIGSEGV);
        }
    }

    /// The child of the crash test: it faults on purpose.
    ///
    /// With a previous handler the signal is given back to it, and
    /// without one the daemon ends the way a process without a handler
    /// ends. Both have to work, because the daemon does not know which of
    /// the two the device has.
    fn run_crash_test_child(with_previous_handler: bool) -> ! {
        use std::os::fd::AsRawFd;

        let directory = super::state_dir();
        let marker = directory.join("previous.txt");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&marker)
            .unwrap();
        CRASH_TEST_MARKER_FD.store(file.as_raw_fd(), std::sync::atomic::Ordering::Release);
        // The mark has to outlive this function: the handler writes to it
        // after the fault, and the file is closed when it is dropped.
        std::mem::forget(file);

        // A page that cannot be touched. A write to it is a fault with an
        // address the test knows, and it is a real fault instead of a
        // null pointer the compiler is allowed to do anything with.
        let page = unsafe {
            libc::mmap(
                core::ptr::null_mut(),
                4096,
                libc::PROT_NONE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        assert_ne!(page as isize, -1, "the page could not be prepared");
        std::fs::write(
            directory.join("page.txt"),
            format!("0x{:x}\n", page as usize),
        )
        .unwrap();

        // The handler that is in place before the daemon takes the signal
        // over. This is what the system does with the signal in the device.
        if with_previous_handler {
            let mut previous: libc::sigaction = unsafe { core::mem::zeroed() };
            previous.sa_sigaction = crash_test_previous_handler as *const () as libc::sighandler_t;
            previous.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
            unsafe { libc::sigemptyset(&mut previous.sa_mask) };
            assert_eq!(
                unsafe { libc::sigaction(libc::SIGSEGV, &previous, core::ptr::null_mut()) },
                0
            );
        }

        super::open_crash_log();
        super::install_crash_reporter();

        // The fault.
        unsafe { core::ptr::write_volatile(page.cast::<u64>(), 1) };

        // The fault did not fault: the daemon is still running.
        std::process::exit(3);
    }

    /// Run the crash test in a child process and give back what it left.
    fn run_crash_test(test: &str, mode: &str) -> (std::process::Output, String, String) {
        // Every test has its own directory: the tests run at the same time
        // and one of them must not take the report of the other away.
        let directory = std::env::temp_dir().join(format!(
            "dash-crash-report-{}-{}",
            std::process::id(),
            test.rsplit("::").next().unwrap_or(test)
        ));
        std::fs::create_dir_all(&directory).unwrap();

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env(CRASH_TEST_CHILD_ENV, mode)
            .env(super::STATE_DIR_ENV, &directory)
            .output()
            .unwrap();

        let report = std::fs::read_to_string(directory.join("crash.log")).unwrap_or_default();
        let page = std::fs::read_to_string(directory.join("page.txt")).unwrap_or_default();
        std::fs::remove_dir_all(&directory).ok();
        (output, report, page.trim().to_string())
    }

    #[test]
    fn a_fault_is_reported_and_the_signal_is_given_back() {
        if std::env::var(CRASH_TEST_CHILD_ENV).as_deref() == Ok("1") {
            run_crash_test_child(true);
        }

        let (output, report, page) = run_crash_test(
            "tests::a_fault_is_reported_and_the_signal_is_given_back",
            "1",
        );
        assert!(
            report.contains("DASH_CRASH signal=11"),
            "the crash was not reported: {report}"
        );
        assert!(
            report.contains(&format!(" addr={page}")),
            "the place of the fault is not in the report: {report}"
        );
        let place = report
            .split(" pc=0x")
            .nth(1)
            .and_then(|rest| rest.split(' ').next())
            .unwrap_or_default();
        // `fault_place` reads the aarch64 signal context only. On another
        // architecture the report carries zeros, and the address of the
        // fault is what is checked there instead.
        if cfg!(target_arch = "aarch64") {
            assert!(
                !place.is_empty() && place != "0",
                "the program counter is not in the report: {report}"
            );
        }
        assert!(
            report.contains(" lr=0x") && report.contains(" sp=0x"),
            "the report is missing the place of the fault: {report}"
        );
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&output.status),
            Some(libc::SIGSEGV),
            "the daemon did not end with the signal: {:?}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_fault_without_a_previous_handler_still_ends_the_daemon() {
        if std::env::var(CRASH_TEST_CHILD_ENV).as_deref() == Ok("default") {
            run_crash_test_child(false);
        }

        let (output, report, page) = run_crash_test(
            "tests::a_fault_without_a_previous_handler_still_ends_the_daemon",
            "default",
        );
        assert!(
            report.contains("DASH_CRASH signal=11"),
            "the crash was not reported: {report}"
        );
        assert!(
            report.contains(&format!(" addr={page}")),
            "the place of the fault is not in the report: {report}"
        );
        assert_eq!(
            std::os::unix::process::ExitStatusExt::signal(&output.status),
            Some(libc::SIGSEGV),
            "the daemon did not end with the signal: {:?}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[derive(Debug, Default)]
pub(crate) struct GameSpaceTouch {
    pub package: String,
    pub action: String,
    pub x: i32,
    pub y: i32,
    pub x2: i32,
    pub y2: i32,
}

#[derive(Debug, Default)]
pub(crate) struct GameSpaceSession {
    pub wifi: Option<bool>,
    pub bt: Option<bool>,
    pub brightness: Option<u32>,
    pub volume: Option<(i32, i32)>,
    pub touch: Option<String>,
    pub original_wifi: Option<bool>,
    pub original_bt: Option<bool>,
    pub original_brightness: Option<u32>,
    pub original_volume: Option<(i32, i32)>,
    pub last_keepalive_ms: u64,
}

impl GameSpaceSession {
    /// Commands that put the overrides back to their safe defaults. The
    /// session never persists past a Game Space disconnect or foreground
    /// change, so these are the only values a release needs.
    pub(crate) fn release_commands(&self) -> Vec<String> {
        let mut commands = Vec::new();
        if self.wifi.is_some() {
            commands.push(format!(
                "SET system.wifi {}",
                i32::from(self.original_wifi.unwrap_or(true))
            ));
        }
        if self.bt.is_some() {
            commands.push(format!(
                "SET system.bt {}",
                i32::from(self.original_bt.unwrap_or(false))
            ));
        }
        if self.brightness.is_some() {
            commands.push(format!(
                "SET display.brightness {}",
                self.original_brightness.unwrap_or(255)
            ));
        }
        if let Some((stream, _)) = self.volume {
            let restore_level = self.original_volume.map(|(_, level)| level).unwrap_or(50);
            commands.push(format!("SET audio.volume {stream} {restore_level}"));
        }
        commands
    }
}

pub(crate) fn game_space_lease_expired(now_ms: u64, last_ms: u64) -> bool {
    last_ms > 0 && now_ms.saturating_sub(last_ms) > 60_000
}

pub(crate) fn game_space_session() -> &'static Mutex<GameSpaceSession> {
    static SESSION: OnceLock<Mutex<GameSpaceSession>> = OnceLock::new();
    static WATCHDOG: OnceLock<()> = OnceLock::new();
    let session = SESSION.get_or_init(|| Mutex::new(GameSpaceSession::default()));
    WATCHDOG.get_or_init(|| {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(std::time::Duration::from_secs(10));
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|value| value.as_millis() as u64)
                    .unwrap_or(0);
                let last = session
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .last_keepalive_ms;
                if game_space_lease_expired(now, last) {
                    crate::app_runtime::release_game_space_session();
                }
            }
        });
    });
    session
}

pub(crate) fn parse_game_space_brightness(raw: &str) -> Result<u32, String> {
    let value: u32 = raw
        .parse()
        .map_err(|_| "brightness must be numeric".to_string())?;
    if value > 255 {
        return Err("brightness must be 0..255".into());
    }
    Ok(value)
}

pub(crate) fn parse_game_space_volume(raw: &str) -> Result<(i32, i32), String> {
    let parts: Vec<&str> = raw.split_whitespace().collect();
    if parts.len() != 2 {
        return Err("volume needs a stream and level".into());
    }
    let stream: i32 = parts[0]
        .parse()
        .map_err(|_| "stream must be numeric".to_string())?;
    let level: i32 = parts[1]
        .parse()
        .map_err(|_| "level must be numeric".to_string())?;
    if !(0..=10).contains(&stream) || !(0..=100).contains(&level) {
        return Err("volume out of range".into());
    }
    Ok((stream, level))
}

pub(crate) fn parse_game_space_touch(raw: &str) -> Result<GameSpaceTouch, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|_| "touch payload must be JSON".to_string())?;
    let package = value
        .get("package")
        .and_then(|item| item.as_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| "touch payload needs a package".to_string())?;
    let action = value
        .get("action")
        .and_then(|item| item.as_str())
        .filter(|name| *name == "tap" || *name == "swipe")
        .ok_or_else(|| "touch action must be tap or swipe".to_string())?;
    let x = value.get("x").and_then(|item| item.as_i64()).unwrap_or(-1);
    let y = value.get("y").and_then(|item| item.as_i64()).unwrap_or(-1);
    let x2 = value.get("x2").and_then(|item| item.as_i64()).unwrap_or(x);
    let y2 = value.get("y2").and_then(|item| item.as_i64()).unwrap_or(y);
    if !(0..=4096).contains(&x)
        || !(0..=4096).contains(&y)
        || !(0..=4096).contains(&x2)
        || !(0..=4096).contains(&y2)
    {
        return Err("touch coordinates out of range".into());
    }
    Ok(GameSpaceTouch {
        package: package.to_string(),
        action: action.to_string(),
        x: x as i32,
        y: y as i32,
        x2: x2 as i32,
        y2: y2 as i32,
    })
}

#[cfg(test)]
mod game_space_tests {
    use super::*;

    #[test]
    fn game_space_brightness_is_bounded() {
        assert_eq!(parse_game_space_brightness("255").unwrap(), 255);
        assert!(parse_game_space_brightness("256").is_err());
        assert!(parse_game_space_brightness("-1").is_err());
    }

    #[test]
    fn game_space_volume_is_bounded() {
        assert!(parse_game_space_volume("3 50").is_ok());
        assert!(parse_game_space_volume("3 101").is_err());
        assert!(parse_game_space_volume("11 20").is_err());
    }

    #[test]
    fn game_space_lease_expires() {
        assert!(!game_space_lease_expired(120_000, 0));
        assert!(!game_space_lease_expired(120_000, 90_000));
        assert!(game_space_lease_expired(160_000, 90_000));
    }

    #[test]
    fn game_space_touch_injection_needs_a_payload() {
        assert!(parse_game_space_touch("not json").is_err());
        assert!(parse_game_space_touch("{}").is_err());
        let valid = parse_game_space_touch(
            "{\"package\":\"com.game\",\"action\":\"tap\",\"x\":10,\"y\":20}",
        )
        .expect("valid touch");
        assert_eq!(valid.package, "com.game");
        let swipe = parse_game_space_touch(
            "{\"package\":\"com.game\",\"action\":\"swipe\",\"x\":10,\"y\":20,\"x2\":30,\"y2\":40}",
        )
        .expect("valid swipe");
        assert_eq!((swipe.x2, swipe.y2), (30, 40));
    }

    #[test]
    fn game_space_session_release_restores_overrides() {
        let session = GameSpaceSession {
            wifi: Some(false),
            original_wifi: Some(true),
            brightness: Some(120),
            original_brightness: Some(87),
            ..Default::default()
        };
        let restore = session.release_commands();
        assert!(restore.iter().any(|command| command == "SET system.wifi 1"));
        assert!(
            restore
                .iter()
                .any(|command| command == "SET display.brightness 87")
        );
    }
}
