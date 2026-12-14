//! sbx-tools: run the omp and agy Docker Sandboxes templates with your host
//! agent config, and write `sbxenv.yaml` files. See the repo README.

mod init;
mod mcp;
mod mcp_common;
mod mcp_refresh;
mod op_mcp;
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
    about = "Run the omp and agy sbx templates with your host agent config"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start (or re-attach to) a sandbox of TEMPLATE with your host config.
    ///
    /// Options: --with-credentials (also hand your host sign-ins over),
    /// --no-sync (copy no host config), --no-mise (leave the mise kit out),
    /// --name NAME, --dry-run. Every other flag goes to `sbx create`; plain
    /// arguments are workspace paths (PATH[:TARGET][:ro]); arguments after
    /// `--` go to the agent.
    #[command(disable_help_flag = true)]
    Run {
        /// omp, agy or claude (sbx's built-in agent, plus your MCP servers)
        template: String,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, num_args = 0..)]
        args: Vec<String>,
    },
    /// Copy the allowlisted host config for TEMPLATE into DIR.
    Stage { template: String, dir: PathBuf },
    /// Allow the remote MCP hosts found in DIR for SANDBOX.
    AllowMcpHosts {
        dir: PathBuf,
        sandbox: String,
        #[arg(long)]
        dry_run: bool,
    },
    /// Write an sbxenv.yaml for a project (interactive without --yes).
    Init {
        /// Agent: omp, agy, or a built-in sbx agent such as claude
        #[arg(long)]
        agent: Option<String>,
        /// Kit to add: `mise`, or any kit reference (repeatable)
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
    /// Print a shell function that makes `sbx run omp|agy` call sbx-tools.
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
    /// 1Password for sandboxed agents through a service account; agents
    /// never see a secret value or the token. They can create and update
    /// items wherever the service account can write; nothing can be
    /// deleted. For a read-only server, give the service account read-only
    /// access in 1Password. Register it with sbx:
    /// sbx-tools op-mcp add --token-ref "op://Private/sbx agents/credential" --vault Agents
    /// (`sbx-tools op-mcp` with no subcommand is the server sbx starts.)
    #[command(name = "op-mcp", args_conflicts_with_subcommands = true)]
    OpMcp {
        #[command(subcommand)]
        action: Option<OpMcpAction>,
        #[command(flatten)]
        serve: Box<OpServeArgs>,
    },
}

#[derive(Subcommand)]
enum McpAction {
    /// After an upgrade, point sbx's registrations of sbx-tools servers
    /// (`mcp` and `op-mcp`) that still run an old sbx-tools binary at this
    /// one, keeping their arguments. `sbx-tools setup` runs it.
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
    /// Show each delegated run in a Rex pane, a tab in the Rex session
    /// sbx-tools (Rex for Mac, or a Rex app connected to this host)
    #[arg(long)]
    rex: bool,
}

#[derive(Subcommand)]
enum OpMcpAction {
    /// Register the 1Password server with sbx (`sbx mcp add`) after checking
    /// that the token and vaults work. Agents can create and update items
    /// wherever the service account can write (within --vault); nothing can
    /// be deleted. For a read-only server, give the service account
    /// read-only access in 1Password. The token comes from --token-ref, --token-file or, with neither,
    /// OP_SERVICE_ACCOUNT_TOKEN (which the server then reads from sbx's
    /// daemon environment, so the daemon must have been started with it).
    Add(Box<OpAddArgs>),
}

#[derive(clap::Args)]
struct OpServeArgs {
    /// 1Password reference to the service account token, read with your
    /// own `op` when the server starts
    #[arg(long, value_name = "op://...", conflicts_with = "token_file")]
    token_ref: Option<String>,
    /// File holding the service account token (mode 0600)
    #[arg(long, value_name = "PATH")]
    token_file: Option<PathBuf>,
    /// Vault agents may use, by name or ID, reads and writes (repeatable;
    /// default: every vault the service account sees). Agents can create
    /// and update items wherever the service account can write; nothing
    /// can be deleted
    #[arg(long = "vault", value_name = "NAME")]
    vaults: Vec<String>,
    /// Environment agents may use, by name or ID, reads and writes
    /// (repeatable; default: every Environment the service account sees)
    #[arg(long = "environment", value_name = "NAME")]
    environments: Vec<String>,
    /// The `op` to run, e.g. the 1Password CLI beta for Environments
    #[arg(long, value_name = "PATH")]
    op_bin: Option<PathBuf>,
    /// Label for this server in the audit log
    #[arg(long)]
    name: Option<String>,
    #[command(flatten)]
    ignored: IgnoredWriteFlags,
}

/// The write flags before 1.13.0, hidden and ignored: writes now follow
/// the service account's permissions. Registrations made earlier still
/// pass them, so they must parse.
#[derive(clap::Args)]
struct IgnoredWriteFlags {
    #[arg(long, hide = true)]
    allow_write: bool,
    #[arg(long = "write-vault", value_name = "NAME", hide = true)]
    write_vaults: Vec<String>,
    #[arg(long = "write-environment", value_name = "NAME", hide = true)]
    write_environments: Vec<String>,
    #[arg(long, hide = true)]
    allow_create_environment: bool,
}

impl IgnoredWriteFlags {
    /// Warn once on stderr about the ones given.
    fn warn(&self) {
        let given = [
            self.allow_write,
            !self.write_vaults.is_empty(),
            !self.write_environments.is_empty(),
            self.allow_create_environment,
        ];
        let names: Vec<&str> = op_mcp::IGNORED_WRITE_FLAGS
            .iter()
            .zip(given)
            .filter_map(|(n, g)| g.then_some(*n))
            .collect();
        if let Some(note) = op_mcp::ignored_flags_note(&names) {
            log(&note);
        }
    }
}

/// Add each of `extra` not in `list` yet, when `list` narrows at all: an
/// old --write-vault (--write-environment) next to --vault (--environment)
/// stays allowed, as it was.
fn keep_allowed(list: &mut Vec<String>, extra: &[String]) {
    if list.is_empty() {
        return;
    }
    for x in extra {
        if !list.contains(x) {
            list.push(x.clone());
        }
    }
}

#[derive(clap::Args)]
struct OpAddArgs {
    /// 1Password reference to the service account token, for example
    /// "op://Private/sbx agents/credential". Without this or --token-file,
    /// the token comes from OP_SERVICE_ACCOUNT_TOKEN
    #[arg(long, value_name = "op://...", conflicts_with = "token_file")]
    token_ref: Option<String>,
    /// File holding the service account token (mode 0600) instead
    #[arg(long, value_name = "PATH")]
    token_file: Option<PathBuf>,
    /// Vault agents may use, reads and writes (repeatable; default: every
    /// vault the service account sees)
    #[arg(long = "vault", value_name = "NAME")]
    vaults: Vec<String>,
    /// Environment agents may use, reads and writes (repeatable; default:
    /// all)
    #[arg(long = "environment", value_name = "NAME")]
    environments: Vec<String>,
    /// The `op` to run, e.g. the 1Password CLI beta (needed for Environments)
    #[arg(long, value_name = "PATH")]
    op_bin: Option<PathBuf>,
    /// Name to register under, used with --static-mcp and sbx mcp load
    #[arg(long, default_value = "1password")]
    name: String,
    /// Register again over an existing server of that name
    #[arg(long)]
    replace: bool,
    /// Skip the check that the token and vaults work
    #[arg(long)]
    no_check: bool,
    /// Print the sbx commands instead of running them
    #[arg(long)]
    dry_run: bool,
    #[command(flatten)]
    ignored: IgnoredWriteFlags,
}

pub fn log(msg: &str) {
    eprintln!("sbx-tools: {msg}");
}

const SHELL_INIT: &str = r#"# sbx-tools: `sbx run omp`, `sbx run agy` and `sbx run claude` start with
# your host config; every other sbx command is unchanged.
sbx() {
  case "${1-} ${2-}" in
    "run omp"|"run agy"|"run claude") shift; command sbx-tools run "$@" ;;
    *) command sbx "$@" ;;
  esac
}
"#;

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
        return run::cmd_run(template, &argv[3..]);
    }
    match Cli::parse().command {
        Cmd::Run { template, args } => run::cmd_run(&template, &args),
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
        } => mcp::serve(mcp::Options {
            allow_roots: s.allow_roots,
            allow_sandboxes: s.allow_sandboxes,
            rex: s.rex,
        }),
        Cmd::OpMcp {
            action: Some(OpMcpAction::Add(a)),
            ..
        } => {
            let a = *a;
            a.ignored.warn();
            let (mut vaults, mut environments) = (a.vaults, a.environments);
            keep_allowed(&mut vaults, &a.ignored.write_vaults);
            keep_allowed(&mut environments, &a.ignored.write_environments);
            op_mcp::add(op_mcp::AddOptions {
                server: op_mcp::Options {
                    token_ref: a.token_ref,
                    token_file: a.token_file,
                    vaults,
                    environments,
                    op_bin: a.op_bin,
                    name: Some(a.name),
                },
                replace: a.replace,
                check: !a.no_check,
                dry_run: a.dry_run,
            })
        }
        Cmd::OpMcp {
            action: None,
            serve: s,
        } => {
            s.ignored.warn();
            op_mcp::serve(op_mcp::Options {
                token_ref: s.token_ref,
                token_file: s.token_file,
                vaults: s.vaults,
                environments: s.environments,
                op_bin: s.op_bin,
                name: s.name,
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
            print!("{SHELL_INIT}");
            Ok(())
        }
    }
}
