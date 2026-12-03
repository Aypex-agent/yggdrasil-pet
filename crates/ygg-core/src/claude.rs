use std::borrow::Cow;
use std::fmt;

use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

use crate::protocol::{Event, EventKind};

const READ_TOOLS: [&str; 6] = ["Read", "Grep", "Glob", "NotebookRead", "WebFetch", "WebSearch"];

/// The fields of a Claude Code hook payload the pet reads. Strings borrow from
/// the input where they can; every other field (such as PostToolUse's large
/// `tool_response`) is skipped without being built.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ClaudeHook<'a> {
    pub hook_event_name: Option<Cow<'a, str>>,
    pub session_id: Option<Cow<'a, str>>,
    pub tool_name: Option<Cow<'a, str>>,
    pub notification_type: Option<Cow<'a, str>>,
    pub message: Option<Cow<'a, str>>,
}

impl<'a> ClaudeHook<'a> {
    /// Parse a hook payload. `None` unless it is a JSON object.
    pub fn from_slice(bytes: &'a [u8]) -> Option<ClaudeHook<'a>> {
        serde_json::from_slice(bytes).ok()
    }
}

/// Any JSON value, kept only if it is a string. A field of another type reads
/// as absent, as `Value::as_str` would.
struct Text<'a>(Option<Cow<'a, str>>);

impl<'de> Deserialize<'de> for Text<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Text<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Text<'de>, E> {
                Ok(Text(Some(Cow::Borrowed(v))))
            }
            fn visit_str<E>(self, v: &str) -> Result<Text<'de>, E> {
                Ok(Text(Some(Cow::Owned(v.to_owned()))))
            }
            fn visit_string<E>(self, v: String) -> Result<Text<'de>, E> {
                Ok(Text(Some(Cow::Owned(v))))
            }
            fn visit_bool<E>(self, _: bool) -> Result<Text<'de>, E> {
                Ok(Text(None))
            }
            fn visit_i64<E>(self, _: i64) -> Result<Text<'de>, E> {
                Ok(Text(None))
            }
            fn visit_u64<E>(self, _: u64) -> Result<Text<'de>, E> {
                Ok(Text(None))
            }
            fn visit_f64<E>(self, _: f64) -> Result<Text<'de>, E> {
                Ok(Text(None))
            }
            fn visit_unit<E>(self) -> Result<Text<'de>, E> {
                Ok(Text(None))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Text<'de>, A::Error> {
                while a.next_element::<IgnoredAny>()?.is_some() {}
                Ok(Text(None))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Text<'de>, A::Error> {
                while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(Text(None))
            }
        }
        d.deserialize_any(V)
    }
}

impl<'de> Deserialize<'de> for ClaudeHook<'de> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = ClaudeHook<'de>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a hook object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<ClaudeHook<'de>, A::Error> {
                let mut h = ClaudeHook::default();
                // A repeated key keeps its last value, like `serde_json::Value`.
                while let Some(Text(key)) = a.next_key::<Text>()? {
                    let slot = match key.as_deref() {
                        Some("hook_event_name") => &mut h.hook_event_name,
                        Some("session_id") => &mut h.session_id,
                        Some("tool_name") => &mut h.tool_name,
                        Some("notification_type") => &mut h.notification_type,
                        Some("message") => &mut h.message,
                        _ => {
                            a.next_value::<IgnoredAny>()?;
                            continue;
                        }
                    };
                    *slot = a.next_value::<Text>()?.0;
                }
                Ok(h)
            }
        }
        d.deserialize_map(V)
    }
}

/// Maps a Claude Code hook payload to a pet event. Returns `None` for hooks
/// the pet does not react to, or payloads missing `hook_event_name`/`session_id`.
pub fn map_claude_hook(hook: &ClaudeHook, agent_pid: u32) -> Option<Event> {
    let name = hook.hook_event_name.as_deref()?;
    let session = hook.session_id.as_deref()?;
    let tool = hook.tool_name.as_deref();

    let event = match name {
        "UserPromptSubmit" | "PostToolUse" => EventKind::Thinking,
        "PreToolUse" => {
            if tool.is_some_and(|t| READ_TOOLS.contains(&t)) {
                EventKind::MemoryRead
            } else {
                EventKind::ToolExec
            }
        }
        "PostToolUseFailure" | "StopFailure" => EventKind::Error,
        "PreCompact" => EventKind::MemoryRead,
        "PermissionRequest" => EventKind::Attention,
        "Notification" => match hook.notification_type.as_deref() {
            Some(
                "permission_prompt" | "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input",
            ) => EventKind::Attention,
            Some("idle_prompt") => EventKind::Waiting,
            Some(_) => return None,
            None => {
                let msg = hook.message.as_deref()?.to_lowercase();
                if msg.contains("permission") || msg.contains("needs your") {
                    EventKind::Attention
                } else if msg.contains("waiting for your input") {
                    EventKind::Waiting
                } else {
                    return None;
                }
            }
        },
        "Stop" => EventKind::Complete,
        "SessionStart" => EventKind::Idle,
        "SessionEnd" => EventKind::SessionEnd,
        _ => return None,
    };

    Some(Event {
        v: 1,
        source: "claude-code".to_string(),
        session: session.to_string(),
        event,
        pid: Some(agent_pid),
        actor: None,
        detail: tool.map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn map(v: &Value) -> Option<Event> {
        let bytes = v.to_string().into_bytes();
        map_claude_hook(&ClaudeHook::from_slice(&bytes)?, 42)
    }

    fn kind(v: Value) -> Option<EventKind> {
        map(&v).map(|e| e.event)
    }

    fn h(name: &str) -> Value {
        json!({"hook_event_name": name, "session_id": "s1"})
    }

    fn pre(tool: &str) -> Value {
        json!({"hook_event_name": "PreToolUse", "session_id": "s1", "tool_name": tool})
    }

    fn notif(ty: Option<&str>, msg: &str) -> Value {
        let mut v = json!({"hook_event_name": "Notification", "session_id": "s1", "message": msg});
        if let Some(t) = ty {
            v["notification_type"] = json!(t);
        }
        v
    }

    #[test]
    fn fills_event_fields() {
        let e = map(&pre("Bash")).unwrap();
        assert_eq!(e.v, 1);
        assert_eq!(e.source, "claude-code");
        assert_eq!(e.session, "s1");
        assert_eq!(e.pid, Some(42));
        assert_eq!(e.detail.as_deref(), Some("Bash"));
        assert_eq!(e.actor, None);
    }

    #[test]
    fn maps_userpromptsubmit_to_thinking() {
        assert_eq!(kind(h("UserPromptSubmit")), Some(EventKind::Thinking));
    }

    #[test]
    fn maps_pretooluse_read_tools_to_memory_read() {
        for t in ["Read", "Grep", "Glob", "NotebookRead", "WebFetch", "WebSearch"] {
            assert_eq!(kind(pre(t)), Some(EventKind::MemoryRead), "{t}");
        }
    }

    #[test]
    fn maps_pretooluse_other_to_tool_exec() {
        assert_eq!(kind(pre("Bash")), Some(EventKind::ToolExec));
        assert_eq!(kind(h("PreToolUse")), Some(EventKind::ToolExec));
    }

    #[test]
    fn maps_posttooluse_to_thinking() {
        assert_eq!(kind(h("PostToolUse")), Some(EventKind::Thinking));
    }

    #[test]
    fn maps_posttoolusefailure_to_error() {
        assert_eq!(kind(h("PostToolUseFailure")), Some(EventKind::Error));
    }

    #[test]
    fn maps_stopfailure_to_error() {
        assert_eq!(kind(h("StopFailure")), Some(EventKind::Error));
    }

    #[test]
    fn maps_precompact_to_memory_read() {
        assert_eq!(kind(h("PreCompact")), Some(EventKind::MemoryRead));
    }

    #[test]
    fn maps_permissionrequest_to_attention() {
        assert_eq!(kind(h("PermissionRequest")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_permission_prompt_to_attention() {
        assert_eq!(kind(notif(Some("permission_prompt"), "x")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_elicitation_dialog_to_attention() {
        assert_eq!(kind(notif(Some("elicitation_dialog"), "x")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_elicitation_url_dialog_to_attention() {
        assert_eq!(kind(notif(Some("elicitation_url_dialog"), "x")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_agent_needs_input() {
        assert_eq!(kind(notif(Some("agent_needs_input"), "x")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_idle_prompt_to_waiting() {
        assert_eq!(kind(notif(Some("idle_prompt"), "x")), Some(EventKind::Waiting));
    }

    #[test]
    fn maps_notification_untyped_permission_message_to_attention() {
        assert_eq!(kind(notif(None, "Claude needs your permission to use Bash")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_untyped_needs_your_message_to_attention() {
        assert_eq!(kind(notif(None, "Claude needs your attention")), Some(EventKind::Attention));
    }

    #[test]
    fn maps_notification_untyped_waiting_message_to_waiting() {
        assert_eq!(kind(notif(None, "Claude is waiting for your input")), Some(EventKind::Waiting));
    }

    #[test]
    fn maps_notification_untyped_other_message_to_none() {
        assert_eq!(kind(notif(None, "hello")), None);
        assert_eq!(kind(h("Notification")), None);
    }

    #[test]
    fn maps_notification_other_type_to_none() {
        assert_eq!(kind(notif(Some("auth_success"), "needs your permission")), None);
    }

    #[test]
    fn maps_stop_to_complete() {
        assert_eq!(kind(h("Stop")), Some(EventKind::Complete));
    }

    #[test]
    fn maps_sessionstart_to_idle() {
        assert_eq!(kind(h("SessionStart")), Some(EventKind::Idle));
    }

    #[test]
    fn maps_sessionend_to_session_end() {
        assert_eq!(kind(h("SessionEnd")), Some(EventKind::SessionEnd));
    }

    #[test]
    fn hook_reads_only_string_fields_and_skips_the_rest() {
        let raw = br#"{"tool_response":{"stdout":"x","n":[1,2,{"a":null}]},"hook_event_name":"PreToolUse",
            "session_id":"s\u00e9","tool_name":7,"message":null,"notification_type":["x"]}"#;
        let h = ClaudeHook::from_slice(raw).unwrap();
        assert_eq!(h.hook_event_name.as_deref(), Some("PreToolUse"));
        assert!(matches!(h.hook_event_name, Some(Cow::Borrowed(_))), "unescaped strings borrow");
        assert_eq!(h.session_id.as_deref(), Some("s\u{e9}"));
        assert_eq!((h.tool_name, h.message, h.notification_type), (None, None, None));
    }

    #[test]
    fn hook_repeated_key_keeps_last_and_non_objects_fail() {
        let h = ClaudeHook::from_slice(br#"{"session_id":"a","session_id":"b"}"#).unwrap();
        assert_eq!(h.session_id.as_deref(), Some("b"));
        assert_eq!(ClaudeHook::from_slice(b"[1]"), None);
        assert_eq!(ClaudeHook::from_slice(b"\"x\""), None);
        assert_eq!(ClaudeHook::from_slice(b"{} trailing"), None);
    }

    #[test]
    fn maps_unknown_hook_to_none() {
        assert_eq!(kind(h("SubagentStop")), None);
        assert_eq!(kind(json!({"session_id": "s1"})), None);
    }
}
