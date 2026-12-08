mod agent;
mod config;
mod launch;
mod picker;
mod report;
mod view;
mod workspace;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand, ValueEnum};
use std::{
    io::{self, IsTerminal},
    process::ExitCode,
};

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Begin the search with this prompt.
    #[arg(value_name = "PROMPT")]
    prompt: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Edit the model and per-agent launch arguments in your editor.
    Config,
    /// Print the shell function that leaves you in the resumed session's directory.
    Init {
        #[arg(value_enum)]
        shell: Shell,
    },
}

#[derive(Clone, ValueEnum)]
enum Shell {
    Zsh,
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("convo-find: {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<ExitCode> {
    match cli.command {
        Some(Command::Config) => config::edit()?,
        Some(Command::Init { .. }) => print!("{}", include_str!("init.zsh")),
        None => {
            ensure!(
                io::stdin().is_terminal() && io::stdout().is_terminal(),
                "Open the picker in an interactive terminal"
            );
            let config = config::load()?;
            let workspace = workspace::Workspace::discover()?;
            let mut agent = agent::Agent::new(config.model, workspace::store_hints()?);
            let picked = picker::choose(&workspace, &mut agent, cli.prompt.join(" ")).await;
            agent.close().await;
            if let Some(selection) = picked? {
                return launch::resume(&selection, &config.launch_args)
                    .context("Resuming the selected conversation");
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}
