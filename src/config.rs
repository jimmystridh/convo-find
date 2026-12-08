use anyhow::{Context, Result, bail};
use serde::Deserialize;
use std::env;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::Command;

use crate::report::Provider;

const TEMPLATE: &str = r#"model = "gpt-6-luna"

[launch_args]
claude = []       # Example: ["--dangerously-skip-permissions"]
codex = []        # Example: ["--dangerously-bypass-approvals-and-sandbox"]
antigravity = []  # Example: ["--dangerously-skip-permissions"]
opencode = []     # Example: ["--auto"]
"#;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub model: String,
    pub launch_args: LaunchArgs,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: "gpt-6-luna".into(),
            launch_args: LaunchArgs::default(),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LaunchArgs {
    claude: Vec<String>,
    codex: Vec<String>,
    antigravity: Vec<String>,
    opencode: Vec<String>,
}

impl LaunchArgs {
    pub fn for_provider(&self, provider: Provider) -> &[String] {
        match provider {
            Provider::Claude => &self.claude,
            Provider::Codex => &self.codex,
            Provider::Antigravity | Provider::AntigravityApp => &self.antigravity,
            Provider::Opencode => &self.opencode,
        }
    }
}

fn path() -> Result<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| dirs::home_dir().map(|p| p.join(".config")))
        .context("Cannot locate your configuration directory")?;
    Ok(root.join("convo-find/config.toml"))
}

pub fn load() -> Result<Config> {
    let path = path()?;
    match fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).with_context(|| format!("Check {}", path.display())),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(e).with_context(|| format!("Reading {}", path.display())),
    }
}

pub fn edit() -> Result<()> {
    let path = path()?;
    fs::create_dir_all(path.parent().expect("config file has a parent"))?;
    match File::create_new(&path) {
        Ok(mut file) => file.write_all(TEMPLATE.as_bytes())?,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let editor = ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|key| env::var(key).ok())
        .find(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "vi".to_owned());
    let words = shell_words::split(&editor).context("Parsing the editor command")?;
    let (program, args) = words.split_first().context("Empty editor command")?;
    let status = Command::new(program)
        .args(args)
        .arg(&path)
        .status()
        .with_context(|| format!("Opening {} with {program}", path.display()))?;
    if !status.success() {
        bail!("The editor exited with {status}");
    }
    load()?;
    Ok(())
}
