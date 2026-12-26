use super::args::Commands;
use super::osascript_cmd;
use crate::parse::{Output, StringMap};
use crate::response::{Data, Response};
use anyhow::{Error, Result};

fn parse_gave_up(record: &StringMap) -> bool {
    record.get("gave up").is_some_and(|v| v == "true")
}

impl Commands {
    pub fn parse_stdout(&self, output: Vec<u8>) -> Result<Data> {
        match self {
            Commands::Mcp | Commands::Notification { .. } => Ok(Data::Notification {}),
            Commands::Dialog { .. } => {
                let raw = String::from_utf8(output).map_err(Error::new)?;
                let record = Output::record(&raw);
                let text = record.get("text returned").cloned();
                let button = record.get("button returned").cloned();
                let gave_up = parse_gave_up(&record);
                Ok(Data::Dialog {
                    raw,
                    record,
                    text,
                    button,
                    gave_up,
                })
            }
            Commands::Alert { .. } => {
                let raw = String::from_utf8(output).map_err(Error::new)?;
                let record = Output::record(&raw);
                let button = record.get("button returned").cloned();
                let gave_up = parse_gave_up(&record);
                Ok(Data::Alert {
                    raw,
                    record,
                    button,
                    gave_up,
                })
            }
        }
    }

    fn execute_process(&self, osascript: &str) -> std::io::Result<std::process::Output> {
        let script = String::from(self.cmd());
        log::debug!(
            "osascript: {osascript}, script: {}",
            self.script_for_logging()
        );

        let mut command = std::process::Command::from(osascript_cmd(osascript));
        let mut child = command
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;

        let write_handle = child.stdin.take().map(|mut stdin| {
            std::thread::spawn(move || {
                use std::io::Write;
                stdin.write_all(script.as_bytes())
            })
        });

        let output = child.wait_with_output()?;

        if let Some(handle) = write_handle {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(err)) if err.kind() == std::io::ErrorKind::BrokenPipe => {
                    log::debug!("osascript closed stdin early (BrokenPipe): {err}");
                }
                Ok(Err(err)) => {
                    log::warn!("failed to write script to osascript stdin: {err}");
                    return Err(err);
                }
                Err(_) => {
                    return Err(std::io::Error::other(
                        "stdin writer thread panicked while feeding osascript",
                    ));
                }
            }
        }

        Ok(output)
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Commands::Alert { buttons, .. } if buttons.len() > 3 => {
                anyhow::bail!(
                    "Alert dialog supports at most 3 buttons, but {} were provided",
                    buttons.len()
                );
            }
            Commands::Dialog { buttons, .. } if buttons.len() > 3 => {
                anyhow::bail!(
                    "Dialog supports at most 3 buttons, but {} were provided",
                    buttons.len()
                );
            }
            _ => {}
        }
        Ok(())
    }

    fn run_osascript(&self, osascript: &str) -> std::result::Result<Data, (Error, Option<i32>)> {
        if matches!(self, Commands::Mcp) {
            return Err((
                anyhow::anyhow!("Cannot execute osascript for Mcp command"),
                None,
            ));
        }
        self.validate().map_err(|err| (err, None))?;
        let output = self
            .execute_process(osascript)
            .map_err(|err| (Error::new(err), None))?;
        if output.status.success() {
            self.parse_stdout(output.stdout).map_err(|err| (err, None))
        } else {
            let code = output.status.code();
            let err = match String::from_utf8(output.stderr) {
                Ok(msg) => anyhow::anyhow!(msg),
                Err(err) => Error::new(err),
            };
            Err((err, code))
        }
    }

    pub fn execute(&self, osascript: &str) -> Result<Data> {
        self.run_osascript(osascript).map_err(|(err, _)| err)
    }

    pub fn execute_response(&self, osascript: &str) -> Response {
        match self.run_osascript(osascript) {
            Ok(data) => Response::from(data),
            Err((err, code)) => Response::from_err_with_code(err, code),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::AlertType;
    use std::collections::HashMap;

    #[test]
    fn test_parse_stdout_alert_source_format() {
        let cmd = Commands::Alert {
            text: "hi".to_string(),
            message: None,
            alert_type: AlertType::Informational,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        let raw = b"{button returned:\"OK\", gave up:false}".to_vec();
        let data = cmd.parse_stdout(raw).unwrap();
        assert_eq!(
            data,
            Data::Alert {
                raw: "{button returned:\"OK\", gave up:false}".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "OK".to_string()),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                button: Some("OK".to_string()),
                gave_up: false,
            }
        );
    }

    #[test]
    fn test_parse_stdout_dialog_source_format_spoofing_defense() {
        let cmd = Commands::Dialog {
            text: "hi".to_string(),
            default_answer: None,
            hidden_answer: false,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        let raw =
            b"{button returned:\"Cancel\", text returned:\"evil, button returned:OK, gave up:true\", gave up:false}"
                .to_vec();
        let data = cmd.parse_stdout(raw).unwrap();
        assert_eq!(
            data,
            Data::Dialog {
                raw: "{button returned:\"Cancel\", text returned:\"evil, button returned:OK, gave up:true\", gave up:false}".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "Cancel".to_string()),
                    (
                        "text returned".to_string(),
                        "evil, button returned:OK, gave up:true".to_string()
                    ),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                text: Some("evil, button returned:OK, gave up:true".to_string()),
                button: Some("Cancel".to_string()),
                gave_up: false,
            }
        );
    }

    #[test]
    fn test_parse_stdout_notification() {
        let cmd = Commands::Notification {
            text: Some("hi".to_string()),
            title: None,
            subtitle: None,
            sound_name: None,
        };
        assert_eq!(
            cmd.parse_stdout(b"".to_vec()).unwrap(),
            Data::Notification {}
        );
    }

    #[test]
    fn test_parse_stdout_alert() {
        let cmd = Commands::Alert {
            text: "hi".to_string(),
            message: None,
            alert_type: AlertType::Informational,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        let raw = b"button returned:OK, gave up:false".to_vec();
        let data = cmd.parse_stdout(raw).unwrap();
        assert_eq!(
            data,
            Data::Alert {
                raw: "button returned:OK, gave up:false".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "OK".to_string()),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                button: Some("OK".to_string()),
                gave_up: false,
            }
        );
    }

    #[test]
    fn test_parse_stdout_dialog() {
        let cmd = Commands::Dialog {
            text: "hi".to_string(),
            default_answer: None,
            hidden_answer: false,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        let raw = b"button returned:OK, text returned:hello, world, gave up:false".to_vec();
        let data = cmd.parse_stdout(raw).unwrap();
        assert_eq!(
            data,
            Data::Dialog {
                raw: "button returned:OK, text returned:hello, world, gave up:false".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "OK".to_string()),
                    ("text returned".to_string(), "hello, world".to_string()),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                text: Some("hello, world".to_string()),
                button: Some("OK".to_string()),
                gave_up: false,
            }
        );
    }

    #[test]
    fn test_parse_stdout_dialog_gave_up() {
        let cmd = Commands::Dialog {
            text: "hi".to_string(),
            default_answer: None,
            hidden_answer: false,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        let raw = b"button returned:, text returned:, gave up:true".to_vec();
        let data = cmd.parse_stdout(raw).unwrap();
        assert_eq!(
            data,
            Data::Dialog {
                raw: "button returned:, text returned:, gave up:true".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "".to_string()),
                    ("text returned".to_string(), "".to_string()),
                    ("gave up".to_string(), "true".to_string()),
                ]),
                text: Some("".to_string()),
                button: Some("".to_string()),
                gave_up: true,
            }
        );
    }

    #[test]
    fn test_parse_stdout_invalid_utf8() {
        let cmd = Commands::Alert {
            text: "hi".to_string(),
            message: None,
            alert_type: AlertType::Informational,
            buttons: vec![],
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        assert!(cmd.parse_stdout(vec![0xff, 0xfe]).is_err());
    }

    #[test]
    fn test_execute_response_success_mock() {
        let cmd = Commands::Notification {
            text: Some("hi".to_string()),
            title: None,
            subtitle: None,
            sound_name: None,
        };
        let resp = cmd.execute_response("true");
        assert!(!resp.is_err());
    }

    #[test]
    fn test_execute_response_failure_mock() {
        let cmd = Commands::Notification {
            text: Some("hi".to_string()),
            title: None,
            subtitle: None,
            sound_name: None,
        };
        let resp = cmd.execute_response("false");
        assert!(resp.is_err());
    }

    #[test]
    fn test_execute_response_large_payload_broken_pipe() {
        let large_text = "x".repeat(128 * 1024);
        let cmd = Commands::Notification {
            text: Some(large_text),
            title: None,
            subtitle: None,
            sound_name: None,
        };
        let ok_resp = cmd.execute_response("true");
        assert!(!ok_resp.is_err());
        let err_resp = cmd.execute_response("false");
        assert!(err_resp.is_err());
    }

    #[test]
    fn test_execute_response_mcp_rejected() {
        let cmd = Commands::Mcp;
        let resp = cmd.execute_response("true");
        assert!(resp.is_err());
    }

    #[test]
    fn test_alert_validate_too_many_buttons() {
        let cmd = Commands::Alert {
            text: "test".to_string(),
            message: None,
            alert_type: AlertType::Informational,
            buttons: vec!["1".into(), "2".into(), "3".into(), "4".into()],
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        assert!(cmd.validate().is_err());
        assert!(cmd.execute_response("true").is_err());
    }

    #[test]
    fn test_dialog_validate_too_many_buttons() {
        let cmd = Commands::Dialog {
            text: "test".to_string(),
            default_answer: None,
            hidden_answer: false,
            buttons: vec!["1".into(), "2".into(), "3".into(), "4".into()],
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        assert!(cmd.validate().is_err());
        assert!(cmd.execute_response("true").is_err());
    }
}
