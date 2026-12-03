use crate::protocol::{Event, EventKind};
use serde_json::Value;

const READ_TOOLS: [&str; 6] = ["Read", "Grep", "Glob", "NotebookRead", "WebFetch", "WebSearch"];

/// Maps a Claude Code hook payload to a pet event. Returns `None` for hooks
/// the pet does not react to, or payloads missing `hook_event_name`/`session_id`.
pub fn map_claude_hook(hook: &Value, agent_pid: u32) -> Option<Event> {
    let name = hook.get("hook_event_name")?.as_str()?;
    let session = hook.get("session_id")?.as_str()?;
    let tool = hook.get("tool_name").and_then(Value::as_str);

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
        "Notification" => match hook.get("notification_type").and_then(Value::as_str) {
            Some("permission_prompt" | "elicitation_dialog" | "agent_needs_input") => EventKind::Attention,
            Some("idle_prompt") => EventKind::Waiting,
            Some(_) => return None,
            None => {
                let msg = hook.get("message").and_then(Value::as_str)?.to_lowercase();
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
    use serde_json::json;

    fn kind(v: Value) -> Option<EventKind> {
        map_claude_hook(&v, 42).map(|e| e.event)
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
        let e = map_claude_hook(&pre("Bash"), 42).unwrap();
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
    fn maps_unknown_hook_to_none() {
        assert_eq!(kind(h("SubagentStop")), None);
        assert_eq!(kind(json!({"session_id": "s1"})), None);
    }
}
