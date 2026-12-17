# Plan: macOS VMs (`sbx run macos`)

Status: **built** (2026-12-17): Phases 0 to 6 done, in CLI 1.28.0 to
1.33.0; each phase's tasks carry their results. Written against Tart
2.43.0, sbx v0.56.0, mise 2026.12.3, Xcode 27.3 on the host and sbx-tools
CLI 1.21.0. Facts marked **verified** come from the code, from `--help` on
an Apple Silicon host, from a test run on that host, or from vendor docs
([References](#references)); facts marked **probe** must be checked in
Phase 0 before the phase that relies on them starts.

The owner asked for: Tart under the hood; one command, `sbx run macos`,
that opens a shell in a macOS VM; the VM image pulled only once; every
agent, and the `asc` CLI, installed on first use through mise; Xcode
sign-in handled like sbx custom secrets ([secrets.md](secrets.md)); and
the security model of this repo carried over wherever it can be.

## Goal

An agent can build, test and ship Apple-platform code in a macOS VM that
is as close as Tart allows to an sbx sandbox: one command to get in, host
agent config copied in read-only and filtered, keys kept on the host, and
network egress limited to an allowlist.

Done when:

- on an Apple Silicon Mac with Tart installed, `sbx run macos` in a
  project folder opens a zsh in a macOS VM, in that folder, with the
  project mounted read-write at the same path as on the host;
- the first run pulls the Xcode image once; later runs, for this or
  another project, start a new VM from a local copy in seconds, without
  pulling again;
- in the VM, typing `claude`, `codex`, `omp`, `agy` (or another agent in
  the list) or `asc` installs it on first use and runs it;
- the user's host skills, subagents and MCP servers for those agents are
  in the VM, filtered by the same allowlist and scrubbing as
  [config-sync.md](config-sync.md);
- with an App Store Connect API key stored on the host with
  `sbx-tools macos secret set-asc`, `xcodebuild -allowProvisioningUpdates`,
  `xcrun notarytool` and `asc` work in the VM, and the real `.p8` key is
  never in the VM;
- the VM can reach only the hosts its policy allows; a request to any
  other host fails;
- `sbx-tools macos ls|stop|rm` manage only VMs sbx-tools made;
- `scripts/test` and `pnpm check` (in `website/`) pass.

## Problem

sbx can't run macOS. Its sandboxes are Linux microVMs built from OCI kits,
and Docker says its VM layer has no native macOS or Windows support. `sbx
create` has no runtime or provider flag (`--platform` is
`linux/amd64|linux/arm64`, cloud only). So `macos` can't be an sbx
sandbox: it is a second backend that sbx-tools owns, next to sbx.

Everything sbx gives a sandbox for free has to be rebuilt or dropped:

| sbx sandbox | macOS VM (this plan) |
| --- | --- |
| `sbx create` / `sbx run` | `tart clone` + `tart run --no-graphics` + `tart exec -i -t` |
| Workspace bind-mounted at the host path | `--dir` (virtiofs), remounted at the host path (probe) |
| Kits (`mise`, `omp`, `agy` images) | One provisioned "golden" VM; agents installed lazily by mise |
| `sbx-config-sync` through `sbx exec` | The same script through `tart exec`, staging mounted read-only |
| Network policy by domain (sbx proxy) | Softnet default-deny + a host proxy with a domain allowlist (Phase 4) |
| Custom secrets (placeholder swapped in a header) | Same idea for the App Store Connect key (Phase 5); nothing else at first |
| MCP gateway, delegation | Not in this plan (open question 2) |
| `sbx ls / stop / rm` | `sbx-tools macos ls / stop / rm` |
| Many sandboxes at once | **Two** macOS VMs per Mac (F3) |

## Findings

| # | Finding | Source |
| --- | --- | --- |
| F1 | Docker Sandboxes on macOS runs Arm Linux microVMs with Apple's virtualization framework; Docker says its VMM has no native macOS or Windows support. `sbx create` has no flag to choose a runtime. | Docker docs and the "Why MicroVMs" blog post; `sbx create --help` (verified) |
| F2 | Tart runs macOS and Linux VMs on Apple Silicon with Virtualization.framework. OpenAI maintains it since 2026-06-05, licensed FSL-1.1-ALv2 (any purpose except a "Competing Use", a commercial product that substitutes for Tart; becomes Apache-2.0 two years after each release). The old Fair Source 100 tiers no longer apply. sbx-tools calls the user's own `tart` and ships none of it. | Tart repo and license post (verified); full FSL text: read before Phase 1 |
| F3 | Apple's licence limits a Mac to **two** macOS VMs running at once; Virtualization.framework enforces it. | Tart and Orchard docs (verified) |
| F4 | `tart clone REMOTE LOCAL` pulls into Tart's OCI cache and clones with APFS copy-on-write: a clone claims space only for what changes. Tart prunes its cache automatically when space runs low (`TART_NO_AUTO_PRUNE` turns that off). | `tart clone --help` (verified) |
| F5 | Cirrus Labs images: `macos-tahoe-vanilla`, `-base` (Homebrew, base tools, Tart guest agent, no Xcode), `-xcode:N` (base + Xcode N + Flutter). `macos-tahoe-xcode:latest` (uploaded 2026-10-31) is about 70 GB to download, with a 140 GB virtual disk; `-base:latest` about 27 GB, 50 GB disk. Tags include `27`, `27.1`, `27.2`. | macos-image-templates README; GHCR manifests read 2026-12-17 (verified) |
| F6 | Cirrus images are made for CI: an `admin` account with auto-login, and SSH (Remote Login) on. The exact password and sudo setup are not checked here. | macos-image-templates README (auto-login verified on paper; the rest **probe P6**) |
| F7 | `tart exec [-i] [-t] VM CMD` runs a command in a running VM through the Tart guest agent (installed in every non-vanilla Cirrus image). It doesn't use the network or SSH. | `tart exec --help` (verified) |
| F8 | `tart run --dir [name:]path[:ro]` shares a host folder over virtiofs (host macOS 13+). In a macOS guest it appears under `/Volumes/My Shared Files/<name>`; it can be remounted elsewhere with `mount_virtiofs`. | `tart run --help`, Tart quick start (verified); same-path remount: **probe P3** |
| F9 | Softnet (`--net-softnet`) is a userspace packet filter. By default a VM may send only to globally routable IPv4 addresses and to the gateway IP of the vmnet bridge (the host, normally `bridge100`); private ranges, the LAN and other VMs are blocked. `--net-softnet-block` / `--net-softnet-allow` take CIDRs (longest prefix wins, block wins a tie); `--net-softnet-block=0.0.0.0/0` gives a default deny. `--net-softnet-control-fd` changes the lists while the VM runs. Without Softnet (shared NAT) the VM can reach the host, the LAN and the internet. | `tart run --help`, Tart FAQ (verified); gateway still reachable under a full block: **probe P7** |
| F10 | `--no-graphics` runs a VM without a window; `--vnc` / `--vnc-experimental` give screen sharing instead. | `tart run --help` (verified) |
| F11 | From macOS 15, Virtualization.framework needs an unlocked `login.keychain` on the host to start a VM: fine on a desktop session, breaks headless hosts. | Tart FAQ (verified) |
| F12 | mise lazy tools (`lazy = true`) get a shim and install the first time one of their commands runs; tools with an explicit backend need `lazy_bins`. `mise activate zsh` puts the shims on `PATH`, and the real binary ahead of the shim once installed. | mise docs (verified); this repo's mise kit already uses it ([kits/mise.md](kits/mise.md)) |
| F13 | **Tested on macOS arm64** (isolated mise home): typed `omp`, `agy`, `claude`, `codex`, `docker-agent` and `asc` each installed on first run, in 4 to 12 s, then ran; later calls used the installed binary. Six installs took about 2.3 GB of downloads and installs. | test run, 2026-12-17 (verified); copilot, cursor-agent, opencode got shims but were not run |
| F14 | In the mise registry: `claude`, `codex`, `copilot`, `cursor-agent`, `opencode`, `agy`, `oh-my-pi` (installs as `omp`). Not in it: `docker-agent` (GitHub releases have `darwin-arm64`), `asc` (`rorkai/App-Store-Connect-CLI`, `macOS_arm64`), `kiro`, `devin`, `droid`. | `mise registry`, `gh release view` (verified) |
| F15 | `asc` through `github:` installs its file as `asc_<version>_macOS` unless `bin = "asc"` is set; without it the shim fails ("not a valid shim"). mise resolved `latest` to 7.18.3 while GitHub's latest release was 7.19.2. | test run (verified); the version lag: **probe P10** |
| F16 | `xcodebuild -allowProvisioningUpdates` creates and updates profiles, app IDs and certificates for automatically signed targets. It needs an account in Xcode's Accounts settings **or** an App Store Connect key passed with `-authenticationKeyPath`, `-authenticationKeyID` and `-authenticationKeyIssuerID`. | `xcodebuild -help` on Xcode 27.3 (verified) |
| F17 | `asc` authenticates with App Store Connect API keys (team, individual or enterprise) from the keychain, a config file or `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_PRIVATE_KEY_PATH` (or `ASC_PRIVATE_KEY`). It can also take a token signed elsewhere: `ASC_BEARER_TOKEN` (sent until it expires) or `ASC_BEARER_TOKEN_COMMAND` (a command that prints a new one). `asc web` uses an Apple ID web session instead. | `asc auth --help`, `asc auth login --help`; the project README and `internal/cli/shared/shared.go` (verified); how `asc` treats a token that is not a valid JWT: **probe P14** |
| F18 | An App Store Connect API key is a P-256 `.p8` key. Each client signs a short-lived ES256 JWT with it (`kid` = key ID; `iss` = issuer ID, or `sub` for individual keys; `aud` = `appstoreconnect-v1`; at most 20 minutes) and sends `Authorization: Bearer <JWT>`. The key itself never travels. | Apple's App Store Connect API docs (verified on paper); which hosts Xcode sends it to: **probe P8** |
| F19 | `sbx-config-sync.sh` is POSIX sh, avoids GNU-only flags (`sed -i`) and its tests run on macOS. It takes the staging folder from `SBX_HOST_CONFIG`. | `cli/src/sbx-config-sync.sh` (verified) |
| F20 | The sbx-tools CLI ships for macOS and Linux; Tart runs only on Apple Silicon Macs. | `cli-release.yml`, Tart docs (verified) |

## Security model

What this repo already does, and how each rule carries over. The VM is a
full virtual machine, so the boundary between the agent and the host is
as strong as an sbx sandbox's. What is weaker is everything sbx's proxy
did; Phases 4 and 5 rebuilt the network policy and the key swap, and the
docs say what still differs. sbx-tools makes no security guarantee for these VMs (as for
sbx: AGENTS.md).

| Rule in this repo | Where | In the macOS VM |
| --- | --- | --- |
| Secrets stay on the host; the sandbox sees a placeholder that is useless anywhere else | [secrets.md](secrets.md), D13 | The App Store Connect key stays on the host, read at use from a `--ref` (1Password), `--command` or `--file`, never stored by sbx-tools. The VM gets a throwaway placeholder key; the host proxy swaps the token (MV10 to MV12) |
| Only HTTP headers are swapped; anything else stays with the user | secrets.md "What it doesn't cover" | Signing certificates (`codesign` needs the private key in the VM) and Apple ID passwords can't be swapped: opt-in only (MV13, MV14) |
| Host config goes in read-only, allowlisted, scrubbed | [config-sync.md](config-sync.md) | Unchanged: `sbx-tools stage`, the `EXCLUDES` list and `stage_config_file` scrubbing; the staging folder is mounted with `--dir …:ro` |
| Sign-ins and token files cross only with `--with-credentials` | D6, config-sync.md | Same flag, same rows (claude, omp, agy) |
| Never write back to host config | AGENTS.md | Only the workspace is mounted read-write. No `~/Library`, keychain, `~/.ssh`, `~/.tart` or agent home folder is mounted |
| No sandbox gets a socket, shell or Rex pane from the host | D11 | `tart exec` goes host to guest only. The guest gets no host socket; the proxy is the only host service it is meant to reach (F9, P7) |
| Images pinned by digest, agents checksummed | [image-size.md](image-size.md), D7 | The CLI pins the image by digest (P9). mise checks checksums where the registry has them (aqua, GitHub `checksums.txt`) |
| Cleanup touches only what sbx-tools made | D11 (`--allow-sandbox` state file) | A state file lists the VMs sbx-tools made; `macos rm` refuses any other Tart VM |
| Logs name things, never values | `stage.rs` scrub log | The proxy logs host, method, status and which swap it made; never headers, tokens or bodies |

Added for the VM:

- **One placeholder per VM, bound to that VM.** The proxy accepts a token
  only if it is signed by the placeholder key it made for that VM **and**
  comes from that VM's IP (`tart ip`). Another VM, or a copy of the
  placeholder taken elsewhere, gets nothing.
- **The proxy's CA is limited to Apple.** sbx-tools makes one CA per host
  with X.509 name constraints (`apple.com` and the other hosts Phase 0
  finds), keeps its private key in a host-only folder, and installs only
  the certificate in the VM. A leaked CA key can't impersonate other
  sites (probe P8 checks macOS honours the constraint).
- **Default deny on the network** once Phase 4 lands: Softnet with
  `--net-softnet-block=0.0.0.0/0`, so the only reachable address is the
  host gateway, where the proxy listens (P7). DNS to the gateway stays
  open; that is a known, low-bandwidth leak.
- **Guest account hardening** in the golden VM: Remote Login off, the
  `admin` password replaced with a random one that is not kept (`tart
  exec` needs none). The agent keeps `sudo` in the VM, as in sbx
  sandboxes: what it breaks stays in that VM.
- **No shared writable tool cache across VMs** at first (MV8). The Linux
  mise kit shares installs through a `host-mount@1`; here that folder
  would let one VM plant a binary another VM runs. Per-VM installs first;
  a read-only shared layer filled by the host later.
- **No window, no clipboard.** VMs run `--no-graphics`. Screen sharing
  only on request (MV14).

Threats left after all phases, for the docs: a prompt-injected agent can
use everything the policy allows (the workspace, allowed hosts, the
App Store Connect key's role through the proxy); host services listening
on all interfaces are reachable at the gateway address; development
certificates created per VM stay in the Apple account after `rm`.

## Decisions

Each has a recommendation. **Decided (2026-12-17)** marks the owner's
choices so far.

### Shape

| # | Question | Recommendation |
| --- | --- | --- |
| MV1 | Runtime | Tart, called as the user's own `tart` binary (`TART_BIN` overrides, like `SBX_BIN`). sbx-tools checks for it and points to `brew install cirruslabs/cli/tart` or mise when missing. **Decided (2026-12-17)**: Tart |
| MV2 | Command | `sbx run macos [PATH...] [FLAGS]` opens a login zsh in the VM, in the workspace. No agent argument: the user starts any agent from the shell. The `sbx` shell function (D9) sends `run macos` to `sbx-tools run macos`; `sbx-tools run macos` works without it. On Linux, or on an Intel Mac, it stops with one line saying why (F20). **Decided (2026-12-17)**: shell only |
| MV3 | Management | `sbx-tools macos ls`, `stop NAME`, `rm NAME`, `update`, `secret …`. VM names: `sbx-macos-<workdir>` (the same sanitising as sandbox names), the golden VM `sbx-tools-macos-golden`. Only VMs in the state file are touched |
| MV4 | Two-VM limit | Before booting, count running macOS VMs (any, not only ours). At two, stop with the list and `sbx-tools macos stop NAME`. Never stop a VM for the user |

### Image: pulled once

| # | Question | Recommendation |
| --- | --- | --- |
| MV5 | Which image | `ghcr.io/cirruslabs/macos-tahoe-xcode:<N>`, pinned by digest in the CLI (`MACOS_IMAGE`), `SBX_MACOS_IMAGE` to override. Xcode comes preinstalled, so no Apple ID is needed to get it. Bumped by PR, like the agents in the templates (D7). **Decided (2026-12-17)**: the Xcode image; disk use is accepted |
| MV6 | Pull once | First `sbx run macos`: `tart pull` the pinned image (about 70 GB, F5), clone it to `sbx-tools-macos-golden`, boot it once, provision it (MV7), stop it. Every `sbx run macos` after that: `tart clone sbx-tools-macos-golden sbx-macos-<workdir>` (copy-on-write, F4) and boot. Re-running in the same folder re-attaches to its VM, as `sbx run` does. The golden VM records the image digest and the provisioning version; `sbx-tools macos update` rebuilds it when either changes. Existing VMs keep the base they were made from, as sandboxes keep their kit. **Decided (2026-12-17)**: pull only once |
| MV7 | What provisioning puts in the golden VM | mise (one checksummed binary); `~/.zshrc` with `eval "$(mise activate zsh)"`; the agent list as `~/.config/mise/conf.d/sbx-agents.toml` (MV9); the proxy CA certificate (Phase 4); SSH off and a random `admin` password (Security model). No agent, no key, no host config. The provisioning script lives in the repo (`macos/provision.sh`), is embedded in the CLI and is versioned |

### Tools: mise, lazily

| # | Question | Recommendation |
| --- | --- | --- |
| MV8 | Where installs go | Per VM, in the VM's own `~/.local/share/mise` (F13: about 2 GB for six tools). Later, an optional read-only shared layer: the host runs `mise install` for the same list into `~/.cache/sbx-tools/macos/mise` (the host is the same platform), and VMs mount it with `--dir …:ro` as a mise shared install folder (probe P11). Rejected: a read-write folder shared across VMs (a cross-VM persistence channel) |
| MV9 | The list | `macos/agents.mise.toml`, embedded in the CLI and copied into the golden VM: `claude`, `codex`, `copilot`, `cursor-agent`, `opencode`, `agy`, `oh-my-pi` from the registry; `github:docker/docker-agent` (`lazy_bins = ["docker-agent"]`); `github:rorkai/App-Store-Connect-CLI` (`lazy_bins = ["asc"]`, `bin = "asc"`, F15); `node`, `python`, `uv` (MCP servers launched with `npx` or `uvx` need them). Versions `latest`, like the kit's extras; the user runs `mise upgrade`. kiro, devin and droid: open question 1. **Decided (2026-12-17)**: agents and `asc` through mise, installed on first use |

### Config sync

| # | Question | Recommendation |
| --- | --- | --- |
| MV10 | Which agents' config | No agent is named (MV2), so stage the rows of every agent in `agents::AGENTS` that has config on the host, into one staging folder, with the same `--sync` parts and `SBX_TOOLS_SYNC`. Mount it read-only; run `sbx-config-sync.sh` with `tart exec` and `SBX_HOST_CONFIG` set to the mount (F19) on every `sbx run macos`. MCP servers go into each agent's own config file, scrubbed, as the omp and agy templates do; there is no sbx file to merge into |

### Xcode and App Store Connect sign-in

| # | Question | Recommendation |
| --- | --- | --- |
| MV11 | Storing the key | `sbx-tools macos secret set-asc --key-id ID --issuer-id ID [--key-type team\|individual] (--ref op://… \| --command PATH \| --file PATH)`, modelled on `sbx secret set-custom`. sbx-tools stores only the IDs and the reference, in `~/.config/sbx-tools/macos/secrets.toml` (mode 600). The proxy reads the key when it needs to sign a token and keeps it in memory only. `secret ls` and `secret rm` as in sbx |
| MV12 | What the VM gets | Two placeholders, both useless outside that VM. For `asc`: `ASC_BEARER_TOKEN` set to a placeholder token made for that VM, exactly as sbx custom secrets set `sbx-cs-…` (F17; if `asc` rejects it, P14, `asc` uses the placeholder key below). For clients that sign their own token (`xcodebuild`, `notarytool`, fastlane): a new P-256 key made for that VM, written as `~/.sbx-tools/asc/AuthKey_<ID>.p8`, with `ASC_KEY_ID`, `ASC_ISSUER_ID` and `ASC_PRIVATE_KEY_PATH` set. An `xcodebuild` wrapper ahead on `PATH` adds `-authenticationKeyPath/-ID/-IssuerID` when `-allowProvisioningUpdates` is passed and none are given. `notarytool` users pass `--key` themselves (documented) |
| MV13 | The swap | The proxy decrypts only Apple's developer hosts (the list comes from probe P8). It swaps `Authorization: Bearer …` when the request comes from the VM's IP and the token is either that VM's placeholder token, or a JWT signed by that VM's placeholder key (checked: signature, `kid`, `aud`, an expiry of at most 20 minutes). It sends a new JWT signed with the real key (same claims for a JWT; standard claims for the placeholder token). A token under the key's ID that fails those checks gets a 403 and one log line; a token for another key ID, or none, passes through unchanged. If Xcode pins its certificates (P8), the swap can't work for Xcode: the fallback is `--with-asc-key`, an opt-in copy of the real key into that VM, with a warning, while `asc` and `notarytool` keep the swap. (P8: no pinning, so no fallback was built) |
| MV14 | Signing certificates | Simulator builds and tests need no signing. For device builds, Xcode creates an Apple Development certificate in the VM's keychain through the swapped key (once per VM; VMs persist until `rm`). `--with-signing` (opt-in) imports a host identity from a `--ref` / `--file` `.p12` instead. Distribution uses Apple's cloud-managed certificates where the key's role allows (probe P12). Apple ID sign-in in Xcode's Accounts settings is never automated: `sbx-tools macos gui NAME` gives screen sharing for the user to do it by hand |

### Network

| # | Question | Recommendation |
| --- | --- | --- |
| MV15 | First release (Phases 1 to 3) | Softnet with its defaults (F9): internet yes, LAN and other VMs no, host gateway yes. The banner says the VM has open internet access |
| MV16 | After Phase 4 | `--net-softnet-block=0.0.0.0/0`; the guest's system proxy (`networksetup`) and `HTTPS_PROXY`/`HTTP_PROXY` point to the host proxy on the gateway address. The proxy allows hosts by name from a policy file (defaults from `shared/policy/` plus Apple's developer hosts and mise's download hosts), and the user adds hosts with `sbx-tools macos policy allow HOST`. Rejected: shared NAT (reaches the LAN and every host service) |

## Target user experience

```console
$ cd ~/dev/my-app
$ sbx run macos
First run: pulling ghcr.io/cirruslabs/macos-tahoe-xcode (about 70 GB, once)...
Setting up the base VM (once)...
Created VM sbx-macos-my-app from the base VM (2 s). Copied host config: skills, agents, mcp.
Network: allowlist (sbx-tools macos policy ls). Xcode and asc sign in with your App Store Connect key.
admin@sbx-macos-my-app ~/dev/my-app % claude
mise installing claude... done (6 s)
╭─ Claude Code ...
```

```console
$ sbx-tools macos secret set-asc --key-id ABC123 --issuer-id 00000000-0000-0000-0000-000000000000 --ref 'op://Agents/ASC key/AuthKey.p8'
$ sbx-tools macos ls
NAME             STATUS   WORKSPACE          IMAGE
sbx-macos-my-app running  ~/dev/my-app       macos-tahoe-xcode@sha256:…
$ sbx-tools macos rm sbx-macos-my-app
```

## Phases

Work top to bottom. Tick a box only when its check has passed, and write
what was learned next to it, as in [plan.md](plan.md). Each phase that
changes `cli/` bumps `cli/Cargo.toml` (a minor version) and records its
result as a new phase in plan.md. Each phase updates the docs it changes
in the same PR: the user docs under `website/src/content/docs/docs/`
(`scripts/check-docs.mjs` fails when a command or flag is missing from the
CLI reference), `README.md` and [SKILL.md](../skills/sbx-tools/SKILL.md).
No phase touches `kits/` or `templates/`, so nothing releases an image.

### Phase 0: probes

Throwaway VMs only, all named `sbx-probe-*`; delete them and their clones
afterwards (AGENTS.md cleanup). Record each answer next to its box.

- [x] **P1** Time from `tart clone` of a provisioned golden VM to a shell
  prompt over `tart exec`; disk used by the pull, the golden VM and one
  clone (`du` and `tart list --format json`).
  **Result:** `tart clone` of the provisioned golden VM takes 0.04 s and
  no disk; boot to the first `tart exec` answer 17 to 23 s; clone to a
  login zsh 20.3 s. The pull took 13.5 minutes (70.8 GB compressed) and
  fills 78 GB in `~/.tart/cache/OCIs` (`tart list`: Size 83, Disk 140).
  `du` counts every clone in full (77 to 78 GB each, copy-on-write), so it
  overstates; free disk (`df`) drops by 0 at clone and about 2.8 GB after
  the first boot. Six agents installed in one VM add 1.7 GB (P13).
  `tart exec` called while the VM still boots can hang for good instead of
  failing: every readiness check needs its own timeout (the CLI uses 15 s
  per try).
- [x] **P2** `tart exec -i -t VM zsh -l`: Claude Code's full-screen UI,
  resize (`SIGWINCH`), Ctrl-C, colours, and leaving with Ctrl-D. Compare
  with `sbx run`.
  **Result:** works as in `sbx run`. `TERM` comes through
  (`xterm-256color`, `tput colors` 256), `stty size` follows two resizes
  (30x100, 40x120, 41x121), Ctrl-C ends `sleep` (status 130), vim's
  alternate screen opens and closes, Claude Code's first-run screen draws
  with 256 colours and box lines and leaves on Ctrl-C twice, and Ctrl-D at
  the prompt ends `tart exec` with status 0. The prompt shows the image's
  host name (`Manageds-Virtual-Machine`), so the CLI renames each VM after
  itself.
- [x] **P3** Remount the workspace share at the host's absolute path in
  the guest (creating `/Users/<host-user>/...` with sudo), then `git
  status`, a file watcher and an `xcodebuild` build on it. Speed against
  the same build on a VM-local copy.
  **Result:** works with one mount tag per share and no share name:
  `--dir=PATH:tag=T` (a named share `NAME:PATH` appears as a subfolder
  `NAME` in the mount), then `sudo /sbin/mount_virtiofs T PATH` in the
  guest (`tart exec` has no `/sbin` on `PATH`; mounting twice fails with
  "Resource busy"). The mount is gone after a reboot, so it runs on every
  attach. Files map to the same uid (501 on both sides) and to the host
  user. `git status`: 46 ms on the share, 11 ms on a VM-local copy. A
  clean `xcodebuild build` of a 40-file Swift package: 9 s on the share,
  5 to 6 s local. File watchers in the VM (kqueue) see changes made in the
  VM; changes made on the host reach no watcher in the VM (none within 15
  s, three tries); the host's FSEvents see changes made in the VM.
- [x] **P4** `sbx-config-sync.sh` in the guest with `SBX_HOST_CONFIG` on a
  read-only `--dir`: the host home path replaced by `/Users/admin`, links
  and read-only folders as on Linux.
  **Result:** works unchanged: the share mounts read-only (`touch` gives
  "Read-only file system"), the script copies, and host paths in text
  files become `/Users/admin` (binary `.pyc` files keep theirs, as on
  Linux). With a real host config (4,667 files staged for omp and agy) it
  takes 36 s, and 38 s again with nothing changed: about four processes
  per file, each slow to start in the VM. So the CLI skips the copy when
  the staged config is the same as at the last sync (a digest of the
  staging folder, kept per VM).
- [x] **P5** Two VMs running, a third `tart run`: the exact error, so
  MV4's check can match it.
  **Result:** Tart checks before it starts, exits 1 at once and prints
  `The number of VMs exceeds the system limit (other running VMs:
  sbx-probe-a, sbx-probe-b)`. `tart get NAME --format json` has `"OS":
  "darwin"`, so the CLI counts running macOS VMs exactly; VMs of other
  apps are caught by matching that message.
- [x] **P6** Cirrus image defaults: login, sudo, SSH state, auto-login,
  screen lock; that SSH can be turned off and the password changed while
  `tart exec` keeps working.
  **Result:** user `admin` (uid 501, `/bin/zsh`), password `admin`,
  passwordless `sudo`, auto-login on (`/etc/kcpassword`), display sleep
  off, FileVault off, Remote Login (SSH) on, Screen Sharing on (port
  5900). macOS 26.6.2 with Xcode 27.2 at `/Applications/Xcode_27.2.app`;
  53 GB free in the VM. The image also has Homebrew's `mise` 2026.10.24,
  `claude` and `codex`, first on `PATH` in login shells (P13). The Tart
  guest agent runs twice: a root daemon and a `--run-agent` in the
  auto-login session, which runs `tart exec` commands as `admin`.
  Provisioning turns SSH off (`launchctl disable`, port 22 closed after a
  reboot), changes the password with `dscl . -passwd /Users/admin OLD NEW`
  (without the old one it asks for it), moves the login keychain to it,
  and keeps auto-login with `sysadminctl -autologin set`; after a reboot
  the session starts and `tart exec` works. The new password is kept in
  the VM only (`~/.sbx-tools/admin-password`, mode 600), so tools there
  can unlock the login keychain. A script sent to `bash -s` must be one
  function called with stdin closed: `sudo` and `sysadminctl` read stdin
  and swallowed the next line (the provision id was never written).
- [x] **P7** Softnet with `--net-softnet-block=0.0.0.0/0`: is the gateway
  still reachable (a listener on the gateway address)? DNS? Do
  `--net-softnet-allow` lists change with `--net-softnet-control-fd`?
  Which other host services answer on the gateway address?
  **Result:** each VM gets its own bridge with a random `/29` (for
  example 192.168.47.88/29), gateway at the VM's address minus one, new
  on every boot; the guest's DNS server is that gateway. With
  `--net-softnet-block=0.0.0.0/0` alone, nothing answers, gateway and DNS
  included. `--net-softnet-allow=@host` opens the gateway, and with it
  every host service listening on all interfaces (here AirPlay receiver,
  `rapportd`, Remote Management and OrbStack); the internet, the LAN and
  the host's LAN address stay closed. Softnet's stateful rules narrow
  that: `--net-softnet-allow=out proto tcp @host port 8999,out proto udp
  @host port 53` lets the guest reach the listener on 8999 and DNS, and
  nothing else on the host (8998 refused). The control channel works
  (`--net-softnet-control-fd`, JSON-RPC): `softnet.policy.set` adding
  `1.1.1.1/32` opened that address at once. So the default deny of Phase 4
  is `block 0.0.0.0/0` plus the proxy port and DNS on `@host`; DNS stays a
  known, small leak.
- [x] **P8** The sign-in swap, the deciding probe. With a throwaway API
  key with the Developer role, in a VM: a mitmproxy-style proxy on the
  host, its CA trusted in the guest's System keychain. Record every host
  `xcodebuild -allowProvisioningUpdates` (with the key flags), `xcrun
  notarytool history` and `asc apps list` contact, and whether each
  accepts the proxy's certificate (certificate pinning) and a token
  swapped from a placeholder-signed one. Check that macOS honours a
  name-constrained CA (a certificate outside the constraint is rejected).
  **Result: the swap works for all three, no pinning.** mitmproxy on the
  gateway with a P-256 CA constrained to `apple.com` and `.apple.com`,
  trusted in the guest's System keychain, decrypting only `*.apple.com`;
  the guest had a placeholder `.p8` under the real key ID; the proxy
  re-signed each placeholder-signed JWT with the real key (same claims,
  real `kid`). Hosts with a bearer token, all answered 2xx after the swap:
  `api.appstoreconnect.apple.com` (`asc apps list`; claims `aud` as a
  list, `exp`, `iat`, `iss`, 660 s), `appstoreconnect.apple.com`
  (`notarytool history` at `/notary/v2/submissions`, claims `aud`, `exp`,
  `iss`; and `xcodebuild` at `/xcbuild/QH65B2/listTeams.action`,
  `/xcbuild/v1/certificates`, `/xcbuild/v1/bundleIds`,
  `/xcbuild/v1/profiles`, claims `aud`, `exp`, `iat`, `iss`, 1200 s), and,
  from `-exportArchive` (P12), `contentdelivery.itunes.apple.com`. Xcode
  also sends `x-apple-baa-*` device attestation headers, which pass
  through untouched. `xcodebuild -allowProvisioningUpdates` with the key
  flags created an Apple Development certificate and a team profile and
  the device build succeeded (the probe certificate was revoked
  afterwards). macOS honours the name constraint: URLSession accepts the
  CA for `api.appstoreconnect.apple.com` and rejects `example.org`
  (-1202), and so does the system curl. It also rejects a proxied `www.apple.com`,
  which Apple's own pinning covers; the developer hosts above are not
  pinned. `ocsp2.apple.com` is fetched too, without a token. The swap
  list is these three hosts; everything else is tunnelled.
- [x] **P9** `tart clone ghcr.io/…@sha256:<digest>`: pull by digest, and
  what `tart list` shows as its source.
  **Result:** `tart pull …@sha256:f8315a…` (the digest of
  `macos-tahoe-xcode:27.2`, also `latest` on 2026-12-17) works; `tart
  clone` of the same reference then copies from the cache (and would pull
  first). `tart list --format json` shows the cached image as `Source:
  "OCI"` with the full digest reference as its name; a clone is `Source:
  "local"` and records no source, so the CLI keeps the digest in its own
  state file.
- [x] **P10** Why mise resolves `asc` `latest` to 7.18.3 when GitHub's
  latest release is 7.19.2 (cached list, prerelease flag or a minimum
  release age).
  **Result:** a minimum release age. With `minimum_release_age` unset,
  mise 2026.12.3 skips releases younger than about a day: in an isolated
  mise home with an empty cache, on 2026-12-17 at 10:00 UTC, `mise
  latest` gives 7.18.3 (published 45 hours before) and skips 7.19.0 to
  7.19.2 (20 hours and less); with `MISE_MINIMUM_RELEASE_AGE=0s` it gives
  7.19.2. The host's own `~/.config/mise/config.toml` sets `0s`, which is
  why the host and the isolated test disagreed. Not a cache (a fresh
  cache gives the same answer) and not a prerelease flag (7.19.2 is
  GitHub's Latest). VMs keep mise's default: a day's delay on new agent
  releases is a cheap guard against a bad or hijacked release, and the
  user can set `minimum_release_age` in the VM.
- [x] **P11** A mise shared install folder on a read-only virtiofs mount:
  does mise run tools from it and install missing ones into the VM's own
  folder? (MV8's later layer.)
  **Result:** yes, as mise's system folder. A host folder filled with
  `MISE_DATA_DIR=DIR mise install jq@1.8.1` and mounted read-only at
  `/usr/local/share/mise` shows as `jq 1.8.1 (system)` in the VM; `mise
  which jq` and `jq` run from the share; a missing tool (`yq`) installs
  into the VM's own `~/.local/share/mise`; `mise install` (all) says
  everything is installed. One catch: `mise install jq@1.8.1`, naming a
  tool the share holds, fails ("failed to rebuild system shims": mise
  tries to publish into the read-only system folder). The layer stays a
  later option; nothing in Phases 1 to 6 needs it.
- [x] **P12** Cloud-managed distribution certificates with an API key:
  which role is needed, and does `xcodebuild -exportArchive` use them
  with the swapped key.
  **Result:** `xcodebuild -exportArchive` (method `app-store-connect`,
  automatic signing, key flags) asks for them through the swapped key:
  `POST appstoreconnect.apple.com/xcbuild/v1/certificates` answers 403
  and Xcode says "You haven't been given access to cloud-managed
  distribution certificates. Please contact your team's Account Holder or
  an Admin". The swap itself works (the same export also called
  `contentdelivery.itunes.apple.com` and `api.appstoreconnect.apple.com`
  with swapped tokens, 200). So cloud signing needs a key with the Admin
  role (or the Account Holder's grant of that permission), which the
  guide says; the Developer-role key gets development signing only.
- [x] **P13** copilot, cursor-agent and opencode: first run through the
  lazy shim in the guest (F13 ran the other six on the host).
  **Result:** each installs on first use and runs: copilot 9 s,
  cursor-agent 7 s, opencode 7 s; also in the VM docker-agent 8 s (it has
  `docker-agent version`, not `--version`), omp 14 s, agy 4 s, codex 10 s,
  claude 1 s, asc 3 s. Two traps, both fixed in provisioning: the image's
  Homebrew `mise` (2026.10.24) came first on `PATH` in login shells and
  rewrote the shims to point at itself, after which opencode and asc
  failed (its older sigstore client can't fetch the TUF root); and
  Homebrew's own `claude` and `codex` shadowed the shims. Provisioning now
  removes Homebrew's mise and puts `~/.local/bin` and the shims first in
  `~/.zprofile` as well as `~/.zshenv`.
- [x] **P14** `asc` with `ASC_BEARER_TOKEN` set to a placeholder that is
  not a valid JWT, and to a JWT-shaped placeholder with a long expiry:
  does it send it unchanged, refuse it, or try to renew it?
  **Result (asc 7.19.2):** it parses the token without checking the
  signature. A non-JWT placeholder is refused before any request
  ("token contains an invalid number of segments"); so are a JWT without
  `exp` ("it has no expiry") and one whose `exp` has passed ("the App
  Store Connect token expired"). A JWT-shaped token with an `exp` in the
  future (tested: year 2100) is sent unchanged as `Authorization: Bearer`
  to `api.appstoreconnect.apple.com` (Apple answered 401); asc never
  tries to renew it. So the per-VM placeholder token must be a JWT with
  a long `exp`: sbx-tools signs it with that VM's placeholder key and the
  proxy recognises it by exact match (MV12, MV13).

If P8 shows Xcode pins its certificates, MV13's fallback becomes the plan
for Xcode, and this plan goes back to the owner before Phase 5.

### Phase 1: `sbx run macos` (MV1 to MV7)

- [x] `cli/src/macos.rs`: Tart detection, platform check, image pin
  (`MACOS_IMAGE`, `SBX_MACOS_IMAGE`), state file
  (`~/.cache/sbx-tools/macos/vms.json`), VM naming.
  **Done** as `cli/src/macos/mod.rs` (`IMAGE` pins
  `macos-tahoe-xcode:27.2` by digest). `TART_BIN` overrides `tart`;
  `SBX_TOOLS_PLATFORM` stands in for the host in tests. The state file
  holds the base VM (image, provisioning digest) and each VM (workspaces,
  base, last synced config), changed under a `flock`.
- [x] Golden VM: pull, clone, boot, run `macos/provision.sh` through
  `tart exec`, stop; rebuild when the digest or provisioning version
  changes.
  **Done:** built as `sbx-tools-macos-golden-build`, renamed when it
  worked. The provisioning version is a digest of `provision.sh`, the
  agent list and the mise checksum, so any change rebuilds. Found on the
  way: `tart stop` lost the last writes of provisioning (the new
  auto-login password and `admin-password` never reached the disk), so
  every clone booted to a locked account and `tart exec` hung. Fixed with
  `sync` at the end of provisioning and a `tart exec VM /bin/sync` (30 s
  limit) before every `tart stop`.
- [x] `run macos`: clone or re-use, boot headless with Softnet and the
  workspace `--dir`, wait for the guest agent, remount (P3), `tart exec
  -i -t` into a login zsh in the workspace. Same workspace argument syntax
  as `run` (`PATH[:TARGET][:ro]`).
  **Done:** `tart run` is started in its own session (`setsid`), so the
  VM keeps running when the shell ends, as a sandbox does; its output
  goes to `~/.cache/sbx-tools/macos/NAME.log`. Each attach mounts the
  shares by tag, renames the host after the VM (P2) and writes
  `~/.sbx-tools/env.zsh` (`SBX_TOOLS_VM`). A VM keeps the workspaces it
  was made with; a re-run that names others says so.
- [x] The two-VM check (MV4) and a clear message when Tart is missing.
  **Done:** counted before anything is cloned, from `tart list` and
  `tart get` (`OS: darwin`); Tart's own refusal (P5) gets the same
  advice. Softnet's setuid bit is checked before a boot, since Tart would
  ask for a sudo password on a terminal it doesn't have.
- [x] `sbx` shell function: route `run macos` (`setup.rs`, `shell-init`).
  **Done** in `shell-init` (setup writes the `eval` line that loads it).
- [x] Tests with a fake `tart` (as `tests/sbx-tools*.test.sh` fake `sbx`):
  argument building, re-attach, the limit, the platform refusal.
  **Done:** `tests/sbx-tools-macos.test.sh`, 14 tests: platform and Tart
  refusals, first run (base VM, clone, shares, attach, config in the VM's
  home), re-attach, a stopped VM, a second folder, the limit (ours and
  Tart's), foreign VMs, another folder's VM, ls/stop/rm, dry run, the
  shell function.
- [x] Check: on a real Mac, `sbx run macos` twice in one folder gives the
  same VM; in a second folder, a new VM without a pull.
  **Result:** first run in a new folder, with the image already pulled:
  prompt `admin@sbx-macos-my-app my-app %` after 135 s (base VM built and
  provisioned, clone, boot, first config sync), in the workspace at its
  host path, host skills in `~/.claude/skills`. Same folder again: 5.4 s,
  same VM. A second folder: a new VM `sbx-macos-other-app` from the base
  VM, no pull, 118 s (most of it the first copy of 4,667 config files,
  P4). A third folder with two VMs running stopped before cloning, naming
  them.

### Phase 2: tools and config (MV8 to MV10)

- [x] `macos/agents.mise.toml` (MV9), embedded and installed by
  provisioning; a test that every agent in `agents::AGENTS` either has an
  entry or is listed as not available on macOS.
  **Done:** copied into `cli/src/macos/` by `scripts/sync-shared`, which
  `--check`s it like the sync script. `macos::NOT_ON_MACOS` names
  claude-acp and codex-acp (Linux templates of agents the VM installs
  itself), devin, droid and kiro (no mise entry, open question 1) and
  shell; the unit test checks every other row has a lazy entry.
- [x] Config sync: stage every row with host config, mount read-only, run
  `sbx-config-sync.sh` on each `run macos`; `--sync`, `--no-sync` and
  `--with-credentials` as for `run`.
  **Done:** the rows of every agent the VM installs are staged into one
  folder (`stage::stage_rows`), mounted read-only at
  `/private/var/sbx-tools/host-config`; the sync script and the MCP merge
  run through `tart exec` (`run::Guest::Tart`), the same code as for sbx's
  own agents. The copy is skipped when a digest of the staged folders and
  the `--sync` list matches the last sync (P4: 36 s each time otherwise).
  `--with-credentials` stages the claude, omp and agy sign-ins into the
  read-only `host-auth` share; the guest copies agy's token files into
  place and runs `omp auth import`. Tests: `--no-sync`, `--sync mcp`, a
  list change re-syncing, `--with-credentials` staging.
- [x] Check: in a new VM, each listed agent starts on first use (P13) and
  sees the host skills and MCP servers.
  **Result** (VM `sbx-macos-other-app`): every agent installed on first
  use in 5 to 8 s and ran (claude 2.1.348, codex 0.178.0, copilot,
  cursor-agent, opencode 2.5.1, omp 19.7.0, agy 1.5.32, docker-agent
  1.171.0, asc 7.18.3). MCP servers: `claude mcp list` and `codex mcp
  list` show the host's (scrubbed); `cursor-agent mcp list` shows them
  "needs approval", as the CLI says; omp's and agy's files hold the host's
  lists. Skills: 295 in `~/.claude/skills` and `~/.agents/skills`, 238 in
  `~/.codex/skills`, 209 in `~/.cursor/skills`, 207 in `~/.gemini/skills`.
  copilot and opencode have no servers on this host, so none arrived.

### Phase 3: management (MV3)

- [x] `sbx-tools macos ls|stop|rm|update`, touching only state-file VMs;
  `rm` also removes the VM's staging folder.
  **Done:** `ls` shows status (`missing` when Tart lost it), workspace and
  image, and marks VMs made from an older base; `stop` flushes the guest's
  disk first; `rm` takes several names, refuses any not in the state file
  before touching one, and removes the staging folder and log; `update`
  rebuilds the base VM only when the image or provisioning changed. Fake
  Tart tests: foreign VMs left alone, ls/stop/rm, update with a new
  `SBX_MACOS_IMAGE` (the old VM stays, marked `(older base)`). On the real
  Mac: `ls` listed the two VMs, `rm sbx-macos-third` removed one, `update`
  said the base VM is up to date.
- [x] Docs: a "macOS VMs" guide on the website (what it is, what it isn't
  compared with sbx sandboxes, the two-VM limit, disk use, the open
  network until Phase 4), the CLI reference, README and SKILL.md.
  **Done:** `guides/macos-vms.md` (in the sidebar after the secrets
  guide), `run macos` and `macos` in the CLI reference with `TART_BIN` and
  `SBX_MACOS_IMAGE`, a README section, a SKILL.md section, AGENTS.md's
  design-doc list. `check-docs.mjs` now reads `run macos`'s flags from
  `cli/src/macos/mod.rs` and the `macos` subcommands, and `website.yml`
  runs when that file changes.

### Phase 4: the host proxy and default-deny network (MV16)

- [x] `sbx-tools macos proxy`: started on demand by `run macos`, one per
  host, listening only on the bridge gateway address; CONNECT tunnels by
  host name against the policy; logs host, method and status only.
  **Done, one per VM instead of one per host:** each VM has its own bridge
  and gateway, new on every boot (P7), so `run macos` starts
  `sbx-tools macos proxy NAME` (hidden, `cli/src/macos/proxy.rs`, std
  threads only) bound to that VM's gateway, port 3128, answering only
  that VM's address; it ends when the VM stops or its gateway goes. It
  tunnels `CONNECT`, forwards plain HTTP (OCSP and CRLs are HTTP), answers
  403 with the `policy allow` command for anything else, and logs time,
  method, host, port and verdict to `~/.cache/sbx-tools/macos/NAME.proxy.log`.
- [x] VMs start with `--net-softnet-block=0.0.0.0/0`; provisioning sets
  the guest's system proxy and the proxy variables.
  **Done** with `--net-softnet-allow=out proto tcp @host port 3128,out
  proto udp @host port 53` (P7: nothing else on the host answers). The
  system proxy (`networksetup`, every enabled service, bypassing
  `localhost` and `*.local`) and `HTTP(S)_PROXY`/`NO_PROXY` in
  `~/.sbx-tools/env.zsh` are set on every attach, not at provisioning: the
  gateway changes on every boot. The base VM is still provisioned with
  open access (sbx-tools' own script, downloading mise). A VM booted by an
  older sbx-tools is named on attach with how to restart it.
- [x] `sbx-tools macos policy ls|allow|rm`; defaults from `shared/policy/`
  plus mise's and Apple's download hosts.
  **Done:** `macos/policy.txt` (Apple, mise and GitHub releases with the
  sigstore TUF host mise's attestation check needs, npm, PyPI, Homebrew,
  the agents' own services) plus `shared/policy/*.txt`, both embedded by
  `scripts/sync-shared`; the user's changes in
  `~/.config/sbx-tools/macos/policy.txt` (`HOST[:PORT]` adds,
  `-HOST[:PORT]` takes a default out), read on every connection. Fake Tart
  tests: allow/rm of own and default rules; a VM's proxy refusing then
  allowing a host, refusing `CONNECT example.com`, never logging an
  `Authorization` value, and ending with its VM.
- [x] Check: a host not on the list fails from the guest (with and
  without the proxy variables); `mise` installs and `xcodebuild` builds
  still work.
  **Result** (VM `sbx-macos-my-app`, restarted under the policy): without
  the proxy variables `curl https://example.com` and even
  `https://github.com` time out (Softnet drops them); with them,
  example.com gets the proxy's 403 and github.com 200; URLSession (system
  proxy) loses the connection to example.org and gets 200 from
  github.com. `mise x yq@4.55.1` installed through the proxy in 5 s, and
  `xcodebuild build` of a package depending on `apple/swift-argument-parser`
  fetched it from GitHub and succeeded. Boot time depends on the host: 17
  to 23 s on an idle Mac (P1), 1 to 2.5 minutes with a load average near
  50, where the guest agent's user half started about a minute after the
  login session; the boot timeout is now 10 minutes.

### Phase 5: App Store Connect key swap (MV11 to MV13)

- [x] CA with name constraints, created once per host; certificate
  installed by provisioning, private key in a host-only folder (mode 600).
  Result: `cli/src/macos/asc.rs` makes a P-256 CA in
  `~/.config/sbx-tools/macos/` (`ca-key.pem` mode 600) that may sign only
  for `appstoreconnect.apple.com` and `contentdelivery.itunes.apple.com`
  and names under them. Provisioning trusts it in the System keychain; the
  CA is part of the provisioning ID, so a new CA rebuilds the base VM. In
  a VM, `security verify-cert -p basic` accepts a leaf it signed for
  `api.appstoreconnect.apple.com` and rejects one for `example.com`
  (`CSSMERR_TP_INVALID_CERTIFICATE`).
- [x] `macos secret set-asc|ls|rm`; the per-VM placeholder; `ASC_*`
  variables at VM creation; the `xcodebuild` wrapper.
  Result: `set-asc` takes `--key-id`, `--issuer-id`, `--key-type` and one
  of `--ref`, `--command`, `--file`, reads the key once to check it, and
  stores only IDs and source in `secrets.toml` (mode 600). On each attach
  a VM without a placeholder for the stored key ID gets one: a new P-256
  key at `~/.sbx-tools/asc/AuthKey_<ID>.p8`, and `~/.sbx-tools/asc.zsh`
  (sourced by `env.zsh`) with `ASC_KEY_ID`, `ASC_ISSUER_ID`,
  `ASC_PRIVATE_KEY_PATH` and `ASC_BEARER_TOKEN` (a JWT the placeholder
  signed, ten-year `exp` for P14). The state file keeps its public key and
  the token's SHA-256. After `secret rm` the next attach removes both. A
  VM from a base without the CA gets no placeholder and a note saying to
  `rm` it. `~/.local/bin/xcodebuild` adds the three key flags when
  `-allowProvisioningUpdates` is given without `-authenticationKeyPath`.
- [x] The swap in the proxy, for the hosts P8 found; refusal (403 with
  one line in the log) for a token from another VM or signed by another
  key.
  Result: on `CONNECT` to the three P8 hosts, with a key stored and a
  placeholder for the VM, the proxy serves TLS with a leaf from the CA
  (ALPN `http/1.1`), reads one request and decides: the placeholder token
  gets standard claims; a JWT under the key ID that the VM's placeholder
  signed, with `aud` `appstoreconnect-v1` and an `exp` at most 20 minutes
  ahead, keeps its claims; both are re-signed with the real key (read
  with `op read`, the command or the file; cached in memory five
  minutes). A token under the key ID signed by anything else, or with bad
  claims, gets a 403 and one `SWAP … refused: REASON` line; a token for
  another key ID, or no token, goes through unchanged (MV13). The request
  goes upstream over rustls with the public roots and `Connection:
  close`; `Expect: 100-continue` is answered by the proxy. Logs carry
  method, host, path and verdict, never a token. The proxy reads the key
  with the environment of the `sbx run macos` that started it: a
  service-account `op` needs `OP_SERVICE_ACCOUNT_TOKEN` there (seen in
  the test run, where the proxy started without it and logged `op`'s
  error and a refusal).
- [x] Tests: unit tests for JWT checks and re-signing (a test key, never
  a real one); an end-to-end check with a throwaway Developer-role key:
  `asc apps list`, `xcodebuild -allowProvisioningUpdates` on a sample
  project, `notarytool history`. `grep -r` of the VM's disk finds no real
  key.
  Result: seven unit tests in `asc.rs` (ES256 sign and verify, every
  `decide` case, individual keys, `.p8` parsing, hosts, state round trip,
  chunked bodies) and three in `tests/sbx-tools-macos.test.sh` (secret
  storage; placeholder, CA, a 403 through the real TLS path, cleanup
  after `secret rm`; a VM from an older base). End to end (2026-12-17,
  throwaway team key, from a new base VM): `asc apps list` listed the
  team's apps; `xcrun notarytool history` with the placeholder key read
  the team's submissions; `xcodebuild -allowProvisioningUpdates` on a
  new iOS app (no flags given) went through the wrapper, created an
  "Apple Development: Created via API" certificate in the VM and built
  (`listTeams`, `certificates`, `bundleIds`, `profiles` all swapped);
  a forged token under the key ID got the 403. A byte scan of the
  stopped VM's whole 140 GB disk image found no part of the real key
  (three base64 chunks past the standard PKCS#8 header, and 20 bytes of
  the DER). The certificate was revoked afterwards. Each VM makes its own
  development certificate this way (Phase 6 documents revoking them).

### Phase 6: signing and Apple ID, opt-in (MV14)

- [x] `--with-signing` importing a `.p12` from a `--ref` or `--file` into
  the VM's login keychain, with a warning.
  Result: one flag, `sbx run macos --with-signing P12`, where `P12` is an
  `op://` reference (read with `op read`) or a path; the password comes
  from `SBX_TOOLS_P12_PASSWORD` or a no-echo prompt on the terminal.
  Password and `.p12` (base64) reach the VM on stdin, never in arguments;
  a script unlocks the login keychain with the VM's admin password,
  `security import`s with `-T` for `codesign`, `productsign`,
  `productbuild` and `security`, sets the key partition list (so
  `codesign` signs from `tart exec` with no prompt) and deletes the file.
  The warning names the new identities. Tested in a VM: a self-signed
  code signing identity imported, `codesign -s "sbx probe signing"` signed
  a binary (`Authority=sbx probe signing`), a second import of the same
  `.p12` succeeds, a wrong password stops with `MAC verification failed`
  and "could not import the .p12 (wrong password?)".
- [x] `sbx-tools macos gui NAME`: screen sharing for manual Apple ID
  sign-in.
  Result: Softnet's default deny keeps the host off the VM's own Screen
  Sharing (port 5900 closed from the host), so `gui` restarts the VM with
  `--vnc-experimental` (Virtualization.framework's VNC server on the
  host's loopback, with a one-off password), waits for the `vnc://` URL
  in the VM's log, reconnects the proxy and runs the attach setup (the
  gateway changes), then `open`s the URL in Screen Sharing. Tested: the
  server answered `RFB 003.008`, a capture showed the auto-logged-in
  desktop, and `asc apps list` still went through the swap. The VM keeps
  the screen until it stops; the next start is headless.
- [x] Docs: per-VM development certificates and how to revoke them in the
  Apple Developer site.
  Result: the guide's "Signing" and "Screen" sections (per-VM "Created
  via API" certificates, `asc certificates revoke` or the Developer site,
  cloud-managed distribution needing the Admin role, the `--with-signing`
  risk), the CLI reference for `macos gui` and `--with-signing`, the
  README and the agent skill.

## Edge and failure cases

- **Not enough disk for the pull:** Tart prunes its own cache (F4); if
  the pull still fails, stop with Tart's error and the size needed. Never
  delete a user's VMs to make room.
- **Golden VM out of date** (new pin, new provisioning version): new VMs
  wait for the rebuild; existing VMs keep running on their base, and `ls`
  marks them.
- **Workspace already used by a VM that is stopped:** start it again, as
  `sbx run` does with a stopped sandbox.
- **The host locks or sleeps:** VMs pause with the host; F11 only matters
  on headless hosts.
- **Tart VM with an `sbx-macos-` name the user made:** not in the state
  file, so `ls` doesn't list it and `rm` refuses it.
- **Two VMs installing the same tool:** no conflict while installs are
  per VM (MV8).
- **The key rotated on the host:** the next swap reads the reference
  again; no VM change needed.

## Risks

- **Certificate pinning (P8).** If Xcode pins its developer hosts, the
  swap doesn't work for Xcode and the only path is a real key in the VM
  (opt-in). `asc` and `notarytool` may still work through the swap.
- **The open network before Phase 4.** Phases 1 to 3 ship a VM with open
  internet access. The banner and the guide say so; the user's choice to
  use it.
- **Disk.** About 70 GB to pull, plus each VM's changes and per-VM tool
  installs (F13). The guide gives the numbers.
- **Tart and its licence.** A source-available licence (F2) and a new
  maintainer. sbx-tools depends on the CLI's interface only (`clone`,
  `run`, `exec`, `ip`, `list`, `stop`, `delete`), so switching runtimes
  later touches one module.
- **Image trust.** Cirrus Labs builds the images; sbx-tools pins a digest
  and the user can point `SBX_MACOS_IMAGE` at their own build from
  Cirrus's Packer templates.
- **Apple's terms.** macOS VMs are allowed on Apple hardware, at most two
  at once (F3). Redistributing Xcode images is Cirrus Labs' arrangement;
  sbx-tools publishes no macOS or Xcode image.

## Open questions

1. kiro, devin and droid aren't in the mise registry (F14): an `http:`
   entry per vendor download URL (checksummed where possible), a small
   wrapper that runs the vendor's install script on first use, or leave
   them out on macOS?
2. Delegation (D11): should `delegate` be able to send a task to a macOS
   VM (`tart exec`) from a Linux sandbox, for example "build and test the
   iOS app"? That needs the MCP gateway's 50-second rule and the two-VM
   limit worked out.
3. Pin the agents' versions in `agents.mise.toml` (as D7 does for the
   templates) or keep `latest` (as the kit's extras do)?

## References

Checked 2026-12-17.

- Tart: <https://tart.run>, repo <https://github.com/openai/tart> (quick
  start: `--dir`; FAQ: Softnet, headless keychain; license post with the
  2026 note; Orchard post: the two-VM limit), read through Context7.
  Local help: `tart run|clone|exec|pull --help` (Tart 2.43.0).
- Softnet: <https://github.com/cirruslabs/softnet>, and `tart run --help`.
- Cirrus Labs images: <https://github.com/cirruslabs/macos-image-templates>
  (variants, base contents), GHCR manifests and tags for
  `cirruslabs/macos-tahoe-xcode` and `macos-tahoe-base`.
- FSL-1.1-ALv2: <https://spdx.org/licenses/FSL-1.1-ALv2.html>,
  <https://fsl.software>.
- Docker Sandboxes: <https://docs.docker.com/ai/sandboxes/>, "Why MicroVMs:
  The Architecture Behind Docker Sandboxes" (docker.com blog); `sbx create
  --help` (v0.56.0).
- mise: lazy tools <https://mise.jdx.dev/dev-tools/shims.html#lazy-tools>,
  GitHub backend options (`bin`, per-platform `asset_pattern`)
  <https://mise.jdx.dev/dev-tools/backends/github.html>; `mise registry`
  (2026.12.3).
- App Store Connect CLI: <https://asccli.sh>,
  <https://github.com/rorkai/App-Store-Connect-CLI> (release assets);
  `asc auth --help`.
- Apple: `xcodebuild -help` (Xcode 27.3); App Store Connect API, "Generating
  tokens for API requests"; `xcrun notarytool --help`.
- This repo: [secrets.md](secrets.md), [config-sync.md](config-sync.md),
  [kits/mise.md](kits/mise.md), [image-size.md](image-size.md), plan D6,
  D7, D9, D11, D13.
