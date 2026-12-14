---
title: Contributing
description: Where the code and design docs live, and how to test changes.
---

sbx-tools is open source under Apache-2.0, at
[github.com/ricardodantas/sbx-tools](https://github.com/ricardodantas/sbx-tools).
Issues and pull requests are welcome.

## Repo layout

```text
kits/mise/          the mise mixin kit
templates/omp/      the omp workload kit
templates/agy/      the agy workload kit
shared/             base Dockerfile, network allow lists and in-sandbox
                    scripts, copied into each template by scripts/sync-shared
cli/                the sbx-tools CLI (Rust)
install.sh          the curl installer (download, checksum, sbx-tools setup)
skills/sbx-tools/   agent skill for using sbx-tools
website/            this site (Astro and Starlight)
docs/               the plan and design docs
```

## Test a change

`scripts/test` runs every check. It needs `shellcheck`, `actionlint`,
`cargo`, `jq` and a logged-in `sbx`; `--no-sbx` skips `sbx kit validate`.

Existing sandboxes keep the kit config they were created with, so test a kit
or template change in a new sandbox (a new `--name`, or `sbx rm` first).

## Design docs

The repo's `docs/` folder holds the decisions and build details behind
these pages. Read the one for the part you change:

- [Plan](https://github.com/ricardodantas/sbx-tools/blob/main/docs/plan.md):
  goals, decisions and what each phase found
- [Config sync](https://github.com/ricardodantas/sbx-tools/blob/main/docs/config-sync.md):
  how host config reaches the sandbox
- [Image size](https://github.com/ricardodantas/sbx-tools/blob/main/docs/image-size.md):
  size rules and budgets
- [mise kit](https://github.com/ricardodantas/sbx-tools/blob/main/docs/kits/mise.md),
  [omp template](https://github.com/ricardodantas/sbx-tools/blob/main/docs/templates/omp.md),
  [agy template](https://github.com/ricardodantas/sbx-tools/blob/main/docs/templates/agy.md)
- [1Password design](https://github.com/ricardodantas/sbx-tools/blob/main/docs/1password-mcp-plan.md)
- [Releases and CI](https://github.com/ricardodantas/sbx-tools/blob/main/docs/release-workflow.md)
- [Website plan](https://github.com/ricardodantas/sbx-tools/blob/main/docs/website-plan.md):
  this site, including these docs
- [AGENTS.md](https://github.com/ricardodantas/sbx-tools/blob/main/AGENTS.md):
  the rules coding agents follow in the repo

## Edit these pages

Every page has an "Edit page" link at the bottom. The pages are Markdown in
`website/src/content/docs/docs/`; `pnpm run build:ci` in `website/` builds
the site and checks the commands, flags and tool names in them against the
CLI's source.

## Credits

The site and these docs are set in
[Martian Mono](https://github.com/evilmartians/mono) by Evil Martians,
used under the [SIL Open Font License 1.1](/licenses/martian-mono-OFL.txt).
