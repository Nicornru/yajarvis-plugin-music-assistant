//! Persistent plugin state stored in the plugin data directory (`state.json`, `profile_tokens.json`).

use crate::ma::normalize_token;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub const LOCAL_SENDSPIN_ID: &str = "__local__";
pub const MODE_MA_PLAYER: &str = "ma_player";
pub const MODE_LOCAL_SENDSPIN: &str = "local_sendspin";

fn default_player_mode() -> String {
    MODE_MA_PLAYER.to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PersistedState {
    #[serde(default)]
    pub selected_player_id: String,
    #[serde(default)]
    pub selected_player_name: String,
    #[serde(default = "default_player_mode")]
    pub player_mode: String,
    #[serde(default)]
    pub sendspin_client_id: String,
    #[serde(default)]
    pub seen_profiles: BTreeSet<String>,
}

impl Default for PersistedState {
    fn default() -> Self {
        Self {
            selected_player_id: String::new(),
            selected_player_name: String::new(),
            player_mode: default_player_mode(),
            sendspin_client_id: String::new(),
            seen_profiles: BTreeSet::new(),
        }
    }
}

/// Generates a stable-looking Sendspin client ID (`yajarvis-<8 hex>`).
pub fn generate_sendspin_client_id() -> String {
    use std::hash::{Hash, Hasher};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    let hash = hasher.finish();
    format!("yajarvis-{:08x}", (hash & 0xffff_ffff) as u32)
}

/// Ensures `state.sendspin_client_id` is populated; returns `true` if it was generated.
pub fn ensure_sendspin_client_id(state: &mut PersistedState) -> bool {
    if !state.sendspin_client_id.trim().is_empty() {
        return false;
    }
    state.sendspin_client_id = generate_sendspin_client_id();
    true
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceprintInfo {
    pub id: String,
    pub name: String,
}

/// Reads enrolled biometry users (`id`, `name`) from `../../../voiceprints.json` (read-only).
/// Embeddings and all other fields are immediately discarded.
pub fn discover_voiceprints(data_dir: &Path) -> Vec<VoiceprintInfo> {
    let mut out = Vec::new();
    let Some(root) = data_dir
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
    else {
        return out;
    };
    let Ok(raw) = fs::read_to_string(root.join("voiceprints.json")) else {
        return out;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return out;
    };
    let Some(arr) = val
        .as_array()
        .or_else(|| val.get("voiceprints").and_then(serde_json::Value::as_array))
    else {
        return out;
    };
    for item in arr {
        let Some(id) = item
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        out.push(VoiceprintInfo {
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }
    out
}

/// Discovers human-readable `(profile_id, label)` entries from YaJarvis core files
/// (`../../../settings.json` and `../../../voiceprints.json`) in read-only mode.
/// Only `profiles[].{id, name}` and `voiceprints[].{name, profile_id}` are read;
/// secrets, tokens, keys, and voice embeddings are immediately discarded.
pub fn discover_jarvis_profiles(data_dir: &Path) -> BTreeMap<String, String> {
    let mut labels = BTreeMap::<String, String>::new();
    let Some(root) = data_dir
        .parent()
        .and_then(Path::parent)
        .and_then(Path::parent)
    else {
        return labels;
    };
    if let Ok(raw) = fs::read_to_string(root.join("settings.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
        && let Some(arr) = val.get("profiles").and_then(serde_json::Value::as_array)
    {
        for item in arr {
            let Some(id) = item
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            labels.insert(id.to_owned(), format!("{name} ({id})"));
        }
    }
    if let Ok(raw) = fs::read_to_string(root.join("voiceprints.json"))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        let items = val
            .as_array()
            .or_else(|| val.get("voiceprints").and_then(serde_json::Value::as_array));
        if let Some(arr) = items {
            let mut people_by_profile = BTreeMap::<String, Vec<String>>::new();
            for item in arr {
                let Some(pid) = item
                    .get("profile_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let Some(person) = item
                    .get("name")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                else {
                    continue;
                };
                let entry = people_by_profile.entry(pid.to_owned()).or_default();
                if !entry.iter().any(|n| n.eq_ignore_ascii_case(person)) {
                    entry.push(person.to_owned());
                }
            }
            for (pid, names) in people_by_profile {
                let who = names.join(", ");
                let merged = match labels.get(&pid) {
                    Some(existing) if !existing.to_lowercase().contains(&who.to_lowercase()) => {
                        format!("{who} — {existing}")
                    }
                    _ => format!("{who} ({pid})"),
                };
                labels.insert(pid, merged);
            }
        }
    }
    labels
}

pub fn load_state(path: &Path) -> PersistedState {
    let Ok(raw) = fs::read_to_string(path) else {
        return PersistedState::default();
    };
    let Ok(mut state) = serde_json::from_str::<PersistedState>(&raw) else {
        return PersistedState::default();
    };
    state.selected_player_id = state.selected_player_id.trim().to_owned();
    state.selected_player_name = state.selected_player_name.trim().to_owned();
    state.player_mode = state.player_mode.trim().to_owned();
    state.sendspin_client_id = state.sendspin_client_id.trim().to_owned();
    if state.player_mode.is_empty() {
        state.player_mode = if state.selected_player_id == LOCAL_SENDSPIN_ID {
            MODE_LOCAL_SENDSPIN.to_owned()
        } else {
            MODE_MA_PLAYER.to_owned()
        };
    }
    state.seen_profiles = state
        .seen_profiles
        .into_iter()
        .filter_map(|p| {
            let trimmed = p.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        })
        .collect();
    state
}

pub fn save_state(path: &Path, state: &PersistedState) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(state)
        .map_err(|e| format!("не удалось сериализовать состояние: {e}"))?;
    write_private_atomic(path, &bytes)
}

pub fn load_profile_tokens(path: &Path) -> BTreeMap<String, String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return BTreeMap::new();
    };
    let Ok(map) = serde_json::from_str::<BTreeMap<String, String>>(&raw) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(k, v)| {
            let key = k.trim();
            if key.is_empty() {
                return None;
            }
            normalize_token(&v).map(|tok| (key.to_owned(), tok))
        })
        .collect()
}

pub fn save_profile_tokens(path: &Path, tokens: &BTreeMap<String, String>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(tokens)
        .map_err(|e| format!("не удалось сериализовать привязки пользователей: {e}"))?;
    write_private_atomic(path, &bytes)
}

fn open_private_write(path: &Path) -> std::io::Result<fs::File> {
    let mut opts = OpenOptions::new();
    opts.create(true).truncate(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

#[cfg(unix)]
fn set_private_permissions(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
}

#[cfg(not(unix))]
fn set_private_permissions(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Writes `bytes` into `{file}.tmp` with `0600` permissions (on unix) and atomically renames to `path`.
pub fn write_private_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)
        .map_err(|e| format!("не удалось создать каталог данных плагина: {e}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "некорректный путь файла состояния плагина".to_owned())?;
    let tmp_path = parent.join(format!("{file_name}.tmp"));
    let result = (|| -> std::io::Result<()> {
        let mut file = open_private_write(&tmp_path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        set_private_permissions(&tmp_path)?;
        fs::rename(&tmp_path, path)?;
        set_private_permissions(path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("не удалось сохранить файл состояния плагина: {e}"));
    }
    Ok(())
}
