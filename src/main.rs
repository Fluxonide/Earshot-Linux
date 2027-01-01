mod bluetooth;
mod bridge;
mod models;
mod protocol;
mod state;
mod stats;

use bluetooth::{UiEvent, start_worker};
use bridge::{BRIDGE_JS, eval_js, handle_bridge, push_update};
use gtk4::prelude::*;
use gtk4::{gdk, glib};
use libadwaita as adw;
use serde_json::Value;
use state::AppState;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc;
use webkit6::prelude::*;
use webkit6::{
    UserContentInjectedFrames, UserContentManager, UserScript, UserScriptInjectionTime, WebView,
};

const APP_ID: &str = "io.github.fluxonide.Earshot";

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
    webview.set_zoom_level(1.0);
    webview.connect_zoom_level_notify(|wv| {
        if (wv.zoom_level() - 1.0).abs() > 0.001 {
            wv.set_zoom_level(1.0);
        }
    });
    let pinch_block = gtk4::GestureZoom::new();
    pinch_block.set_propagation_phase(gtk4::PropagationPhase::Capture);
    pinch_block.connect_begin(|g, _| {
        g.set_state(gtk4::EventSequenceState::Claimed);
    });
    webview.add_controller(pinch_block);
    if let Some(ctx) = webview.context() {
        ctx.set_cache_model(webkit6::CacheModel::DocumentViewer);
    }
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(&webview) {
        settings.set_allow_file_access_from_file_urls(true);
        settings.set_allow_universal_access_from_file_urls(true);
        settings.set_enable_page_cache(false);
        settings.set_enable_dns_prefetching(false);
        settings.set_enable_back_forward_navigation_gestures(false);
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
         window.earshot-rounded.maximized, window.earshot-rounded.fullscreen { border-radius: 0; }
         overlay.earshot-rounded-clip { border-radius: 14px; }
         window.earshot-rounded.maximized overlay.earshot-rounded-clip,
         window.earshot-rounded.fullscreen overlay.earshot-rounded-clip { border-radius: 0; }",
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
        .margin_top(15)
        .margin_end(14)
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

    gtk4::Window::set_default_icon_name("earshot");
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
            if w.is_fullscreen() {
                w.unfullscreen();
            } else if w.is_maximized() {
                w.unmaximize();
            } else {
                w.maximize();
            }
        });
    }
    {
        let mb = max_btn.clone();
        window.connect_maximized_notify(move |w| {
            mb.set_icon_name(if w.is_maximized() {
                "window-restore-symbolic"
            } else {
                "window-maximize-symbolic"
            });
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
                "hide_to_tray" => {
                    win.minimize();
                    Value::Null
                }
                "exit_app" => {
                    st.borrow_mut().stats.save();
                    win.close();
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
                let patch = st.borrow_mut().apply_ui_event(ev);
                if !patch.is_empty() {
                    push_update(&wv, Value::Object(patch));
                }
            }
            glib::ControlFlow::Continue
        });
    }

    // Track listening stats every 15s and save on exit
    {
        let st = state.clone();
        let wv = webview.clone();
        glib::timeout_add_seconds_local(15, move || {
            let mut s = st.borrow_mut();
            let connected = s.connected;
            let worn = s.worn;
            let mode = s.anc_mode;
            if s.stats.tick(connected, worn, mode, 0.25) {
                let summary = s.stats.summary();
                drop(s);
                push_update(&wv, serde_json::json!({ "listening": summary }));
            }
            glib::ControlFlow::Continue
        });
    }
    {
        let st = state.clone();
        window.connect_close_request(move |_| {
            st.borrow_mut().stats.save();
            glib::Propagation::Proceed
        });
    }

    window.present();
    webview.grab_focus();
}
