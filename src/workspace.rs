use anyhow::{Context, Result};
use chrono::Local;
use serde_json::json;
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    All,
    Repo,
    Worktree,
    Cwd,
}

impl Scope {
    pub const ALL: [Self; 4] = [Self::All, Self::Repo, Self::Worktree, Self::Cwd];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Repo => "Repo",
            Self::Worktree => "Worktree",
            Self::Cwd => "Cwd",
        }
    }
}

#[derive(Debug)]
pub struct Workspace {
    pub cwd: PathBuf,
    pub worktree: Option<PathBuf>,
    common_dir: Option<PathBuf>,
    remote: Option<String>,
}

fn git(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    Some(stdout.trim_end_matches(['\n', '\r']).to_owned()).filter(|s| !s.is_empty())
}

impl Workspace {
    pub fn discover() -> Result<Self> {
        let cwd = env::current_dir().context("Reading the launch directory")?;
        let worktree = git(&cwd, &["rev-parse", "--show-toplevel"]).map(PathBuf::from);
        let common_dir = git(
            &cwd,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )
        .map(PathBuf::from);
        let remote = git(&cwd, &["config", "--get", "remote.origin.url"]).map(|url| {
            // HTTPS remotes may embed credentials before the hostname.
            if let Some((scheme, rest)) = url.split_once("://") {
                let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
                let host = authority.rsplit('@').next().unwrap_or(authority);
                format!(
                    "{scheme}://{host}/{}",
                    path.split(['?', '#']).next().unwrap_or("")
                )
            } else {
                url
            }
        });
        Ok(Self {
            cwd,
            worktree,
            common_dir,
            remote,
        })
    }

    pub fn allows(&self, scope: Scope) -> bool {
        match scope {
            Scope::Repo | Scope::Worktree => self.worktree.is_some(),
            _ => true,
        }
    }

    pub fn step_scope(&self, scope: Scope, backward: bool) -> Scope {
        let scopes = Scope::ALL
            .into_iter()
            .filter(|&s| self.allows(s))
            .collect::<Vec<_>>();
        let index = scopes.iter().position(|&s| s == scope).unwrap_or(0);
        let step = if backward { scopes.len() - 1 } else { 1 };
        scopes[(index + step) % scopes.len()]
    }

    pub fn prompt(&self, scope: Scope, request: &str) -> String {
        json!({
            "request": request,
            "scope": scope.label(),
            "local_time": Local::now().to_rfc3339(),
            "launch_directory": self.cwd,
            "current_worktree": self.worktree,
            "git_common_directory": self.common_dir,
            "origin": self.remote,
        })
        .to_string()
    }
}

pub fn store_hints() -> Result<String> {
    let home = dirs::home_dir().context("Cannot locate local conversation history")?;
    let root = |var: &str, fallback: &str| {
        env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(fallback))
    };
    Ok(json!({
        "claude": root("CLAUDE_CONFIG_DIR", ".claude").join("projects"),
        "codex": root("CODEX_HOME", ".codex"),
        "antigravity": home.join(".gemini/antigravity-cli"),
        "antigravity_app": home.join(".gemini/antigravity"),
        "opencode": root("XDG_DATA_HOME", ".local/share").join("opencode"),
    })
    .to_string())
}
