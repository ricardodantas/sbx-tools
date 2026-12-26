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
kits/rex/           the rex mixin kit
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

```console
$ git clone https://github.com/ricardodantas/sbx-tools.git
$ cd sbx-tools
$ scripts/test            # every check, ending in "all checks passed"
$ scripts/test --no-sbx   # the same without sbx kit validate, as CI runs it
```

`scripts/test` needs `shellcheck`, `actionlint`, `cargo`, `jq` and a
logged-in `sbx`. Use `--no-sbx` when you have no `sbx` login or VM, such as
on a Linux box without KVM. It lists any step that failed at the end.

By the part you change:

- **The CLI** (`cli/`). Run its tests, and try a command from the build:

  ```console
  $ cd cli
  $ cargo test
  $ cargo run -q -- init --help
  ```

  A new command, flag or MCP tool goes in the [CLI reference](/docs/reference/cli/)
  or [MCP tools](/docs/reference/mcp-tools/) page and the agent skill in the
  same pull request; the website build fails without it.
- **A kit or template.** Validate it, then try it in a new sandbox:
  existing sandboxes keep the kit config they were created with.

  ```console
  $ sbx kit validate ./templates/omp
  $ sbx run ./templates/omp --name omp-test
  ```

- **`shared/`** (the base Dockerfile, network lists, in-sandbox scripts).
  Edit it, then copy it into the templates:

  ```console
  $ scripts/sync-shared           # update templates/*/
  $ scripts/sync-shared --check   # fails if a copy is out of date
  ```

- **A Dockerfile.** Check the image against its size budget with
  `scripts/image-size <image-ref> <name>` (such as `mise`, `rex` or `omp`). It
  needs `docker buildx` and an image pushed to a registry.

To ship a CLI change, bump `version` in `cli/Cargo.toml` in the same pull
request; see [How releases work](/docs/project/releases/#ship-a-change).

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
  [rex kit](https://github.com/ricardodantas/sbx-tools/blob/main/docs/kits/rex.md),
  [omp template](https://github.com/ricardodantas/sbx-tools/blob/main/docs/templates/omp.md),
  [agy template](https://github.com/ricardodantas/sbx-tools/blob/main/docs/templates/agy.md)
- [API keys for agents](https://github.com/ricardodantas/sbx-tools/blob/main/docs/secrets.md):
  sbx custom secrets, and why `op` no longer runs in the sandbox
- [Releases and CI](https://github.com/ricardodantas/sbx-tools/blob/main/docs/release-workflow.md)
- [Website plan](https://github.com/ricardodantas/sbx-tools/blob/main/docs/website-plan.md):
  this site, including these docs
- [AGENTS.md](https://github.com/ricardodantas/sbx-tools/blob/main/AGENTS.md):
  the rules coding agents follow in the repo

## Edit these pages

Every page has an "Edit page" link at the bottom. The pages are Markdown in
`website/src/content/docs/docs/`. Preview and check them from `website/`:

```console
$ cd website
$ pnpm install --frozen-lockfile
$ pnpm dev            # live preview; the docs are at /docs/
$ pnpm run build:ci   # what CI runs
```

`build:ci` builds the site, checks every `sbx-tools` command, flag and MCP
tool name in the pages against the CLI's source, checks that install
commands match the README, and checks the links.

## Credits

The site and these docs are set in
[Martian Mono](https://github.com/evilmartians/mono) by Evil Martians,
used under the [SIL Open Font License 1.1](/licenses/martian-mono-OFL.txt).
