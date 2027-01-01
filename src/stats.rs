use crate::models;
use crate::protocol::AncMode;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::process::Command as OsCommand;

const FILE: &str = "listening.json";

pub struct ListeningStats {
    days: BTreeMap<String, [f64; 4]>,
    dirty: bool,
    ticks_since_save: u8,
}

impl ListeningStats {
    pub fn load() -> Self {
        let mut days = BTreeMap::new();
        let saved = models::load_json(FILE);
        if let Some(map) = saved.get("days").and_then(Value::as_object) {
            for (date, val) in map {
                if let Some(arr) = val.as_array() {
                    if arr.len() >= 4 {
                        let row = [
                            arr[0].as_f64().unwrap_or(0.0),
                            arr[1].as_f64().unwrap_or(0.0),
                            arr[2].as_f64().unwrap_or(0.0),
                            arr[3].as_f64().unwrap_or(0.0),
                        ];
                        days.insert(date.clone(), row);
                    }
                }
            }
        }
        Self {
            days,
            dirty: false,
            ticks_since_save: 0,
        }
    }

    pub fn tick(&mut self, connected: bool, worn: bool, mode: AncMode, dt_minutes: f64) -> bool {
        if !connected || !worn {
            return false;
        }
        let today = today_ymd();
        let row = self.days.entry(today).or_insert([0.0; 4]);
        row[3] += dt_minutes;

        if is_audio_playing() {
            let idx = match mode {
                AncMode::Off => 2,
                AncMode::Transparency => 1,
                _ => 0,
            };
            row[idx] += dt_minutes;
        }

        self.dirty = true;
        self.ticks_since_save = self.ticks_since_save.saturating_add(1);
        if self.ticks_since_save >= 4 {
            self.save();
        }
        true
    }

    pub fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let mut map = Map::new();
        for (date, row) in &self.days {
            map.insert(
                date.clone(),
                json!([
                    (row[0] * 100.0).round() / 100.0,
                    (row[1] * 100.0).round() / 100.0,
                    (row[2] * 100.0).round() / 100.0,
                    (row[3] * 100.0).round() / 100.0,
                ]),
            );
        }
        models::save_json(FILE, &json!({ "days": Value::Object(map) }));
        self.dirty = false;
        self.ticks_since_save = 0;
    }

    pub fn summary(&self) -> Value {
        let mut map = Map::new();
        for (date, row) in &self.days {
            map.insert(
                date.clone(),
                json!([
                    row[0].round() as i64,
                    row[1].round() as i64,
                    row[2].round() as i64,
                    row[3].round() as i64,
                ]),
            );
        }
        json!({
            "today": today_ymd(),
            "days": Value::Object(map),
            "devices": [],
        })
    }
}

pub fn today_ymd() -> String {
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!(
            "{:04}-{:02}-{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday
        )
    }
}

fn is_audio_playing() -> bool {
    let Ok(out) = OsCommand::new("pactl")
        .args(["-f", "json", "list", "sink-inputs"])
        .output()
    else {
        return false;
    };
    if !out.status.success() {
        return false;
    }
    let Ok(list) = serde_json::from_slice::<Vec<Value>>(&out.stdout) else {
        return false;
    };
    list.iter().any(|item| {
        !item.get("corked").and_then(Value::as_bool).unwrap_or(false)
            && !item.get("mute").and_then(Value::as_bool).unwrap_or(false)
    })
}
