---
title: The Rex kit
description: Open a sandbox in Rex, with your agent in every new tab.
---

## What the sandbox can do to your Mac

The `rex` kit makes a sandbox a host you can open in
[Rex](https://www.superlogical.com/rex/docs), a terminal app for the Mac.
Read this section before you connect: the Rex app on your Mac then talks to a
server that the agent in the sandbox controls.

- **It can list your SSH keys.** sbx passes your Mac's SSH agent into
  `claude` and `codex` sandboxes, with or without this kit. Code there can
  list the keys without asking you. sbx describes the setting behind this as
  letting sandboxes list keys and sign with them; we tested listing, not
  signing. `omp`, `agy` and `shell` sandboxes had no access to it, and we didn't
  check the other agents. To turn it off for every sandbox:

  ```console
  $ sbx settings set ssh.agentForwardingEnabled false
  ```

  sbx then blocks new connections to the SSH agent. Connections that are
  already open stay open.
- **Keep Remote Control off in Rex** while you're connected to a sandbox. It's
  in Settings > General > Client Info, and off by default. When it's on, the
  app accepts actions from other programs, and the sandbox is one of them. Rex's
  list of actions includes setting the command a new local terminal runs, and
  opening a session: together they look like a way to run a command on your
  Mac. We tested nothing with Remote Control on. With it off, Rex for Mac
  refused every link, file and action we tried from the sandbox, but still
  showed it the list of actions.
- **The kit's device policy does nothing yet.** The kit ships a policy file
  meant to turn off other ways to reach the Rex server in the sandbox. Rex
  1.0.1, the version the kit installs, ignores that file.
- **Copy and paste between the sandbox and your Mac wasn't tested**, in either
  direction. Don't assume that the sandbox can't read your clipboard.

This is what we saw with sbx 0.57.0 and Rex for Mac 1.0.2, not a guarantee.
The kit tells tools in the sandbox not to send links to your Mac, but the agent
can undo that. sbx-tools never adds the kit by itself.

## What you get

- **An agent in each new tab.** It starts in your project folder. Quit it and
  you're in a shell in the same tab.
- **A shell in each split**, in the project folder too, for tests or `git`.
- **A sandbox that keeps running** when you close Rex, with its tabs and
  agents, until you run `sbx stop`. It uses memory until then.

Agents start for you in these sandboxes, with permission prompts off, as when
you start them with `sbx run`:

| Sandbox | What a new tab runs |
| --- | --- |
| `claude` | `claude --dangerously-skip-permissions` |
| `codex` | `codex --dangerously-bypass-approvals-and-sandbox` |
| `omp` | `sbx-launch omp` |
| `agy` | `sbx-launch agy` |
| Any other | A shell: type the agent's name |

## Set up once

You need Rex on your Mac. Let `ssh` reach your sandboxes by name:

```console
$ sbx setup ssh
```

This adds an include to `~/.ssh/config`, so `ssh NAME.sbx` connects to the
sandbox `NAME`. [`sbx-tools setup`](/docs/install/#what-setup-does) already
lets sbx use this project's kits.

Its shell hook also sends `sbx run AGENT` through sbx-tools, which adds the
mise kit and knows `omp` and `agy`. The commands below assume the hook. Without
it, write `sbx-tools run` in place of `sbx run`.

## Open a project in Rex

1. Create the sandbox with the kit:

   ```console
   $ cd ~/dev/my-project
   $ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
   ```

2. Find the sandbox's name with `sbx ls`. Capitals and some characters in the
   folder's name change: a folder called `My_App` gives `claude-my-app`.

3. In Rex, open the command palette, choose **Add Remote Host…** and enter
   `ssh://claude-my-project.sbx`. Or add the host with the `rex` command on
   your Mac, then open it in Rex:

   ```console
   $ rex hosts add my-project ssh://claude-my-project.sbx
   ```

   `rex -S my-project new` starts a session there from the command line. It
   prints the session's ID and opens no window.

4. Quit the agent in the first terminal if you don't need it. It's separate
   from the agents in your Rex tabs, and the sandbox keeps running.

To come back to the first terminal's chat later, run `sbx run claude` without
`--kit`. With plain sbx, `--kit` fails on a sandbox that already exists.

## Examples

### Day to day

| I want to | Do this |
| --- | --- |
| Start another agent on the same files | Open a new tab |
| Run tests beside the agent | Split the tab |
| Stop the sandbox | `sbx stop claude-my-project` |
| Start it again | Connect to it in Rex |
| Remove it from Rex and sbx | The commands below |

```console
$ rex hosts remove my-project
$ sbx stop claude-my-project
$ sbx rm claude-my-project
```

Stop the sandbox first: `sbx rm` refuses one that is running, and this kit keeps
it running. `sbx rm` then asks you to confirm, because it can't be undone.

### Use another agent

```console
$ sbx run omp --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

The host in Rex is then `ssh://omp-my-project.sbx`. sbx itself doesn't know the
name `omp`, so this needs [sbx-tools](#set-up-once). With plain sbx, give the
template's full reference:

```console
$ sbx run ghcr.io/ricardodantas/sbx-tools/omp:1 --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

That sandbox has no mise kit. If you want it, add
`--kit ghcr.io/ricardodantas/sbx-tools/mise:1` too.

### Open shells only

```console
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1 --kit-arg rex.autostart=false
```

New tabs open a shell in the project, and you start the agent yourself.

### Add it for everyone on a project

```console
$ sbx-tools init --agent claude --kit mise --kit rex --yes
$ sbx env run
```

The first command writes the kit into the project's `sbxenv.yaml`. The second
shows a plan and asks you to approve it. Name `mise` too, because
`--kit` replaces the default. Tell the others about the
[risks above](#what-the-sandbox-can-do-to-your-mac) before they start it. See
[Projects](/docs/guides/projects/).

### Add it to a sandbox you already have

sbx adds kits when it creates a sandbox, so make the sandbox again. This
deletes what is inside it, chat history included. Your project folder stays.

```console
$ sbx stop claude-my-project
$ sbx rm claude-my-project
$ sbx run claude --kit ghcr.io/ricardodantas/sbx-tools/rex:1
```

### Watch a delegated run

The kit doesn't show tasks that an agent [hands to another
agent](/docs/guides/delegation/). Each run writes a log on your Mac, which you
can follow in any terminal, a local Rex tab included:

```console
$ tail -f ~/.cache/sbx-tools/delegations/dlg-omp-my-project.log
```

This replaces the panes that `--rex` opened before sbx-tools 1.34.0. See
[Follow a run on the host](/docs/guides/delegation/#follow-a-run-on-the-host).

## Options

| Option | Use it when | Without it |
| --- | --- | --- |
| `--kit ghcr.io/ricardodantas/sbx-tools/rex:1` | You want to open the new sandbox in Rex | No sandbox gets the kit |
| `--kit-arg rex.autostart=false` | You want shells only | The first terminal of each tab starts the agent |
| `--kit rex` (on `sbx-tools init`) | The project's `sbxenv.yaml` should have the kit | The file has the mise kit only |
| `SBX_REX_KIT=REF` (on `sbx-tools init`) | `--kit rex` should write another reference, such as a pinned version | `ghcr.io/ricardodantas/sbx-tools/rex:1` |

The kit options apply when the sandbox is created. To stay on one release, use
its full version, such as `rex:1.0.0`. The
[releases page](/docs/project/releases/) explains the image tags.

## Limits

- **Stopping ends your sessions.** After `sbx stop`, connecting starts the
  sandbox again. Rex brings back the tabs and splits with new shells, and the
  first terminal of each tab starts a new agent, even in a tab where you had
  quit it. Close the tabs you don't need, or the agents add up. The old chats
  aren't resumed.
- **Other agents can't ask questions in a Rex tab.** They only reach chats
  opened with `sbx run AGENT` ([how that
  works](/docs/guides/delegation/#follow-it-in-a-chat)). Open the chat that way
  when you want that.
- **Connecting in Rex doesn't copy your host config again.** `sbx run AGENT`
  does.
- **Not tested:** Rex for iOS, and sandboxes on x86-64 machines.

## When Rex can't connect

Check each step, in this order:

```console
$ sbx ls
$ ssh claude-my-project.sbx whoami
$ sbx exec claude-my-project /home/agent/.local/bin/rex version
```

1. `sbx ls` lists the sandbox. If it doesn't, the name in Rex is wrong or the
   sandbox is gone. A stopped sandbox is fine: connecting starts it.
2. `ssh` prints `agent`. If it can't find the host, run `sbx setup ssh` again.
3. `rex version` prints a version. If the file is missing, the sandbox was
   probably made without the kit:
   [make it again](#add-it-to-a-sandbox-you-already-have).

Other problems:

- **`sbx run` fails while it creates the sandbox.** The kit downloads Rex at
  that point and stops if the download or its checksum fails. The sandbox needs
  `blob.superlogical.com` and `dl.superlogical.com` on port 443, which the kit
  allows; a proxy or firewall on your network can still block them.
- **`sbx run` says the sandbox already exists.** Leave out `--kit`. If the
  sandbox was made without the kit,
  [make it again](#add-it-to-a-sandbox-you-already-have).
- **`"omp" is not an existing sandbox, known agent…`.** Plain sbx got the command. See
  [Use another agent](#use-another-agent).
- **sbx refuses the kit's source.** Run `sbx-tools setup`.
- **A new tab opens a shell, not the agent.** Check that the sandbox is in the
  [table above](#what-you-get) and that it was made without
  `rex.autostart=false`. If the tab says that Rex didn't say which pane it is,
  type the agent's name.
- **"Rex.app is not accepting actions"** in the sandbox means that Remote
  Control is off. Leave it off.

## Rex and the kit's licence

Rex is a commercial app made by [Superlogical](https://www.superlogical.com/).
The kit doesn't contain it: each new sandbox downloads one pinned version from
Superlogical and checks its SHA-256.

The kit is adapted from
[`dirien/rex-sandbox-kit`](https://github.com/dirien/rex-sandbox-kit) by Engin
Diri, under the MIT licence. How it's built is in the repo's
[kit doc](https://github.com/ricardodantas/sbx-tools/blob/main/docs/kits/rex.md).
