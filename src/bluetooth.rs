use crate::protocol::{AncMode, BudsProtocol, DecodedEvent, parse_frames};
use gtk4::gio;
use gtk4::glib;
use std::collections::HashMap;
use std::os::fd::RawFd;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

const BTPROTO_L2CAP: i32 = 0;
const BTPROTO_RFCOMM: i32 = 3;

const CONTROL_UUID: [u8; 16] = [
    0x00, 0x00, 0x07, 0x9A, 0xD1, 0x02, 0x11, 0xE1,
    0x9B, 0x23, 0x00, 0x02, 0x5B, 0x00, 0xA5, 0xA5,
];
const SERIAL_UUID: [u8; 16] = [
    0x00, 0x00, 0x11, 0x01, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB,
];

#[derive(Debug, Clone)]
pub struct PairedBuds {
    pub name: String,
    pub address: String,
    pub connected: bool,
}

#[derive(Debug)]
#[allow(dead_code)]
pub enum UiEvent {
    Devices(Vec<PairedBuds>),
    Connected { name: String, address: String, service: &'static str },
    Disconnected,
    Protocol(DecodedEvent),
}

#[derive(Debug)]
#[allow(dead_code)]
pub enum Command {
    Refresh,
    Reconnect,
    SelectDevice(PairedBuds),
    SetAnc(AncMode),
    SetAncCycle(u8),
    SetGesture(String, String, u8),
    RefreshGestures,
    RefreshConnections,
    DeviceAction(Vec<u8>, u8),
    SetFeature(&'static str, bool),
    SetVolumeEnhancer(bool),
    SelectEq(u8),
    Ring(bool),
}

#[repr(C)]
struct SockAddrRc {
    rc_family: u16,
    rc_bdaddr: [u8; 6],
    rc_channel: u8,
}

#[repr(C)]
struct SockAddrL2 {
    l2_family: u16,
    l2_psm: u16,
    l2_bdaddr: [u8; 6],
    l2_cid: u16,
    l2_bdaddr_type: u8,
}

fn is_supported(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["buds", "realme", "oppo", "enco", "oneplus", "dizo"]
        .iter()
        .any(|k| lower.contains(k))
}

fn parse_mac_le(mac: &str) -> Option<[u8; 6]> {
    let parts: Vec<u8> = mac
        .split(':')
        .filter_map(|p| u8::from_str_radix(p, 16).ok())
        .collect();
    if parts.len() != 6 {
        return None;
    }
    Some([parts[5], parts[4], parts[3], parts[2], parts[1], parts[0]])
}

pub fn paired_buds() -> Vec<PairedBuds> {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE) else {
        return Vec::new();
    };
    let Ok(reply) = bus.call_sync(
        Some("org.bluez"),
        "/",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        None,
        None,
        gio::DBusCallFlags::NONE,
        2000,
        gio::Cancellable::NONE,
    ) else {
        return Vec::new();
    };

    type ManagedObjects = HashMap<
        glib::variant::ObjectPath,
        HashMap<String, HashMap<String, glib::Variant>>,
    >;
    let Some((objects,)) = reply.get::<(ManagedObjects,)>() else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for ifaces in objects.values() {
        let Some(dev) = ifaces.get("org.bluez.Device1") else {
            continue;
        };
        let paired = dev
            .get("Paired")
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        if !paired {
            continue;
        }
        let name = dev
            .get("Name")
            .or_else(|| dev.get("Alias"))
            .and_then(|v| v.get::<String>())
            .unwrap_or_default();
        let address = dev
            .get("Address")
            .and_then(|v| v.get::<String>())
            .unwrap_or_default()
            .to_uppercase();
        let connected = dev
            .get("Connected")
            .and_then(|v| v.get::<bool>())
            .unwrap_or(false);
        if !address.is_empty() && is_supported(&name) {
            list.push(PairedBuds {
                name,
                address,
                connected,
            });
        }
    }

    list.sort_by_key(|b| {
        (
            !b.connected,
            !b.name.to_lowercase().contains("buds air 7"),
            b.name.clone(),
        )
    });
    list
}

fn set_socket_timeout(fd: RawFd, secs: i64, usecs: i64) {
    let tv = libc::timeval {
        tv_sec: secs,
        tv_usec: usecs,
    };
    unsafe {
        for opt in [libc::SO_RCVTIMEO, libc::SO_SNDTIMEO] {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                opt,
                &tv as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::timeval>() as libc::socklen_t,
            );
        }
    }
}

fn sdp_rfcomm_channel(mac: &str, uuid: &[u8; 16]) -> Option<u8> {
    let bdaddr = parse_mac_le(mac)?;
    let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_SEQPACKET, BTPROTO_L2CAP) };
    if fd < 0 {
        return None;
    }
    set_socket_timeout(fd, 2, 500_000);

    let addr = SockAddrL2 {
        l2_family: libc::AF_BLUETOOTH as u16,
        l2_psm: 1u16.to_le(),
        l2_bdaddr: bdaddr,
        l2_cid: 0,
        l2_bdaddr_type: 0,
    };
    let rc = unsafe {
        libc::connect(
            fd,
            &addr as *const _ as *const libc::sockaddr,
            std::mem::size_of::<SockAddrL2>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        unsafe { libc::close(fd) };
        return None;
    }

    let mut pdu = Vec::with_capacity(32);
    let params_len: u16 = 19 + 2 + 5 + 1;
    pdu.push(0x06);
    pdu.extend_from_slice(&1u16.to_be_bytes());
    pdu.extend_from_slice(&params_len.to_be_bytes());
    pdu.extend_from_slice(&[0x35, 0x11, 0x1C]);
    pdu.extend_from_slice(uuid);
    pdu.extend_from_slice(&[0xFF, 0xFF]);
    pdu.extend_from_slice(&[0x35, 0x03, 0x09, 0x00, 0x04]);
    pdu.push(0x00);

    let sent = unsafe { libc::send(fd, pdu.as_ptr() as *const libc::c_void, pdu.len(), 0) };
    if sent < 0 {
        unsafe { libc::close(fd) };
        return None;
    }

    let mut resp = [0u8; 1024];
    let n = unsafe { libc::recv(fd, resp.as_mut_ptr() as *mut libc::c_void, resp.len(), 0) };
    unsafe { libc::close(fd) };
    if n <= 0 {
        return None;
    }
    let slice = &resp[..n as usize];

    for i in 0..slice.len() {
        if i + 4 < slice.len() && slice[i..i + 4] == [0x19, 0x00, 0x03, 0x08] {
            return Some(slice[i + 4]);
        }
        if i + 6 < slice.len() && slice[i..i + 6] == [0x1A, 0x00, 0x00, 0x00, 0x03, 0x08] {
            return Some(slice[i + 6]);
        }
    }
    None
}

fn open_rfcomm(mac: &str, channel: u8) -> Option<RawFd> {
    let bdaddr = parse_mac_le(mac)?;
    let fd = unsafe { libc::socket(libc::AF_BLUETOOTH, libc::SOCK_STREAM, BTPROTO_RFCOMM) };
    if fd < 0 {
        return None;
    }
    set_socket_timeout(fd, 0, 250_000);

    let addr = SockAddrRc {
        rc_family: libc::AF_BLUETOOTH as u16,
        rc_bdaddr: bdaddr,
        rc_channel: channel,
    };
    let rc = unsafe {
        libc::connect(
            fd,
            &addr as *const _ as *const libc::sockaddr,
            std::mem::size_of::<SockAddrRc>() as libc::socklen_t,
        )
    };
    if rc != 0 {
        unsafe { libc::close(fd) };
        return None;
    }
    Some(fd)
}

fn send_all(fd: RawFd, data: &[u8]) -> bool {
    let mut sent = 0;
    while sent < data.len() {
        let n = unsafe {
            libc::send(
                fd,
                data[sent..].as_ptr() as *const libc::c_void,
                data.len() - sent,
                0,
            )
        };
        if n <= 0 {
            return false;
        }
        sent += n as usize;
    }
    true
}

pub fn start_worker(on_event: impl Fn(UiEvent) + Send + 'static) -> Sender<Command> {
    let (tx, rx): (Sender<Command>, Receiver<Command>) = mpsc::channel();
    thread::spawn(move || worker_loop(rx, on_event));
    tx
}

fn worker_loop(rx: Receiver<Command>, on_event: impl Fn(UiEvent)) {
    let mut proto = BudsProtocol::new();
    let mut fd: Option<RawFd> = None;
    let mut read_buf: Vec<u8> = Vec::new();
    let mut selected: Option<PairedBuds> = None;
    let mut last_poll = std::time::Instant::now();

    let refresh = |selected: &mut Option<PairedBuds>| {
        let list = paired_buds();
        if selected.is_none() || !list.iter().any(|b| Some(&b.address) == selected.as_ref().map(|s| &s.address)) {
            *selected = list.first().cloned();
        }
        on_event(UiEvent::Devices(list));
    };

    refresh(&mut selected);

    loop {
        while let Ok(cmd) = rx.try_recv() {
            match cmd {
                Command::Refresh => {
                    if let Some(f) = fd.take() {
                        unsafe { libc::close(f) };
                    }
                    refresh(&mut selected);
                }
                Command::Reconnect => {
                    if let Some(f) = fd.take() {
                        unsafe { libc::close(f) };
                    }
                }
                Command::SelectDevice(dev) => {
                    if let Some(f) = fd.take() {
                        unsafe { libc::close(f) };
                    }
                    selected = Some(dev);
                }
                Command::SetAnc(mode) => {
                    if let Some(f) = fd {
                        let frame = proto.set_anc(mode);
                        if !send_all(f, &frame) {
                            unsafe { libc::close(f) };
                            fd = None;
                            on_event(UiEvent::Disconnected);
                        }
                    }
                }
                Command::SetAncCycle(mask) => {
                    if let Some(f) = fd {
                        let frame = proto.set_anc_cycle(mask);
                        let _ = send_all(f, &frame);
                    }
                }
                Command::SetGesture(side, gesture, action) => {
                    if let (Some(f), Some(frame)) = (fd, proto.set_gesture(&side, &gesture, action)) {
                        let _ = send_all(f, &frame);
                    }
                }
                Command::RefreshGestures => {
                    if let Some(f) = fd {
                        let _ = send_all(f, &proto.query_gestures());
                    }
                }
                Command::RefreshConnections => {
                    if let Some(f) = fd {
                        let _ = send_all(f, &proto.query_dual_devices());
                    }
                }
                Command::DeviceAction(mac, action) => {
                    if let Some(f) = fd {
                        let _ = send_all(f, &proto.device_action(&mac, action));
                    }
                }
                Command::SetFeature(name, enabled) => {
                    if let (Some(f), Some(frame)) = (fd, proto.set_feature(name, enabled)) {
                        if !send_all(f, &frame) {
                            unsafe { libc::close(f) };
                            fd = None;
                            on_event(UiEvent::Disconnected);
                        }
                    }
                }
                Command::SetVolumeEnhancer(enabled) => {
                    if let Some(f) = fd {
                        let frame = proto.set_volume_enhancer(enabled);
                        if !send_all(f, &frame) {
                            unsafe { libc::close(f) };
                            fd = None;
                            on_event(UiEvent::Disconnected);
                        }
                    }
                }
                Command::SelectEq(id) => {
                    if let Some(f) = fd {
                        let frame = proto.select_eq(id);
                        if !send_all(f, &frame) {
                            unsafe { libc::close(f) };
                            fd = None;
                            on_event(UiEvent::Disconnected);
                        }
                    }
                }
                Command::Ring(on) => {
                    if let Some(f) = fd {
                        let frame = proto.ring(on);
                        if !send_all(f, &frame) {
                            unsafe { libc::close(f) };
                            fd = None;
                            on_event(UiEvent::Disconnected);
                        }
                    }
                }
            }
        }

        if fd.is_none() {
            if let Some(dev) = selected.clone() {
                let mut connected_service = None;
                for (name, uuid) in [("control", &CONTROL_UUID), ("serial", &SERIAL_UUID)] {
                    if let Some(ch) = sdp_rfcomm_channel(&dev.address, uuid) {
                        if let Some(new_fd) = open_rfcomm(&dev.address, ch) {
                            fd = Some(new_fd);
                            connected_service = Some(name);
                            break;
                        }
                    }
                }
                if let (Some(f), Some(service)) = (fd, connected_service) {
                    read_buf.clear();
                    on_event(UiEvent::Connected {
                        name: dev.name,
                        address: dev.address,
                        service,
                    });
                    for msg in [
                        proto.hello(),
                        proto.auth(),
                        proto.query_product(),
                        proto.query_anc(),
                        proto.query_anc_cycle(),
                        proto.query_battery(),
                        proto.query_worn(),
                        proto.query_gestures(),
                        proto.query_features(),
                        proto.query_volume_enhancer(),
                        proto.query_eq_presets(),
                        proto.query_dual_devices(),
                        proto.query_firmware(),
                        proto.query_color(),
                    ] {
                        let _ = send_all(f, &msg);
                        thread::sleep(Duration::from_millis(60));
                    }
                    last_poll = std::time::Instant::now();
                } else {
                    thread::sleep(Duration::from_secs(2));
                    refresh(&mut selected);
                    continue;
                }
            } else {
                thread::sleep(Duration::from_secs(2));
                refresh(&mut selected);
                continue;
            }
        }

        if let Some(f) = fd {
            let mut chunk = [0u8; 512];
            let n = unsafe {
                libc::recv(f, chunk.as_mut_ptr() as *mut libc::c_void, chunk.len(), 0)
            };
            if n > 0 {
                read_buf.extend_from_slice(&chunk[..n as usize]);
                for ev in parse_frames(&mut read_buf) {
                    on_event(UiEvent::Protocol(ev));
                }
            } else if n == 0 {
                unsafe { libc::close(f) };
                fd = None;
                on_event(UiEvent::Disconnected);
            } else {
                let err = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
                if err != libc::EAGAIN && err != libc::EWOULDBLOCK {
                    unsafe { libc::close(f) };
                    fd = None;
                    on_event(UiEvent::Disconnected);
                }
            }

            if fd.is_some() && last_poll.elapsed() >= Duration::from_secs(20) {
                last_poll = std::time::Instant::now();
                let _ = send_all(f, &proto.query_battery());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_paired_and_sdp() {
        let list = paired_buds();
        println!("paired_buds: {list:?}");
        if let Some(b) = list.first() {
            let ch = sdp_rfcomm_channel(&b.address, &CONTROL_UUID);
            println!("sdp ch for {}: {ch:?}", b.address);
            if let Some(c) = ch {
                let f = open_rfcomm(&b.address, c);
                println!("open_rfcomm: {f:?}, errno: {}", std::io::Error::last_os_error());
                if let Some(fd) = f {
                    unsafe { libc::close(fd) };
                }
            }
        }
    }
}
