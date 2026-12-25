// SPDX-License-Identifier: MIT
//! Closed Claude Code sessions (opt-in): a registry keyed by the FULL session id, so a name can
//! never be separated from the id it belongs to. Names come from Claude Code's own title or the
//! first prompt, and can be renamed (a manual name is never overwritten by a rescan).

mod commands;
mod context;
mod opencode;
mod registry;
mod settings;
mod transcript;

use self::commands::write_outputs;
pub(crate) use self::commands::{Action, main};
pub(crate) use self::context::{Chats, ContextArgs, finish, prep, tab};
use self::context::{chat_catalog, chat_label, chat_label_short, chat_to_mark, chats_up_to, last_of, usage_of_chats};
use self::opencode::scan_opencode;
use self::registry::{
    find_session, is_opencode, label, load_registry, local_time, now_secs, rec_name, register, save_registry,
    save_registry_noted, scan_sessions, sessions, sessions_mut, set_name, up_to_date, when,
};
use self::settings::{NAME_MAX, SESSION_ID_RE, SESSION_LOAD_MAX};
pub(crate) use self::settings::{Settings, settings};
use self::transcript::{clean_name, read_transcript, s, session_chars, session_info, session_text};

#[cfg(test)]
mod tests {
    use super::context::save_presets;
    use super::transcript::real_prompt;
    use super::*;
    use crate::library::Choices;
    use crate::popup;
    use crate::util::chars;
    use serde_json::{Value, json};

    #[test]
    fn pastes_are_prompts_and_compaction_summaries_are_not() {
        let e = |v: Value| v.as_object().unwrap().clone();
        let paste = e(json!({"type": "user", "message": {"content":
            "\n\n<pasted_content id=\"ab12\">\nthe brief\n</pasted_content id=\"ab12\">\n"}}));
        assert_eq!(real_prompt(&paste), "the brief");
        let summary = e(json!({"type": "user", "isCompactSummary": true, "message": {"content": "This session is"}}));
        assert_eq!(real_prompt(&summary), "");
        assert_eq!(real_prompt(&e(json!({"type": "user", "message": {"content": "<command-name>x"}}))), "");
        let tool = |t: &str| real_prompt(&e(json!({"type": "user", "message": {"content": t}})));
        for t in ["<task-notification>done", "<local-command-stdout>ok", "<bash-input>ls", "<system-reminder>x"] {
            assert_eq!(tool(t), "", "{t}");
        }
        // the user's own pasted HTML or log line is a prompt
        assert_eq!(tool("<!DOCTYPE html><p>fix this page"), "<!DOCTYPE html><p>fix this page");
        assert_eq!(tool("<error> disk full, why?"), "<error> disk full, why?");
    }

    #[test]
    fn queued_prompts_commands_with_arguments_and_no_interrupt_lines() {
        let e = |v: Value| v.as_object().unwrap().clone();
        let tool = |t: &str| real_prompt(&e(json!({"type": "user", "message": {"content": t}})));
        // a prompt typed while Claude was busy
        let queued = e(json!({"type": "attachment", "attachment":
            {"type": "queued_command", "commandMode": "prompt", "prompt": "ah now it left"}}));
        assert_eq!(real_prompt(&queued), "ah now it left");
        let handback = e(json!({"type": "attachment", "attachment":
            {"type": "queued_command", "commandMode": "prompt", "prompt": "<agent-message from=\"x\">report"}}));
        assert_eq!(real_prompt(&handback), "");
        let other = e(json!({"type": "attachment", "attachment": {"type": "file", "prompt": "x"}}));
        assert_eq!(real_prompt(&other), "");
        // a slash command with arguments is what the user asked; without them it says nothing
        assert_eq!(
            tool(
                "<command-message>goal</command-message>\n<command-name>/goal</command-name>\n<command-args>find 20 issues</command-args>"
            ),
            "/goal find 20 issues"
        );
        assert_eq!(tool("<command-name>/clear</command-name>\n<command-args></command-args>"), "");
        assert_eq!(tool("[Request interrupted by user]"), "");
        assert_eq!(tool("[Request interrupted by user for tool use]"), "");
    }

    #[test]
    fn names_are_cleaned_and_cut() {
        assert_eq!(clean_name("  a \n  b  "), "a b");
        let long = "x".repeat(100);
        let c = clean_name(&long);
        assert_eq!(chars(&c), NAME_MAX);
        assert!(c.ends_with('…'));
    }

    #[test]
    fn a_renamed_preset_moves_its_ticks() {
        let mut presets: Choices =
            serde_json::from_str(r#"{"old": {"selected": ["a"], "known": ["a"]}, "keep": {}}"#).unwrap();
        let pick = |name: &str, save_as: &str, remember: bool| popup::Pick {
            name: name.into(),
            ticked: ["b".to_string()].into(),
            remember,
            save_as: save_as.into(),
            title: None,
        };
        let catalog = ["a".to_string(), "b".to_string()];
        let none = |_: &String| false;
        assert!(!save_presets(&mut presets, &[pick("old", "new", false)], &catalog, false, &none)); // not remembered
        assert!(presets.contains_key("old"));
        assert!(save_presets(&mut presets, &[pick("old", "new", true)], &catalog, false, &none));
        assert!(!presets.contains_key("old"));
        assert_eq!(presets["new"]["selected"], serde_json::json!(["b"]));
        assert!(presets.contains_key("keep"));
        assert!(save_presets(&mut presets, &[pick("fresh", "fresh", true)], &catalog, false, &none));
        assert_eq!(presets["fresh"]["known"], serde_json::json!(["a", "b"]));
    }

    #[test]
    fn a_chat_out_of_view_keeps_its_tick() {
        let mut presets: Choices =
            serde_json::from_str(r#"{"p": {"selected": ["a", "far", "gone"], "known": ["a", "far", "gone"]}}"#)
                .unwrap();
        let pick = popup::Pick {
            name: "p".into(),
            ticked: ["b".to_string()].into(),
            remember: true,
            save_as: "p".into(),
            title: None,
        };
        let catalog = ["a".to_string(), "b".to_string()];
        let away = |d: &String| d == "far"; // on a drive that is not mounted; "gone" was deleted
        assert!(save_presets(&mut presets, &[pick], &catalog, false, &away));
        assert_eq!(presets["p"]["selected"], serde_json::json!(["b", "far"]));
        assert_eq!(presets["p"]["known"], serde_json::json!(["a", "b", "far"]));
    }
}
