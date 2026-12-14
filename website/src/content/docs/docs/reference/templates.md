---
title: Templates
description: "The omp and agy templates and the mise kit: contents and differences."
---

Each template is a workload kit published to GHCR. `sbx run omp` and
`sbx run agy` use them with your host config; plain `sbx` can run them too,
without it:

```console
$ sbx run ghcr.io/ricardodantas/sbx-tools/omp:1   # works, but no host config
```

| Template | `omp` | `agy` |
| --- | --- | --- |
| Image | `ghcr.io/ricardodantas/sbx-tools/omp:1` | `ghcr.io/ricardodantas/sbx-tools/agy:1` |
| Agent | Oh My Pi (`omp`), with `agy` installed too | Google Antigravity CLI (`agy`) |
| Config synced | omp and agy | agy |
| Signs in with | The Claude subscription or API key stored in `sbx`, or `/login` in omp; agy's Google sign-in | agy's Google sign-in |
| Network policy | omp, Anthropic and Google hosts | Google hosts |

Both are built on one shared base (`debian:trixie-slim`, pinned by digest,
with `bash`, `git`, `jq`, `curl` and `sudo`), with each agent as a single
downloaded binary checked against a pinned SHA-256. Claude Code isn't in the
`omp` template: omp calls Anthropic's API itself, and leaving Claude Code out
keeps the image small. For Claude Code, use `sbx run claude`.

## On every start

The templates' entrypoint, `sbx-launch`:

1. copies your staged host config into the sandbox
   ([Config sync](/docs/guides/config-sync/));
2. adds sbx's MCP gateway to the agent's config, so servers you registered
   with `sbx mcp add` reach it;
3. restores sign-ins from the template's auth store;
4. runs the agent, saving sign-ins back every 30 seconds and on exit.

## The mise kit

`ghcr.io/ricardodantas/sbx-tools/mise:1` is a mixin: a file overlay built
`FROM scratch`, added to any sandbox with `--kit`. See
[the mise kit](/docs/guides/mise-kit/).

## Versions

The `:1` tags follow each image's latest `1.x` release. Each release is also
tagged with its full version and minor (`omp:1.2.0`, `omp:1.2`) and as `latest`, and in git as
`<image>-v<version>`. See [How releases work](/docs/project/releases/).

Build details (Dockerfile stages, descriptors, size budgets) are in the
repo's
[template docs](https://github.com/ricardodantas/sbx-tools/tree/main/docs/templates).
