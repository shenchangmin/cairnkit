//! Conservative credential-pattern guardrails used before knowledge crosses a trust boundary.
//!
//! This is deliberately not presented as a complete secret scanner. It catches common private-key
//! headers, assigned credential variables, provider token prefixes, bearer/JWT tokens, and URI
//! userinfo without ever returning the matched value.

fn redacted_placeholder(value: &str) -> bool {
    matches!(
        value
            .trim()
            .trim_matches(['\'', '"', '`'])
            .to_ascii_lowercase()
            .as_str(),
        "null"
            | "none"
            | "redacted"
            | "<redacted>"
            | "[redacted]"
            | "***"
            | "placeholder"
            | "example"
    )
}

fn assigned_credential(line: &str) -> bool {
    let trimmed = line
        .trim()
        .trim_start_matches(['-', '*'])
        .trim_start()
        .strip_prefix("export ")
        .unwrap_or_else(|| line.trim().trim_start_matches(['-', '*']).trim_start());
    let (key, value) = match trimmed.split_once('=').or_else(|| trimmed.split_once(':')) {
        Some(pair) => pair,
        None => return false,
    };
    let compact_key: String = key
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    let sensitive = [
        "password",
        "passwd",
        "token",
        "accesstoken",
        "refreshtoken",
        "apikey",
        "secret",
        "clientsecret",
        "cookie",
        "authorization",
        "accesskey",
        "privatekey",
        "credential",
        "credentials",
    ]
    .iter()
    .any(|suffix| compact_key.ends_with(suffix));
    sensitive && !value.trim().is_empty() && !redacted_placeholder(value)
}

fn token_tail_len(text: &str, start: usize) -> usize {
    text[start..]
        .chars()
        .take_while(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
        .count()
}

fn has_token_boundary_before(text: &str, start: usize) -> bool {
    start == 0
        || text[..start]
            .chars()
            .next_back()
            .map(|character| !character.is_ascii_alphanumeric() && character != '_')
            .unwrap_or(true)
}

fn has_provider_token(text: &str) -> bool {
    for (prefix, minimum_tail) in [
        ("ghp_", 12),
        ("gho_", 12),
        ("ghu_", 12),
        ("ghs_", 12),
        ("ghr_", 12),
        ("github_pat_", 12),
        ("xoxb-", 12),
        ("xoxp-", 12),
        ("xoxa-", 12),
        ("xoxr-", 12),
        ("sk-proj-", 12),
        ("sk-", 20),
    ] {
        let mut offset = 0;
        while let Some(found) = text[offset..].find(prefix) {
            let start = offset + found;
            if has_token_boundary_before(text, start)
                && token_tail_len(text, start) >= prefix.len() + minimum_tail
            {
                return true;
            }
            offset = start + prefix.len();
        }
    }
    let bytes = text.as_bytes();
    bytes.windows(20).enumerate().any(|(start, window)| {
        let before_ok =
            start == 0 || !(bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_');
        let after = start + window.len();
        let after_ok = after == bytes.len()
            || !(bytes[after].is_ascii_uppercase() || bytes[after].is_ascii_digit());
        before_ok
            && after_ok
            && window.starts_with(b"AKIA")
            && window[4..]
                .iter()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
    })
}

fn has_bearer_token(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let Some(position) = lower.find("bearer") else {
        return false;
    };
    let before = lower[..position].trim();
    if !(before.is_empty() || before.contains("authorization") || before.ends_with(':')) {
        return false;
    }
    let candidate = line[position + "bearer".len()..]
        .trim_start_matches(|character: char| {
            character.is_ascii_whitespace() || matches!(character, ':' | '=' | '"' | '\'')
        })
        .split_ascii_whitespace()
        .next()
        .unwrap_or("")
        .trim_matches(|character: char| matches!(character, '"' | '\'' | '`' | ',' | ';'));
    let token_like = candidate
        .chars()
        .any(|character| character.is_ascii_digit() || "._-~+/=".contains(character));
    candidate.len() >= 10
        && token_like
        && !redacted_placeholder(candidate)
        && candidate
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "._-~+/=".contains(character))
}

fn has_jwt(text: &str) -> bool {
    text.split(|character: char| {
        character.is_ascii_whitespace()
            || matches!(
                character,
                '"' | '\'' | '`' | ',' | ';' | '(' | ')' | '[' | ']'
            )
    })
    .any(|candidate| {
        let mut segments = candidate.split('.');
        let first = segments.next().unwrap_or("");
        let second = segments.next().unwrap_or("");
        let third = segments.next().unwrap_or("");
        segments.next().is_none()
            && first.starts_with("eyJ")
            && first.len() >= 8
            && second.len() >= 8
            && third.len() >= 8
            && candidate.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
            })
    })
}

fn has_uri_userinfo(text: &str) -> bool {
    let mut remainder = text;
    while let Some(scheme) = remainder.find("://") {
        let after_scheme = &remainder[scheme + 3..];
        let authority = after_scheme
            .split(|character: char| {
                character.is_ascii_whitespace() || matches!(character, '/' | '?' | '#')
            })
            .next()
            .unwrap_or("");
        if let Some((userinfo, _)) = authority.rsplit_once('@') {
            if let Some((_, password)) = userinfo.split_once(':') {
                if !password.is_empty() && !redacted_placeholder(password) {
                    return true;
                }
            }
        }
        remainder = after_scheme;
    }
    false
}

pub(crate) fn contains_secret_pattern(text: &str) -> bool {
    let uppercase = text.to_ascii_uppercase();
    uppercase
        .lines()
        .any(|line| line.contains("-----BEGIN ") && line.contains("PRIVATE KEY-----"))
        || text.lines().any(assigned_credential)
        || has_provider_token(text)
        || text.lines().any(has_bearer_token)
        || has_jwt(text)
        || has_uri_userinfo(text)
}

fn decode_json_yaml_escapes(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = String::with_capacity(text.len());
    let mut copied_until = 0;
    let mut cursor = 0;

    while cursor + 1 < bytes.len() {
        if bytes[cursor] != b'\\' {
            cursor += 1;
            continue;
        }
        let simple = match bytes[cursor + 1] {
            b'0' => Some('\0'),
            b'a' => Some('\u{0007}'),
            b'b' => Some('\u{0008}'),
            b't' => Some('\t'),
            b'n' => Some('\n'),
            b'v' => Some('\u{000b}'),
            b'f' => Some('\u{000c}'),
            b'r' => Some('\r'),
            b'e' => Some('\u{001b}'),
            b' ' => Some(' '),
            b'"' => Some('"'),
            b'/' => Some('/'),
            b'\\' => Some('\\'),
            b'N' => Some('\u{0085}'),
            b'_' => Some('\u{00a0}'),
            b'L' => Some('\u{2028}'),
            b'P' => Some('\u{2029}'),
            _ => None,
        };
        let decoded_escape = if let Some(character) = simple {
            Some((character, cursor + 2))
        } else {
            let width = match bytes[cursor + 1] {
                b'x' => 2,
                b'u' => 4,
                b'U' => 8,
                _ => {
                    cursor += 1;
                    continue;
                }
            };
            let digits_start = cursor + 2;
            let Some(sequence_end) = digits_start.checked_add(width) else {
                cursor += 1;
                continue;
            };
            if sequence_end > bytes.len()
                || !bytes[digits_start..sequence_end]
                    .iter()
                    .all(u8::is_ascii_hexdigit)
            {
                cursor += 1;
                continue;
            }
            let Ok(hex) = std::str::from_utf8(&bytes[digits_start..sequence_end]) else {
                cursor += 1;
                continue;
            };
            u32::from_str_radix(hex, 16)
                .ok()
                .and_then(char::from_u32)
                .map(|character| (character, sequence_end))
        };
        let Some((character, sequence_end)) = decoded_escape else {
            cursor += 1;
            continue;
        };

        decoded.push_str(&text[copied_until..cursor]);
        decoded.push(character);
        copied_until = sequence_end;
        cursor = sequence_end;
    }

    decoded.push_str(&text[copied_until..]);
    decoded
}

/// Scan a conservative full-text decoding of JSON/YAML escapes.
///
/// This deliberately does not depend on the surrounding document being valid Markdown, JSON, or
/// YAML: publication boundaries must also catch encoded fields in prose and fenced examples.
pub(crate) fn contains_secret_pattern_after_escape_decode(text: &str) -> bool {
    let decoded = decode_json_yaml_escapes(text);
    decoded != text && contains_secret_pattern(&decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_common_unassigned_tokens_without_returning_values() {
        for sample in [
            "ghp_abcdefghijklmnopqrstuvwxyz123456",
            "sk-proj-abcdefghijklmnopqrstuvwxyz123456",
            "Authorization Bearer abcdefghij.klmnopqrst.uvwxyz1234",
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.signature123",
            "https://user:password-value@example.invalid/path",
            "-----BEGIN ENCRYPTED PRIVATE KEY-----",
        ] {
            assert!(contains_secret_pattern(sample), "missed secret pattern");
        }
    }

    #[test]
    fn allows_explicitly_redacted_placeholders() {
        for sample in [
            "OPENAI_API_KEY=<redacted>",
            "authorization: redacted",
            "https://user:redacted@example.invalid/path",
        ] {
            assert!(
                !contains_secret_pattern(sample),
                "blocked redacted placeholder"
            );
        }
    }

    #[test]
    fn ordinary_security_prose_is_not_mistaken_for_a_provider_token() {
        for sample in [
            "Use risk-based validation before publication.",
            "Bearer authentication is a supported HTTP scheme.",
            "Document the task-based workflow without credentials.",
        ] {
            assert!(!contains_secret_pattern(sample), "false positive: {sample}");
        }
    }

    #[test]
    fn catches_hex_escaped_secret_fields_inside_arbitrary_markdown() {
        for encoded_underscore in ["\\x5f", "\\u005f", "\\U0000005f"] {
            let sample = format!(
                "---\ntitle: Example\n---\n\n```yaml\napi{encoded_underscore}key: private-value-123\n```"
            );
            assert!(
                contains_secret_pattern_after_escape_decode(&sample),
                "missed {encoded_underscore}"
            );
        }
        assert!(contains_secret_pattern_after_escape_decode(
            "```json\n{\"endpoint\":\"https:\\/\\/user:private-value@example.invalid\"}\n```"
        ));
    }
}
