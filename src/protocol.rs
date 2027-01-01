use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
#[repr(u8)]
pub enum AncMode {
    Off = 0x01,
    Transparency = 0x02,
    AncMild = 0x04,
    AncMax = 0x08,
    AncModerate = 0x10,
    AncSmart = 0x20,
}

impl AncMode {
    pub fn from_u8(val: u8) -> Self {
        match val {
            0x02 => Self::Transparency,
            0x04 => Self::AncMild,
            0x08 => Self::AncMax,
            0x10 => Self::AncModerate,
            0x20 => Self::AncSmart,
            _ => Self::Off,
        }
    }

    pub fn is_anc(self) -> bool {
        matches!(
            self,
            Self::AncMild | Self::AncMax | Self::AncModerate | Self::AncSmart
        )
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "TRANSPARENCY" => Self::Transparency,
            "ANC_MILD" => Self::AncMild,
            "ANC_MAX" => Self::AncMax,
            "ANC_MODERATE" => Self::AncModerate,
            "ANC_SMART" => Self::AncSmart,
            _ => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Transparency => "TRANSPARENCY",
            Self::AncMild => "ANC_MILD",
            Self::AncMax => "ANC_MAX",
            Self::AncModerate => "ANC_MODERATE",
            Self::AncSmart => "ANC_SMART",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Noise control off",
            Self::Transparency => "Transparency",
            Self::AncMild => "Cancelling · Mild",
            Self::AncMax => "Cancelling · Max",
            Self::AncModerate => "Cancelling · Moderate",
            Self::AncSmart => "Cancelling · Smart",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BatteryState {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub charging_left: bool,
    pub charging_right: bool,
    pub charging_case: bool,
}

#[derive(Debug, Clone)]
pub struct EqPreset {
    pub id: u8,
    pub selected: bool,
    pub name: String,
    pub gains: Vec<i8>,
}

#[derive(Debug, Clone)]
pub struct DualDevice {
    pub name: String,
    pub mac: String,
    pub mac_hex: String,
    pub connected: bool,
    pub is_this_device: bool,
    pub is_playing: bool,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum DecodedEvent {
    Hello { abilities_ring: bool, abilities_eq: bool, abilities_noise: bool },
    Product(String),
    Firmware(HashMap<String, String>),
    ColorId(u8),
    Battery(BatteryState),
    AncMode(AncMode),
    AncCycleMask(u8),
    Gestures(HashMap<String, u8>),
    Features(HashMap<&'static str, bool>),
    VolumeEnhancer(bool),
    EqPresets(Vec<EqPreset>),
    DualDevices(Vec<DualDevice>),
    Worn(bool),
}

pub const SYNC_BYTE: u8 = 0xAA;
pub const CMD_HELLO: u16 = 0x0100;
pub const CMD_QUERY_PRODUCT: u16 = 0x0103;
pub const CMD_QUERY_FIRMWARE: u16 = 0x0105;
pub const CMD_QUERY_BATTERY: u16 = 0x0106;
pub const CMD_QUERY_WORN: u16 = 0x0109;
pub const CMD_QUERY_GESTURES: u16 = 0x0108;
pub const CMD_QUERY_COLOR: u16 = 0x010B;
pub const CMD_QUERY_ANC: u16 = 0x010C;
pub const CMD_QUERY_FEATURES: u16 = 0x010D;
pub const CMD_QUERY_VOLUME_ENHANCER: u16 = 0x0110;
pub const CMD_QUERY_DUAL_DEVICES: u16 = 0x0112;
pub const CMD_QUERY_EQ_PRESETS: u16 = 0x0122;
pub const CMD_RING: u16 = 0x0400;
pub const CMD_SET_GESTURE: u16 = 0x0401;
pub const CMD_SET_FEATURE: u16 = 0x0403;
pub const CMD_SET_ANC: u16 = 0x0404;
pub const CMD_SELECT_EQ: u16 = 0x0406;
pub const CMD_SET_VOLUME_ENHANCER: u16 = 0x0407;
pub const CMD_DEVICE_ACTION: u16 = 0x040B;
pub const CMD_AUTH: u16 = 0x8500;

pub const RSP_BROADCAST: u16 = 0x0204;
pub const RSP_HELLO: u16 = 0x8100;
pub const RSP_QUERY_PRODUCT: u16 = 0x8103;
pub const RSP_QUERY_FIRMWARE: u16 = 0x8105;
pub const RSP_QUERY_BATTERY: u16 = 0x8106;
pub const RSP_QUERY_GESTURES: u16 = 0x8108;
pub const RSP_QUERY_WORN: u16 = 0x8109;
pub const RSP_QUERY_COLOR: u16 = 0x810B;
pub const RSP_QUERY_ANC: u16 = 0x810C;
pub const RSP_QUERY_FEATURES: u16 = 0x810D;
pub const RSP_QUERY_VOLUME_ENHANCER: u16 = 0x8110;
pub const RSP_QUERY_DUAL_DEVICES: u16 = 0x8112;
pub const RSP_QUERY_EQ_PRESETS: u16 = 0x8122;

const AUTH_TOKEN: &[u8] = &[0x00, 0xB5, 0x50, 0xA0, 0x69];

pub const FEATURE_LIST: &[(u8, &str)] = &[
    (0x04, "in_ear"),
    (0x06, "game_mode"),
    (0x08, "auto_answer"),
    (0x09, "voice_enhancement"),
    (0x11, "dual_enabled"),
    (0x18, "hi_res"),
    (0x1A, "wind_noise"),
    (0x1B, "spatial_audio"),
];

pub struct BudsProtocol {
    seq: u8,
}

impl BudsProtocol {
    pub fn new() -> Self {
        Self { seq: 0 }
    }

    pub fn build_frame(&mut self, command: u16, payload: &[u8]) -> Vec<u8> {
        self.seq = (self.seq % 255) + 1;
        let len = 7 + payload.len();
        let mut frame = Vec::with_capacity(2 + len);
        frame.push(SYNC_BYTE);
        frame.push(len as u8);
        frame.extend_from_slice(&0u16.to_le_bytes());
        frame.extend_from_slice(&command.to_le_bytes());
        frame.push(self.seq);
        frame.extend_from_slice(&(payload.len() as u16).to_le_bytes());
        frame.extend_from_slice(payload);
        frame
    }

    pub fn hello(&mut self) -> Vec<u8> {
        self.build_frame(CMD_HELLO, &[])
    }

    pub fn auth(&mut self) -> Vec<u8> {
        self.build_frame(CMD_AUTH, AUTH_TOKEN)
    }

    pub fn query_product(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_PRODUCT, &[])
    }

    pub fn query_firmware(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_FIRMWARE, &[])
    }

    pub fn query_battery(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_BATTERY, &[])
    }

    pub fn query_worn(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_WORN, &[])
    }

    pub fn query_anc(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_ANC, &[0x01, 0x01])
    }

    pub fn query_anc_cycle(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_ANC, &[0x02, 0x01])
    }

    pub fn set_anc_cycle(&mut self, mask: u8) -> Vec<u8> {
        self.build_frame(CMD_SET_ANC, &[0x02, 0x01, mask & 0x0B])
    }

    pub fn query_color(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_COLOR, &[])
    }

    pub fn query_gestures(&mut self) -> Vec<u8> {
        let actions: &[u8] = &[
            0x1F, 0x1B, 0x1A, 0x11, 0x0D, 0x0C, 0x0B, 0x08, 0x06, 0x05, 0x04, 0x03, 0x01, 0x00,
        ];
        let mut p = Vec::with_capacity(1 + actions.len());
        p.push(actions.len() as u8);
        p.extend_from_slice(actions);
        self.build_frame(CMD_QUERY_GESTURES, &p)
    }

    pub fn set_gesture(&mut self, side: &str, gesture: &str, action: u8) -> Option<Vec<u8>> {
        let s = match side {
            "left" => 0x01,
            "right" => 0x02,
            _ => return None,
        };
        let g = match gesture {
            "single" => 0x01,
            "double" => 0x02,
            "triple" => 0x03,
            "hold" => 0x04,
            "slide" => 0x05,
            "long" => 0x06,
            _ => return None,
        };
        Some(self.build_frame(CMD_SET_GESTURE, &[0x01, s, 0x01, g, action]))
    }

    pub fn device_action(&mut self, mac: &[u8], action: u8) -> Vec<u8> {
        let mut p = vec![0x01];
        p.extend_from_slice(&mac[..mac.len().min(6)]);
        p.push(action);
        self.build_frame(CMD_DEVICE_ACTION, &p)
    }

    pub fn set_anc(&mut self, mode: AncMode) -> Vec<u8> {
        self.build_frame(CMD_SET_ANC, &[0x01, 0x01, mode as u8])
    }

    pub fn query_features(&mut self) -> Vec<u8> {
        let mut payload = Vec::with_capacity(1 + FEATURE_LIST.len());
        payload.push(FEATURE_LIST.len() as u8);
        for &(code, _) in FEATURE_LIST {
            payload.push(code);
        }
        self.build_frame(CMD_QUERY_FEATURES, &payload)
    }

    pub fn set_feature(&mut self, name: &str, enabled: bool) -> Option<Vec<u8>> {
        let code = FEATURE_LIST
            .iter()
            .find(|&&(_, n)| n == name)
            .map(|&(c, _)| c)?;
        Some(self.build_frame(CMD_SET_FEATURE, &[code, u8::from(enabled)]))
    }

    pub fn query_volume_enhancer(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_VOLUME_ENHANCER, &[])
    }

    pub fn set_volume_enhancer(&mut self, enabled: bool) -> Vec<u8> {
        self.build_frame(CMD_SET_VOLUME_ENHANCER, &[u8::from(enabled)])
    }

    pub fn query_eq_presets(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_EQ_PRESETS, &[])
    }

    pub fn select_eq(&mut self, preset_id: u8) -> Vec<u8> {
        self.build_frame(CMD_SELECT_EQ, &[preset_id])
    }

    pub fn query_dual_devices(&mut self) -> Vec<u8> {
        self.build_frame(CMD_QUERY_DUAL_DEVICES, &[])
    }

    pub fn ring(&mut self, on: bool) -> Vec<u8> {
        self.build_frame(CMD_RING, &[u8::from(on)])
    }
}

pub fn parse_frames(buf: &mut Vec<u8>) -> Vec<DecodedEvent> {
    let mut events = Vec::new();
    let mut start = 0;

    while start < buf.len() {
        if buf[start] != SYNC_BYTE {
            start += 1;
            continue;
        }
        let mut length: usize = 0;
        let mut shift = 0;
        let mut at = start + 1;
        let mut complete_len = false;
        while at < buf.len() && shift < 21 {
            let b = buf[at];
            length |= ((b & 0x7F) as usize) << shift;
            shift += 7;
            at += 1;
            if b < 0x80 {
                complete_len = true;
                break;
            }
        }
        if !complete_len {
            if shift < 21 {
                break;
            }
            start += 1;
            continue;
        }
        if at + length > buf.len() {
            break;
        }
        if length >= 7 {
            if let Some(ev) = decode_body(&buf[at..at + length]) {
                events.push(ev);
            }
        }
        start = at + length;
    }

    if start > 0 {
        buf.drain(..start);
    }
    events
}

fn decode_body(body: &[u8]) -> Option<DecodedEvent> {
    if body.len() < 7 {
        return None;
    }
    let cmd = u16::from_le_bytes([body[2], body[3]]);
    let size = u16::from_le_bytes([body[5], body[6]]) as usize;
    let payload = body.get(7..7 + size)?;

    match cmd {
        RSP_BROADCAST => decode_broadcast(payload),
        RSP_QUERY_BATTERY => decode_battery(payload).map(DecodedEvent::Battery),
        RSP_QUERY_WORN if payload.first() == Some(&0x00) => {
            let worn = payload.get(2..).is_some_and(decode_worn);
            Some(DecodedEvent::Worn(worn))
        }
        _ if payload.len() < 2 || payload[0] != 0x00 => None,
        RSP_HELLO => {
            let mut bits: u64 = 0;
            for (i, &b) in payload[1..].iter().take(8).enumerate() {
                bits |= (b as u64) << (i * 8);
            }
            let ring = (bits >> 5) & 1 == 1;
            let noise = (bits >> 8) & 1 == 1;
            let eq = ((bits >> 10) & 1 == 1) && ((bits >> 34) & 1 == 1);
            Some(DecodedEvent::Hello {
                abilities_ring: ring,
                abilities_eq: eq,
                abilities_noise: noise,
            })
        }
        RSP_QUERY_PRODUCT if payload.len() >= 4 => {
            Some(DecodedEvent::Product(format!(
                "{:02X}{:02X}{:02X}",
                payload[3], payload[2], payload[1]
            )))
        }
        RSP_QUERY_COLOR => Some(DecodedEvent::ColorId(payload[1])),
        RSP_QUERY_FIRMWARE if payload.len() >= 3 => {
            let text = String::from_utf8_lossy(&payload[2..]);
            let parts: Vec<&str> = text.trim_end_matches('\0').split(',').collect();
            let mut fw = HashMap::new();
            for chunk in parts.chunks_exact(3) {
                if chunk[1] == "2" {
                    let key = match chunk[0] {
                        "1" => "left",
                        "2" => "right",
                        "3" => "case",
                        _ => continue,
                    };
                    fw.insert(key.to_string(), chunk[2].to_string());
                }
            }
            (!fw.is_empty()).then_some(DecodedEvent::Firmware(fw))
        }
        RSP_QUERY_ANC if payload.len() >= 4 && payload[3] != 0 => {
            if payload[1] == 0x01 {
                Some(DecodedEvent::AncMode(AncMode::from_u8(payload[3])))
            } else if payload[1] == 0x02 {
                Some(DecodedEvent::AncCycleMask(payload[3] & 0x0B))
            } else {
                None
            }
        }
        RSP_QUERY_GESTURES if payload.len() >= 3 => {
            let count = payload[1] as usize;
            let mut map = HashMap::new();
            for chunk in payload[2..].chunks_exact(4).take(count) {
                if chunk[1] != 0x01 {
                    continue;
                }
                let side = match chunk[0] {
                    0x01 => "left",
                    0x02 => "right",
                    _ => continue,
                };
                let gesture = match chunk[2] {
                    0x01 => "single",
                    0x02 => "double",
                    0x03 => "triple",
                    0x04 => "hold",
                    0x05 => "slide",
                    0x06 => "long",
                    _ => continue,
                };
                map.insert(format!("{side}:{gesture}"), chunk[3]);
            }
            (!map.is_empty()).then_some(DecodedEvent::Gestures(map))
        }
        RSP_QUERY_FEATURES if payload.len() >= 2 => {
            let count = payload[1] as usize;
            let mut map = HashMap::new();
            for pair in payload[2..].chunks_exact(2).take(count) {
                if let Some(&(_, name)) = FEATURE_LIST.iter().find(|&&(c, _)| c == pair[0]) {
                    map.insert(name, pair[1] != 0);
                }
            }
            Some(DecodedEvent::Features(map))
        }
        RSP_QUERY_VOLUME_ENHANCER => Some(DecodedEvent::VolumeEnhancer(payload[1] != 0)),
        RSP_QUERY_EQ_PRESETS if payload.len() >= 2 => {
            Some(DecodedEvent::EqPresets(decode_eq_presets(&payload[2..], payload[1] as usize)))
        }
        RSP_QUERY_DUAL_DEVICES => Some(DecodedEvent::DualDevices(decode_devices(&payload[1..]))),
        _ => None,
    }
}

fn decode_broadcast(payload: &[u8]) -> Option<DecodedEvent> {
    match payload.first()? {
        0x01 if payload.len() >= 3 => decode_battery(&payload[1..]).map(DecodedEvent::Battery),
        0x02 => Some(DecodedEvent::Worn(payload.get(2..).is_some_and(decode_worn))),
        0x03 if payload.len() >= 4 && payload[1] == 0x01 => {
            Some(DecodedEvent::AncMode(AncMode::from_u8(payload[3])))
        }
        0x06 if payload.len() >= 2 => Some(DecodedEvent::DualDevices(decode_devices(&payload[1..]))),
        _ => None,
    }
}

fn decode_worn(data: &[u8]) -> bool {
    data.chunks_exact(2).any(|p| (p[0] == 1 || p[0] == 2) && (p[1] & 0x02) != 0)
}

fn decode_battery(mut payload: &[u8]) -> Option<BatteryState> {
    if payload.len() >= 3 && payload[0] == 0x00 && (1..=4).contains(&payload[1]) {
        payload = &payload[2..];
    } else if !payload.is_empty() && (1..=4).contains(&payload[0]) {
        payload = &payload[1..];
    }
    let mut state = BatteryState::default();
    let mut any = false;
    for pair in payload.chunks_exact(2) {
        let part = pair[0];
        let level = pair[1] & 0x7F;
        let charging = (pair[1] & 0x80) != 0;
        if level > 100 {
            continue;
        }
        any = true;
        match part {
            1 => {
                state.left = Some(level);
                state.charging_left = charging;
            }
            2 => {
                state.right = Some(level);
                state.charging_right = charging;
            }
            3 => {
                state.case = if level > 0 { Some(level) } else { None };
                state.charging_case = charging;
            }
            4 => {
                state.left = Some(level);
                state.right = Some(level);
            }
            _ => {}
        }
    }
    any.then_some(state)
}

fn decode_eq_presets(data: &[u8], count: usize) -> Vec<EqPreset> {
    let mut presets = Vec::new();
    let mut at = 0;
    for _ in 0..count {
        if at + 5 > data.len() {
            break;
        }
        let selected = data[at] == 0x01;
        let id = data[at + 3];
        let name_len = data[at + 4] as usize;
        let name_at = at + 5;
        let name_end = name_at + name_len;
        if name_end >= data.len() {
            break;
        }
        let band_count = data[name_end] as usize;
        let end = name_end + 1 + band_count * 3;
        if end > data.len() {
            break;
        }
        let mut gains = Vec::with_capacity(band_count);
        for b in data[name_end + 1..end].chunks_exact(3) {
            gains.push(b[2] as i8);
        }
        let name = String::from_utf8_lossy(&data[name_at..name_end]).to_string();
        presets.push(EqPreset {
            id,
            selected,
            name,
            gains,
        });
        at = end;
    }
    presets
}

fn decode_devices(data: &[u8]) -> Vec<DualDevice> {
    let mut devices = Vec::new();
    let count = *data.first().unwrap_or(&0) as usize;
    let mut at = 1;
    for _ in 0..count {
        if at + 7 > data.len() {
            break;
        }
        let mac_bytes = &data[at..at + 6];
        let size = data[at + 6] as usize;
        let entry = match data.get(at + 7..at + 7 + size) {
            Some(e) if size >= 3 => e,
            _ => break,
        };
        at += 7 + size;
        let state = entry[0];
        let flags = entry[1];
        let name_len = entry[2] as usize;
        let name_slice = entry.get(3..3 + name_len).unwrap_or(&[]);
        let name = String::from_utf8_lossy(name_slice)
            .trim_end_matches('\0')
            .to_string();
        let mac = mac_bytes
            .iter()
            .rev()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        let mac_hex: String = mac_bytes.iter().map(|b| format!("{b:02x}")).collect();
        devices.push(DualDevice {
            name: if name.is_empty() {
                "Unknown Device".to_string()
            } else {
                name
            },
            mac,
            mac_hex,
            connected: state == 0x02,
            is_this_device: (flags & 0x01) != 0,
            is_playing: (flags & 0x04) != 0,
        });
    }
    devices
}
