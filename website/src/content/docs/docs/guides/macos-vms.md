---
title: macOS VMs
description: sbx run macos opens a shell in a macOS VM with Xcode, your agents and your host config, on a Mac with Apple silicon.
---

sbx can't run macOS: its sandboxes are Linux. For Apple-platform work
(Xcode builds, simulators, `xcodebuild`, `notarytool`, `asc`) sbx-tools
runs a macOS VM with [Tart](https://tart.run) instead, and makes it as
close to an sbx sandbox as Tart allows.

```console
$ cd ~/dev/my-app
$ sbx run macos
sbx-tools: first run: pulling macos-tahoe-xcode:27.2 (about 70 GB, once) and setting up the base VM
sbx-tools: created VM sbx-macos-my-app from the base VM (0 s)
admin@sbx-macos-my-app my-app % claude
```

You land in a zsh in the VM, in your project, mounted read-write at the
same path as on the host. Type any agent's name, or `asc`, and it
installs itself the first time.

## What you need

- **A Mac with Apple silicon.** Tart runs only there. On Linux or an
  Intel Mac, `sbx run macos` stops with one line saying so.
- **Tart**: `brew install cirruslabs/cli/tart`, or `mise use -g tart`.
  sbx-tools calls your own `tart` (`TART_BIN` names another one) and ships
  none of it. Tart's license (FSL-1.1-ALv2) allows any use but a product
  that competes with Tart.
- **Softnet, setuid root.** It keeps each VM off your network. Download
  it from [the releases](https://github.com/openai/softnet/releases), check
  its SHA-256 against the release's checksums file, then install it once:

  ```console
  $ sudo install -d -m 755 /usr/local/bin
  $ sudo install -o root -g wheel -m 4755 softnet /usr/local/bin/softnet
  ```

- **Disk.** The image takes about 78 GB in Tart's cache, pulled once.
  Each VM is a copy-on-write clone: it costs nothing when made and grows
  with what you do in it (about 3 GB after the first boot, plus about
  2 GB for six agents).

## What you get

| | sbx sandbox | macOS VM |
| --- | --- | --- |
| Start | `sbx run AGENT` | `sbx run macos`, a shell; start agents from it |
| Workspace | Mounted at its host path | Mounted at its host path (`PATH[:TARGET][:ro]` as for `run`) |
| Tools | Kits (mise, omp, agy) | Xcode 27.2, Homebrew, and mise: agents install on first use |
| Your config | Skills, subagents, MCP servers, scrubbed | The same, for every agent the VM installs |
| Network | sbx's proxy, by domain | A proxy on your Mac, by domain; your LAN, other VMs and the rest of the host are off limits |
| API keys | [Custom secrets](/docs/guides/secrets/) | Not yet |
| How many | As many as your machine runs | **Two** macOS VMs at once (Apple's licence) |
| Manage | `sbx ls`, `sbx stop`, `sbx rm` | `sbx-tools macos ls`, `stop`, `rm` |

The VM is a full virtual machine, so it separates the agent from your
host as well as a sandbox does: only the workspace is shared read-write;
no keychain, `~/.ssh`, `~/Library` or agent home folder of yours goes in.
Its network is closed but for one door: a proxy sbx-tools runs on your
Mac for that VM, which lets through only the hosts in the [network
policy](#network). A prompt-injected agent can still use everything the
policy allows (the workspace, your synced config, allowed hosts).
sbx-tools makes no security promise for these VMs, as for sbx.

## How it works

The first `sbx run macos` pulls Cirrus Labs' macOS Tahoe image with Xcode,
pinned by digest, once. It clones it into a base VM,
`sbx-tools-macos-golden`, and sets it up: mise and the agent list, Remote
Login (SSH) off, and a new random password for `admin`, kept only in the
VM. Every project gets its own copy of the base VM, `sbx-macos-<folder>`,
which keeps running after you leave its shell, as a sandbox does. Running
`sbx run macos` in the same folder again attaches to it in seconds.

Agents come from mise, installed lazily into each VM: `claude`, `codex`,
`copilot`, `cursor-agent`, `opencode`, `agy`, `omp`, `docker-agent` and
`asc`, plus `node`, `python` and `uv` for MCP servers. Each installs the
first time you type its name (5 to 15 seconds). The list is
`~/.config/mise/conf.d/sbx-agents.toml` in the VM; edit it there, and run
`mise upgrade` for newer releases. mise waits about a day before it takes
a new release; set `minimum_release_age` in the VM to change that. kiro,
devin and droid aren't there: mise has no entry for them.

Your host config for every agent the VM installs is staged on each run,
with the same allowlist and secret scrubbing as for sandboxes ([Config
sync](/docs/guides/config-sync/)), shared into the VM read-only and
copied into its home. `--sync`, `--no-sync` and `--with-credentials` work
as for `run`. The copy is skipped when nothing changed since the last
one; the first one takes a while for a large skills collection.

## Network

Each VM starts with Softnet's default deny: it can't reach the internet,
your LAN, other VMs, or any service on your Mac but two: DNS, and a proxy
sbx-tools starts for that VM (`sbx-tools macos proxy`, on the VM's own
gateway address, port 3128). The VM's system proxy and its
`HTTPS_PROXY`/`HTTP_PROXY` variables point there, so Xcode, Swift
packages, mise, git, curl and the agents go through it. The proxy lets a
request through only to a host in the policy, and logs host, method and
verdict (`~/.cache/sbx-tools/macos/NAME.proxy.log`), never headers or
bodies.

```console
admin@sbx-macos-my-app my-app % curl -s https://example.com
sbx-tools: example.com:443 is not in this VM's network policy. On the host: sbx-tools macos policy allow example.com
```

The default policy has Apple's developer and download hosts, GitHub and
its release downloads, mise, npm and PyPI, Homebrew, the model providers
the agents use and the agents' own services. Add a host on your Mac; it
applies at once to every VM:

```console
$ sbx-tools macos policy allow api.example.com
$ sbx-tools macos policy ls
```

DNS lookups still go out, a known and small leak. A VM started by
sbx-tools before 1.31.0 has open internet access until you stop it and
run `sbx run macos` again.

## App Store Connect

`asc`, `xcodebuild -allowProvisioningUpdates` and `xcrun notarytool` sign
in with an App Store Connect API key. Your `.p8` key stays on your Mac:
tell sbx-tools where to read it, once.

```console
$ sbx-tools macos secret set-asc --key-id 2X9R4HXF34 --issuer-id 57246542-96fe-1a63-e053-0824d011072a \
    --ref 'op://Private/App Store Connect/AuthKey_2X9R4HXF34.p8'
```

`--ref` reads it with your 1Password CLI (`op read`), `--command PATH`
runs a program that prints it, `--file PATH` reads a file. sbx-tools
stores the IDs and where to read the key
(`~/.config/sbx-tools/macos/secrets.toml`), never the key, and reads it
when a token needs signing, at most every five minutes. Use `--key-type
individual` (and no `--issuer-id`) for an individual key. The VM's proxy
runs `op` (or your command) with the environment of the `sbx run macos`
that started it: with a 1Password service account, have
`OP_SERVICE_ACCOUNT_TOKEN` set there.

Every VM you attach to then gets a placeholder of its own: a new key under
your key's ID in `~/.sbx-tools/asc/AuthKey_ID.p8`, and `ASC_KEY_ID`,
`ASC_ISSUER_ID`, `ASC_PRIVATE_KEY_PATH` and `ASC_BEARER_TOKEN` set to
match. Tools in the VM sign their tokens with the placeholder; the VM's
proxy decrypts App Store Connect's hosts, and sends a token with the same
claims signed by your real key instead. A token under your key's ID that
this VM's placeholder didn't sign (another VM's, say) gets a 403 and a
line in the proxy log; a token for another key passes through unchanged.
The placeholder is useless outside that VM.

```console
admin@sbx-macos-my-app my-app % asc apps list
admin@sbx-macos-my-app my-app % xcodebuild -scheme App -destination generic/platform=iOS -allowProvisioningUpdates
admin@sbx-macos-my-app my-app % xcrun notarytool history --key "$ASC_PRIVATE_KEY_PATH" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID"
```

`xcodebuild` adds the key flags itself when `-allowProvisioningUpdates`
is given without them; `notarytool` needs them passed, as above.

To decrypt those hosts the proxy has its own certificate authority, made
on your Mac (`~/.config/sbx-tools/macos/ca.pem`, its key next to it, only
readable by you) and trusted in the base VM. Its certificate may only sign
for `appstoreconnect.apple.com` and `contentdelivery.itunes.apple.com`, so
even a stolen key can't pose as any other site. Other traffic is
tunnelled, never decrypted.

```console
$ sbx-tools macos secret ls
asc  key 2X9R4HXF34  issuer 57246542-96fe-1a63-e053-0824d011072a  team  ref op://Private/App Store Connect/AuthKey_2X9R4HXF34.p8
$ sbx-tools macos secret rm asc
```

After `secret rm`, the proxy has nothing to sign with, and the next
attach takes the placeholder out of the VM. A VM made from a base VM
older than 1.32.0 doesn't trust the proxy's CA: `sbx-tools macos rm` it
and run again.

## Signing

Simulator builds and tests need no signing. For a device build,
`xcodebuild -allowProvisioningUpdates` signs in with your App Store
Connect key (above) and makes what it needs: profiles, app IDs, and an
"Apple Development: Created via API" certificate whose private key stays
in that VM's keychain. Each VM makes its own, once. A VM you remove takes
its key with it, so revoke its certificate on your Mac:

```console
$ asc certificates list                       # "Created via API" ones are the VMs'
$ asc certificates revoke --id CERT_ID --confirm
```

or in the Apple Developer site, under Certificates, IDs & Profiles.
Distribution signing uses Apple's cloud-managed certificates, which need a
key with the Admin role.

To sign with an identity you already have, pass its `.p12`:

```console
$ SBX_TOOLS_P12_PASSWORD=... sbx run macos --with-signing 'op://Private/Apple Development/cert.p12'
sbx-tools: WARNING: sbx-macos-my-app's keychain now holds the private key of Apple Development: Jane Appleseed (ABCDE12345): anything running in that VM can sign as it, until sbx-tools macos rm sbx-macos-my-app
```

This copies the private key into the VM, which the App Store Connect key
never does: anything in the VM, a misled agent included, can sign as you
until you remove the VM. Without `SBX_TOOLS_P12_PASSWORD`, sbx-tools asks
for the password.

## Screen

VMs run without a screen. To do something only a person can, like
signing in to Xcode with an Apple ID (Xcode > Settings > Accounts):

```console
$ sbx-tools macos gui sbx-macos-my-app
sbx-tools: restarting sbx-macos-my-app with a screen (shells open in it end; run sbx run macos again)
sbx-tools: sbx-macos-my-app's screen is open in Screen Sharing: vnc://:...@127.0.0.1:59234 (this Mac only). ...
```

The VM restarts with a screen that only this Mac can reach, and keeps it
until it stops. sbx-tools never signs in to an Apple ID for you.

## Two VMs at most

macOS lets a Mac run two macOS VMs at once, and other apps' VMs (UTM,
Parallels) count. With two running, `sbx run macos` stops before it makes
anything and names them:

```console
$ sbx run macos
sbx-tools: two macOS VMs are running (sbx-macos-app, sbx-macos-api), and macOS allows two at once. Stop one first: sbx-tools macos stop NAME (or tart stop NAME for a VM sbx-tools didn't make)
$ sbx-tools macos stop sbx-macos-api
```

## Manage VMs

```console
$ sbx-tools macos ls
NAME              STATUS   WORKSPACE      IMAGE
sbx-macos-my-app  running  ~/dev/my-app   macos-tahoe-xcode@sha256:f8315a2f627d
$ sbx-tools macos stop sbx-macos-my-app
$ sbx-tools macos rm sbx-macos-my-app     # the VM and its staged config
$ sbx-tools macos update                  # rebuild the base VM after an upgrade
```

These commands only touch VMs sbx-tools made (it keeps a list in
`~/.cache/sbx-tools/macos/vms.json`). A Tart VM you made yourself is never
listed, stopped or removed, even with an `sbx-macos-` name; `sbx run
macos` refuses to use one.

A new sbx-tools release can pin a newer image or change the setup; the
next `sbx run macos` or `sbx-tools macos update` rebuilds the base VM.
VMs made before keep the base they were made from, and `ls` marks them
`(older base)`; `rm` one and run again for the new base.

## Good to know

- **File watchers.** Changes you make in the VM reach watchers in the VM
  and on the host. Changes you make on the host don't reach watchers in
  the VM: restart a dev server there after editing on the host.
- **Speed.** The workspace is shared over virtiofs: `git status` is about
  four times slower than on a VM-local copy, an `xcodebuild` build about
  1.6 times. DerivedData stays in the VM.
- **No window.** VMs run headless, with no clipboard; `sbx-tools macos
  gui` gives one a screen.
- **Logs.** Each VM's Tart output is in `~/.cache/sbx-tools/macos/NAME.log`.
