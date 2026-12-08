use anyhow::{Context, Result, ensure};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use crate::{
    config::LaunchArgs,
    report::{Hit, Provider},
};

pub struct Selection {
    pub hit: Hit,
    pub directory: PathBuf,
}

pub fn existing_dir(path: &Path) -> bool {
    path.is_absolute() && path.is_dir()
}

pub fn validate_id(id: &str) -> Result<()> {
    ensure!(
        id.starts_with(|c: char| c.is_ascii_alphanumeric())
            && id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-')),
        "This result has an invalid session ID. Ask Codex to verify it."
    );
    Ok(())
}

fn command(provider: Provider, id: &str, extra: &[String]) -> Result<Command> {
    validate_id(id)?;
    let mut cmd = Command::new(provider.program());
    match provider {
        Provider::Claude => {
            cmd.args(extra).args(["--resume", id]);
        }
        Provider::Codex => {
            cmd.arg("resume").args(extra).arg(id);
        }
        Provider::Antigravity => {
            cmd.args(extra).args(["--conversation", id]);
        }
        Provider::Opencode => {
            cmd.args(extra).args(["--session", id]);
        }
        Provider::AntigravityApp => return Ok(import_command(id, extra)),
    }
    Ok(cmd)
}

fn import_command(id: &str, extra: &[String]) -> Command {
    if cfg!(unix)
        && Command::new("expect")
            .arg("-v")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        let mut cmd = Command::new("expect");
        cmd.args(["-N", "-n", "-c", include_str!("import.exp")])
            .env("CONVO_FIND_IMPORT_ID", id)
            .env("CONVO_FIND_IMPORT_COUNT", extra.len().to_string());
        for (i, arg) in extra.iter().enumerate() {
            cmd.env(format!("CONVO_FIND_IMPORT_ARG_{i}"), arg);
        }
        return cmd;
    }
    let mut cmd = Command::new("agy");
    cmd.args(extra);
    cmd
}

pub fn resume(selection: &Selection, config: &LaunchArgs) -> Result<ExitCode> {
    let hit = &selection.hit;
    ensure!(
        existing_dir(&selection.directory),
        "Working directory disappeared: {}",
        selection.directory.display()
    );
    let mut cmd = command(
        hit.provider,
        &hit.session_id,
        config.for_provider(hit.provider),
    )?;
    if hit.provider == Provider::AntigravityApp {
        eprintln!(
            "Antigravity import · Select {} in /resume → Other and confirm the import.",
            hit.session_id
        );
    }
    if hit.provider == Provider::Codex && Path::new(&hit.cwd) != selection.directory {
        cmd.arg("--cd").arg(&selection.directory);
    }
    cmd.current_dir(&selection.directory)
        .env_remove("CONVO_FIND_CWD_FILE");
    let cwd_file = env::var_os("CONVO_FIND_CWD_FILE");
    if let Some(path) = &cwd_file {
        let mut bytes = selection.directory.as_os_str().as_encoded_bytes().to_vec();
        bytes.push(0);
        fs::write(path, bytes).context("Returning the selected working directory to the shell")?;
    }
    #[cfg(unix)]
    let error = std::os::unix::process::CommandExt::exec(&mut cmd);
    #[cfg(not(unix))]
    let error = match cmd.status() {
        Ok(status) => return Ok(ExitCode::from(status.code().unwrap_or(1) as u8)),
        Err(e) => e,
    };
    if let Some(path) = &cwd_file {
        fs::write(path, []).context("Clearing the directory after a failed launch")?;
    }
    Err(error).with_context(|| {
        format!(
            "Starting {} in {}",
            hit.provider.program(),
            selection.directory.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_arguments_remain_separate_from_session_data() {
        let extra = vec!["--model".into(), "model with spaces".into()];
        for (provider, expected) in [
            (
                Provider::Claude,
                vec!["--model", "model with spaces", "--resume", "abc-123"],
            ),
            (
                Provider::Codex,
                vec!["resume", "--model", "model with spaces", "abc-123"],
            ),
            (
                Provider::Antigravity,
                vec!["--model", "model with spaces", "--conversation", "abc-123"],
            ),
            (
                Provider::Opencode,
                vec!["--model", "model with spaces", "--session", "abc-123"],
            ),
        ] {
            let cmd = command(provider, "abc-123", &extra).unwrap();
            assert_eq!(cmd.get_args().collect::<Vec<_>>(), expected);
        }
        assert!(command(Provider::Codex, "--last", &[]).is_err());
    }
}
