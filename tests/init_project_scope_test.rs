//! A project `rtk init` installs the Claude Code hook in the project's personal
//! settings file, keeps that file out of commits the way Claude Code does, and
//! `rtk init --uninstall` takes it out again.

use std::path::Path;
use std::process::{Output, Stdio};

mod common;

const PATTERN: &str = "**/.claude/settings.local.json";

fn init(dir: &Path, home: &Path, args: &[&str]) -> Output {
    common::rtk_command()
        .arg("init")
        .args(args)
        .current_dir(dir)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("RTK_TELEMETRY_DISABLED", "1")
        .stdin(Stdio::null())
        .output()
        .expect("run rtk init")
}

fn local_settings(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(".claude").join("settings.local.json")).unwrap_or_default()
}

fn excludes(home: &Path) -> String {
    std::fs::read_to_string(home.join(".config").join("git").join("ignore")).unwrap_or_default()
}

fn untracked(repo: &Path, home: &Path) -> String {
    let mut git = common::native_command("git");
    common::isolate_git(&mut git);
    let out = git
        .args(["status", "--porcelain", "--untracked-files=all"])
        .current_dir(repo)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join(".config"))
        .output()
        .expect("run git status");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn project_init_installs_the_hook_in_the_personal_file_and_keeps_it_out_of_commits() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    for _ in 0..2 {
        let out = init(repo.path(), home.path(), &[]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert!(
        local_settings(repo.path()).contains("rtk hook claude"),
        "{}",
        local_settings(repo.path())
    );
    assert!(!home.path().join(".claude").join("settings.json").exists());
    assert_eq!(excludes(home.path()).matches(PATTERN).count(), 1);
    let status = untracked(repo.path(), home.path());
    assert!(!status.contains("settings.local.json"), "{status}");
}

#[test]
fn a_file_the_repository_already_ignores_adds_nothing_to_the_global_excludes() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    std::fs::write(
        repo.path().join(".gitignore"),
        ".claude/settings.local.json\n",
    )
    .expect("write .gitignore");
    let out = init(repo.path(), home.path(), &[]);
    assert!(out.status.success());
    assert!(local_settings(repo.path()).contains("rtk hook claude"));
    assert_eq!(excludes(home.path()), "");
}

#[test]
fn outside_a_repository_the_hook_is_installed_and_no_excludes_file_is_written() {
    let dir = common::tempdir();
    let home = common::tempdir();
    let out = init(dir.path(), home.path(), &[]);
    assert!(out.status.success());
    assert!(local_settings(dir.path()).contains("rtk hook claude"));
    assert_eq!(excludes(home.path()), "");
}

#[test]
fn project_uninstall_removes_what_project_init_wrote() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    assert!(init(repo.path(), home.path(), &[]).status.success());
    let out = init(repo.path(), home.path(), &["--uninstall"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("RTK uninstalled from this project"),
        "{stdout}"
    );
    assert!(!local_settings(repo.path()).contains("rtk hook claude"));
    let claude_md = std::fs::read_to_string(repo.path().join("CLAUDE.md")).unwrap_or_default();
    assert!(!claude_md.contains("rtk-instructions"), "{claude_md}");
}

#[test]
fn the_backup_of_a_personal_settings_file_stays_out_of_the_project() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    let claude = repo.path().join(".claude");
    std::fs::create_dir_all(&claude).expect("create .claude");
    std::fs::write(
        claude.join("settings.local.json"),
        r#"{"permissions":{"allow":["Bash(ls:*)"]}}"#,
    )
    .expect("write settings.local.json");
    for args in [&[][..], &["--uninstall"][..]] {
        let out = init(repo.path(), home.path(), args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let left: Vec<String> = std::fs::read_dir(&claude)
        .expect("read .claude")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, ["settings.local.json"], "{left:?}");
    assert!(local_settings(repo.path()).contains("Bash(ls:*)"));
    let status = untracked(repo.path(), home.path());
    assert!(!status.contains(".claude"), "{status}");
}

#[test]
fn a_project_run_that_does_not_patch_names_the_personal_file() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    let out = init(repo.path(), home.path(), &["--no-patch"]);
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("settings.local.json"), "{stdout}");
    assert!(!stdout.contains(".claude/settings.json"), "{stdout}");
}

#[test]
fn show_reports_the_project_hook() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    assert!(init(repo.path(), home.path(), &[]).status.success());
    let out = init(repo.path(), home.path(), &["--show"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("This project") && stdout.contains("RTK hook configured"),
        "{stdout}"
    );
}

#[test]
fn a_project_opencode_uninstall_is_refused_and_keeps_the_project_hook() {
    let repo = common::temp_git_repo();
    let home = common::tempdir();
    assert!(init(repo.path(), home.path(), &[]).status.success());
    let out = init(repo.path(), home.path(), &["--opencode", "--uninstall"]);
    assert!(!out.status.success());
    assert!(local_settings(repo.path()).contains("rtk hook claude"));
}
