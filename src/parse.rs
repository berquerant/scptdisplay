use std::collections::HashMap;

/// Set of conversions into apple script input.
pub struct Input;

impl Input {
    pub fn quoted(x: &str) -> String {
        let escaped = x.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }

    // Accept only canonical unsigned decimal u8 literals (e.g. "0", "1", "255").
    // Rejecting "+1" or leading-zero forms like "01" ensures button names or paths
    // with signs/zero-padding are safely quoted instead of interpolated as bare tokens.
    fn is_canonical_u8(x: &str) -> bool {
        !x.is_empty()
            && x.bytes().all(|b| b.is_ascii_digit())
            && (x.len() == 1 || !x.starts_with('0'))
            && x.parse::<u8>().is_ok()
    }

    pub fn integer_or_text(x: &str) -> String {
        if Self::is_canonical_u8(x) {
            x.into()
        } else {
            Input::quoted(x)
        }
    }

    pub fn icon(x: &str) -> String {
        const CONSTANTS: &[&str] = &["stop", "note", "caution"];
        if let Some(&c) = CONSTANTS.iter().find(|&&c| c.eq_ignore_ascii_case(x)) {
            c.to_string()
        } else if Self::is_canonical_u8(x) {
            x.into()
        } else {
            Input::quoted(x)
        }
    }

    pub fn apple_script_list<S: Into<String>>(v: Vec<S>) -> String {
        let x = v
            .into_iter()
            .map(|x| {
                let s = x.into();
                Input::quoted(&s)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!("{{{x}}}")
    }
}

/// Set of conversions from apple script output.
pub struct Output;

pub type StringMap = HashMap<String, String>;

impl Output {
    pub fn record(x: &str) -> StringMap {
        let trimmed = x.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') && trimmed.len() >= 2 {
            Self::parse_source_record(&trimmed[1..trimmed.len() - 1])
        } else {
            Self::parse_legacy_record(x)
        }
    }

    // Parses AppleScript source-format records emitted by `osascript -s s`
    // (e.g. `{button returned:"OK", text returned:"hello", gave up:false}`).
    // macOS `osascript -s s` emits literal newlines/tabs inside quoted strings and
    // escapes only `\"` and `\\`, so only backslash-escaped single characters are unescaped.
    fn parse_source_record(x: &str) -> StringMap {
        let mut m = StringMap::new();
        let chars: Vec<char> = x.chars().collect();
        let len = chars.len();
        let mut i = 0;

        while i < len {
            // Skip leading whitespace and commas
            while i < len && (chars[i].is_whitespace() || chars[i] == ',') {
                i += 1;
            }
            if i >= len {
                break;
            }

            // Parse key up to ':'
            let key_start = i;
            while i < len && chars[i] != ':' {
                i += 1;
            }
            if i >= len {
                break;
            }
            let key = chars[key_start..i]
                .iter()
                .collect::<String>()
                .trim()
                .to_string();
            i += 1; // skip ':'

            // Skip whitespace after ':'
            while i < len && chars[i].is_whitespace() {
                i += 1;
            }
            if i >= len {
                m.insert(key, String::new());
                break;
            }

            // Parse value
            if chars[i] == '"' {
                // Quoted string
                i += 1; // skip opening '"'
                let mut val = String::new();
                while i < len {
                    if chars[i] == '\\' && i + 1 < len {
                        i += 1;
                        val.push(chars[i]);
                    } else if chars[i] == '"' {
                        i += 1; // skip closing '"'
                        break;
                    } else {
                        val.push(chars[i]);
                    }
                    i += 1;
                }
                m.insert(key, val);
            } else {
                // Unquoted literal (e.g. true, false, 123)
                let val_start = i;
                while i < len && chars[i] != ',' {
                    i += 1;
                }
                let val = chars[val_start..i]
                    .iter()
                    .collect::<String>()
                    .trim()
                    .to_string();
                m.insert(key, val);
            }
        }
        m
    }

    // Retained as a backwards-compatible fallback for unquoted `osascript` record output.
    // Anchoring splits on `KNOWN_KEYS` preserves embedded commas and colons inside values
    // when standard dialog/alert keys are present.
    fn parse_legacy_record(x: &str) -> StringMap {
        const KNOWN_KEYS: &[&str] = &["button returned", "text returned", "gave up"];

        let xs: Vec<_> = x.trim_end().split(',').collect();
        let mut m = StringMap::new();
        let mut current_key: Option<String> = None;

        let has_known_keys = xs.iter().any(|part| {
            part.split_once(':')
                .map(|(k, _)| KNOWN_KEYS.contains(&k.trim_start()))
                .unwrap_or(false)
        });

        for part in xs {
            if let Some((k, v)) = part.split_once(':') {
                let trimmed_k = k.trim_start();
                if has_known_keys {
                    if KNOWN_KEYS.contains(&trimmed_k) {
                        current_key = Some(trimmed_k.to_string());
                        m.insert(trimmed_k.to_string(), v.to_string());
                    } else if let Some(ref prev_k) = current_key {
                        if let Some(val) = m.get_mut(prev_k) {
                            val.push(',');
                            val.push_str(part);
                        }
                    } else {
                        current_key = Some(trimmed_k.to_string());
                        m.insert(trimmed_k.to_string(), v.to_string());
                    }
                } else {
                    current_key = Some(trimmed_k.to_string());
                    m.insert(trimmed_k.to_string(), v.to_string());
                }
            } else if let Some(ref prev_k) = current_key {
                if let Some(val) = m.get_mut(prev_k) {
                    val.push(',');
                    val.push_str(part);
                }
            }
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    macro_rules! test_output_record {
        ($name:ident, $input:expr, $want:expr) => {
            #[test]
            fn $name() {
                let got = Output::record($input);
                assert_eq!($want, got);
            }
        };
    }

    test_output_record!(test_record_empty, "", StringMap::new());
    test_output_record!(
        test_record_one,
        "key:value",
        StringMap::from([("key".to_string(), "value".to_string())])
    );
    test_output_record!(
        test_record_two,
        "key:value, key 2:value 2",
        StringMap::from([
            ("key".to_string(), "value".to_string()),
            ("key 2".to_string(), "value 2".to_string()),
        ])
    );
    test_output_record!(
        test_record_dialog_with_commas,
        "button returned:OK, text returned:hello, world, gave up:false",
        StringMap::from([
            ("button returned".to_string(), "OK".to_string()),
            ("text returned".to_string(), "hello, world".to_string()),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_dialog_with_colons_and_commas,
        "button returned:OK, text returned:Note: first, second: item, gave up:false",
        StringMap::from([
            ("button returned".to_string(), "OK".to_string()),
            (
                "text returned".to_string(),
                "Note: first, second: item".to_string()
            ),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_standard,
        "{button returned:\"OK\", text returned:\"hello, world\", gave up:false}",
        StringMap::from([
            ("button returned".to_string(), "OK".to_string()),
            ("text returned".to_string(), "hello, world".to_string()),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_injected_spoofing_attempt,
        "{button returned:\"Cancel\", text returned:\"evil, button returned:OK, gave up:true\", gave up:false}",
        StringMap::from([
            ("button returned".to_string(), "Cancel".to_string()),
            (
                "text returned".to_string(),
                "evil, button returned:OK, gave up:true".to_string()
            ),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_escaped_quotes_and_backslashes,
        "{button returned:\"OK\\\"\", text returned:\"path\\\\to\\\\file and \\\"quotes\\\"\", gave up:false}",
        StringMap::from([
            ("button returned".to_string(), "OK\"".to_string()),
            (
                "text returned".to_string(),
                "path\\to\\file and \"quotes\"".to_string()
            ),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_no_gave_up,
        "{button returned:\"OK\", text returned:\"hello\"}",
        StringMap::from([
            ("button returned".to_string(), "OK".to_string()),
            ("text returned".to_string(), "hello".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_literal_newlines_and_tabs,
        "{button returned:\"OK\", text returned:\"line1\nline2\tend\", gave up:false}",
        StringMap::from([
            ("button returned".to_string(), "OK".to_string()),
            ("text returned".to_string(), "line1\nline2\tend".to_string()),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_multibyte_utf8,
        "{button returned:\"はい\", text returned:\"日本語テスト 🎉\", gave up:false}",
        StringMap::from([
            ("button returned".to_string(), "はい".to_string()),
            ("text returned".to_string(), "日本語テスト 🎉".to_string()),
            ("gave up".to_string(), "false".to_string()),
        ])
    );
    test_output_record!(
        test_record_source_format_empty_braces,
        "{}",
        StringMap::new()
    );
    test_output_record!(
        test_record_source_format_malformed_no_colon,
        "{not_a_record}",
        StringMap::new()
    );
    test_output_record!(
        test_record_source_format_unterminated_quote,
        "{text returned:\"unterminated}",
        StringMap::from([("text returned".to_string(), "unterminated".to_string())])
    );

    macro_rules! test_input_quoted {
        ($name:ident, $input:expr, $want:expr) => {
            #[test]
            fn $name() {
                let got = Input::quoted($input);
                assert_eq!($want, got);
            }
        };
    }

    test_input_quoted!(test_quoted_plain, "hello", "\"hello\"");
    test_input_quoted!(
        test_quoted_multibyte,
        "日本語\"テスト\"",
        "\"日本語\\\"テスト\\\"\""
    );
    test_input_quoted!(test_quoted_quotes, "foo\"bar", "\"foo\\\"bar\"");
    test_input_quoted!(test_quoted_backslash, "foo\\bar", "\"foo\\\\bar\"");
    test_input_quoted!(
        test_quoted_injection_attempt,
        "foo\" & (do shell script \"pwned\") & \"",
        "\"foo\\\" & (do shell script \\\"pwned\\\") & \\\"\""
    );

    macro_rules! test_input_integer_or_text {
        ($name:ident, $input:expr, $want:expr) => {
            #[test]
            fn $name() {
                let got = Input::integer_or_text($input);
                assert_eq!($want, got);
            }
        };
    }

    test_input_integer_or_text!(test_integer_or_text_0, "0", "0");
    test_input_integer_or_text!(test_integer_or_text_1, "1", "1");
    test_input_integer_or_text!(test_integer_or_text_255, "255", "255");
    test_input_integer_or_text!(test_integer_or_text_256, "256", "\"256\"");
    test_input_integer_or_text!(test_integer_or_text_plus_sign, "+1", "\"+1\"");
    test_input_integer_or_text!(test_integer_or_text_minus_sign, "-1", "\"-1\"");
    test_input_integer_or_text!(test_integer_or_text_leading_zero, "01", "\"01\"");
    test_input_integer_or_text!(test_integer_or_text_one, "one", "\"one\"");

    macro_rules! test_input_icon {
        ($name:ident, $input:expr, $want:expr) => {
            #[test]
            fn $name() {
                let got = Input::icon($input);
                assert_eq!($want, got);
            }
        };
    }

    test_input_icon!(test_icon_stop, "stop", "stop");
    test_input_icon!(test_icon_note, "note", "note");
    test_input_icon!(test_icon_caution, "caution", "caution");
    test_input_icon!(test_icon_note_uppercase, "NOTE", "note");
    test_input_icon!(test_icon_0, "0", "0");
    test_input_icon!(test_icon_1, "1", "1");
    test_input_icon!(test_icon_2, "2", "2");
    test_input_icon!(test_icon_plus_sign, "+1", "\"+1\"");
    test_input_icon!(test_icon_leading_zero, "01", "\"01\"");
    test_input_icon!(test_icon_256, "256", "\"256\"");
    test_input_icon!(test_icon_custom, "custom.icns", "\"custom.icns\"");
    test_input_icon!(
        test_icon_injection,
        "note\" & (do shell script \"pwned\")",
        "\"note\\\" & (do shell script \\\"pwned\\\")\""
    );

    macro_rules! test_input_apple_script_list {
        ($name:ident, $input:expr, $want:expr) => {
            #[test]
            fn $name() {
                let got = Input::apple_script_list($input);
                assert_eq!($want, got);
            }
        };
    }

    test_input_apple_script_list!(
        test_apple_script_list_empty,
        Vec::<String>::new(),
        "{}".to_string()
    );
    test_input_apple_script_list!(test_apple_script_list_one, vec!["a"], "{\"a\"}".to_string());
    test_input_apple_script_list!(
        test_apple_script_list_two,
        vec!["a", "b"],
        "{\"a\",\"b\"}".to_string()
    );
}
