---
title: API keys for agents
description: Agents use API keys through sbx custom secrets, never seeing them.
---

Let an agent in a sandbox call an API with a key it never sees: run
`hcloud`, `curl` or a deploy script against the real service. You store the
key on the host with sbx's **custom secrets**; the sandbox only gets a
placeholder, and sbx's proxy puts the real value into the request headers
on the way out.

```text
 host (macOS / Linux)                          sandbox
 sbx secret set-custom                         HCLOUD_TOKEN=sbx-cs-…  (placeholder)
   --host api.hetzner.cloud                    hcloud server list
   --env HCLOUD_TOKEN                            │ Authorization: Bearer sbx-cs-…
   --ref op://Agents/Hetzner/credential          ▼
        │                                      sbx proxy ── swaps in the real key ──► api.hetzner.cloud
        └─ your own `op` resolves the ref on the host
```

sbx-tools doesn't pass anything for this: custom secrets are sbx's own
feature, and they work for every agent, with or without sbx-tools. Custom
secrets are **experimental** in sbx (`sbx secret set-custom --help` says
so): the command and its flags may change between sbx releases. Everything
below was tested on sbx v0.56.0.

## 1. Store the key on the host

Pick where the value comes from. With a 1Password reference, your own `op`
on the host reads it whenever sbx needs it; the value is never on a command
line:

```console
$ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --ref 'op://Agents/Hetzner/credential'
```

Other sources:

```console
$ printf '%s' "$HCLOUD_TOKEN" | sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --value-stdin
$ sbx secret set-custom --host api.hetzner.cloud --env HCLOUD_TOKEN --command '/usr/local/bin/print-hcloud-token'
```

- `--host` is the API host the key is for. Repeat it, or use a wildcard
  (`'*.example.com'`), for a key several hosts share.
- `--env NAME` sets `NAME` in the sandbox to the placeholder, so tools that
  read their key from a variable (`HCLOUD_TOKEN`, `GITHUB_TOKEN`, ...) work
  unchanged.
- `--ref` also takes an AWS Secrets Manager ARN. `--value-stdin` keeps the
  value out of your shell history; avoid `--value`, which doesn't.
- `--command` runs on the host with your permissions: give an absolute path
  outside any folder a sandbox can write to.
- The proxy puts the value in the request headers sbx's
  `secret.custom.defaultHeaders` setting names (by default `Authorization`,
  `X-Api-Key`, `Api-Key`, `X-Auth-Token`, `Private-Token`,
  `X-Goog-Api-Key` and `DD-API-KEY`). If the service reads its key from
  another header, name it with `--header`.

## 2. Allow the host in the network policy

The proxy only swaps the key into requests the sandbox may send. If the
host isn't allowed, the request is held with "Approval required" and never
reaches the API:

```console
$ sbx policy allow network 'api.hetzner.cloud:443'
```

Add `--sandbox NAME` to allow it for one sandbox only. Sandboxes made with
the [mise kit](/docs/guides/mise-kit/) already allow some API hosts (GitHub,
Supabase, Neon, Hetzner and others; a sandbox keeps the kit rules it was
created with). `sbx policy ls` shows what is allowed; when in doubt, allow
the host and send the check request in step 4.

## 3. Create the secret before the sandbox

The placeholder variable (`--env`) is set **when a sandbox is created**:
only sandboxes created after the secret exists get it. Restarting a
sandbox doesn't add it. The swap itself works in every sandbox the secret
applies to, so in an older sandbox an agent can still use the placeholder
value directly. Simplest: remove the sandbox (`sbx rm NAME`) and run it
again.

A secret without `--sandbox` is global and applies to every sandbox. To
give one sandbox a key, scope it:

```console
$ sbx secret set-custom --sandbox omp-my-project --host api.hetzner.cloud --env HCLOUD_TOKEN --ref 'op://Agents/Hetzner/credential'
```

## 4. Check it works

In the sandbox, the variable holds the placeholder, never the key:

```console
$ printenv HCLOUD_TOKEN
sbx-cs-…
$ curl -s -o /dev/null -w '%{http_code}\n' -H "Authorization: Bearer $HCLOUD_TOKEN" https://api.hetzner.cloud/v1/servers
200
```

A `200` means the proxy swapped the real key in; with a wrong key the same
request gets `401`. If the request is blocked instead, the host isn't
allowed yet (step 2).

## Manage secrets

```console
$ sbx secret ls
$ sbx secret ls --sandbox omp-my-project
$ sbx secret rm --placeholder sbx-cs-…
```

`sbx secret ls` lists the stored secrets, global and per sandbox. Remove a
custom secret by its placeholder (what `printenv` shows in the sandbox), or
run `sbx secret rm` without arguments and pick it. To rotate a key stored
with `--value-stdin`, run the same `set-custom` command again with the new
value: sbx updates the secret with the same hosts and variable and keeps
its placeholder. For a `--ref` or `--command` secret, `--refresh` sets when
sbx reads the source again (see `sbx secret set-custom --help`).

## What it doesn't cover

Only **HTTP request headers** are swapped. A secret that travels any other
way can't be used like this:

- a database password sent over TCP (Postgres, MySQL, Redis);
- SSH keys, and anything else a tool reads from a file (a kubeconfig, a
  service account JSON file, a `.npmrc` token);
- keys sent in a request body or URL.

Agents can't get those. Run tasks that need them yourself, on the host.

## Why not `op` in the sandbox

From 1.17.0 to 1.20.0, sbx-tools passed a 1Password service account token
into sandboxes (`OP_SERVICE_ACCOUNT_TOKEN`) and the mise kit installed
`op`. Since 1.21.0 it doesn't:

- `op` decrypts on the machine it runs on, so it needs the **real** token in
  the sandbox. The agent, and anything else running there (a dependency's
  install script, a prompt-injected instruction), could read the token and
  every secret it reaches, and use them outside the sandbox until the token
  was revoked.
- A proxy can't stand in for that token. 1Password Connect could keep it on
  the host, but needs two more containers to run, which is too much to set
  up for this. varlock's broker does what sbx custom secrets do, with more
  setup.

Custom secrets keep the key on the host and need nothing from sbx-tools.
`sbx-tools run --no-op-token` is still accepted, so old scripts keep
working; it changes nothing and prints a note. A sandbox made by an older
sbx-tools keeps the token it was created with until you remove it
(`sbx rm NAME`); revoke the service account if you no longer use it.

The [sbx-tools agent skill](https://github.com/ricardodantas/sbx-tools/blob/main/skills/sbx-tools/SKILL.md)
tells agents how to use keys this way.
