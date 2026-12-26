---
name: sbx-tools
description: Run any Docker Sandboxes agent (claude, codex, copilot, opencode and the rest, or the omp and agy templates) with the user's skills, subagents and MCP servers, using sbx-tools. Use when the user wants to start or re-attach to an `sbx run <agent>` sandbox, bring their skills, subagents or MCP servers into one, install or set up sbx-tools, write a project's sbxenv.yaml, get a Claude subscription or agy sign-in working in a sandbox, hand a task to another agent in its own sandbox (sbx-tools mcp, `delegate`), let an agent in a sandbox use API keys it never sees (sbx custom secrets, `sbx secret set-custom`), open a sandbox in the Rex terminal app (the `rex` kit), or open a macOS VM with Xcode for Apple-platform work (`sbx run macos`, `sbx-tools macos`).
---

# sbx-tools

`sbx-tools` starts any agent sbx ships in a Docker Sandboxes (`sbx`)
microVM with the user's own host config for that agent (skills, subagents,
MCP servers), the mise toolchain kit and secrets left on the host. It also
ships two extra agents as templates: `omp` (Oh My Pi, with agy installed
too) and `agy` (Antigravity CLI). Run every
command here **on the host**, unless the step says you are inside a sandbox.
`sbx-tools <command> --help` is the source of truth for flags.

## Install and set up

1. `sbx-tools --version`. If it's missing, install it with the user's OK:
   `curl -fsSL https://raw.githubusercontent.com/ricardodantas/sbx-tools/main/install.sh | sh`
   (or `brew install ricardodantas/tap/sbx-tools`, `cargo binstall sbx-tools`).
2. `sbx-tools setup`. It adds `eval "$(sbx-tools shell-init)"` to the shell
   rc, adds `ghcr.io/ricardodantas/sbx-tools/` to sbx's `kit.allowedSources`
   (an empty list `[]` it leaves alone and prints the command to run),
   registers again any `sbx-tools mcp` server that sbx starts from an old
   version's path (`--no-mcp-refresh` skips that) and installs this skill
   (`--no-skill` skips that); re-running it changes nothing. The hook loads in a new shell, so in the current one call
   `sbx-tools run …` directly.

Done when `sbx-tools setup` reports the shell hook and the kit images as
already in place.

## Start an agent

From the project folder: `sbx run AGENT` (or `sbx-tools run AGENT`), for
any sbx agent (claude, codex, copilot, cursor, devin, docker-agent, droid,
kiro, opencode) or the omp, agy, claude-acp and codex-acp templates. Pick
`claude-acp` or `codex-acp` over sbx's `claude` or `codex` when delegation
should drive that agent over ACP; by hand they are the same chat. The first run creates sandbox
`<agent>-<folder>`; later runs re-attach to it. Each agent gets its own
host skills, subagents and MCP servers (copied in, and merged into its MCP
file with `sbx exec` for sbx's agents, keeping sbx's `mcp-gateway`): remote
servers, and local ones that run `npx`, `uvx`, `bunx`, `node`, `python3`,
`uv` or `bun` (other local servers stay on the host; the log names the
`sbx mcp add` command to serve one through sbx's gateway). Literal header,
env and URL secrets stay on the host without `--with-credentials` (claude,
omp and agy only; refused for the rest). A sandbox made by plain
`sbx run AGENT`, or by sbx-tools 1.18 or 1.19 for an agent other than
claude, omp and agy, has no staging mount and needs `sbx rm` once
(sbx-tools says so). Where each agent's config comes from:
https://sbxtools.dev/docs/reference/agents/.

- `shell` has nothing to bring: `sbx run shell` stays sbx's own command;
  `sbx-tools run shell` adds the mise kit.
  `command sbx run AGENT` is plain sbx for any agent.
- claude, codex, cursor and opencode sandboxes are made with
  `--skills off` when skills sync: the host skills replace sbx's skills
  store there. A user-passed `--skills` keeps the store and skips the
  host skills for that folder.
- cursor: approve a new MCP server with `cursor-agent mcp enable NAME` (or
  start it with `--approve-mcps`). opencode: after a run that changed its
  servers, `sbx exec NAME opencode service restart`.
- Agent arguments go after `--`: `sbx run omp -- --model sonnet`.
- omp and agy sandboxes: `sbx exec -it NAME omp` (or `agy`) opens another
  session with the sign-ins, Anthropic placeholder and MCP gateway that
  `sbx run` sets up, and `sbx exec NAME omp -p "TASK"` runs one task
  headless. The staged host config is copied in once per sandbox start, so
  an exec session uses the copy made then; prefix the command with
  `SBX_LAUNCH_SYNC=always` (`sbx exec NAME env SBX_LAUNCH_SYNC=always omp`)
  to copy it again. This needs a sandbox made from omp or agy image 1.7.0
  or later (released after 1.6.0); in an older one, run
  `sbx exec -it NAME sbx-launch omp` (or `agy`), or `sbx rm` it and
  `sbx run omp --pull always` (sbx otherwise reuses a kit image it already
  has).
- Options before `--`: `--name NAME`, `--no-mise` (leave out the mise kit),
  `--sync LIST` (comma list of `skills`, `agents`, `mcp`, `rules`, or
  `none`; default `skills,agents,mcp`, or `SBX_TOOLS_SYNC`; `rules` adds
  the host rules file as a marked block), `--no-sync` (same as
  `--sync none`), `--dry-run` (print the sbx commands and
  the staged totals), folders to mount as `PATH[:TARGET][:ro]` (the first is the workspace,
  default `.`, so pass `.` before extra folders). Any other flag goes to
  `sbx create`.
- Create-time options only apply when the sandbox is created. To change
  them on an existing one: `sbx rm <name>`, then run again.
- An existing sandbox is only reused from the folder it was made for. If
  another folder has the same name ("already exists for another folder"),
  pass `--name NAME`, or `sbx rm` the old sandbox.
- `--with-credentials` copies the host's agent sign-ins into the sandbox.
  Pass it only when the user asks for it.

## Open a sandbox in Rex

The `rex` kit makes a sandbox a remote host for the Rex terminal app. It is
opt-in: add it only when the user asks to open a sandbox in Rex, and first
tell them what https://sbxtools.dev/docs/guides/rex-kit/ opens with. Code in
`claude` and `codex` sandboxes can list the keys in the host's SSH agent, with
or without the kit (sbx setting `ssh.agentForwardingEnabled`), and Remote
Control in Rex should stay off while connected.

1. `sbx setup ssh`, once per machine (it adds an include to `~/.ssh/config`).
2. `sbx run AGENT --kit ghcr.io/ricardodantas/sbx-tools/rex:1`. Kits are added
   only at creation, so leave `--kit` out to come back to it. A sandbox made
   without the kit needs `sbx stop NAME` and `sbx rm NAME` first, which
   deletes its chat history: ask the user. `omp` and `agy` need sbx-tools
   (the shell hook or `sbx-tools run`); plain sbx doesn't know them.
3. The user adds `ssh://NAME.sbx` as a remote host in Rex, with NAME from
   `sbx ls` (capitals and some characters in the folder name change).

A new tab starts the agent in claude, codex, omp and agy sandboxes
(`--kit-arg rex.autostart=false` gives shells only). The sandbox keeps running
until `sbx stop NAME`, and `sbx rm` refuses it while it runs. After a stop,
connecting starts a new agent in every restored tab, and old chats aren't
resumed. An agent in a Rex tab can't be asked questions by other agents:
that needs a chat opened with `sbx run AGENT`. The kit doesn't show delegated
runs: `tail -f ~/.cache/sbx-tools/delegations/<run name>.log` on the host does.

## macOS VMs

sbx sandboxes are Linux. For Xcode, simulators, `xcodebuild`,
`notarytool` or `asc`, on a Mac with Apple silicon: `sbx run macos` (or
`sbx-tools run macos`) in the project folder opens a login zsh in a macOS
VM (Tart), with the project mounted at its host path. It needs `tart` and
`softnet` (setuid root) installed; sbx-tools says how when one is
missing. The first run pulls the Xcode image (about 70 GB, once) and
builds a base VM; each folder then gets `sbx-macos-<folder>`, which keeps
running after the shell ends. Agents (claude, codex, copilot,
cursor-agent, opencode, agy, omp, docker-agent) and `asc` install on
first use inside it; kiro, devin and droid aren't available there.

- Options: `--name NAME`, `--sync LIST`, `--no-sync`,
  `--with-credentials`, `--with-signing P12`, `--dry-run`, and workspaces as
  `PATH[:TARGET][:ro]`. No other flag: there is no `sbx create`.
- At most two macOS VMs run at once; with two up, `run macos` names them
  and stops. Stop one with `sbx-tools macos stop NAME`.
- `sbx-tools macos ls`, `stop NAME`, `gui NAME`, `rm NAME...` and `update` (rebuild
  the base VM) touch only VMs sbx-tools made. Never `tart delete` a VM
  for the user.
- The VM reaches only hosts in the network policy, through a proxy on the
  host. A 403 from the proxy names the host: the user runs
  `sbx-tools macos policy allow HOST` on the host (`policy ls` lists the
  hosts, `policy rm HOST` takes one out).
- App Store Connect (`asc`, `xcodebuild -allowProvisioningUpdates`,
  `xcrun notarytool`): the user stores where to read the `.p8` once, on
  the host: `sbx-tools macos secret set-asc --key-id ID --issuer-id ID
  --ref op://...` (or `--command PATH`, `--file PATH`; `secret ls`,
  `secret rm asc`). The VM gets a placeholder key and `ASC_KEY_ID`,
  `ASC_ISSUER_ID`, `ASC_PRIVATE_KEY_PATH`, `ASC_BEARER_TOKEN`; the proxy
  swaps its tokens for the real key's. Never copy the real key into the
  VM. `notarytool` needs `--key "$ASC_PRIVATE_KEY_PATH" --key-id
  "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID"`.
- Signing: simulator builds need none; `xcodebuild
  -allowProvisioningUpdates` makes a per-VM development certificate
  through the key. `sbx run macos --with-signing P12` (`op://` or a path,
  password in `SBX_TOOLS_P12_PASSWORD` or prompted) copies an identity's
  private key into the VM: only when the user asks. An Apple ID sign-in in
  Xcode is the user's to do: `sbx-tools macos gui NAME` (restarts the VM
  with a screen in Screen Sharing). Never sign in for them.

## Credentials

- **Claude subscription in omp**: stored once in sbx (`sbx setup` or
  `sbx secret set`) plus an approved `anthropic` binding, which the first
  interactive `sbx run omp` asks for. The token stays in sbx's proxy; omp
  sees a placeholder. A 401 "x-api-key header is required" means the
  binding isn't approved.
- **agy**: no credential sbx can hold. The user signs in once inside
  `sbx run agy`; sandboxes of that template share the sign-in.
- **sbx's own agents**: a key or sign-in the user stores in sbx
  (`sbx secret set openai --oauth` for codex, for example), served by
  sbx's proxy, or a sign-in inside the sandbox. The delegation section
  below has the line per agent.
- **Blocked host**: the sandbox allows a fixed network list. The user runs
  `sbx policy allow network "<host>:443" --sandbox NAME` on the host. A
  sandbox created before a mise kit release lacks the hosts that release
  added; `sbx-tools run` names them when it re-attaches.

## Project file

`sbx-tools init --yes --agent omp` writes `sbxenv.yaml` (default kit:
mise; `--kit REF` repeatable, with `mise` and `rex` as short names,
`--no-kits`, `--name`, `--force`). Without `--yes` it asks interactively, so use `--yes` when you run it yourself.
For omp and agy the file copies the host config before each start; for
sbx's own agents it only adds the kits (their copy runs after the sandbox
starts, where `sbx env run` has no host step), so use `sbx run AGENT` when
the user wants their config there.

## Hand a task to another agent

Nothing to set up: `sbx-tools run` (so `sbx run AGENT` after setup)
registers a delegation server for each sandbox it makes,
`sbx-tools-<sandbox>` running `sbx-tools mcp --caller <sandbox>`, and
creates the sandbox with `--static-mcp sbx-tools-<sandbox>`. A sandbox made
before that gets it loaded the next time the user opens it with
`sbx-tools run`. `--no-delegate` or `SBX_TOOLS_DELEGATE=0` turns it off
(also skipped for `shell`, `--static-mcp none` and `--static-mcp
sbx-tools`). `sbx-tools setup` removes the registration of a sandbox that
is gone. To check it: `sbx mcp ls` on the host lists
`sbx-tools-<sandbox>` as `ready`; in the sandbox, your tools should
include `delegate`, `delegation_result`, `list_delegations` and
`remove_delegation`. If they don't, the user opens the sandbox again with
`sbx-tools run`.

For a sandbox made with plain sbx, or for `--allow-root` and
`--allow-sandbox`, the user registers one shared server:
`sbx mcp add sbx-tools --command sbx-tools --args mcp,--allow-root,$HOME/dev`,
then starts the caller with `--static-mcp sbx-tools` or
`sbx mcp load sbx-tools --sandbox <name>`. After an
upgrade of sbx-tools, `sbx-tools setup` (run by the installers) registers
again any sbx-tools server that sbx starts by a full path to an old version,
keeping its arguments; `sbx-tools mcp refresh [--dry-run]` does it by hand.
One registered as the name `sbx-tools` needs nothing: sbx looks it up on its
PATH at each start. Either way, a server already running for a sandbox
keeps the old version (and one registered again has its tools refused)
until the user runs `sbx mcp load NAME --sandbox <name>`; restarting the
sandbox isn't enough.

The caller can be any agent whose sandbox loads sbx's MCP gateway (omp
and agy do; sbx adds it to claude, codex, copilot, devin, kiro and
opencode; omp and claude are tested as the caller). If `delegate` isn't among your tools, this
agent can't delegate. The task runs in `omp`, `agy`, or any agent sbx
runs: `claude`, `codex`, `copilot`, `cursor`, `devin`, `docker-agent`,
`droid`, `kiro`, `opencode` (headless, tool use approved). `shell` is
refused.

Inside the calling sandbox, the MCP tools:

1. `delegate` {agent, task, workspace?, model?, timeout_minutes?,
   wait_seconds?, sandbox?} waits up to `wait_seconds` (default 30, max
   40) and returns the answer if the agent is done by then, else a run
   name. Use it when the user says "ask codex ...", "get a second opinion
   from claude", "have copilot check ...". By default it creates its
   own sandbox, `dlg-<agent>-<folder>`, even if the user named another
   sandbox. The task text is all the other agent
   sees, so make it complete. Without `workspace` the agent works in your
   own project folder (through the sandbox's own registration) or in a
   scratch folder (through the shared one); `"scratch"` asks for the
   scratch folder. Another `workspace` must be an absolute folder, without
   `:`, inside your sandbox's writable workspaces or an `--allow-root`
   folder. At most 4 tasks run at once on the host and at most 12
   delegated sandboxes are kept: `remove_delegation` frees one. "already exists for
   another folder" means two folders map to one sandbox name; the user
   removes that sandbox on the host with `sbx rm NAME`.
   **A sandbox the user already has** ("ask omp-sbx to ..."): pass
   `sandbox: "omp-sbx"` and leave `agent` out. It works only if the server
   was registered with `--allow-sandbox omp-sbx`; otherwise the error says
   so, and you tell the user to register it again with
   `--args mcp,...,--allow-sandbox,omp-sbx` (don't fall back to a new
   sandbox without asking). To give a sandbox a name for this, the user
   creates it with `sbx run <agent> --name NAME` (default
   `<agent>-<folder>`; renaming means `sbx rm` and creating it again;
   `dlg-` names can't be allowed). The sandbox's own agent, workspace (a
   `workspace` must be mounted in it), config, sign-ins and MCP servers
   are used, so the task can reach any MCP server loaded there, this one
   included. Never
   name the sandbox you are running in. `remove_delegation` never removes
   it.
   **Follow-ups**: `delegate` {follow_up: <run name>, task} sends the next
   turn to the same agent session (omp, agy, claude, codex and copilot run
   over ACP, so they keep their context; the session stays open 10
   minutes). Leave agent, sandbox and workspace out. A run that went
   headless (cursor, devin, docker-agent, droid, kiro, opencode) can't be
   followed up: start a new task. In one of the user's own sandboxes,
   permission requests its config didn't approve are denied and listed at
   the end of the answer; tell the user.
   **Open chats**: when the user has a chat of that agent open on the same
   project (`sbx run codex` in another terminal), `delegate` types the task
   into that chat ("Sent the question to the open codex chat in ..."); the
   user sees it there and that agent answers with `answer_delegation`.
   `mode` picks: `auto` (default), `chat` (only an open chat; refused when
   none is), `headless` (never a chat). `model`, or a `workspace` other
   than `"scratch"` or the chat's folder, skips the chat in `auto`. Chats
   on other projects need `sbx run <agent> --ask NAME` on your sandbox;
   `list_delegations` shows the chats you may ask. An ask that would loop
   back to you, or pass a question on a second time, is refused: answer
   the question you were asked instead. A chat opened with `--live`
   (claude, codex, opencode) gets the question through the agent's own
   path instead of typing; nothing changes for you.
2. `delegation_result` {name, wait_seconds ≤ 40}: poll until the answer
   comes back. "still working" means call it again (it shows the end of
   the run's transcript). sbx's gateway drops calls that take longer than
   about 50 seconds, which is why `delegate` waits at most 40 seconds.
3. `list_delegations`, `remove_delegation` {name}: list or delete the
   delegated sandboxes for folders this server allows (the list also shows
   the user's allowed sandboxes, which can't be removed).
4. `answer_delegation` {id, answer}: a message in your own chat that starts
   with `[sbx-tools] NAME asks (id ID):` is another agent asking you
   through the user's chat. Do what it asks, then call this once with that
   id and your full answer: the asking agent sees only what you send here.
   If you can't do it, still answer, saying why. The user may be watching
   and can step in.

On a quota error ("Individual quota reached"), call `delegate` again with
another `model` (for agy, a name from `agy models`; for opencode and
docker-agent, `provider/model`). A failed run returns the agent's error and
how that agent signs in (for example `sbx secret set openai --oauth` for
codex, `sbx secret set github --command 'gh auth token'` for copilot,
`sbx exec -it dlg-kiro-<folder> kiro-cli login --use-device-flow` for kiro);
pass that line to the user, who runs it on the host. omp, agy, claude and
copilot are tested end to end; codex runs with its sbx sign-in and takes
`model`, but a full answer is unconfirmed (the test account hit its Codex
usage limit); the other agents' commands were checked in a sandbox without
a sign-in.

## API keys in the sandbox

API keys reach agents as sbx **custom secrets**: the user stores each key
on the host, the sandbox only holds a placeholder (`sbx-cs-…`) in the
variable they named, and sbx's proxy swaps the real key into the request
headers sent to the hosts the secret is for. Full guide:
https://sbxtools.dev/docs/guides/secrets/.

Inside the sandbox:

- Use the variable as if it held the key (`hcloud server list`,
  `curl -H "Authorization: Bearer $HCLOUD_TOKEN" https://api.hetzner.cloud/...`).
  The placeholder is all you get; that is expected, not a bug.
- Never ask the user for a raw key, and never ask them to paste one into
  the chat, a file or an environment variable for you.
- If a key is missing (the variable is unset, or the API answers 401),
  ask the user to run this on the host, with the API host and variable
  the tool needs:

  ```console
  $ sbx secret set-custom --host api.example.com --env EXAMPLE_API_KEY --ref 'op://Vault/Item/credential'
  $ sbx policy allow network 'api.example.com:443'
  ```

  `--value-stdin` or `--command` instead of `--ref` when the key isn't in
  1Password; `--header NAME` when the service reads its key from a header
  other than `Authorization` or the usual API-key headers. The variable
  only appears in sandboxes created after the secret: `sbx rm <name>` and
  run again (until then, the swap still works if you use the placeholder
  value directly).
- A request held with "Approval required" means the host isn't allowed in
  sbx's network policy yet: ask for the `sbx policy allow network` line.
- Only HTTP headers are swapped. Database passwords over TCP, SSH keys and
  credentials read from files can't be used this way: tell the user the
  task has to run on the host.
- sbx-tools no longer passes a 1Password token in and the mise kit has no
  `op`; don't try to sign in to 1Password in the sandbox.
  `--no-op-token` is accepted and ignored, and so is `--rex`.
