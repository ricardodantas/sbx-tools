//! sbx-tools: run any Docker Sandboxes agent with your host skills,
//! subagents and MCP servers (and the two agents it adds as templates, omp
//! and agy), and write `sbxenv.yaml` files. See the repo README.

mod acp;
mod agents;
mod asks;
mod chat;
mod delegation_reg;
mod host_mcp;
mod init;
mod live;
mod macos;
mod mcp;
mod mcp_common;
mod mcp_refresh;
mod run;
mod setup;
mod stage;

use anyhow::Result;
use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "sbx-tools",
    version,
    about = "Run AI coding agents in Docker Sandboxes with your host agent config"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start (or re-attach to) a sandbox for any sbx agent, or omp or agy.
    ///
    /// AGENT is one of sbx's agents (claude, codex, copilot, cursor, devin,
    /// docker-agent, droid, kiro, opencode, shell) or one of the omp and agy
    /// templates.
    /// Every agent but shell gets your host config for it (skills,
    /// subagents and MCP servers by default); every agent gets the mise kit.
    ///
    /// Options: --with-credentials (also hand your host sign-ins over;
    /// claude, claude-acp, omp and agy only), --sync LIST (what to bring: skills, agents, mcp,
    /// rules, or none; default skills,agents,mcp or SBX_TOOLS_SYNC),
    /// --no-sync (same as --sync none), --no-mise (leave the mise kit out),
    /// --no-delegate (no delegation server of its own; also
    /// SBX_TOOLS_DELEGATE=0), --no-chat (start sbx run as before, so no
    /// other agent's question is typed into this chat; also
    /// SBX_TOOLS_CHAT=0), --ask NAME (this agent may also ask sandbox NAME's
    /// chat), --live (claude, codex, opencode: questions reach the chat
    /// through the agent's own path; also SBX_TOOLS_LIVE=1), --name NAME,
    /// --dry-run. Every other flag goes to `sbx create`; plain
    /// arguments are workspace paths (PATH[:TARGET][:ro]); arguments after
    /// `--` go to the agent.
    #[command(disable_help_flag = true)]
    Run {
        /// omp, agy, or one of sbx's agents: claude, codex, copilot,
        /// cursor, devin, docker-agent, droid, kiro, opencode, shell
        #[arg(value_name = "AGENT")]
        template: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, num_args = 0..)]
        args: Vec<String>,
    },
    /// Copy the allowlisted host config for AGENT into DIR: a template's
    /// allowlist, or an sbx agent's skills, subagents and MCP servers.
    Stage {
        #[arg(value_name = "AGENT")]
        template: String,
        dir: PathBuf,
    },
    /// Allow the remote MCP hosts found in DIR for SANDBOX.
    AllowMcpHosts {
        dir: PathBuf,
        sandbox: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Write an sbxenv.yaml for a project (interactive without --yes).
    Init {
        /// Agent: omp, agy, or one of sbx's agents such as claude (kits only)
        #[arg(long)]
        agent: Option<String>,
        /// Kit to add: `mise`, `rex` (open the sandbox in Rex), or any kit
        /// reference (repeatable)
        #[arg(long = "kit")]
        kits: Vec<String>,
        /// Add no kits (the default is mise)
        #[arg(long, conflicts_with = "kits")]
        no_kits: bool,
        /// Sandbox name (default: <agent>-<folder>)
        #[arg(long)]
        name: Option<String>,
        /// Don't ask; use flags and defaults
        #[arg(long, short)]
        yes: bool,
        /// Replace an existing file
        #[arg(long)]
        force: bool,
        /// File name to write
        #[arg(long, short, default_value = "sbxenv.yaml")]
        output: String,
        /// Project folder
        #[arg(default_value = ".")]
        dir: PathBuf,
    },
    /// Print a shell function that makes `sbx run AGENT` call sbx-tools, for
    /// every agent but shell.
    ShellInit,
    /// One-time setup: load shell-init from your shell's rc file, allow the
    /// sbx-tools images in sbx's kit.allowedSources, and install the agent
    /// skill with the skills CLI. Safe to re-run.
    Setup {
        /// Leave your shell rc file alone
        #[arg(long)]
        no_modify_rc: bool,
        /// Leave sbx's kit.allowedSources alone
        #[arg(long)]
        no_sbx_settings: bool,
        /// Leave sbx's MCP registrations alone (setup otherwise registers
        /// sbx-tools servers that run an old binary again)
        #[arg(long)]
        no_mcp_refresh: bool,
        /// Don't install the sbx-tools agent skill (npx skills add)
        #[arg(long)]
        no_skill: bool,
        /// Shell to set up (zsh or bash; default: from $SHELL)
        #[arg(long)]
        shell: Option<String>,
        /// Also put DIR on PATH in the rc file when it isn't already
        #[arg(long, value_name = "DIR")]
        path_dir: Option<PathBuf>,
    },
    /// MCP server (stdio) that lets an agent hand tasks to another coding
    /// agent (omp, agy, claude, codex and the other sbx agents) in another
    /// sandbox. Register it on the host:
    /// sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
    #[command(args_conflicts_with_subcommands = true)]
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
        #[command(flatten)]
        serve: McpServeArgs,
    },
    /// Manage the macOS VMs `sbx run macos` makes (Apple silicon, with
    /// Tart). Only VMs sbx-tools made are listed, stopped or removed.
    Macos {
        #[command(subcommand)]
        action: MacosAction,
    },
}

#[derive(Subcommand)]
enum MacosAction {
    /// List the macOS VMs sbx-tools made
    Ls,
    /// Stop a macOS VM sbx-tools made
    Stop {
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Show a macOS VM's screen in Screen Sharing (restarts it with one),
    /// to sign in to Xcode with an Apple ID by hand
    Gui {
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Stop and delete macOS VMs sbx-tools made, with their staged config
    Rm {
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
    },
    /// Rebuild the base VM when the pinned image or provisioning changed
    Update {
        /// Say what would run, run nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// The hosts macOS VMs may reach through their proxy
    Policy {
        #[command(subcommand)]
        action: PolicyAction,
    },
    /// Keys macOS VMs use without ever holding them
    Secret {
        #[command(subcommand)]
        action: SecretAction,
    },
    /// A VM's egress proxy (started by `run macos`)
    #[command(hide = true)]
    Proxy {
        #[arg(value_name = "NAME")]
        name: String,
    },
}

#[derive(Subcommand)]
enum SecretAction {
    /// Store where to read your App Store Connect API key (.p8); VMs then
    /// sign in with a placeholder the proxy swaps for it
    #[command(group = clap::ArgGroup::new("source").required(true).args(["reference", "command", "file"]))]
    SetAsc {
        /// The key's ID (10 characters)
        #[arg(long)]
        key_id: String,
        /// The issuer ID (team keys)
        #[arg(long)]
        issuer_id: Option<String>,
        /// team or individual
        #[arg(long, default_value = "team")]
        key_type: String,
        /// A 1Password reference to the .p8 (op://...), read with your op
        #[arg(long = "ref", value_name = "REF")]
        reference: Option<String>,
        /// A program that prints the .p8
        #[arg(long, value_name = "PATH")]
        command: Option<String>,
        /// The .p8 file
        #[arg(long, value_name = "PATH")]
        file: Option<String>,
    },
    /// List the stored keys (IDs and where they are read from, never a key)
    Ls,
    /// Forget a stored key (asc)
    Rm {
        #[arg(value_name = "NAME")]
        name: String,
    },
}

#[derive(Subcommand)]
enum PolicyAction {
    /// List the hosts in force: sbx-tools' defaults and your own
    Ls,
    /// Let every macOS VM reach HOST[:PORT] (443 by default; *.example.com
    /// for every name under it)
    Allow {
        #[arg(value_name = "HOST", required = true)]
        hosts: Vec<String>,
    },
    /// Take HOST[:PORT] out, one of yours or a default
    Rm {
        #[arg(value_name = "HOST", required = true)]
        hosts: Vec<String>,
    },
}

#[derive(Subcommand)]
enum McpAction {
    /// After an upgrade, point sbx's registrations of `sbx-tools mcp` that
    /// still run an old sbx-tools binary at this one, keeping their
    /// arguments. `sbx-tools setup` runs it.
    Refresh {
        /// Only these registered servers (default: all)
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Say what would change, change nothing
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(clap::Args)]
struct McpServeArgs {
    /// Host folder a delegated sandbox may use as its workspace
    /// (repeatable). Without one, delegations get a scratch folder.
    #[arg(long = "allow-root")]
    allow_roots: Vec<PathBuf>,
    /// One of your own sandboxes that `delegate` may run tasks in when
    /// the caller names it (repeatable). The task runs with that
    /// sandbox's agent, config, sign-ins and MCP servers. Without this
    /// flag, every delegation gets a new dlg- sandbox of its own.
    #[arg(long = "allow-sandbox", value_name = "NAME")]
    allow_sandboxes: Vec<String>,
    /// Ignored: registrations made up to 1.33.0 may still pass it, and
    /// their servers must start.
    #[arg(long, hide = true)]
    rex: bool,
    /// The sandbox this server serves: set by `sbx-tools run` in each
    /// sandbox's own registration (sbx-tools-SANDBOX). Tasks default to
    /// that sandbox's workspace and may use its writable workspaces.
    #[arg(long, value_name = "SANDBOX")]
    caller: Option<String>,
}

pub fn log(msg: &str) {
    eprintln!("sbx-tools: {msg}");
}

/// The shell function `shell-init` prints: `sbx run AGENT` goes to
/// `sbx-tools run` for every agent with config to bring (every row but
/// `shell`); plain sbx stays `command sbx run AGENT` (plan decision 1).
fn shell_init() -> String {
    let routed: Vec<String> = agents::AGENTS
        .iter()
        .filter(|a| a.none_reason.is_none())
        .map(|a| format!("\"run {}\"", a.name))
        .chain(["\"run macos\"".to_string()])
        .collect();
    format!(
        "# sbx-tools: `sbx run AGENT` starts AGENT with your host config (skills,\n\
         # subagents, MCP servers); `command sbx run AGENT` is plain sbx. Every\n\
         # other sbx command is unchanged.\n\
         sbx() {{\n\
         \x20 case \"${{1-}} ${{2-}}\" in\n\
         \x20   {}) shift; command sbx-tools run \"$@\" ;;\n\
         \x20   *) command sbx \"$@\" ;;\n\
         \x20 esac\n\
         }}\n",
        routed.join("|")
    )
}

fn main() {
    if let Err(e) = real_main() {
        log(&format!("{e:#}"));
        std::process::exit(2);
    }
}

fn real_main() -> Result<()> {
    // `run` passes its arguments through untouched, `--` included, so it is
    // parsed by hand rather than by clap.
    let argv: Vec<String> = std::env::args().collect();
    if argv.get(1).map(String::as_str) == Some("run")
        && let Some(template) = argv.get(2).filter(|t| !t.starts_with('-'))
    {
        if template == "macos" {
            return macos::cmd_run(&argv[3..]);
        }
        return run::cmd_run(template, &argv[3..]);
    }
    match Cli::parse().command {
        Cmd::Run { template, args } if template == "macos" => macos::cmd_run(&args),
        Cmd::Run { template, args } => run::cmd_run(&template, &args),
        Cmd::Macos { action } => match action {
            MacosAction::Ls => macos::ls(),
            MacosAction::Stop { name } => macos::stop_vm(&name),
            MacosAction::Gui { name } => macos::gui(&name),
            MacosAction::Rm { names } => macos::rm(&names),
            MacosAction::Update { dry_run } => macos::update(dry_run),
            MacosAction::Policy { action } => match action {
                PolicyAction::Ls => macos::policy_ls(),
                PolicyAction::Allow { hosts } => macos::policy_allow(&hosts),
                PolicyAction::Rm { hosts } => macos::policy_rm(&hosts),
            },
            MacosAction::Secret { action } => match action {
                SecretAction::SetAsc {
                    key_id,
                    issuer_id,
                    key_type,
                    reference,
                    command,
                    file,
                } => {
                    let source = match (reference, command, file) {
                        (Some(r), _, _) => macos::SecretSource::Ref(r),
                        (_, Some(c), _) => macos::SecretSource::Command(c),
                        (_, _, Some(f)) => macos::SecretSource::File(f),
                        _ => anyhow::bail!("set-asc needs --ref, --command or --file"),
                    };
                    macos::secret_set_asc(&key_id, issuer_id.as_deref(), &key_type, source)
                }
                SecretAction::Ls => macos::secret_ls(),
                SecretAction::Rm { name } => macos::secret_rm(&name),
            },
            MacosAction::Proxy { name } => macos::serve_proxy(&name),
        },
        Cmd::Stage { template, dir } => stage::stage(&template, &dir),
        Cmd::AllowMcpHosts {
            dir,
            sandbox,
            dry_run,
        } => run::allow_mcp_hosts(&dir, &sandbox, dry_run),
        Cmd::Init {
            agent,
            kits,
            no_kits,
            name,
            yes,
            force,
            output,
            dir,
        } => init::cmd_init(init::InitArgs {
            agent,
            kits,
            no_kits,
            name,
            yes,
            force,
            dir,
            output,
        }),
        Cmd::Mcp {
            action: Some(McpAction::Refresh { names, dry_run }),
            ..
        } => mcp_refresh::refresh(mcp_refresh::Options { names, dry_run }),
        Cmd::Mcp {
            action: None,
            serve: s,
        } => {
            if s.rex {
                log(run::REX_NOTE);
            }
            mcp::serve(mcp::Options {
                allow_roots: s.allow_roots,
                allow_sandboxes: s.allow_sandboxes,
                caller: s.caller,
            })
        }
        Cmd::Setup {
            no_modify_rc,
            no_sbx_settings,
            no_mcp_refresh,
            no_skill,
            shell,
            path_dir,
        } => setup::setup(setup::Options {
            modify_rc: !no_modify_rc,
            sbx_settings: !no_sbx_settings,
            mcp_refresh: !no_mcp_refresh,
            skill: !no_skill,
            shell,
            path_dir,
        }),
        Cmd::ShellInit => {
            print!("{}", shell_init());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shell_init_routes_every_agent_with_config_and_not_shell() {
        let f = super::shell_init();
        assert!(
            f.contains(
                "\"run omp\"|\"run agy\"|\"run claude-acp\"|\"run codex-acp\"|\"run claude\"|\"run codex\""
            ),
            "{f}"
        );
        assert!(f.contains("\"run opencode\"|\"run macos\")"), "{f}");
        assert!(!f.contains("run shell"), "{f}");
    }
}
