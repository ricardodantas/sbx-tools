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

| Option | Effect |
| --- | --- |
| `--agent AGENT` | `omp`, `agy`, or a built-in sbx agent such as `claude` |
| `--kit KIT` | A kit to add: `mise`, or any kit reference. Repeat for more |
| `--no-kits` | Add no kits (the default is mise) |
| `--name NAME` | Sandbox name (default `<agent>-<folder>`) |
| `-y`, `--yes` | Don't ask; use the flags and defaults |
| `--force` | Replace an existing file |
| `-o`, `--output FILE` | File name to write (default `sbxenv.yaml`) |
| `DIR` | Project folder (default `.`) |

## What the file does

For `omp` and `agy`, the file:

- lists the template and, by default, the mise kit under `kits:`;
- mounts `.sbx/host-config` read-only at `/run/host-config`;
- runs `sbx-tools stage <agent> .sbx/host-config` on the host before each
  start (`lifecycle.initialize`), so the sandbox gets your latest config;
- allows the remote MCP hosts in that config for the new sandbox
  (`lifecycle.postCreate`).

The staging folder sits in the project because environment files can't
refer to `$HOME`. `init` writes `.sbx/.gitignore` (`*`), so it stays out of
git. For built-in agents (`claude`, `codex`, ...) the file only adds the
kits.

:::note
There is no `--with-credentials` for `sbx env run`. Sign in inside the
sandbox instead; the sign-in is kept for the next one.
:::

The [sbxenv.yaml reference](/docs/reference/sbxenv/) shows a whole file.
