use scptdisplay::response::Response;
use serde_json::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

fn bin_path() -> &'static str {
    env!("CARGO_BIN_EXE_scptdisplay")
}

struct TempMockScript {
    dir: PathBuf,
    script_path: PathBuf,
    stdin_capture_path: PathBuf,
}

impl TempMockScript {
    fn new(body: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("scptdisplay-it-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp test dir");
        let script_path = dir.join("mock-osascript.sh");
        let stdin_capture_path = dir.join("stdin.txt");
        let full_script = format!(
            "#!/usr/bin/env sh\ncat > \"{}\"\n{}\n",
            stdin_capture_path.display(),
            body
        );
        fs::write(&script_path, full_script).expect("write mock script");
        let mut perms = fs::metadata(&script_path)
            .expect("stat mock script")
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&script_path, perms).expect("chmod mock script");
        Self {
            dir,
            script_path,
            stdin_capture_path,
        }
    }

    fn captured_stdin(&self) -> String {
        fs::read_to_string(&self.stdin_capture_path).expect("read captured stdin")
    }
}

impl Drop for TempMockScript {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn test_cli_notification_success_exit_0_and_json() {
    let output = Command::new(bin_path())
        .args([
            "--osascript",
            "true",
            "notification",
            "Build completed",
            "--title",
            "CI",
        ])
        .output()
        .expect("run scptdisplay");

    assert!(output.status.success(), "expected exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let parsed: Value = serde_json::from_str(&stdout).expect("valid json");
    assert_eq!(parsed["result"], "ok");
    assert_eq!(parsed["code"], 0);
    assert!(parsed["error"].is_null());
    assert!(parsed["data"]["notification"].is_object());

    let decoded: Response = serde_json::from_str(&stdout).expect("roundtrip Response");
    assert!(!decoded.is_err());
}

#[test]
fn test_cli_notification_failure_exit_1_and_error_json() {
    let output = Command::new(bin_path())
        .args(["--osascript", "false", "notification", "hi"])
        .output()
        .expect("run scptdisplay");

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let parsed: Value = serde_json::from_str(&stdout).expect("valid json");
    assert_eq!(parsed["result"], "error");
    assert_eq!(parsed["code"], 1);
    assert!(parsed["data"].is_null());

    let decoded: Response = serde_json::from_str(&stdout).expect("roundtrip Response");
    assert!(decoded.is_err());
}

#[test]
fn test_cli_alert_repeated_buttons_succeeds_and_too_many_buttons_exits_1() {
    let ok_out = Command::new(bin_path())
        .args([
            "--osascript",
            "true",
            "alert",
            "File not found",
            "--message",
            "Search again?",
            "--as",
            "warning",
            "--buttons",
            "Cancel",
            "--buttons",
            "Search",
            "--default_button",
            "2",
            "--cancel_button",
            "1",
        ])
        .output()
        .expect("run scptdisplay alert");
    assert!(ok_out.status.success(), "expected exit 0");

    let err_out = Command::new(bin_path())
        .args([
            "--osascript",
            "true",
            "alert",
            "Too many",
            "--buttons",
            "1",
            "--buttons",
            "2",
            "--buttons",
            "3",
            "--buttons",
            "4",
        ])
        .output()
        .expect("run scptdisplay alert with 4 buttons");
    assert_eq!(err_out.status.code(), Some(1));
    let stdout = String::from_utf8(err_out.stdout).expect("utf8 stdout");
    let parsed: Value = serde_json::from_str(&stdout).expect("valid json");
    assert_eq!(parsed["result"], "error");
    assert!(parsed["error"]
        .as_str()
        .unwrap_or("")
        .contains("at most 3 buttons"));
}

#[test]
fn test_cli_dialog_mock_osascript_verifies_stdin_and_source_record_parsing() {
    let mock = TempMockScript::new(
        r#"printf '{button returned:"OK", text returned:"hello, world", gave up:false}\n'"#,
    );

    let output = Command::new(bin_path())
        .args([
            "--osascript",
            mock.script_path.to_str().expect("mock path utf8"),
            "dialog",
            "Enter name:",
            "--default_answer",
            "Alice",
            "--buttons",
            "Cancel",
            "--buttons",
            "OK",
            "--default_button",
            "2",
        ])
        .output()
        .expect("run scptdisplay dialog");

    assert!(output.status.success(), "expected exit 0");
    let captured = mock.captured_stdin();
    assert!(captured.contains("display dialog \"Enter name:\n(via scptdisplay)\""));
    assert!(captured.contains("buttons {\"Cancel\",\"OK\"}"));
    assert!(captured.contains("with title \"scptdisplay\""));

    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let parsed: Value = serde_json::from_str(&stdout).expect("valid json");
    assert_eq!(parsed["result"], "ok");
    assert_eq!(parsed["data"]["dialog"]["button"], "OK");
    assert_eq!(parsed["data"]["dialog"]["text"], "hello, world");
    assert_eq!(parsed["data"]["dialog"]["gave_up"], false);
}

#[test]
fn test_cli_spawn_failure_exits_1_with_json_on_stdout() {
    let output = Command::new(bin_path())
        .args([
            "--osascript",
            "/nonexistent/osascript-does-not-exist",
            "notification",
            "hi",
        ])
        .output()
        .expect("run scptdisplay with missing osascript");

    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8(output.stdout).expect("utf8 stdout");
    let parsed: Value = serde_json::from_str(&stdout).expect("valid json");
    assert_eq!(parsed["result"], "error");
    assert!(parsed["code"].is_null());
    assert!(parsed["error"].is_string());
}

#[test]
fn test_readme_cli_examples_succeed() {
    let examples: &[&[&str]] = &[
        &[
            "--osascript",
            "true",
            "notification",
            "Build completed successfully.",
            "--title",
            "CI",
            "--subtitle",
            "scptdisplay",
            "--sound",
            "Glass",
        ],
        &[
            "--osascript",
            "true",
            "notification",
            "--title",
            "Quick Reminder",
        ],
        &[
            "--osascript",
            "true",
            "alert",
            "File not found",
            "--message",
            "Would you like to search again?",
            "--as",
            "warning",
            "--buttons",
            "Cancel",
            "--buttons",
            "Search",
            "--default_button",
            "2",
            "--cancel_button",
            "1",
        ],
        &[
            "--osascript",
            "true",
            "dialog",
            "Enter your name:",
            "--default_answer",
            "Alice",
            "--title",
            "User Profile",
        ],
        &[
            "--osascript",
            "true",
            "dialog",
            "Enter token:",
            "--default_answer",
            "",
            "--hidden_answer",
            "--title",
            "Authentication",
        ],
        &[
            "--osascript",
            "true",
            "dialog",
            "Are you still there?",
            "--buttons",
            "No",
            "--buttons",
            "Yes",
            "--default_button",
            "2",
            "--giving_up_after",
            "10",
        ],
    ];

    for args in examples {
        let output = Command::new(bin_path())
            .args(*args)
            .output()
            .expect("run README example");
        assert!(
            output.status.success(),
            "README example failed for {args:?}: stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
