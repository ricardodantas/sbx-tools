//! sbx-tools: run the omp and agy Docker Sandboxes templates with your host
//! agent config, and write `sbxenv.yaml` files. See the repo README.

mod init;
mod mcp;
mod mcp_common;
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
    /// MCP server (stdio) that lets an agent hand tasks to omp or agy in
    /// another sandbox. Register it on the host:
    /// sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev
    Mcp {
        /// Host folder a delegated sandbox may use as its workspace
        /// (repeatable). Without one, delegations get a scratch folder.
        #[arg(long = "allow-root")]
        allow_roots: Vec<PathBuf>,
        /// Show each delegated run in a Rex pane on the host
        #[arg(long)]
        rex: bool,
    },
    /// MCP server (stdio) that gives sandboxed agents 1Password through a
    /// service account; the token stays on the host. Register it:
    /// sbx mcp add 1password --command sbx-tools --args op-mcp,--token-ref,op://Private/item/credential,--vault,Agents
    #[command(name = "op-mcp")]
    OpMcp {
        /// 1Password reference to the service account token, read with your
        /// own `op` when the server starts
        #[arg(long, value_name = "op://...", conflicts_with = "token_file")]
        token_ref: Option<String>,
        /// File holding the service account token (mode 0600)
        #[arg(long, value_name = "PATH")]
        token_file: Option<PathBuf>,
        /// Vault agents may use, by name or ID (repeatable; default: every
        /// vault the service account sees)
        #[arg(long = "vault", value_name = "NAME")]
        vaults: Vec<String>,
        /// Environment agents may use, by name or ID (repeatable; default:
        /// every Environment the service account sees)
        #[arg(long = "environment", value_name = "NAME")]
        environments: Vec<String>,
        /// Turn on the write tools (with --write-vault, --write-environment
        /// or --allow-create-environment). Nothing can be deleted.
        #[arg(long)]
        allow_write: bool,
        /// Vault agents may create and update items in (repeatable)
        #[arg(long = "write-vault", value_name = "NAME")]
        write_vaults: Vec<String>,
        /// Environment agents may set variables in (repeatable)
        #[arg(long = "write-environment", value_name = "NAME")]
        write_environments: Vec<String>,
        /// Let agents create Environments (and set their variables)
        #[arg(long)]
        allow_create_environment: bool,
        /// The `op` to run, e.g. the 1Password CLI beta for Environments
        #[arg(long, value_name = "PATH")]
        op_bin: Option<PathBuf>,
        /// Label for this server in the audit log
        #[arg(long)]
        name: Option<String>,
    },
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
        Cmd::Mcp { allow_roots, rex } => mcp::serve(mcp::Options { allow_roots, rex }),
        Cmd::OpMcp {
            token_ref,
            token_file,
            vaults,
            environments,
            allow_write,
            write_vaults,
            write_environments,
            allow_create_environment,
            op_bin,
            name,
        } => op_mcp::serve(op_mcp::Options {
            token_ref,
            token_file,
            vaults,
            environments,
            allow_write,
            write_vaults,
            write_environments,
            allow_create_environment,
            op_bin,
            name,
        }),
        Cmd::Setup {
            no_modify_rc,
            no_sbx_settings,
            no_skill,
            shell,
            path_dir,
        } => setup::setup(setup::Options {
            modify_rc: !no_modify_rc,
            sbx_settings: !no_sbx_settings,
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
