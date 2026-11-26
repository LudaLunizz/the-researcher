// SPDX-License-Identifier: MIT
//! The name of the program that asked for the load (Claude Code or opencode).

/// The program that asked for the load, for the popup text: `RESEARCHER_HOST` if set, `opencode` when
/// opencode started us (it sets `OPENCODE=1` for its tools), otherwise Claude Code.
pub(crate) fn host_name() -> String {
    host_from(std::env::var("RESEARCHER_HOST").ok(), std::env::var_os("OPENCODE").is_some())
}

/// Same, for "Nothing is sent to ..." ("Claude" for Claude Code).
pub(super) fn host_short() -> String {
    match host_name().as_str() {
        "Claude Code" => "Claude".to_string(),
        other => other.to_string(),
    }
}

pub(super) fn host_from(over: Option<String>, opencode: bool) -> String {
    match over.map(|h| h.trim().to_string()) {
        Some(h) if !h.is_empty() => h,
        _ if opencode => "opencode".to_string(),
        _ => "Claude Code".to_string(),
    }
}

#[cfg(test)]
mod host_tests {
    use super::host_from;

    #[test]
    fn host_follows_override_then_opencode() {
        assert_eq!(host_from(None, false), "Claude Code");
        assert_eq!(host_from(None, true), "opencode");
        assert_eq!(host_from(Some("Zed".into()), true), "Zed");
        assert_eq!(host_from(Some("  ".into()), true), "opencode");
    }
}
