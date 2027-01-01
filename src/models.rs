use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::RegexBuilder;
use serde_json::{Map, Value, json};
use std::fs;
use std::path::{Path, PathBuf};

pub fn find_assets_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors() {
            if ancestor.join("ui/web/index.html").is_file() {
                return ancestor.to_path_buf();
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for ancestor in cwd.ancestors() {
            if ancestor.join("ui/web/index.html").is_file() {
                return ancestor.to_path_buf();
            }
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn config_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("earshot");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("earshot");
    }
    PathBuf::from("/tmp/earshot")
}

pub fn load_json(name: &str) -> Map<String, Value> {
    let path = config_dir().join(name);
    let Ok(text) = fs::read_to_string(path) else {
        return Map::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_json(name: &str, value: &Value) {
    let dir = config_dir();
    if fs::create_dir_all(&dir).is_ok() {
        if let Ok(text) = serde_json::to_string(value) {
            let _ = fs::write(dir.join(name), text);
        }
    }
}

fn load_catalog(assets_dir: &Path) -> Map<String, Value> {
    let path = assets_dir.join("models/models.json");
    let Ok(text) = fs::read_to_string(path) else {
        return Map::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn list_models(assets_dir: &Path) -> Value {
    let catalog = load_catalog(assets_dir);
    let mut out = Vec::new();
    for (key, model) in &catalog {
        if key == "plain" {
            continue;
        }
        let Some(title) = model.get("title").and_then(Value::as_str) else {
            continue;
        };
        let colors = if let Some(tints) = model.get("tints").and_then(Value::as_array) {
            tints.clone()
        } else if let Some(cmap) = model.get("colors").and_then(Value::as_object) {
            cmap.values()
                .filter_map(|c| c.get("chip")?.as_array()?.first().cloned())
                .collect()
        } else {
            Vec::new()
        };
        out.push(json!({ "name": title, "colors": colors }));
    }
    Value::Array(out)
}

pub fn get_model(assets_dir: &Path, name: &str, product: Option<&str>) -> Value {
    let catalog = load_catalog(assets_dir);
    let mut found_key: Option<String> = None;

    for (key, model) in &catalog {
        if let Some(pat) = model.get("match").and_then(Value::as_str) {
            if let Ok(re) = RegexBuilder::new(pat).case_insensitive(true).build() {
                if re.is_match(name) {
                    found_key = Some(key.clone());
                    break;
                }
            }
        }
    }
    if found_key.is_none() {
        if let Some(prod) = product {
            for (key, model) in &catalog {
                if let Some(prods) = model.get("products").and_then(Value::as_array) {
                    if prods.iter().any(|p| p.as_str() == Some(prod)) {
                        found_key = Some(key.clone());
                        break;
                    }
                }
            }
        }
    }

    let Some(key) = found_key else {
        return Value::Null;
    };
    let Some(mut model) = catalog.get(&key).cloned() else {
        return Value::Null;
    };

    let mut data_urls = Vec::new();
    if let Some(files) = model.get("files").and_then(Value::as_array) {
        for f in files {
            let Some(fname) = f.get("name").and_then(Value::as_str) else {
                continue;
            };
            let bin_path = assets_dir.join("models").join(fname);
            let Ok(bytes) = fs::read(bin_path) else {
                return Value::Null;
            };
            let b64 = STANDARD.encode(bytes);
            data_urls.push(Value::String(format!(
                "data:application/octet-stream;base64,{b64}"
            )));
        }
    }

    if let Some(obj) = model.as_object_mut() {
        obj.insert("files".to_string(), Value::Array(data_urls));
        obj.insert("id".to_string(), Value::String(key));
    }
    model
}
