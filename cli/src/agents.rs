//! One row per agent `sbx-tools run` accepts (`stage::TEMPLATES` plus
//! `init::BUILTIN_AGENTS`): where that agent keeps its skills, subagents,
//! rules and MCP servers, relative to $HOME. Staging reads these rows; the
//! sources and what was checked in a real sandbox are in
//! docs/agent-agnostic-plan.md ("Per-agent locations").
//!
//! Paths are the same on the host and in the sandbox (the staging folder
//! mirrors $HOME), except a rules file, which may go to another path.

use anyhow::{Result, bail};

/// Who copies the staged config into the sandbox's home.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// A template this repo ships: its entrypoint, `sbx-launch`, runs
    /// `sbx-config-sync`. Everything on the row is copied whatever
    /// `--sync` says (its config mixes skills, MCP and rules in one tree).
    Template,
    /// sbx's own agent, or a template that carries one of them (claude-acp,
    /// codex-acp): the CLI copies the config in through `sbx exec` before
    /// the terminal is handed over and merges the MCP servers into the
    /// agent's own MCP file, which holds more than servers.
    Builtin,
}

/// How an agent's host MCP file lists its servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `mcpServers.NAME` in a JSON file of its own.
    McpServersJson,
    /// `mcpServers.NAME` in `~/.claude.json`, which also holds account and
    /// project state: only the servers ever leave the host.
    ClaudeJson,
    /// `[mcp_servers.NAME]` tables in Codex's `config.toml`.
    CodexToml,
    /// `mcp.NAME` or `mcp.servers.NAME` in opencode's `opencode.json`;
    /// `command` is one array.
    OpencodeJson,
}

/// An agent's host MCP file.
#[derive(Clone, Copy, Debug)]
pub struct Mcp {
    pub file: &'static str,
    pub format: Format,
}

/// Where the agent's host rules file goes in the sandbox (`--sync rules`).
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// The host file.
    pub from: &'static str,
    /// The sandbox file: a side file in a folder the agent loads, or the
    /// host path itself when sbx writes nothing there.
    pub to: &'static str,
    /// sbx owns `to` (its guidance is in it), so the host file is added as
    /// a marked block instead of replacing it. Staged under
    /// `RULE_BLOCKS/<to>`.
    pub block: bool,
}

/// Where rules that go into a file sbx owns are staged, relative to the
/// staging folder: `RULE_BLOCKS/.codex/AGENTS.md` is appended to
/// `~/.codex/AGENTS.md` between `sbx-tools:host-rules` markers.
pub const RULE_BLOCKS: &str = ".sbx-tools/rules";

/// Whether `--with-credentials` is accepted, and which host sign-in files
/// it stages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Credentials {
    /// Refused (plan decision 5).
    Refused,
    /// Accepted: these files go to the `auth/` folder, and the agent's MCP
    /// servers go there with their secrets.
    Files(&'static [&'static str]),
}

/// What a sandbox gets from the host (`--sync LIST`). Templates get their
/// whole allowlist whatever it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parts {
    pub skills: bool,
    pub subagents: bool,
    pub mcp: bool,
    pub rules: bool,
}

impl Parts {
    /// Skills, subagents and MCP servers; rules only when asked for (plan
    /// decision 3).
    pub const DEFAULT: Parts = Parts {
        skills: true,
        subagents: true,
        mcp: true,
        rules: false,
    };

    /// Nothing (`--sync none`, `--no-sync`).
    pub const NONE: Parts = Parts {
        skills: false,
        subagents: false,
        mcp: false,
        rules: false,
    };

    /// Parse a `--sync` list: a comma list of `skills`, `agents`, `mcp` and
    /// `rules`, or `none` alone.
    pub fn parse(list: &str) -> Result<Parts> {
        if list.trim() == "none" {
            return Ok(Parts::NONE);
        }
        let mut parts = Parts::NONE;
        for word in list.split(',').map(str::trim) {
            match word {
                "skills" => parts.skills = true,
                "agents" => parts.subagents = true,
                "mcp" => parts.mcp = true,
                "rules" => parts.rules = true,
                "none" => bail!("--sync: none can't go with other parts"),
                _ => bail!(
                    "--sync: unknown part {word:?} (expected a comma list of skills, agents, \
                     mcp and rules, or none)"
                ),
            }
        }
        Ok(parts)
    }

    pub fn is_none(self) -> bool {
        self == Parts::NONE
    }
}

/// The skills folder many agents read besides their own.
pub const SHARED_SKILLS: &str = ".agents/skills";

/// One agent: what `sbx-tools stage` and `run` bring for it.
#[derive(Debug)]
pub struct Agent {
    pub name: &'static str,
    pub entry: Entry,
    /// Other rows whose config this one's sandbox also gets (the omp
    /// template carries agy's config).
    pub also: &'static [&'static str],
    /// Skills folders the agent reads.
    pub skills: &'static [&'static str],
    /// Subagent folders the agent reads.
    pub subagents: &'static [&'static str],
    pub rules: Option<Rules>,
    pub mcp: &'static [Mcp],
    /// Other allowlisted paths (templates only).
    pub extra: &'static [&'static str],
    pub credentials: Credentials,
    /// Why the agent has nothing to bring, when it hasn't.
    pub none_reason: Option<&'static str>,
    /// sbx mounts its skills store read-only over this agent's skills
    /// folder unless the sandbox is made with `--skills off` (plan step 0,
    /// decision 9).
    pub store_over_skills: bool,
}

/// A row with nothing in it, to fill in with `..`.
const EMPTY: Agent = Agent {
    name: "",
    entry: Entry::Builtin,
    also: &[],
    skills: &[],
    subagents: &[],
    rules: None,
    mcp: &[],
    extra: &[],
    credentials: Credentials::Refused,
    none_reason: None,
    store_over_skills: false,
};

/// Claude Code's paths: sbx's `claude`, and the `claude-acp` template.
const CLAUDE: Agent = Agent {
    name: "claude",
    store_over_skills: true,
    skills: &[".claude/skills"],
    subagents: &[".claude/agents"],
    rules: Some(Rules {
        from: ".claude/CLAUDE.md",
        to: ".claude/rules/sbx-tools-host.md",
        block: false,
    }),
    mcp: &[Mcp {
        file: ".claude.json",
        format: Format::ClaudeJson,
    }],
    // No sign-in file: --with-credentials hands over the MCP servers
    // with their headers.
    credentials: Credentials::Files(&[]),
    ..EMPTY
};

/// Codex's paths: sbx's `codex`, and the `codex-acp` template.
const CODEX: Agent = Agent {
    name: "codex",
    store_over_skills: true,
    skills: &[SHARED_SKILLS, ".codex/skills"],
    subagents: &[".codex/agents"],
    rules: Some(Rules {
        from: ".codex/AGENTS.md",
        to: ".codex/AGENTS.md",
        block: true,
    }),
    mcp: &[Mcp {
        file: ".codex/config.toml",
        format: Format::CodexToml,
    }],
    ..EMPTY
};

/// Every agent, templates first, then sbx's own in `BUILTIN_AGENTS` order.
pub const AGENTS: [Agent; 14] = [
    Agent {
        name: "omp",
        entry: Entry::Template,
        also: &["agy"],
        skills: &[".omp/agent/skills", SHARED_SKILLS],
        subagents: &[".omp/agent/agents"],
        mcp: &[Mcp {
            file: ".omp/agent/mcp.json",
            format: Format::McpServersJson,
        }],
        extra: &[
            ".omp/agent/config.yml",
            ".omp/agent/models.yml",
            ".omp/agent/hooks",
            ".omp/agent/commands",
            ".omp/agent/rules",
            ".omp/agent/AGENTS.md",
            ".omp/agent/SYSTEM.md",
        ],
        // omp's sign-ins come from `omp auth export` (stage_credentials).
        credentials: Credentials::Files(&[]),
        ..EMPTY
    },
    Agent {
        name: "agy",
        entry: Entry::Template,
        skills: &[".gemini/skills", ".gemini/config/skills", SHARED_SKILLS],
        subagents: &[".gemini/config/agents"],
        mcp: &[
            Mcp {
                file: ".gemini/config/mcp_config.json",
                format: Format::McpServersJson,
            },
            Mcp {
                file: ".gemini/antigravity/mcp_config.json",
                format: Format::McpServersJson,
            },
        ],
        extra: &[
            ".gemini/GEMINI.md",
            ".gemini/config/config.json",
            ".gemini/config/hooks.json",
            ".gemini/antigravity-cli/settings.json",
        ],
        credentials: Credentials::Files(&[
            ".gemini/antigravity-cli/antigravity-oauth-token",
            // agy 1.5 on Linux uses these names.
            ".gemini/antigravity-cli/antigravity-oauth-token-unified",
            ".gemini/antigravity-cli/antigravity-oauth-token-unified-session",
            ".gemini/antigravity-cli/mcp_oauth_tokens.json",
        ]),
        ..EMPTY
    },
    // The ACP templates carry Claude Code and Codex, so they read the same
    // paths as sbx's claude and codex.
    Agent {
        name: "claude-acp",
        ..CLAUDE
    },
    Agent {
        name: "codex-acp",
        ..CODEX
    },
    CLAUDE,
    CODEX,
    Agent {
        name: "copilot",
        skills: &[".copilot/skills", SHARED_SKILLS],
        subagents: &[".copilot/agents"],
        mcp: &[Mcp {
            file: ".copilot/mcp-config.json",
            format: Format::McpServersJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "cursor",
        store_over_skills: true,
        skills: &[".cursor/skills"],
        mcp: &[Mcp {
            file: ".cursor/mcp.json",
            format: Format::McpServersJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "devin",
        skills: &[SHARED_SKILLS, ".config/devin/skills"],
        subagents: &[".config/devin/agents"],
        rules: Some(Rules {
            from: ".config/devin/AGENTS.md",
            to: ".config/devin/AGENTS.md",
            block: false,
        }),
        mcp: &[Mcp {
            file: ".config/devin/mcp_config.json",
            format: Format::McpServersJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "docker-agent",
        skills: &[SHARED_SKILLS],
        ..EMPTY
    },
    Agent {
        name: "droid",
        skills: &[".factory/skills", SHARED_SKILLS],
        subagents: &[".factory/droids"],
        rules: Some(Rules {
            from: ".factory/AGENTS.md",
            to: ".factory/AGENTS.md",
            block: false,
        }),
        mcp: &[Mcp {
            file: ".factory/mcp.json",
            format: Format::McpServersJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "kiro",
        skills: &[".kiro/skills", SHARED_SKILLS],
        subagents: &[".kiro/agents"],
        mcp: &[Mcp {
            file: ".kiro/settings/mcp.json",
            format: Format::McpServersJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "opencode",
        store_over_skills: true,
        skills: &[".config/opencode/skills", ".claude/skills", SHARED_SKILLS],
        subagents: &[".config/opencode/agents"],
        rules: Some(Rules {
            from: ".config/opencode/AGENTS.md",
            to: ".config/opencode/AGENTS.md",
            block: true,
        }),
        mcp: &[Mcp {
            file: ".config/opencode/opencode.json",
            format: Format::OpencodeJson,
        }],
        ..EMPTY
    },
    Agent {
        name: "shell",
        none_reason: Some("a plain shell has no agent config"),
        ..EMPTY
    },
];

/// The row for `name`.
pub fn row(name: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|a| a.name == name)
}

/// The rows whose config a sandbox of `name` gets: its own, then `also`.
pub fn agents_for(name: &str) -> Result<Vec<&'static Agent>> {
    let Some(agent) = row(name) else {
        let names: Vec<&str> = AGENTS.iter().map(|a| a.name).collect();
        bail!("unknown agent '{name}' (expected {})", names.join(", "));
    };
    let mut rows = vec![agent];
    rows.extend(agent.also.iter().filter_map(|n| row(n)));
    Ok(rows)
}

impl Agent {
    /// Every path a template copies as it is: skills, subagents, MCP files
    /// and the rest of its allowlist.
    pub fn allow_list(&self) -> Vec<&'static str> {
        let mcp = self.mcp.iter().map(|m| m.file);
        self.skills
            .iter()
            .chain(self.subagents)
            .copied()
            .chain(mcp)
            .chain(self.extra.iter().copied())
            .collect()
    }

    /// The folders and files staged as they are for `parts`: a template's
    /// whole allowlist, or a built-in agent's skills and subagent folders.
    /// Rules and MCP servers are staged on their own.
    pub fn copied(&self, parts: Parts) -> Vec<&'static str> {
        if self.entry == Entry::Template {
            return self.allow_list();
        }
        let skills = self.skills.iter().filter(|_| parts.skills);
        let subagents = self.subagents.iter().filter(|_| parts.subagents);
        skills.chain(subagents).copied().collect()
    }

    /// Whether the agent reads `SHARED_SKILLS` besides `folder`, so an
    /// entry of `folder` that is also there would be listed twice.
    pub fn reads_shared_skills_besides(&self, folder: &str) -> bool {
        folder != SHARED_SKILLS
            && self.skills.contains(&folder)
            && self.skills.contains(&SHARED_SKILLS)
    }

    /// The host sign-in files `--with-credentials` stages, or none.
    pub fn credential_files(&self) -> &'static [&'static str] {
        match self.credentials {
            Credentials::Files(files) => files,
            Credentials::Refused => &[],
        }
    }
}

/// The agents that accept `--with-credentials`, as "a, b and c".
pub fn with_credentials_names() -> String {
    let names: Vec<&str> = AGENTS
        .iter()
        .filter(|a| a.credentials != Credentials::Refused)
        .map(|a| a.name)
        .collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => names.join(""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sync_lists_parse_and_refuse_what_they_do_not_know() {
        let p = Parts::parse("skills,agents").unwrap();
        assert!(p.skills && p.subagents && !p.mcp && !p.rules);
        assert!(Parts::parse(" mcp , rules ").unwrap().mcp);
        assert!(Parts::parse("none").unwrap().is_none());
        for bad in ["", "skills,", "skill", "none,mcp", "settings"] {
            assert!(Parts::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_store_covers_the_skills_folder_of_claude_codex_cursor_and_opencode() {
        let covered: Vec<&str> = AGENTS
            .iter()
            .filter(|a| a.store_over_skills)
            .map(|a| a.name)
            .collect();
        assert_eq!(
            covered,
            [
                "claude-acp",
                "codex-acp",
                "claude",
                "codex",
                "cursor",
                "opencode"
            ]
        );
    }

    use std::collections::BTreeSet;

    fn sorted(paths: &[&str]) -> Vec<String> {
        let mut v: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        v.sort();
        v
    }

    /// A new sbx agent in `BUILTIN_AGENTS`, or a new template, needs a row.
    #[test]
    fn every_agent_run_accepts_has_exactly_one_row() {
        let want: BTreeSet<&str> = crate::stage::TEMPLATES
            .iter()
            .chain(crate::init::BUILTIN_AGENTS.iter())
            .copied()
            .collect();
        let have: Vec<&str> = AGENTS.iter().map(|a| a.name).collect();
        assert_eq!(have.iter().copied().collect::<BTreeSet<_>>(), want);
        assert_eq!(have.len(), want.len(), "a name has two rows");
    }

    /// Template rows are this repo's templates; the ACP templates carry an
    /// sbx agent's config, which the CLI copies in as for that agent.
    #[test]
    fn templates_are_the_template_rows() {
        for a in &AGENTS {
            let acp = ["claude-acp", "codex-acp"].contains(&a.name);
            assert_eq!(
                a.entry == Entry::Template,
                crate::stage::TEMPLATES.contains(&a.name) && !acp,
                "{}",
                a.name
            );
        }
    }

    /// The lists `allow_list` in stage.rs held before the table, plus the
    /// shared skills folder (plan step 2).
    #[test]
    fn omp_copies_what_it_did_before_the_table() {
        let before = [
            ".omp/agent/config.yml",
            ".omp/agent/mcp.json",
            ".omp/agent/models.yml",
            ".omp/agent/agents",
            ".omp/agent/hooks",
            ".omp/agent/skills",
            ".omp/agent/commands",
            ".omp/agent/rules",
            ".omp/agent/AGENTS.md",
            ".omp/agent/SYSTEM.md",
        ];
        let mut now = before.to_vec();
        now.push(SHARED_SKILLS);
        assert_eq!(sorted(&row("omp").unwrap().allow_list()), sorted(&now));
    }

    #[test]
    fn agy_copies_what_it_did_before_the_table() {
        let before = [
            ".gemini/GEMINI.md",
            ".gemini/skills",
            ".gemini/config/config.json",
            ".gemini/config/hooks.json",
            ".gemini/config/mcp_config.json",
            ".gemini/config/agents",
            ".gemini/config/skills",
            ".gemini/antigravity/mcp_config.json",
            ".gemini/antigravity-cli/settings.json",
        ];
        let mut now = before.to_vec();
        now.push(SHARED_SKILLS);
        assert_eq!(sorted(&row("agy").unwrap().allow_list()), sorted(&now));
    }

    #[test]
    fn sandboxes_carry_the_same_agents_as_before() {
        let names =
            |t: &str| -> Vec<&str> { agents_for(t).unwrap().iter().map(|a| a.name).collect() };
        assert_eq!(names("omp"), ["omp", "agy"]);
        assert_eq!(names("agy"), ["agy"]);
        assert_eq!(names("claude"), ["claude"]);
        assert_eq!(names("codex"), ["codex"]);
        let e = agents_for("nope").unwrap_err().to_string();
        assert!(
            e.contains("unknown agent 'nope'") && e.contains("opencode"),
            "{e}"
        );
    }

    #[test]
    fn builtin_agents_stage_only_what_parts_ask_for() {
        let claude = row("claude").unwrap();
        assert_eq!(
            claude.copied(Parts::DEFAULT),
            [".claude/skills", ".claude/agents"]
        );
        let only_mcp = Parts {
            skills: false,
            subagents: false,
            ..Parts::DEFAULT
        };
        assert!(claude.copied(only_mcp).is_empty());
        // Templates copy everything on their list.
        assert_eq!(
            row("omp").unwrap().copied(only_mcp),
            row("omp").unwrap().allow_list()
        );
    }

    #[test]
    fn a_skill_is_listed_once_where_the_shared_folder_is_read() {
        let codex = row("codex").unwrap();
        assert!(codex.reads_shared_skills_besides(".codex/skills"));
        assert!(!codex.reads_shared_skills_besides(SHARED_SKILLS));
        assert!(
            !row("claude")
                .unwrap()
                .reads_shared_skills_besides(".claude/skills")
        );
        assert!(
            row("opencode")
                .unwrap()
                .reads_shared_skills_besides(".claude/skills")
        );
    }

    #[test]
    fn credentials_stay_with_omp_agy_and_claude() {
        assert_eq!(with_credentials_names(), "omp, agy, claude-acp and claude");
        assert_eq!(row("agy").unwrap().credential_files().len(), 4);
        assert!(row("claude").unwrap().credential_files().is_empty());
    }

    /// sbx writes its own settings, and agent state stays on the host,
    /// whatever a built-in row says (plan design 2).
    #[test]
    fn builtin_rows_never_name_settings_plugins_state_or_sign_ins() {
        let bad = [
            "settings",
            "plugins",
            "history",
            "sessions",
            "cache",
            "logs",
            "sqlite",
            ".db",
            "auth",
            "credentials",
            "token",
        ];
        for a in AGENTS.iter().filter(|a| a.entry == Entry::Builtin) {
            let paths = a
                .skills
                .iter()
                .chain(a.subagents)
                .chain(a.extra)
                .chain(a.credential_files())
                .chain(a.rules.iter().flat_map(|r| [&r.from, &r.to]));
            for p in paths {
                assert!(!bad.iter().any(|b| p.contains(b)), "{}: {p}", a.name);
            }
            assert!(a.extra.is_empty(), "{}: extra is for templates", a.name);
        }
    }

    /// The supported-agents page, relative to this crate.
    const AGENTS_PAGE: &str = "../website/src/content/docs/docs/reference/agents.md";

    /// The body rows of the page's table whose header starts with
    /// `header`, as (agent name, cells after the name).
    fn page_table(page: &str, header: &str) -> Vec<(String, Vec<String>)> {
        let mut lines = page.lines().skip_while(|l| !l.starts_with(header));
        assert!(lines.next().is_some(), "no table starting {header:?}");
        lines
            .skip(1) // the |---| line
            .take_while(|l| l.starts_with('|'))
            .map(|l| {
                let mut cells = l.trim_matches('|').split('|').map(|c| c.trim().to_string());
                let name = cells.next().unwrap_or_default();
                (name.trim_matches('`').to_string(), cells.collect())
            })
            .collect()
    }

    /// The inline code spans of a table cell.
    fn spans(cell: &str) -> Vec<String> {
        cell.split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_string)
            .collect()
    }

    fn home(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|p| format!("~/{p}")).collect()
    }

    /// The page's path columns are what the rows say, so the docs can't
    /// drift from the table (the name check is website/scripts/check-docs.mjs).
    #[test]
    fn the_supported_agents_page_matches_the_rows() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(AGENTS_PAGE);
        if !path.parent().is_some_and(|p| p.is_dir()) {
            // A packaged crate has no website next to it.
            eprintln!("skipped: no {}", path.display());
            return;
        }
        let page = std::fs::read_to_string(&path).unwrap();
        let paths = page_table(&page, "| Agent | Comes from |");
        let sandboxes = page_table(&page, "| Agent | sbx's skills store |");
        for table in [&paths, &sandboxes] {
            let mut names: Vec<&str> = table.iter().map(|(n, _)| n.as_str()).collect();
            let mut want: Vec<&str> = AGENTS.iter().map(|a| a.name).collect();
            names.sort();
            want.sort();
            assert_eq!(names, want, "one row per agent");
        }
        let cells_of = |table: &[(String, Vec<String>)], name: &str| -> Vec<String> {
            table.iter().find(|(n, _)| n == name).unwrap().1.clone()
        };
        for a in &AGENTS {
            let cells = cells_of(&paths, a.name);
            let [from, skills, subagents, mcp, rules] = &cells[..] else {
                panic!("{}: expected 6 columns, got {cells:?}", a.name);
            };
            let n = a.name;
            assert_eq!(
                from.contains("sbx-tools"),
                crate::stage::TEMPLATES.contains(&n),
                "{n}: {from}"
            );
            assert_eq!(spans(skills), home(a.skills), "{n}: skills");
            assert_eq!(spans(subagents), home(a.subagents), "{n}: subagents");
            let want_mcp: Vec<String> = a
                .mcp
                .iter()
                .flat_map(|m| {
                    let key = match m.format {
                        Format::McpServersJson | Format::ClaudeJson => "mcpServers",
                        Format::CodexToml => "mcp_servers",
                        Format::OpencodeJson => "mcp",
                    };
                    [format!("~/{}", m.file), key.to_string()]
                })
                .collect();
            assert_eq!(spans(mcp), want_mcp, "{n}: MCP servers");
            let want_rules = match a.rules {
                None => vec![],
                Some(r) if r.from == r.to && !r.block => home(&[r.from]),
                Some(r) => home(&[r.from, r.to]),
            };
            assert_eq!(spans(rules), want_rules, "{n}: rules");
            if let Some(r) = a.rules {
                assert_eq!(rules.contains("marked block"), r.block, "{n}: {rules}");
            }
        }
        for a in &AGENTS {
            let cells = cells_of(&sandboxes, a.name);
            let (store, credentials) = (&cells[0], &cells[1]);
            assert_eq!(
                store.contains("--skills off"),
                a.store_over_skills,
                "{}: {store}",
                a.name
            );
            assert_eq!(
                credentials.starts_with("Yes"),
                a.credentials != Credentials::Refused,
                "{}: {credentials}",
                a.name
            );
        }
    }

    #[test]
    fn an_agent_with_nothing_to_bring_says_why() {
        for a in &AGENTS {
            let empty = a.allow_list().is_empty() && a.rules.is_none();
            assert_eq!(empty, a.none_reason.is_some(), "{}", a.name);
        }
    }
}
