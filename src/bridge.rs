use crate::bluetooth::Command;
use crate::models;
use crate::protocol::AncMode;
use crate::state::AppState;
use gtk4::gio;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::process::Command as OsCommand;
use std::rc::Rc;
use std::sync::mpsc;
use webkit6::WebView;
use webkit6::prelude::*;

pub const BRIDGE_JS: &str = r#"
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
      html, body {
        user-select: none !important;
        -webkit-user-select: none !important;
        touch-action: pan-x pan-y !important;
      }
      input, textarea, [contenteditable="true"], pre {
        user-select: text !important;
        -webkit-user-select: text !important;
      }
      .topbar-actions { margin-right: 112px !important; }
      @media (min-width: 1200px) {
        .sidebar { width: clamp(248px, 18vw, 320px) !important; }
        .page { padding-top: 0 !important; }
        .stack { width: min(100% - 64px, 1400px) !important; }
        #page-home .stack { min-height: calc(100% - 16px) !important; }
      }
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
  document.addEventListener("wheel", (e) => {
    if (e.ctrlKey || e.metaKey) e.preventDefault();
  }, { passive: false });
  document.addEventListener("gesturestart", (e) => e.preventDefault());
  document.addEventListener("gesturechange", (e) => e.preventDefault());
  document.addEventListener("keydown", (e) => {
    if ((e.ctrlKey || e.metaKey) && ["+", "=", "-", "_", "0"].includes(e.key)) {
      e.preventDefault();
      return;
    }
    if (e.key !== "ArrowUp" && e.key !== "ArrowDown") return;
    const active = document.activeElement;
    const inSidebar = active && active.closest && active.closest(".sidebar");
    const onControl = active && active.closest && active.closest("input, textarea, select, [role='slider'], [role='tablist'], [role='listbox'], .chart");
    if (!inSidebar && onControl) return;
    const items = Array.from(document.querySelectorAll(".sidebar .nav-item"))
      .filter((el) => !el.hidden && el.offsetParent !== null);
    if (items.length === 0) return;
    const current = inSidebar
      ? active.closest(".nav-item")
      : (document.querySelector(".sidebar .nav-item.is-active") || items[0]);
    const idx = items.indexOf(current);
    if (idx === -1) return;
    e.preventDefault();
    const next = items[(idx + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length];
    next.focus();
    next.click();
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

pub fn eval_js(webview: &WebView, script: &str) {
    webview.evaluate_javascript(script, None, None, gio::Cancellable::NONE, |res| {
        if let Err(e) = res {
            eprintln!("[JS eval err] {e}");
        }
    });
}

pub fn push_update(webview: &WebView, patch: Value) {
    if let Ok(json_str) = serde_json::to_string(&patch) {
        eval_js(webview, &format!("window.__budsUpdate?.({json_str});"));
    }
}

pub fn handle_bridge(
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
                .arg("https://github.com/Fluxonide/Earshot-Linux")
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
        "set_startup" => {
            if let Some(enabled) = args.first().and_then(Value::as_bool) {
                let path = crate::state::autostart_path();
                if enabled {
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let exe = std::env::current_exe()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|_| "earshot".to_string());
                    let entry = format!(
                        "[Desktop Entry]\nType=Application\nName=Earshot\nExec={exe}\nIcon=earshot\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
                    );
                    let _ = std::fs::write(&path, entry);
                } else if path.exists() {
                    let _ = std::fs::remove_file(&path);
                }
                return json!(true);
            }
            json!(false)
        }
        "set_eq" => json!({ "status": "Active on your buds" }),
        "set_eq_on_buds" => json!(true),
        "is_worn" => json!(true),
        "refresh_listening" => {
            push_update(wv, json!({ "listening": state.borrow().stats.summary() }));
            Value::Null
        }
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
