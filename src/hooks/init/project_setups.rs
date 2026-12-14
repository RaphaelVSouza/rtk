//! The projects whose `.claude/settings.local.json` a project `rtk init` left
//! an rtk hook or a dependency key in, so `rtk init -g --uninstall` can take
//! them out again after the project itself is out of sight.

use crate::core::user_dirs;
use std::path::{Path, PathBuf};

const FILE: &str = "init-projects.json";

fn list_path() -> Option<PathBuf> {
    user_dirs::data().map(|dir| dir.join(FILE))
}

fn read_list(path: &Path) -> Vec<PathBuf> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<PathBuf>>(&text).ok())
        .unwrap_or_default()
}

pub(super) fn holds_rtk(settings: &Path) -> bool {
    let Ok(Some(mut root)) = super::read_json_file(settings) else {
        return false;
    };
    #[cfg(feature = "engine")]
    {
        let keys = crate::core::deps::recorded_key_envs();
        let has_key = root
            .get("env")
            .and_then(|env| env.as_object())
            .is_some_and(|env| {
                keys.iter().any(|key| {
                    env.get(key).and_then(|v| v.as_str()) == Some(super::dependency::KEY_VALUE)
                })
            });
        if has_key {
            return true;
        }
    }
    super::claude::remove_hook_from_json(&mut root)
}

pub(super) fn record_if_set_up(settings: &Path) {
    if !holds_rtk(settings) {
        return;
    }
    let Ok(settings) = std::path::absolute(settings) else {
        return;
    };
    let Some(project) = settings.parent().and_then(Path::parent) else {
        return;
    };
    let project = project.to_path_buf();
    if project.as_os_str().is_empty() {
        return;
    }
    let Some(path) = list_path() else {
        return;
    };
    let mut list = read_list(&path);
    if list.contains(&project) {
        return;
    }
    list.push(project);
    let written = serde_json::to_string_pretty(&list)
        .map_err(anyhow::Error::from)
        .and_then(|text| {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            super::atomic_write(&path, &text)
        });
    if let Err(e) = written {
        eprintln!(
            "  [warn] {} was not updated: {e:#}; `rtk init --uninstall` in this project removes its hook.",
            path.display()
        );
    }
}

pub(super) fn settings_to_clean() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = list_path()
        .map(|path| read_list(&path))
        .unwrap_or_default()
        .into_iter()
        .map(|project| {
            project
                .join(".claude")
                .join(crate::hooks::constants::SETTINGS_LOCAL_JSON)
        })
        .filter(|settings| settings.is_file())
        .collect();
    let here = std::path::absolute(super::claude::project_local_settings())
        .unwrap_or_else(|_| super::claude::project_local_settings());
    if !out.contains(&here) && holds_rtk(&here) {
        out.push(here);
    }
    out
}

pub(super) fn forget() {
    let Some(path) = list_path() else {
        return;
    };
    if path.exists() {
        // nosemgrep: filesystem-deletion -- rtk's own list of the projects it set up, cleaned by the full uninstall
        let _ = std::fs::remove_file(&path);
    }
}
