use anyhow::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::convert::From;
use std::fmt;

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Response {
    result: Code,
    code: Option<i32>,
    error: Option<String>,
    data: Option<Data>,
}

impl Response {
    pub fn from_err_with_code(from: Error, code: Option<i32>) -> Self {
        Response {
            result: Code::Err,
            code,
            error: Some(format!("{from}")),
            data: None,
        }
    }

    pub fn is_err(&self) -> bool {
        matches!(self.result, Code::Err)
    }
}

impl From<Error> for Response {
    fn from(from: Error) -> Self {
        Response {
            result: Code::Err,
            code: None,
            error: Some(format!("{from}")),
            data: None,
        }
    }
}

impl From<Data> for Response {
    fn from(from: Data) -> Self {
        Response {
            result: Code::Ok,
            code: Some(0),
            error: None,
            data: Some(from),
        }
    }
}

impl From<Result<Data>> for Response {
    fn from(from: Result<Data>) -> Self {
        match from {
            Ok(x) => x.into(),
            Err(x) => x.into(),
        }
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Code {
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "error")]
    Err,
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let s = match self {
            Code::Ok => "ok",
            Code::Err => "error",
        };
        write!(f, "{s}")
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
pub enum Data {
    #[serde(rename = "notification")]
    Notification {},
    #[serde(rename = "dialog")]
    Dialog {
        raw: String,
        record: HashMap<String, String>,
        text: Option<String>,
        button: Option<String>,
        gave_up: bool,
    },
    #[serde(rename = "alert")]
    Alert {
        raw: String,
        record: HashMap<String, String>,
        button: Option<String>,
        gave_up: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_response_is_err() {
        let ok_resp = Response::from(Data::Notification {});
        assert!(!ok_resp.is_err());

        let err_resp = Response::from_err_with_code(anyhow::anyhow!("error"), Some(1));
        assert!(err_resp.is_err());

        let err_from = Response::from(anyhow::anyhow!("error 2"));
        assert!(err_from.is_err());
    }

    #[test]
    fn test_response_serde_roundtrip() {
        let cases = vec![
            Response::from(Data::Notification {}),
            Response::from(Data::Dialog {
                raw: "{button returned:\"OK\", text returned:\"Alice\", gave up:false}\n"
                    .to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "OK".to_string()),
                    ("text returned".to_string(), "Alice".to_string()),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                text: Some("Alice".to_string()),
                button: Some("OK".to_string()),
                gave_up: false,
            }),
            Response::from(Data::Alert {
                raw: "{button returned:\"OK\", gave up:false}\n".to_string(),
                record: HashMap::from([
                    ("button returned".to_string(), "OK".to_string()),
                    ("gave up".to_string(), "false".to_string()),
                ]),
                button: Some("OK".to_string()),
                gave_up: false,
            }),
            Response::from_err_with_code(anyhow::anyhow!("execution error"), Some(1)),
        ];

        for orig in cases {
            let json = serde_json::to_string(&orig).expect("serialize response");
            let decoded: Response = serde_json::from_str(&json).expect("deserialize response");
            assert_eq!(orig, decoded);
        }
    }
}
