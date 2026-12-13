//! A pipeline's local service is installed only by `rtk init` after a yes in a
//! terminal, and `rtk init -g --uninstall` removes its service but keeps its files.
#![cfg(all(unix, feature = "engine"))]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod common;

const MS_INTEGRITY: &str = "sha512-6FlzubTLZG3J2a/NVCAleEhjzq5oxgHyaCU9yYXvcLsvoVaHJq/s5xXI6/XXP6tz7R9xAOtHnSO/tXtF3WRTlA==";

fn data_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/Application Support/rtk")
    } else {
        home.join(".local/share/rtk")
    }
}

fn service_file(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library/LaunchAgents/app.rtk-ai.dependency.svc.plist")
    } else {
        home.join(".config/systemd/user/rtk-dependency-svc.service")
    }
}

fn stub(bin: &Path, name: &str, body: &str) {
    let path = bin.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write stub");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod stub");
}

fn rtk(home: &Path, bin: &Path, args: &[&str]) -> Command {
    let mut cmd = common::rtk_command();
    let mut paths = vec![bin.to_path_buf()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    cmd.args(args)
        .current_dir(home)
        .env("PATH", std::env::join_paths(paths).expect("test PATH"))
        .env("HOME", home)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("XDG_DATA_HOME", home.join(".local/share"))
        .env("RTK_DB_PATH", home.join("rtk.db"))
        .env("RTK_PROXY_BIND", "127.0.0.1:59998")
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .env("https_proxy", "http://127.0.0.1:1")
        .stdin(Stdio::null());
    cmd
}

fn service_tools(bin: &Path, log: &Path) {
    let record = format!("echo \"$0 $*\" >> '{}'", log.display());
    stub(bin, "launchctl", &record);
    stub(bin, "systemctl", &record);
}

#[test]
fn uninstall_removes_the_service_and_rtks_key_value_but_keeps_the_files() {
    let home = common::tempdir();
    let bin = home.path().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let log = home.path().join("service-tools.log");
    service_tools(&bin, &log);
    let dir = data_dir(home.path()).join("dependencies/svc");
    std::fs::create_dir_all(&dir).expect("dependency dir");
    std::fs::write(
        dir.join(".rtk-dependency.json"),
        r#"{"name":"svc","fingerprint":"x","key_envs":["SVC_TOKEN","USER_TOKEN"]}"#,
    )
    .expect("marker");
    std::fs::write(dir.join("server.mjs"), "").expect("file");
    let service = service_file(home.path());
    std::fs::create_dir_all(service.parent().expect("parent")).expect("service dir");
    std::fs::write(&service, "").expect("service file");
    let settings = home.path().join(".claude/settings.json");
    std::fs::create_dir_all(settings.parent().expect("parent")).expect("claude dir");
    std::fs::write(
        &settings,
        r#"{"env":{"SVC_TOKEN":"local","USER_TOKEN":"theirs"}}"#,
    )
    .expect("settings");

    let out = rtk(home.path(), &bin, &["init", "-g", "--uninstall"])
        .output()
        .expect("run rtk");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(!service.exists(), "the service file stays: {stdout}");
    assert!(dir.join("server.mjs").exists(), "the files were removed");
    assert!(stdout.contains("files kept in"), "{stdout}");
    let calls = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        calls.contains("unload") || calls.contains("disable --now rtk-dependency-svc.service"),
        "{calls}"
    );
    let root: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&settings).expect("settings"))
            .expect("settings json");
    assert_eq!(root["env"], serde_json::json!({ "USER_TOKEN": "theirs" }));
}

#[test]
fn without_a_terminal_init_installs_no_service() {
    let home = common::tempdir();
    let bin = home.path().join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    let log = home.path().join("service-tools.log");
    service_tools(&bin, &log);
    let pipeline = home.path().join("pipeline.toml");
    std::fs::write(
        &pipeline,
        format!(
            "[pipeline]\nname = \"deptest\"\n\n[dependency.svc]\nnpm = \"ms@2.1.3\"\nintegrity = \"{MS_INTEGRITY}\"\nnpm_lock = '{}'\nrun = [\"node\", \"server.mjs\"]\nlisten = \"127.0.0.1:41998\"\n",
            serde_json::json!({
                "lockfileVersion": 3,
                "packages": {
                    "": { "dependencies": { "ms": "2.1.3" } },
                    "node_modules/ms": {
                        "version": "2.1.3",
                        "resolved": "https://registry.npmjs.org/ms/-/ms-2.1.3.tgz",
                        "integrity": MS_INTEGRITY,
                    },
                },
            })
        ),
    )
    .expect("pipeline");
    stub(
        &bin,
        "gh",
        &format!(
            "case \"$*\" in *contents/pipeline.toml*) cat '{}';; *) exit 1;; esac",
            pipeline.display()
        ),
    );
    let sha = "a".repeat(40);
    let data = data_dir(home.path());
    std::fs::create_dir_all(&data).expect("data dir");
    std::fs::write(
        data.join("pipeline-catalog.json"),
        serde_json::json!({
            "generated": "2099-01-01T00:00:00.000Z",
            "pipelines": [{
                "id": "tester/rtk-pipeline-deptest",
                "name": "deptest",
                "sha": sha,
                "install": format!("rtk pipeline add github:tester/rtk-pipeline-deptest@{sha}"),
            }],
        })
        .to_string(),
    )
    .expect("catalog");

    let out = rtk(
        home.path(),
        &bin,
        &["init", "-g", "--agent", "claude", "--pipeline", "deptest"],
    )
    .env("RTK_TELEMETRY_DISABLED", "1")
    .output()
    .expect("run rtk");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stdout.contains("installs only after a yes"),
        "{stdout}\n{stderr}"
    );
    assert!(!data.join("dependencies").exists(), "{stdout}");
    assert!(!service_file(home.path()).exists());
    assert!(!log.exists(), "a service tool ran");
}
