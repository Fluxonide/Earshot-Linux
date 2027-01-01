use crate::bluetooth::{PairedBuds, UiEvent};
use crate::models;
use crate::protocol::{AncMode, DecodedEvent};
use crate::stats::ListeningStats;
use libadwaita as adw;
use serde_json::{Map, Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

pub struct AppState {
    pub assets_dir: PathBuf,
    pub connected: bool,
    pub device_name: String,
    pub model_name: Option<String>,
    pub product: Option<String>,
    pub service: Option<&'static str>,
    pub anc_mode: AncMode,
    pub anc_cycle_mask: u8,
    pub battery: Map<String, Value>,
    pub gestures: Map<String, Value>,
    pub features: HashMap<&'static str, bool>,
    pub volume_enhancer: bool,
    pub ringing: bool,
    pub dual_devices: Value,
    pub firmware: Value,
    pub color_id: Value,
    pub eq_presets: Value,
    pub abilities: Value,
    pub theme_choice: String,
    pub bud_color: Value,
    pub bud_look: Value,
    pub hints_seen: Value,
    pub welcomed: bool,
    pub paired: Vec<PairedBuds>,
    pub worn: bool,
    pub stats: ListeningStats,
    pub abilities_noise: Option<bool>,
    pub reported: BTreeSet<String>,
    pub refused: BTreeSet<String>,
}

impl AppState {
    pub fn new(assets_dir: PathBuf) -> Self {
        let theme_choice = models::load_json("theme_pref.json")
            .get("override")
            .and_then(Value::as_str)
            .filter(|s| matches!(*s, "auto" | "dark" | "light"))
            .unwrap_or("auto")
            .to_string();
        let device_name = models::load_json("device_name.json")
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Your earbuds")
            .to_string();
        let bud_color = models::load_json("bud_color.json")
            .get("color")
            .cloned()
            .unwrap_or(Value::Null);
        let bud_look_map = models::load_json("bud_look.json");
        let bud_look = if bud_look_map.is_empty() {
            Value::Null
        } else {
            Value::Object(bud_look_map)
        };
        let hints_seen = models::load_json("hints.json")
            .get("seen")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let welcomed = models::load_json("welcome.json")
            .get("seen")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let mut battery = Map::new();
        battery.insert("left".into(), Value::Null);
        battery.insert("right".into(), Value::Null);
        battery.insert("case".into(), Value::Null);
        battery.insert("charging_left".into(), Value::Bool(false));
        battery.insert("charging_right".into(), Value::Bool(false));
        battery.insert("charging_case".into(), Value::Bool(false));
        battery.insert("docked_left".into(), Value::Bool(false));
        battery.insert("docked_right".into(), Value::Bool(false));

        Self {
            assets_dir,
            connected: false,
            device_name,
            model_name: None,
            product: None,
            service: None,
            anc_mode: AncMode::Off,
            anc_cycle_mask: 0x0B,
            battery,
            gestures: Map::new(),
            features: HashMap::new(),
            volume_enhancer: false,
            ringing: false,
            dual_devices: json!([]),
            firmware: json!({}),
            color_id: Value::Null,
            eq_presets: json!([]),
            abilities: json!({}),
            theme_choice,
            bud_color,
            bud_look,
            hints_seen,
            welcomed,
            paired: Vec::new(),
            worn: true,
            stats: ListeningStats::load(),
            abilities_noise: None,
            reported: BTreeSet::new(),
            refused: BTreeSet::new(),
        }
    }

    pub fn theme_mode(&self) -> &'static str {
        match self.theme_choice.as_str() {
            "dark" => "Dark",
            "light" => "Light",
            _ => {
                if adw::StyleManager::default().is_dark() {
                    "Dark"
                } else {
                    "Light"
                }
            }
        }
    }

    pub fn theme_json(&self) -> Value {
        json!({ "mode": self.theme_mode(), "override": self.theme_choice })
    }

    pub fn model_json(&self) -> Value {
        let name = self.model_name.as_deref().unwrap_or("");
        let known = name.is_empty() || name.to_lowercase().contains("buds air 7");
        let levels = if !known && self.abilities_noise == Some(false) {
            json!([])
        } else {
            json!(["OFF", "TRANSPARENCY", "ANC_MILD", "ANC_MODERATE", "ANC_MAX", "ANC_SMART"])
        };
        let has = if known || self.reported.is_empty() {
            Value::Null
        } else {
            let list: Vec<Value> = self
                .reported
                .iter()
                .filter(|k| !self.refused.contains(*k))
                .map(|k| Value::String(k.clone()))
                .collect();
            Value::Array(list)
        };
        json!({
            "name": if name.is_empty() { Value::Null } else { Value::String(name.to_string()) },
            "product": self.product,
            "known": known,
            "levels": levels,
            "has": has,
            "listed": [],
            "codec": "LHDC",
            "extras": [],
            "trying": [],
            "offer": [],
            "refused": self.refused.iter().cloned().collect::<Vec<_>>(),
            "touches": Value::Null,
            "refusedTouches": {},
            "stuck": false,
        })
    }

    pub fn snapshot(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("connected".into(), json!(self.connected));
        obj.insert("deviceName".into(), json!(self.device_name));
        obj.insert("model".into(), self.model_json());
        obj.insert("stuck".into(), json!(false));
        obj.insert("hintsSeen".into(), self.hints_seen.clone());
        obj.insert("ancMode".into(), json!(self.anc_mode.as_str()));
        obj.insert("battery".into(), Value::Object(self.battery.clone()));
        obj.insert("gestures".into(), Value::Object(self.gestures.clone()));
        obj.insert("ancCycleMask".into(), json!(self.anc_cycle_mask));
        obj.insert("inEar".into(), json!(self.features.get("in_ear").copied().unwrap_or(true)));
        obj.insert("volumeEnhancer".into(), json!(self.volume_enhancer));
        obj.insert(
            "spatialAudio".into(),
            json!(self.features.get("spatial_audio").copied().unwrap_or(false)),
        );
        obj.insert(
            "gameMode".into(),
            json!(self.features.get("game_mode").copied().unwrap_or(false)),
        );
        obj.insert(
            "hiRes".into(),
            json!(self.features.get("hi_res").copied().unwrap_or(false)),
        );
        obj.insert(
            "windNoise".into(),
            self.features.get("wind_noise").map_or(Value::Null, |v| json!(v)),
        );
        obj.insert(
            "voiceEnhancement".into(),
            self.features.get("voice_enhancement").map_or(Value::Null, |v| json!(v)),
        );
        obj.insert(
            "autoAnswer".into(),
            self.features.get("auto_answer").map_or(Value::Null, |v| json!(v)),
        );
        obj.insert("abilities".into(), self.abilities.clone());
        obj.insert("ringing".into(), json!(self.ringing));
        obj.insert(
            "dualEnabled".into(),
            json!(self.features.get("dual_enabled").copied().unwrap_or(true)),
        );
        obj.insert("devices".into(), self.dual_devices.clone());
        obj.insert("firmware".into(), self.firmware.clone());
        obj.insert("colorId".into(), self.color_id.clone());
        obj.insert("budColor".into(), self.bud_color.clone());
        obj.insert("budLook".into(), self.bud_look.clone());
        obj.insert("eqPreset".into(), json!("Balanced"));
        obj.insert("eqGains".into(), json!([0, 0, 0, 0, 0, 0]));
        obj.insert("eqCustomGains".into(), Value::Null);
        obj.insert("eqOwn".into(), json!([]));
        obj.insert("eqOnBuds".into(), json!(true));
        obj.insert("eqWaiting".into(), json!(false));
        obj.insert("eqBudsPresets".into(), self.eq_presets.clone());
        obj.insert("eqApoText".into(), json!(""));
        obj.insert("hearing".into(), Value::Null);
        obj.insert("hearingOn".into(), json!(false));
        obj.insert("batteryEstimate".into(), json!({}));
        obj.insert("startup".into(), json!(autostart_path().exists()));
        obj.insert("listening".into(), self.stats.summary());
        obj.insert("touchLock".into(), Value::Null);
        obj.insert("autoModes".into(), json!(false));
        obj.insert("autoRules".into(), json!([]));
        obj.insert("shortcuts".into(), json!(false));
        obj.insert("shortcutKeys".into(), json!({}));
        obj.insert("shortcutTaken".into(), json!([]));
        obj.insert("sync".into(), json!({ "paired": false, "devices": [] }));
        obj.insert("welcomed".into(), json!(self.welcomed));
        obj.insert("reminder".into(), json!(false));
        obj.insert("reminderHour".into(), json!(20));
        obj.insert("connectCard".into(), json!(false));
        obj.insert("walkLock".into(), json!(false));
        obj.insert("walkLockDelay".into(), json!(10));
        obj.insert(
            "update".into(),
            json!({
                "version": Value::Null,
                "progress": Value::Null,
                "ready": false,
                "failed": false,
                "checkedAt": Value::Null,
            }),
        );
        obj.insert("version".into(), json!(env!("CARGO_PKG_VERSION")));
        Value::Object(obj)
    }

    pub fn apply_ui_event(&mut self, ev: UiEvent) -> Map<String, Value> {
        let mut patch = Map::new();
        match ev {
            UiEvent::Devices(list) => {
                self.paired = list;
            }
            UiEvent::Connected {
                name,
                address: _,
                service,
            } => {
                self.connected = true;
                self.worn = true;
                self.abilities_noise = None;
                self.reported.clear();
                self.refused.clear();
                self.model_name = Some(name.clone());
                self.service = Some(service);
                if self.device_name == "Your earbuds" {
                    self.device_name = name;
                    patch.insert("deviceName".into(), json!(self.device_name));
                }
                patch.insert("connected".into(), json!(true));
                patch.insert("model".into(), self.model_json());
            }
            UiEvent::Disconnected => {
                self.connected = false;
                self.ringing = false;
                patch.insert("connected".into(), json!(false));
                patch.insert("ringing".into(), json!(false));
            }
            UiEvent::Protocol(dec) => match dec {
                DecodedEvent::Hello {
                    abilities_ring,
                    abilities_eq,
                    abilities_noise,
                } => {
                    self.abilities_noise = Some(abilities_noise);
                    if abilities_noise {
                        self.reported.insert("ancMode".into());
                    }
                    self.abilities = json!({
                        "ring": abilities_ring,
                        "eq": abilities_eq,
                        "noise": abilities_noise,
                        "beep": true,
                    });
                    patch.insert("abilities".into(), self.abilities.clone());
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::Product(p) => {
                    self.product = Some(p);
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::ColorId(c) => {
                    self.color_id = json!(c);
                    patch.insert("colorId".into(), json!(c));
                }
                DecodedEvent::Firmware(fw) => {
                    self.firmware = json!(fw);
                    patch.insert("firmware".into(), self.firmware.clone());
                }
                DecodedEvent::Battery(b) => {
                    if let Some(v) = b.left {
                        self.battery.insert("left".into(), json!(v));
                        self.battery.insert("charging_left".into(), json!(b.charging_left));
                    }
                    if let Some(v) = b.right {
                        self.battery.insert("right".into(), json!(v));
                        self.battery.insert("charging_right".into(), json!(b.charging_right));
                    }
                    if let Some(v) = b.case {
                        self.battery.insert("case".into(), json!(v));
                        self.battery.insert("charging_case".into(), json!(b.charging_case));
                    }
                    patch.insert("battery".into(), Value::Object(self.battery.clone()));
                }
                DecodedEvent::AncMode(mode) => {
                    self.anc_mode = mode;
                    self.reported.insert("ancMode".into());
                    patch.insert("ancMode".into(), json!(mode.as_str()));
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::AncCycleMask(mask) => {
                    self.anc_cycle_mask = mask;
                    self.reported.insert("ancCycleMask".into());
                    patch.insert("ancCycleMask".into(), json!(mask));
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::Gestures(g) => {
                    for (k, v) in g {
                        self.gestures.insert(k, json!(v));
                    }
                    self.reported.insert("gestures".into());
                    patch.insert("gestures".into(), Value::Object(self.gestures.clone()));
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::Features(map) => {
                    for (k, v) in map {
                        self.features.insert(k, v);
                        let js_key = match k {
                            "in_ear" => "inEar",
                            "game_mode" => "gameMode",
                            "spatial_audio" => "spatialAudio",
                            "hi_res" => "hiRes",
                            "wind_noise" => "windNoise",
                            "voice_enhancement" => "voiceEnhancement",
                            "auto_answer" => "autoAnswer",
                            "dual_enabled" => "dualEnabled",
                            _ => continue,
                        };
                        self.reported.insert(js_key.into());
                        patch.insert(js_key.into(), json!(v));
                    }
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::VolumeEnhancer(on) => {
                    self.volume_enhancer = on;
                    self.reported.insert("volumeEnhancer".into());
                    patch.insert("volumeEnhancer".into(), json!(on));
                    patch.insert("model".into(), self.model_json());
                }
                DecodedEvent::EqPresets(presets) => {
                    let arr: Vec<Value> = presets
                        .into_iter()
                        .map(|p| {
                            json!({
                                "id": p.id,
                                "selected": p.selected,
                                "name": p.name,
                                "gains": p.gains,
                            })
                        })
                        .collect();
                    self.eq_presets = Value::Array(arr.clone());
                    patch.insert("eqBudsPresets".into(), Value::Array(arr));
                }
                DecodedEvent::DualDevices(devs) => {
                    let arr: Vec<Value> = devs
                        .into_iter()
                        .map(|d| {
                            json!({
                                "name": d.name,
                                "mac": d.mac,
                                "mac_hex": d.mac_hex,
                                "connected": d.connected,
                                "is_this_device": d.is_this_device,
                                "is_playing": d.is_playing,
                            })
                        })
                        .collect();
                    self.dual_devices = Value::Array(arr.clone());
                    patch.insert("devices".into(), Value::Array(arr));
                }
                DecodedEvent::Worn(w) => {
                    self.worn = w;
                }
            },
        }
        patch
    }
}

pub fn autostart_path() -> PathBuf {
    models::config_dir()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("/tmp"))
        .join("autostart")
        .join("earshot.desktop")
}
