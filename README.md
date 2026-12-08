# convo-find

Describe an old coding conversation, inspect the matches, and press Enter to resume one. A single Codex thread searches your local Claude Code, Codex, Antigravity CLI, Antigravity App, and OpenCode history through the [codex-sdk-rs crate](https://crates.io/crates/codex-sdk-rs).

## Install and set up zsh

Install the picker from this directory with Cargo. Search requires the `codex` CLI on your `PATH`. Run `codex login status` to check your sign-in, or `codex login` to sign in. To resume a match, you also need that agent's CLI on your `PATH`.

```sh
cargo install --path . --locked
```

Add this line to `~/.zshrc` after your `PATH` setup. It lets your shell stay in the selected session's working directory when the agent exits.

```zsh
eval "$(convo-find init zsh)"
```

Open a new zsh session or run `source ~/.zshrc` to activate it in your current shell.

## Find and resume a conversation

```sh
convo-find "where did we fix the test that failed after midnight?"
```

You can also run `convo-find` by itself, type a prompt, and press **Enter** to search.

1. Use **↑/↓** to highlight a conversation as matches arrive. The detail pane shows why it matched, a supporting passage, a summary, and the available dates, directory, and session ID. **PgUp/PgDn** scrolls the details.
2. To narrow the results, type a follow-up such as *“Only the Claude sessions from last week”* and press **Enter**. Codex continues the same conversation and decides which matches to keep. **Tab** switches focus between the prompt and the results.
3. Press **Enter** on the highlighted result to open it. If the recorded directory is missing, choose a suggested checkout or enter an existing directory's absolute path. **Esc** goes back from a dialog or closes the picker.

### Search scope

Press **F2**, select a scope, and press **Enter**. Changing scope asks the same Codex thread to revisit your search. Scopes are relative to the directory where you started `convo-find`.

| Scope | Sessions included |
| --- | --- |
| **All** (default) | All projects |
| **Repo** | Worktrees and clones of the same Git repository |
| **Worktree** | The current checkout, including its subdirectories |
| **Cwd** | The exact launch directory |

Outside a Git checkout, **All** and **Cwd** are available.

### Session history

Codex chooses its search tools and generates summaries on demand. The model receives your prompt and the excerpts its tools read from local records. The search runs in a read-only filesystem sandbox, and the thread lasts until you close the picker or launch a result.

| Agent | Default starting location | What Enter opens |
| --- | --- | --- |
| Claude Code | `~/.claude/projects` | `claude --resume <id>` |
| Codex | `~/.codex` | `codex resume <id>` |
| Antigravity CLI | `~/.gemini/antigravity-cli` | `agy --conversation <id>` |
| Antigravity App | `~/.gemini/antigravity` | `agy` for desktop import |
| OpenCode | `~/.local/share/opencode` | `opencode --session <id>` |

For custom locations, the picker uses `$CLAUDE_CONFIG_DIR/projects`, `$CODEX_HOME`, or `$XDG_DATA_HOME/opencode` when the corresponding variable contains an absolute path.

For an Antigravity App hit, confirming the native import creates a CLI copy. On Unix with `expect` installed, the picker switches to **Other** and enters the selected ID. Press **Enter** on the matching row and confirm. To select it manually in `agy`, type `/resume`, switch to **Other**, and enter the ID. [Antigravity resume guide](https://antigravity.google/docs/cli/commands/resume/#importing-from-the-antigravity-app)

## Configure

Run `convo-find config` to create or edit `~/.config/convo-find/config.toml`. An absolute `XDG_CONFIG_HOME` places the file at `$XDG_CONFIG_HOME/convo-find/config.toml`. The editor comes from `VISUAL`, then `EDITOR`, and defaults to `vi`.

`model` selects the Codex model that searches and summarizes sessions. It defaults to `gpt-6-luna`. Each `launch_args` list starts empty. The example below skips approval prompts when resuming sessions. The Codex flag also disables its sandbox, and OpenCode's `--auto` still respects explicit denials.

```toml
model = "gpt-6-luna"

[launch_args]
claude = ["--dangerously-skip-permissions"]
codex = ["--dangerously-bypass-approvals-and-sandbox"]
antigravity = ["--dangerously-skip-permissions"]
opencode = ["--auto"]
```

Each string is one literal argument. For a flag that takes a value, put the flag and value in separate strings. Both Antigravity histories use the `antigravity` list.
