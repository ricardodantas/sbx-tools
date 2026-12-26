---
title: Projects and sbxenv.yaml
sidebar:
  label: Projects
description: Save a project's agent and kits in sbxenv.yaml, then start it anywhere.
---

`sbx-tools init` writes an
[environment file](https://docs.docker.com/ai/sandboxes/configuration/environment-files/)
for the project, so anyone can start the same sandbox with `sbx env run`.
Run it with no flags to pick the agent and kits, or pass them:

```console
$ sbx-tools init --agent omp --kit mise --yes
$ sbx env run
```

Use a file when the project should always start the same way, or when
other people start it too. For your own sandboxes, `sbx run AGENT` needs
no file.

| Option | Use it when | Without it |
| --- | --- | --- |
| `--agent AGENT` | Always with `--yes`: `omp`, `agy`, or one of sbx's agents such as `claude` (kits only; see [What the file does](#what-the-file-does)) | You pick from a list; with `--yes` or no terminal, `init` stops and asks for it |
| `--kit KIT` | You want a kit other than mise, or more than one. Repeat it; `mise` and `rex` are short for [the mise kit](/docs/guides/mise-kit/) and [the Rex kit](/docs/guides/rex-kit/) | The mise kit only |
| `--no-kits` | The project needs no kits (can't be combined with `--kit`) | The mise kit |
| `--name NAME` | Everyone should get the same sandbox name | No `name:` in the file; `sbx env run` uses `<agent>-<folder>` |
| `-y`, `--yes` | Scripts, agents, or when you already passed every flag | It asks for each choice in a terminal |
| `--force` | You are replacing a file you wrote earlier | It stops if the file exists (or asks, in a terminal) |
| `-o`, `--output FILE` | You want a second file next to `sbxenv.yaml` | `sbxenv.yaml` |
| `DIR` | You aren't in the project folder | The current folder |

## Examples

### Pick the agent and kits interactively

Run it in a terminal with no flags. It asks for the agent, the kits and
the sandbox name, and offers `<agent>-<folder>` as the name.

```console
$ sbx-tools init
```

### Write the file without questions

```console
$ sbx-tools init --agent agy --yes
```

Use `--yes` from scripts and agents. Without a terminal, `init` never
asks, so `--agent` is required.

### Add another kit next to mise

Passing `--kit` replaces the default, so name `mise` too when you want to
keep it:

```console
$ sbx-tools init --agent omp --kit mise --kit ghcr.io/example/my-kit:1 --yes
```

### Let people open the sandbox in Rex

```console
$ sbx-tools init --agent claude --kit mise --kit rex --yes
```

Read [what the sandbox can do to your
Mac](/docs/guides/rex-kit/#what-the-sandbox-can-do-to-your-mac) first: it
applies to everyone who opens the sandbox in Rex.

### Use one of sbx's agents without kits

```console
$ sbx-tools init --agent claude --no-kits --yes
```

The file then holds only the agent and the workspace. sbx's own agents get
no config sync from the file; see [What the file does](#what-the-file-does).

### Fix the sandbox name

```console
$ sbx-tools init --agent omp --name web --yes
```

Use it when the folder name differs between machines (a clone called
`web-app` on one, `webapp` on another) and you want one name everywhere.

### Replace an existing file

```console
$ sbx-tools init --agent agy --yes --force
```

The old file is overwritten, not merged.

### Keep a second file for another setup

```console
$ sbx-tools init --agent claude -o sbxenv.claude.yaml --yes
$ sbx env run sbxenv.claude.yaml
```

`sbx env run` takes a file path as well as a folder.

### Write the file for another folder

```console
$ sbx-tools init ~/dev/other-project --agent omp --yes
```

## What the file does

For `omp` and `agy`, the file:

- lists the template and, by default, the mise kit under `kits:`;
- mounts `.sbx/host-config` read-only at `/run/host-config`;
- runs `sbx-tools stage <agent> .sbx/host-config` on the host before each
  start (`lifecycle.initialize`), so the sandbox gets your latest config;
- allows the remote MCP hosts in that config for the new sandbox
  (`lifecycle.postCreate`).

The staging folder sits in the project because environment files can't
refer to `$HOME`. The folder holds its own `.gitignore` (`*`), written on
every start, so it stays out of git. It does hold your config between
starts, with secrets taken out, so any sandbox that mounts the project can
read it.

For sbx's own agents (`claude`, `codex`, ...) the file only adds the kits.
Their config is copied in after the sandbox starts and before the agent
attaches, with `sbx exec`, and `sbx env run` has no host step at that
point. To start one of them with your skills, subagents and MCP servers,
use `sbx run AGENT` (or `sbx-tools run AGENT`) instead of the file.

Those lifecycle commands run `sbx-tools` on the host, so everyone who
starts the file needs sbx-tools installed. `sbx env run` asks you to
approve its plan, host commands included; preview it first with:

```console
$ sbx env plan
```

:::note
There is no `--with-credentials` for `sbx env run`. Sign in inside the
sandbox instead; the sign-in is kept for the next one.
:::

### Start options

`sbx env run` has its own flags. Two that are often useful:

```console
$ sbx env run --name web-review                             # another sandbox from the same file
$ sbx env run --kit-arg mise.writeProjectConfig=false     # a kit argument, see the mise kit guide
```

The [sbxenv.yaml reference](/docs/reference/sbxenv/) shows a whole file.
