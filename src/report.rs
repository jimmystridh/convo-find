use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Claude,
    Codex,
    Antigravity,
    AntigravityApp,
    Opencode,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity CLI",
            Self::AntigravityApp => "Antigravity App",
            Self::Opencode => "OpenCode",
        }
    }

    pub fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Antigravity | Self::AntigravityApp => "agy",
            Self::Opencode => "opencode",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hit {
    pub provider: Provider,
    /// Full native session ID verified against the source.
    pub session_id: String,
    pub title: String,
    /// Recorded absolute working directory, or an empty string if unknown.
    pub cwd: String,
    /// ISO date or timestamp if available, otherwise an empty string.
    pub started_at: String,
    pub updated_at: String,
    pub summary: String,
    /// Why this particular session fits the user's current request.
    pub reason: String,
    /// A short supporting passage from the session when available.
    pub evidence: String,
    /// Existing checkouts of the same repo if the original directory is missing.
    pub alternate_dirs: Vec<PathBuf>,
}

impl Hit {
    pub fn same_session(&self, other: &Self) -> bool {
        self.provider == other.provider && self.session_id == other.session_id
    }
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Report {
    /// The complete list to display now, in the agent's chosen order.
    pub matches: Vec<Hit>,
    /// A short reply to the user, including a clarification if needed.
    pub message: String,
}

/// Publish complete entries as the SDK streams the final JSON array.
#[derive(Default)]
pub struct LiveReport {
    item: String,
    text: String,
    next_hit: Option<usize>,
}

impl LiveReport {
    pub fn push(&mut self, item: &str, delta: &str, mut emit: impl FnMut(Hit)) {
        if self.item != item {
            self.item = item.to_owned();
            self.text.clear();
            self.next_hit = None;
        }
        self.text.push_str(delta);
        if !delta.contains('}') {
            return;
        }
        let Some(mut offset) = self.next_hit.or_else(|| matches_start(&self.text)) else {
            return;
        };
        loop {
            let rest = self.text[offset..].trim_start();
            let rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
            let mut reader = serde_json::Deserializer::from_str(rest).into_iter::<Hit>();
            let Some(Ok(hit)) = reader.next() else {
                break;
            };
            offset = self.text.len() - rest.len() + reader.byte_offset();
            self.next_hit = Some(offset);
            emit(hit);
        }
    }
}

fn matches_start(text: &str) -> Option<usize> {
    let mut rest = text.trim_start().strip_prefix('{')?.trim_start();
    loop {
        let mut keys = serde_json::Deserializer::from_str(rest).into_iter::<String>();
        let key = keys.next()?.ok()?;
        rest = rest[keys.byte_offset()..]
            .trim_start()
            .strip_prefix(':')?
            .trim_start();
        if key == "matches" {
            return Some(text.len() - rest.strip_prefix('[')?.len());
        }
        let mut values =
            serde_json::Deserializer::from_str(rest).into_iter::<serde::de::IgnoredAny>();
        values.next()?.ok()?;
        rest = rest[values.byte_offset()..]
            .trim_start()
            .strip_prefix(',')?
            .trim_start();
    }
}

pub fn clean(text: &str) -> String {
    text.chars()
        .filter(|&c| c == '\n' || !c.is_control())
        .collect()
}

pub fn one_line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_results_are_selectable_before_the_report_finishes() {
        let hit = serde_json::json!({
            "provider": "codex", "session_id": "alpha", "title": "Unicode å & }",
            "cwd": "/tmp", "started_at": "", "updated_at": "", "alternate_dirs": [],
            "summary": "", "reason": "", "evidence": "code in {braces}"
        });
        let mut live = LiveReport::default();
        let mut ids = Vec::new();
        let prefix = format!(r#"{{"message":"a }} in a string","matches":[{hit}"#);
        for ch in prefix.chars() {
            live.push("item", &ch.to_string(), |h| ids.push(h.session_id));
        }
        assert_eq!(ids, ["alpha"]);
        let mut second = hit;
        second["session_id"] = "beta".into();
        live.push("item", &format!(",{second}]}}"), |h| ids.push(h.session_id));
        assert_eq!(ids, ["alpha", "beta"]);
    }
}
