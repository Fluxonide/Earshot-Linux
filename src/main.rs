mod bluetooth;
mod models;
mod protocol;

use bluetooth::{Command, PairedBuds, UiEvent, start_worker};
use gtk4::{gdk, gio, glib};
use gtk4::prelude::*;
use libadwaita as adw;
use protocol::{AncMode, DecodedEvent};
use serde_json::{Map, Value, json};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command as OsCommand;
use std::rc::Rc;
use std::sync::mpsc;
use webkit6::prelude::*;
use webkit6::{
    UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime, WebView,
};

const APP_ID: &str = "io.github.samiifound.Earshot";
const BRIDGE_JS: &str = r#"
(function () {
  const pending = new Map();
  let nextId = 1;
  window.__earshotResolve = function (id, ok, value) {
    const entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    if (ok) entry.resolve(value);
    else entry.reject(new Error(String(value || "Bridge error")));
  };
  const api = new Proxy({}, {
    get(_, method) {
      return (...args) => new Promise((resolve, reject) => {
        const id = nextId++;
        pending.set(id, { resolve, reject });
        window.webkit.messageHandlers.earshot.postMessage(
          JSON.stringify({ id, method: String(method), args })
        );
      });
    }
  });
  window.pywebview = { api };
  const injectStyle = () => {
    if (document.getElementById("earshot-linux-style")) return;
    const style = document.createElement("style");
    style.id = "earshot-linux-style";
    style.textContent = `
      .topbar-actions { margin-right: 112px !important; }
      .topbar { user-select: none !important; -webkit-user-select: none !important; }
    `;
    (document.head || document.documentElement).appendChild(style);
  };
  document.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    const bar = e.target && e.target.closest ? e.target.closest(".topbar") : null;
    if (!bar || e.target.closest("button, a, input, select")) return;
    api.start_drag();
  });
  document.addEventListener("dblclick", (e) => {
    const bar = e.target && e.target.closest ? e.target.closest(".topbar") : null;
    if (!bar || e.target.closest("button, a, input, select")) return;
    api.toggle_maximize();
  });
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => {
      injectStyle();
      window.dispatchEvent(new Event("pywebviewready"));
    });
  } else {
    injectStyle();
    queueMicrotask(() => window.dispatchEvent(new Event("pywebviewready")));
  }
})();
"#;

struct AppState {
    assets_dir: PathBuf,
    connected: bool,
    device_name: String,
    model_name: Option<String>,
    product: Option<String>,
    service: Option<&'static str>,
    anc_mode: AncMode,
    anc_cycle_mask: u8,
    battery: Map<String, Value>,
    gestures: Map<String, Value>,
    features: HashMap<&'static str, bool>,
    volume_enhancer: bool,
    ringing: bool,
    dual_devices: Value,
    firmware: Value,
    color_id: Value,
    eq_presets: Value,
    abilities: Value,
    theme_choice: String,
    bud_color: Value,
    bud_look: Value,
    hints_seen: Value,
    welcomed: bool,
    paired: Vec<PairedBuds>,
}

impl AppState {
    fn new(assets_dir: PathBuf) -> Self {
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
        }
    }

    fn theme_mode(&self) -> &'static str {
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

    fn theme_json(&self) -> Value {
        json!({ "mode": self.theme_mode(), "override": self.theme_choice })
    }

    fn model_json(&self) -> Value {
        let name = self.model_name.as_deref().unwrap_or("");
        let known = name.is_empty() || name.to_lowercase().contains("buds air 7");
        json!({
            "name": if name.is_empty() { Value::Null } else { Value::String(name.to_string()) },
            "product": self.product,
            "known": known,
            "levels": ["OFF", "TRANSPARENCY", "ANC_MILD", "ANC_MODERATE", "ANC_MAX", "ANC_SMART"],
            "has": Value::Null,
            "listed": [],
            "codec": "LHDC",
            "extras": [],
            "trying": [],
            "offer": [],
            "refused": [],
            "touches": [],
            "refusedTouches": [],
            "stuck": false,
        })
    }

    fn snapshot(&self) -> Value {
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
        obj.insert("listening".into(), json!({ "today": 0, "week": [], "days": 0 }));
        obj.insert("touchLock".into(), json!({}));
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
}

fn autostart_path() -> PathBuf {
    models::config_dir()
        .parent()
        .unwrap_or_else(|| std::path::Path::new("/tmp"))
        .join("autostart")
        .join("earshot.desktop")
}

fn eval_js(webview: &WebView, script: &str) {
    webview.evaluate_javascript(script, None, None, gio::Cancellable::NONE, |res| {
        if let Err(e) = res {
            eprintln!("[JS eval err] {e}");
        }
    });
}

fn push_update(webview: &WebView, patch: Value) {
    if let Ok(json_str) = serde_json::to_string(&patch) {
        eval_js(webview, &format!("window.__budsUpdate?.({json_str});"));
    }
}

fn main() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run()
}

fn build_ui(app: &adw::Application) {
    if let Some(win) = app.active_window() {
        win.present();
        return;
    }

    let assets_dir = models::find_assets_dir();
    let state = Rc::new(RefCell::new(AppState::new(assets_dir.clone())));

    let (ui_tx, ui_rx) = mpsc::channel::<UiEvent>();
    let cmd_tx = start_worker(move |ev| {
        let _ = ui_tx.send(ev);
    });

    let ucm = UserContentManager::new();
    ucm.register_script_message_handler("earshot", None);
    let script = UserScript::new(
        BRIDGE_JS,
        UserContentInjectedFrames::TopFrame,
        UserScriptInjectionTime::Start,
        &[],
        &[],
    );
    ucm.add_script(&script);

    let webview = WebView::builder().user_content_manager(&ucm).build();
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(&webview) {
        settings.set_allow_file_access_from_file_urls(true);
        settings.set_allow_universal_access_from_file_urls(true);
    }

    let bg = if state.borrow().theme_mode() == "Dark" {
        gdk::RGBA::new(0.067, 0.067, 0.067, 1.0)
    } else {
        gdk::RGBA::new(0.937, 0.933, 0.922, 1.0)
    };
    webview.set_background_color(&bg);

    let index_path = assets_dir.join("ui/web/index.html");
    webview.load_uri(&format!("file://{}", index_path.display()));

    let css = gtk4::CssProvider::new();
    css.load_from_string(
        "window.earshot-rounded { border-radius: 14px; }
         window.earshot-rounded.maximized { border-radius: 0; }
         overlay.earshot-rounded-clip { border-radius: 14px; }
         window.earshot-rounded.maximized overlay.earshot-rounded-clip { border-radius: 0; }",
    );
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let overlay = gtk4::Overlay::new();
    overlay.add_css_class("earshot-rounded-clip");
    overlay.set_overflow(gtk4::Overflow::Hidden);
    overlay.set_child(Some(&webview));

    let controls = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(4)
        .halign(gtk4::Align::End)
        .valign(gtk4::Align::Start)
        .margin_top(10)
        .margin_end(12)
        .build();

    let min_btn = gtk4::Button::from_icon_name("window-minimize-symbolic");
    let max_btn = gtk4::Button::from_icon_name("window-maximize-symbolic");
    let close_btn = gtk4::Button::from_icon_name("window-close-symbolic");
    for btn in [&min_btn, &max_btn, &close_btn] {
        btn.add_css_class("flat");
        btn.add_css_class("circular");
        controls.append(btn);
    }
    overlay.add_overlay(&controls);

    let window = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Earshot")
        .decorated(false)
        .default_width(1120)
        .default_height(660)
        .width_request(520)
        .height_request(480)
        .child(&overlay)
        .build();
    window.add_css_class("earshot-rounded");

    {
        let w = window.clone();
        min_btn.connect_clicked(move |_| w.minimize());
    }
    {
        let w = window.clone();
        max_btn.connect_clicked(move |_| {
            if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        });
    }
    {
        let w = window.clone();
        close_btn.connect_clicked(move |_| w.close());
    }

    // Handle JS -> Rust bridge calls
    {
        let st = state.clone();
        let tx = cmd_tx.clone();
        let wv = webview.clone();
        let win = window.clone();
        ucm.connect_script_message_received(Some("earshot"), move |_, msg| {
            let text = msg.to_str();
            let Ok(req) = serde_json::from_str::<Value>(text.as_str()) else {
                return;
            };
            let id = req.get("id").and_then(Value::as_u64).unwrap_or(0);
            let method = req.get("method").and_then(Value::as_str).unwrap_or("");
            let args = req
                .get("args")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();

            let result = match method {
                "start_drag" => {
                    if let (Some(surface), Some(pointer)) = (
                        win.surface().and_then(|s| s.downcast::<gdk::Toplevel>().ok()),
                        gdk::Display::default()
                            .and_then(|d| d.default_seat())
                            .and_then(|s| s.pointer()),
                    ) {
                        if let Some((x, y, _)) = surface.device_position(&pointer) {
                            surface.begin_move(&pointer, 1, x, y, gdk::CURRENT_TIME);
                        }
                    }
                    Value::Null
                }
                "toggle_maximize" => {
                    if win.is_maximized() {
                        win.unmaximize();
                    } else {
                        win.maximize();
                    }
                    Value::Null
                }
                _ => handle_bridge(&st, &tx, &wv, method, &args),
            };
            let json_res = serde_json::to_string(&result).unwrap_or_else(|_| "null".to_string());
            eval_js(&wv, &format!("window.__earshotResolve({id}, true, {json_res});"));
        });
    }

    // System theme change listener
    {
        let st = state.clone();
        let wv = webview.clone();
        adw::StyleManager::default().connect_dark_notify(move |_| {
            let theme = st.borrow().theme_json();
            if let Ok(s) = serde_json::to_string(&theme) {
                eval_js(&wv, &format!("window.__applyTheme?.({s});"));
            }
        });
    }

    // Poll Bluetooth events on the GTK main loop
    {
        let st = state.clone();
        let wv = webview.clone();
        glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            while let Ok(ev) = ui_rx.try_recv() {
                let mut patch = Map::new();
                {
                    let mut s = st.borrow_mut();
                    match ev {
                        UiEvent::Devices(list) => {
                            s.paired = list;
                        }
                        UiEvent::Connected {
                            name,
                            address: _,
                            service,
                        } => {
                            s.connected = true;
                            s.model_name = Some(name.clone());
                            s.service = Some(service);
                            if s.device_name == "Your earbuds" {
                                s.device_name = name;
                                patch.insert("deviceName".into(), json!(s.device_name));
                            }
                            patch.insert("connected".into(), json!(true));
                            patch.insert("model".into(), s.model_json());
                        }
                        UiEvent::Disconnected => {
                            s.connected = false;
                            s.ringing = false;
                            patch.insert("connected".into(), json!(false));
                            patch.insert("ringing".into(), json!(false));
                        }
                        UiEvent::Protocol(dec) => match dec {
                            DecodedEvent::Hello {
                                abilities_ring,
                                abilities_eq,
                                abilities_noise,
                            } => {
                                s.abilities = json!({
                                    "ring": abilities_ring,
                                    "eq": abilities_eq,
                                    "noise": abilities_noise,
                                    "beep": true,
                                });
                                patch.insert("abilities".into(), s.abilities.clone());
                            }
                            DecodedEvent::Product(p) => {
                                s.product = Some(p);
                                patch.insert("model".into(), s.model_json());
                            }
                            DecodedEvent::ColorId(c) => {
                                s.color_id = json!(c);
                                patch.insert("colorId".into(), json!(c));
                            }
                            DecodedEvent::Firmware(fw) => {
                                s.firmware = json!(fw);
                                patch.insert("firmware".into(), s.firmware.clone());
                            }
                            DecodedEvent::Battery(b) => {
                                if let Some(v) = b.left {
                                    s.battery.insert("left".into(), json!(v));
                                    s.battery.insert("charging_left".into(), json!(b.charging_left));
                                }
                                if let Some(v) = b.right {
                                    s.battery.insert("right".into(), json!(v));
                                    s.battery.insert("charging_right".into(), json!(b.charging_right));
                                }
                                if let Some(v) = b.case {
                                    s.battery.insert("case".into(), json!(v));
                                    s.battery.insert("charging_case".into(), json!(b.charging_case));
                                }
                                patch.insert("battery".into(), Value::Object(s.battery.clone()));
                            }
                            DecodedEvent::AncMode(mode) => {
                                s.anc_mode = mode;
                                patch.insert("ancMode".into(), json!(mode.as_str()));
                            }
                            DecodedEvent::AncCycleMask(mask) => {
                                s.anc_cycle_mask = mask;
                                patch.insert("ancCycleMask".into(), json!(mask));
                            }
                            DecodedEvent::Gestures(g) => {
                                for (k, v) in g {
                                    s.gestures.insert(k, json!(v));
                                }
                                patch.insert("gestures".into(), Value::Object(s.gestures.clone()));
                            }
                            DecodedEvent::Features(map) => {
                                for (k, v) in map {
                                    s.features.insert(k, v);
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
                                    patch.insert(js_key.into(), json!(v));
                                }
                            }
                            DecodedEvent::VolumeEnhancer(on) => {
                                s.volume_enhancer = on;
                                patch.insert("volumeEnhancer".into(), json!(on));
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
                                s.eq_presets = Value::Array(arr.clone());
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
                                s.dual_devices = Value::Array(arr.clone());
                                patch.insert("devices".into(), Value::Array(arr));
                            }
                            DecodedEvent::Worn(_) => {}
                        },
                    }
                }
                if !patch.is_empty() {
                    push_update(&wv, Value::Object(patch));
                }
            }
            glib::ControlFlow::Continue
        });
    }

    window.present();
}

fn handle_bridge(
    state: &Rc<RefCell<AppState>>,
    tx: &mpsc::Sender<Command>,
    wv: &WebView,
    method: &str,
    args: &[Value],
) -> Value {
    match method {
        "get_initial_state" => {
            let s = state.borrow();
            json!({ "theme": s.theme_json(), "state": s.snapshot() })
        }
        "set_anc_mode" => {
            if let Some(name) = args.first().and_then(Value::as_str) {
                let mode = AncMode::from_name(name);
                state.borrow_mut().anc_mode = mode;
                let _ = tx.send(Command::SetAnc(mode));
                return json!(true);
            }
            json!(false)
        }
        "set_anc_cycle" => {
            if let Some(mask) = args.first().and_then(Value::as_u64) {
                let m = mask as u8;
                state.borrow_mut().anc_cycle_mask = m;
                let _ = tx.send(Command::SetAncCycle(m));
                return json!(true);
            }
            json!(false)
        }
        "set_gesture" => {
            if let (Some(side), Some(gesture), Some(action)) = (
                args.first().and_then(Value::as_str),
                args.get(1).and_then(Value::as_str),
                args.get(2).and_then(Value::as_u64),
            ) {
                state
                    .borrow_mut()
                    .gestures
                    .insert(format!("{side}:{gesture}"), json!(action));
                let _ = tx.send(Command::SetGesture(
                    side.to_string(),
                    gesture.to_string(),
                    action as u8,
                ));
                return json!(true);
            }
            json!(false)
        }
        "refresh_touch_controls" => {
            let _ = tx.send(Command::RefreshGestures);
            Value::Null
        }
        "set_in_ear" => set_feat(state, tx, "in_ear", args),
        "set_game_mode" => set_feat(state, tx, "game_mode", args),
        "set_spatial_audio" => set_feat(state, tx, "spatial_audio", args),
        "set_hi_res" => set_feat(state, tx, "hi_res", args),
        "set_wind_noise" => set_feat(state, tx, "wind_noise", args),
        "set_voice_enhancement" => set_feat(state, tx, "voice_enhancement", args),
        "set_auto_answer" => set_feat(state, tx, "auto_answer", args),
        "set_dual_connection" => set_feat(state, tx, "dual_enabled", args),
        "set_volume_enhancer" => {
            if let Some(on) = args.first().and_then(Value::as_bool) {
                state.borrow_mut().volume_enhancer = on;
                let _ = tx.send(Command::SetVolumeEnhancer(on));
                return json!(true);
            }
            json!(false)
        }
        "ring_buds" => {
            if let Some(on) = args.first().and_then(Value::as_bool) {
                state.borrow_mut().ringing = on;
                let _ = tx.send(Command::Ring(on));
                return json!(true);
            }
            json!(false)
        }
        "refresh_connections" | "look_at_connections" => {
            let _ = tx.send(Command::RefreshConnections);
            Value::Null
        }
        "device_action" => {
            if let (Some(mac_hex), Some(action)) = (
                args.first().and_then(Value::as_str),
                args.get(1).and_then(Value::as_u64),
            ) {
                let bytes: Vec<u8> = (0..mac_hex.len())
                    .step_by(2)
                    .filter_map(|i| u8::from_str_radix(mac_hex.get(i..i + 2)?, 16).ok())
                    .collect();
                let _ = tx.send(Command::DeviceAction(bytes, action as u8));
            }
            Value::Null
        }
        "reconnect" => {
            let _ = tx.send(Command::Reconnect);
            Value::Null
        }
        "get_model" => {
            let name = args.first().and_then(Value::as_str).unwrap_or("");
            let prod = args.get(1).and_then(Value::as_str);
            let dir = state.borrow().assets_dir.clone();
            models::get_model(&dir, name, prod)
        }
        "list_models" => {
            let dir = state.borrow().assets_dir.clone();
            models::list_models(&dir)
        }
        "set_device_name" => {
            if let Some(name) = args.first().and_then(Value::as_str) {
                let clean = if name.trim().is_empty() {
                    "Your earbuds"
                } else {
                    name.trim()
                };
                state.borrow_mut().device_name = clean.to_string();
                models::save_json("device_name.json", &json!({ "name": clean }));
                push_update(wv, json!({ "deviceName": clean }));
            }
            Value::Null
        }
        "set_bud_color" => {
            let color = args.first().cloned().unwrap_or(Value::Null);
            state.borrow_mut().bud_color = color.clone();
            models::save_json("bud_color.json", &json!({ "color": color }));
            push_update(wv, json!({ "budColor": color }));
            Value::Null
        }
        "set_bud_look" => {
            let look = args.first().cloned().unwrap_or(Value::Null);
            state.borrow_mut().bud_look = look.clone();
            if look.is_object() {
                models::save_json("bud_look.json", &look);
            }
            push_update(wv, json!({ "budLook": look }));
            Value::Null
        }
        "set_theme_override" => {
            if let Some(choice) = args.first().and_then(Value::as_str) {
                if matches!(choice, "auto" | "dark" | "light") {
                    state.borrow_mut().theme_choice = choice.to_string();
                    models::save_json("theme_pref.json", &json!({ "override": choice }));
                    let theme = state.borrow().theme_json();
                    if let Ok(s) = serde_json::to_string(&theme) {
                        eval_js(wv, &format!("window.__applyTheme?.({s});"));
                    }
                }
            }
            Value::Null
        }
        "set_hint_seen" => {
            if let (Some(name), Some(seen)) = (
                args.first().and_then(Value::as_str),
                args.get(1).and_then(Value::as_bool),
            ) {
                let mut s = state.borrow_mut();
                let mut list: Vec<String> = s
                    .hints_seen
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default();
                if seen && !list.iter().any(|x| x == name) {
                    list.push(name.to_string());
                } else if !seen {
                    list.retain(|x| x != name);
                }
                s.hints_seen = json!(list);
                models::save_json("hints.json", &json!({ "seen": s.hints_seen }));
            }
            Value::Null
        }
        "finish_welcome" => {
            state.borrow_mut().welcomed = true;
            models::save_json("welcome.json", &json!({ "seen": true }));
            Value::Null
        }
        "open_website" => {
            let _ = OsCommand::new("xdg-open")
                .arg("https://github.com/samiifound/Earshot")
                .spawn();
            Value::Null
        }
        "open_maker" => {
            let _ = OsCommand::new("xdg-open")
                .arg("https://samiii.framer.website")
                .spawn();
            Value::Null
        }
        "open_bluetooth" => {
            for cmd in [
                "blueman-manager",
                "gnome-control-center",
                "kcmshell6",
                "kcmshell5",
            ] {
                let mut c = OsCommand::new(cmd);
                if cmd == "gnome-control-center" {
                    c.arg("bluetooth");
                } else if cmd.starts_with("kcmshell") {
                    c.arg("kcm_bluetooth");
                }
                if c.spawn().is_ok() {
                    break;
                }
            }
            Value::Null
        }
        "set_eq" => json!({ "status": "Active on your buds" }),
        "set_eq_on_buds" => json!(true),
        "is_worn" => json!(true),
        "list_apps" => json!([]),
        "check_for_update" => json!(false),
        "report" => {
            let s = state.borrow();
            json!(format!(
                "Earshot Linux (Rust)\nModel: {:?}\nProduct: {:?}\nService: {:?}\n",
                s.model_name, s.product, s.service
            ))
        }
        _ => Value::Null,
    }
}

fn set_feat(
    state: &Rc<RefCell<AppState>>,
    tx: &mpsc::Sender<Command>,
    key: &'static str,
    args: &[Value],
) -> Value {
    if let Some(on) = args.first().and_then(Value::as_bool) {
        state.borrow_mut().features.insert(key, on);
        let _ = tx.send(Command::SetFeature(key, on));
        return json!(true);
    }
    json!(false)
}
