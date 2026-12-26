# Kit: `rex`

A mixin that makes a sandbox a remote host for
[Rex](https://www.superlogical.com/rex/docs), a terminal app: the user adds
`ssh://<sandbox>.sbx` in Rex and works in the sandbox's own tabs and panes.
A new tab starts the sandbox's agent in the project, a split gives a shell
there, and quitting the agent leaves a shell.

Based on [`dirien/rex-sandbox-kit`](https://github.com/dirien/rex-sandbox-kit)
at `58c1288` (MIT, Copyright (c) 2026 Engin Diri). The decisions and probe
results are in [rex-kit-plan.md](../rex-kit-plan.md). The user guide is
<https://sbxtools.dev/docs/guides/rex-kit/>.

```console
$ sbx setup ssh                      # once: adds an include to ~/.ssh/config
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1 \
    --kit-arg rex.autostart=false    # only shells
```

## What the sandbox can do to your Mac

Read this before using the kit. The Rex app becomes a client of a server that
the sandbox's agent controls: both run as the same user in there.

- **SSH agent.** sbx forwards the host's SSH agent into `claude` and `codex`
  sandboxes, **with or without this kit**. Code there can list its keys
  without a prompt (observed); whether it can sign with them was not tested.
  `shell`, `omp` and `agy` had no agent socket. The host setting is sbx's
  `ssh.agentForwardingEnabled`, on by default.
- **Remote Control.** Keep it off in Rex (Settings > General > Client Info)
  while connected to a sandbox; off is its default. With it off, Rex for Mac
  refused every open and action the sandbox asked for (observed), though it
  still listed its actions. With it on, the app accepts actions from the
  sandbox (documented), and its list has some that together look like a way to
  run a command on the Mac. Nothing was tried with it on.
- **The device policy protects nothing yet.** The kit ships
  `/etc/rex/device-policy.jsonc` with `allow_remote_access: false`, but Rex
  1.0.1, the pinned version, ignores the file. Newer previews read it
  (1.0.2-preview.3, 1.1.0-preview.4).
- `REX_BROWSER=off` stops tools from sending links to the Mac by themselves.
  The agent has `sudo` and can undo it, and the device policy too.

The kit is opt-in for these reasons, and because it keeps the sandbox running.

## Files

```text
kits/rex/
  rex.yaml                    descriptor: kind mixin; holds the Rex pin
  rex.dockerfile              FROM scratch, copies the files below
  scripts/rex-install         install and startup hooks
  scripts/zz-sbx-rex.sh       login snippet, in /etc/profile.d
  device-policy.jsonc         in /etc/rex; ignored by Rex 1.0.1
  LICENSE.rex-sandbox-kit     the reference kit's MIT licence
```

Every folder in the image is 0755 (`COPY --chmod=u=rwX,go=rX`). An overlay's
folders replace the workload's own, so another mode on `/etc` or `/usr` would
break the sandbox. `ci.yml` checks this on the built image. For the same
reason the image has no `/etc/environment`: it would replace the workload's.

Size: about 8 KB compressed, budget 1 MB, the smallest that
`scripts/image-size` can express.

## The Rex binary

Rex is commercial, so it is never in the image, the repo or a test fixture.
Each sandbox downloads it when it is created, from

```text
https://blob.superlogical.com/download/rex/stable/COMMIT/rex-linux-ARCH.tar.gz
```

which redirects to `dl.superlogical.com`; the network policy allows only those
two hosts, on 443. `rex.yaml` pins the version, the commit and one SHA-256 per
architecture. They are build args, so a published kit has them fixed and no
`--kit-arg` changes them.

**To change the version**, edit all four `rex_*` defaults in `rex.yaml`
together. The channel's release list,
`https://blob.superlogical.com/api/releases/rex/stable`, has the commit and
digests; download both archives and compare their SHA-256 with it. Then check
that the archive still holds only `rex`, that the snippet's `rex block ls`
call still works, and whether the new version reads the device policy
(`rex server device-policy`). If it does, update this page and the note in
`device-policy.jsonc`.

A Rex app and server of different versions mostly work together: see P3 in the
plan for the pairs that were tried.

## Hooks

The order of `--kit` flags doesn't matter. sbx runs the kits' hooks in the
order of their full references. The published kit's run after mise's; from a
local folder they can run before. They use nothing from it.

`install`, once per sandbox. A failure fails `sbx create`:

1. As root, `rex-install prepare` appends `REX_BROWSER=off` to
   `/etc/environment` if the line isn't there, and makes `~/.local/bin`, owned
   by `agent`. The Rex server doesn't see variables from
   `/etc/sandbox-persistent.sh`.
2. As `agent`, `rex-install download` fetches the archive into a temporary
   folder, checks its digest **before** unpacking, runs `rex version`, and only
   then moves the binary to `~/.local/bin/rex`. The archive has no `rex-open`,
   so it links that name to `rex`. If a step fails, the temporary folder goes
   and nothing is installed.

`startup`, on every start, in the background: the same download. It does
nothing while the binary is there, and never fails the start.

These are glibc builds. A workload on musl would fail at `rex version`, with a
message that says so.

`long-running@1` keeps the sandbox running when nothing is attached.
Otherwise it stops, and every Rex session in it ends. It uses memory until
`sbx stop`.

## The login snippet

Rex starts the agent user's login shell in `$HOME`, without most of the
sandbox's environment. That shell is `dash` in Docker's `claude` and `codex`
and `bash` in our templates, so `/etc/profile.d/zz-sbx-rex.sh` is POSIX `sh`
and is tested in both. It acts only in interactive shells with `REX_BLOCK`
set:

1. Restores variables from `/proc/1/environ` (credential placeholders,
   `MCP_GATEWAY_URL`, `WORKSPACE_DIR`, CA files) and never replaces one that is
   set. Values are quoted, so quotes, `$( )` and backticks stay text. It skips
   a value with a newline, and a name that isn't a plain identifier.
2. Goes to `WORKSPACE_DIR` when the shell starts in `$HOME`.
3. In the first pane of a tab, once, starts the agent named by `SBX_AGENT`:

   | `SBX_AGENT` | Command |
   | --- | --- |
   | `claude` | `claude --dangerously-skip-permissions` |
   | `codex` | `codex --dangerously-bypass-approvals-and-sandbox` |
   | `omp` | `sbx-launch omp` |
   | `agy` | `sbx-launch agy` |
   | anything else | none: a shell, and the user types the name |

   These are what each entrypoint runs. `omp` and `agy` never start by bare
   name: a mise shim can come first on `PATH` and skip `sbx-launch`, which
   brings their config and sign-ins.

The first pane is the tab's oldest: the snippet asks `rex block ls` and
compares block IDs, which sort by age. If Rex doesn't say after 20 tries, it
prints a note and leaves a shell.

`--kit-arg rex.autostart=false` skips step 3. sbx refuses any value but `true`
and `false`.

## Limits

- After `sbx stop`, connecting starts the sandbox again and Rex brings the
  tabs and panes back, each with a **new** shell. So the first pane of every
  restored tab starts a new agent. The old chat is not resumed.
- A chat in a Rex tab is not in `sbx-tools run`'s terminal relay, so other
  agents can't ask questions in it (plan DL6).
- Existing sandboxes don't get the kit. Kits are added at create, and plain
  sbx refuses `--kit` for a sandbox that exists.
- `sbx rm` refuses a running sandbox, and this kit keeps it running: `sbx stop`
  it first.

## Checked

By hand on 2026-12-26, on arm64, with sbx v0.57.0, Rex 1.0.1 on both sides,
the kit from the local folder, and the host's `rex` CLI over
`ssh://<sandbox>.sbx`. "Started" means its screen came up in the project.

| Agent | New tab | Split | After quitting |
| --- | --- | --- | --- |
| `claude`, alone and with mise | started, at its prompt | shell in the project | shell in the project |
| `codex`, alone and with mise | started, at its prompt | shell in the project | shell in the project |
| `omp`, alone and with mise | started, at its setup screen (sign-in) | shell in the project | shell in the project (seen with mise) |
| `agy`, alone and with mise | started, at its sign-in screen | shell in the project | shell in the project |

A second tab also started the agent, and a login shell inside a pane didn't.
`rex.autostart=false` (tried with `claude`) gave shells in the project. The
hooks worked before mise's; run by hand after mise's, they worked too.

**The released kit** (`rex:1`, 1.0.0), also on 2026-12-26, with sbx v0.57.0 and
a build of CLI 1.34.0: the commands in the
[guide](https://sbxtools.dev/docs/guides/rex-kit/) were run, except the ones
that change the Mac's own setup (listed in step 3.7 of the plan). mise's install hook
ran before both of this kit's for `claude`, `codex`, `omp` and `agy`, even with
`--kit rex` first. Quitting to a shell was run for `claude` only; `omp` and
`agy` started at their setup and sign-in screens. The sandbox still ran a
minute after the first terminal's agent was quit. Results: step 3.7 of the
plan.

The owner opened a `claude` sandbox made with the released kit in Rex for Mac.

Not checked: the Rex app with the other agents and this kit, Rex for iOS,
amd64, and signed-in `omp` and `agy`.
