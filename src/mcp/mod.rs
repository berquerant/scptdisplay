mod schema;

use crate::cli::{AlertType, Commands};
use crate::response::Data;
use rmcp::{
    handler::server::{
        router::tool::ToolRouter,
        wrapper::{Json, Parameters},
    },
    schemars, tool, tool_handler, tool_router, ErrorData, ServerHandler,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct ScptdisplayMcpServer {
    osascript: String,
}

impl Default for ScptdisplayMcpServer {
    fn default() -> Self {
        Self::new()
    }
}

impl ScptdisplayMcpServer {
    pub fn new() -> Self {
        Self {
            osascript: "/usr/bin/osascript".to_string(),
        }
    }

    pub fn with_osascript(osascript: impl Into<String>) -> Self {
        Self {
            osascript: osascript.into(),
        }
    }

    pub fn tool_router() -> ToolRouter<Self> {
        let mut router = Self::raw_tool_router();
        schema::normalize_tool_router(&mut router);
        router
    }
}

#[derive(Debug, Deserialize, Serialize, JsonSchema, Default)]
pub struct NotificationParams {
    #[schemars(description = "The body text of the notification")]
    pub text: Option<String>,
    #[schemars(description = "The title of the notification")]
    pub title: Option<String>,
    #[schemars(description = "The subtitle of the notification")]
    pub subtitle: Option<String>,
    #[schemars(
        description = "The name of a sound to play when the notification appears (installed in Library/Sounds)"
    )]
    pub sound_name: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct NotificationResult {
    #[schemars(description = "Whether the notification command completed successfully")]
    pub success: bool,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema, Default)]
pub struct AlertParams {
    #[schemars(description = "The alert text, which is displayed in emphasized system font")]
    pub text: String,
    #[schemars(
        description = "An explanatory message displayed below the alert text in smaller font"
    )]
    pub message: Option<String>,
    #[schemars(description = "The type of alert: 'informational', 'warning', or 'critical'")]
    pub alert_type: Option<AlertType>,
    #[schemars(description = "A list of up to three button names")]
    pub buttons: Option<Vec<String>>,
    #[schemars(description = "The name or 1-based index of the default button")]
    pub default_button: Option<String>,
    #[schemars(description = "The name or 1-based index of the cancel button")]
    pub cancel_button: Option<String>,
    #[schemars(description = "The number of seconds to wait before automatically dismissing")]
    pub giving_up_after: Option<u8>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct AlertResult {
    #[schemars(description = "The name of the button clicked by the user, if any")]
    pub button: Option<String>,
    #[schemars(description = "True if the alert timed out and gave up")]
    pub gave_up: bool,
    #[schemars(description = "Raw AppleScript record key-value pairs")]
    pub record: HashMap<String, String>,
}

#[derive(Debug, Deserialize, Serialize, JsonSchema, Default)]
pub struct DialogParams {
    #[schemars(description = "The dialog prompt text displayed in emphasized system font")]
    pub text: String,
    #[schemars(
        description = "The initial contents of an editable text field. If omitted, no text field is displayed."
    )]
    pub default_answer: Option<String>,
    #[schemars(description = "If true, obscures entered text with bullets for passwords")]
    pub hidden_answer: Option<bool>,
    #[schemars(description = "A list of up to three button names")]
    pub buttons: Option<Vec<String>>,
    #[schemars(description = "The name or 1-based index of the default button")]
    pub default_button: Option<String>,
    #[schemars(description = "The name or 1-based index of the cancel button")]
    pub cancel_button: Option<String>,
    #[schemars(description = "The dialog window title")]
    pub title: Option<String>,
    #[schemars(
        description = "Icon type ('stop'/0, 'note'/1, 'caution'/2) or path to a .icns file"
    )]
    pub icon: Option<String>,
    #[schemars(description = "The number of seconds to wait before automatically dismissing")]
    pub giving_up_after: Option<u8>,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DialogResult {
    #[schemars(description = "The text entered by the user in the editable field")]
    pub text: Option<String>,
    #[schemars(description = "The name of the button clicked by the user, if any")]
    pub button: Option<String>,
    #[schemars(description = "True if the dialog timed out and gave up")]
    pub gave_up: bool,
    #[schemars(description = "Raw AppleScript record key-value pairs")]
    pub record: HashMap<String, String>,
}

async fn execute_cmd(cmd: Commands, osascript: String) -> Result<Data, ErrorData> {
    tokio::task::spawn_blocking(move || cmd.execute(&osascript))
        .await
        .map_err(|e| ErrorData::internal_error(format!("Task execution failed: {e}"), None))?
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))
}

#[tool_router(router = raw_tool_router)]
impl ScptdisplayMcpServer {
    #[tool(
        description = "Posts a macOS desktop notification banner using Notification Center",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn notification(
        &self,
        Parameters(params): Parameters<NotificationParams>,
    ) -> Result<Json<NotificationResult>, ErrorData> {
        if params.text.is_none() && params.title.is_none() {
            return Err(ErrorData::invalid_params(
                "At least one of 'text' or 'title' must be specified for notification",
                None,
            ));
        }

        let cmd = Commands::Notification {
            text: params.text,
            title: params.title,
            subtitle: params.subtitle,
            sound_name: params.sound_name,
        };

        execute_cmd(cmd, self.osascript.clone()).await?;

        Ok(Json(NotificationResult { success: true }))
    }

    #[tool(
        description = "Displays a standardized macOS alert dialog with 1 to 3 buttons",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn alert(
        &self,
        Parameters(params): Parameters<AlertParams>,
    ) -> Result<Json<AlertResult>, ErrorData> {
        let buttons = params.buttons.unwrap_or_default();
        if buttons.len() > 3 {
            return Err(ErrorData::invalid_params(
                format!("Alert supports at most 3 buttons, got {}", buttons.len()),
                None,
            ));
        }

        let cmd = Commands::Alert {
            text: params.text,
            message: params.message,
            alert_type: params.alert_type.unwrap_or(AlertType::Informational),
            buttons,
            default_button: params.default_button,
            cancel_button: params.cancel_button,
            giving_up_after: params.giving_up_after,
        };

        let data = execute_cmd(cmd, self.osascript.clone()).await?;

        match data {
            Data::Alert {
                record,
                button,
                gave_up,
                ..
            } => Ok(Json(AlertResult {
                button,
                gave_up,
                record,
            })),
            _ => Err(ErrorData::internal_error(
                "Unexpected alert response data",
                None,
            )),
        }
    }

    #[tool(
        description = "Displays an interactive macOS dialog with buttons and optional text field",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn dialog(
        &self,
        Parameters(params): Parameters<DialogParams>,
    ) -> Result<Json<DialogResult>, ErrorData> {
        let buttons = params.buttons.unwrap_or_default();
        if buttons.len() > 3 {
            return Err(ErrorData::invalid_params(
                format!("Dialog supports at most 3 buttons, got {}", buttons.len()),
                None,
            ));
        }

        let cmd = Commands::Dialog {
            text: params.text,
            default_answer: params.default_answer,
            hidden_answer: params.hidden_answer.unwrap_or(false),
            buttons,
            default_button: params.default_button,
            cancel_button: params.cancel_button,
            title: params.title,
            icon: params.icon,
            giving_up_after: params.giving_up_after,
        };

        let data = execute_cmd(cmd, self.osascript.clone()).await?;

        match data {
            Data::Dialog {
                record,
                text,
                button,
                gave_up,
                ..
            } => Ok(Json(DialogResult {
                text,
                button,
                gave_up,
                record,
            })),
            _ => Err(ErrorData::internal_error(
                "Unexpected dialog response data",
                None,
            )),
        }
    }
}

#[tool_handler(router = Self::tool_router())]
impl ServerHandler for ScptdisplayMcpServer {}

pub async fn run_mcp_server() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    run_mcp_server_with_osascript("/usr/bin/osascript").await
}

pub async fn run_mcp_server_with_osascript(
    osascript: impl Into<String>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    use rmcp::serve_server;
    use rmcp::transport::io::stdio;
    let server = ScptdisplayMcpServer::with_osascript(osascript);
    let service = serve_server(server, stdio()).await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn has_schema_type_keyword(obj: &serde_json::Map<String, Value>) -> bool {
        ["type", "anyOf", "oneOf", "allOf", "$ref"]
            .iter()
            .any(|k| obj.contains_key(*k))
    }

    fn collect_schema_issues(path: &str, value: &Value, issues: &mut Vec<String>) {
        match value {
            Value::Bool(b) => issues.push(format!("{path} is boolean schema ({b})")),
            Value::Object(obj) => {
                if obj.is_empty() {
                    issues.push(format!("{path} is empty schema {{}}"));
                }
                if let Some(Value::Array(types)) = obj.get("type") {
                    issues.push(format!(
                        "{path} has array type {types:?} (use anyOf single-type branches)"
                    ));
                }
                if let Some(Value::Object(props)) = obj.get("properties") {
                    for (prop_name, prop_val) in props {
                        let sub_path = format!("{path}.{prop_name}");
                        if let Value::Object(prop_obj) = prop_val {
                            if !has_schema_type_keyword(prop_obj) {
                                issues
                                    .push(format!("{sub_path} has no type/anyOf/oneOf/allOf/$ref"));
                            }
                        }
                        collect_schema_issues(&sub_path, prop_val, issues);
                    }
                }
                if let Some(items) = obj.get("items") {
                    collect_schema_issues(&format!("{path}[]"), items, issues);
                }
                if let Some(Value::Object(defs)) = obj.get("$defs") {
                    for (def_name, def_val) in defs {
                        collect_schema_issues(&format!("{path}.$defs.{def_name}"), def_val, issues);
                    }
                }
                for keyword in ["anyOf", "oneOf", "allOf"] {
                    if let Some(Value::Array(branches)) = obj.get(keyword) {
                        for (i, branch) in branches.iter().enumerate() {
                            collect_schema_issues(
                                &format!("{path}.{keyword}[{i}]"),
                                branch,
                                issues,
                            );
                        }
                    }
                }
            }
            _ => {}
        }
    }

    #[test]
    fn test_default_server_uses_default_osascript() {
        let server = ScptdisplayMcpServer::default();
        assert_eq!(server.osascript, "/usr/bin/osascript");
    }

    #[tokio::test]
    async fn test_notification_params_validation() {
        let server = ScptdisplayMcpServer::with_osascript("true");
        let params = NotificationParams {
            text: None,
            title: None,
            subtitle: None,
            sound_name: None,
        };
        assert!(server.notification(Parameters(params)).await.is_err());
    }

    #[tokio::test]
    async fn test_notification_execution_mock() {
        let server = ScptdisplayMcpServer::with_osascript("true");
        let params = NotificationParams {
            text: Some("hello".to_string()),
            title: Some("world".to_string()),
            subtitle: None,
            sound_name: None,
        };
        let res = server.notification(Parameters(params)).await.unwrap();
        assert_eq!(res.0, NotificationResult { success: true });
    }

    #[tokio::test]
    async fn test_alert_execution_mock() {
        let server = ScptdisplayMcpServer::with_osascript("echo");
        let params = AlertParams {
            text: "test".to_string(),
            message: None,
            alert_type: Some(AlertType::Warning),
            buttons: Some(vec!["OK".to_string()]),
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        let res = server.alert(Parameters(params)).await.unwrap();
        assert!(!res.0.gave_up);
    }

    #[tokio::test]
    async fn test_dialog_execution_mock() {
        let server = ScptdisplayMcpServer::with_osascript("echo");
        let params = DialogParams {
            text: "prompt".to_string(),
            default_answer: Some("alice".to_string()),
            hidden_answer: None,
            buttons: Some(vec!["OK".to_string()]),
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        let res = server.dialog(Parameters(params)).await.unwrap();
        assert!(!res.0.gave_up);
    }

    #[tokio::test]
    async fn test_alert_buttons_validation() {
        let server = ScptdisplayMcpServer::with_osascript("echo");
        let params = AlertParams {
            text: "test".to_string(),
            message: None,
            alert_type: Some(AlertType::Warning),
            buttons: Some(vec!["1".into(), "2".into(), "3".into(), "4".into()]),
            default_button: None,
            cancel_button: None,
            giving_up_after: None,
        };
        assert!(server.alert(Parameters(params)).await.is_err());
    }

    #[tokio::test]
    async fn test_dialog_buttons_validation() {
        let server = ScptdisplayMcpServer::with_osascript("echo");
        let params = DialogParams {
            text: "test".to_string(),
            default_answer: None,
            hidden_answer: None,
            buttons: Some(vec!["1".into(), "2".into(), "3".into(), "4".into()]),
            default_button: None,
            cancel_button: None,
            title: None,
            icon: None,
            giving_up_after: None,
        };
        assert!(server.dialog(Parameters(params)).await.is_err());
    }

    #[test]
    fn test_tool_annotations() {
        let tools = ScptdisplayMcpServer::tool_router().list_all();
        let expected_names = ["notification", "alert", "dialog"];
        assert_eq!(tools.len(), expected_names.len());
        for name in expected_names {
            let tool = tools
                .iter()
                .find(|t| t.name == name)
                .unwrap_or_else(|| panic!("missing tool {name}"));
            let annotations = tool
                .annotations
                .as_ref()
                .unwrap_or_else(|| panic!("missing annotations on tool {name}"));
            assert_eq!(annotations.read_only_hint, Some(false), "{name}");
            assert_eq!(annotations.destructive_hint, Some(false), "{name}");
            assert_eq!(annotations.idempotent_hint, Some(false), "{name}");
            assert_eq!(annotations.open_world_hint, Some(false), "{name}");
        }

        let serialized = serde_json::to_value(&tools).unwrap();
        let arr = serialized.as_array().unwrap();
        assert_eq!(arr.len(), expected_names.len());
        for item in arr {
            let ann = &item["annotations"];
            assert_eq!(ann["readOnlyHint"], serde_json::json!(false));
            assert_eq!(ann["destructiveHint"], serde_json::json!(false));
            assert_eq!(ann["idempotentHint"], serde_json::json!(false));
            assert_eq!(ann["openWorldHint"], serde_json::json!(false));
        }
    }

    #[test]
    fn test_tool_schemas_are_strictly_typed() {
        let tools = ScptdisplayMcpServer::tool_router().list_all();
        assert_eq!(tools.len(), 3);

        let mut issues = Vec::new();
        for tool in tools {
            let input_val = Value::Object((*tool.input_schema).clone());
            collect_schema_issues(&format!("{}(IN)", tool.name), &input_val, &mut issues);
            if let Some(output_schema) = &tool.output_schema {
                let output_val = Value::Object((**output_schema).clone());
                collect_schema_issues(&format!("{}(OUT)", tool.name), &output_val, &mut issues);
            }
        }
        assert!(
            issues.is_empty(),
            "MCP tool schemas contain strict portability issues:\n{}",
            issues.join("\n")
        );
    }
}
