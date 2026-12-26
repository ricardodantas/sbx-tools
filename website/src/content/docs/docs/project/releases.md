---
title: How releases work
description: How images and the CLI are versioned, released and reach you.
---

Releases are automatic. A merge to `main` ships whatever it changed; nobody
tags or publishes by hand.

## Images

A push to `main` that changes a kit or template releases that image with the
next **minor** version (`1.0.0`, `1.1.0`, `1.2.0`, ...). A change to the
shared base releases every template. For `omp` released as `1.2.0`:

| Thing | Value |
| --- | --- |
| Image tags | `ghcr.io/ricardodantas/sbx-tools/omp:1.2.0`, `:1.2`, `:1`, `:latest` |
| Git tag | `omp-v1.2.0` |
| Attestation | Build provenance, pushed to the registry |

`sbx-tools` uses the `:1` tags, so a new image reaches you in the next
sandbox you create. An existing sandbox keeps the image it was created with;
`sbx rm` it to pick up the new one. An image over its size budget is never
tagged.

```console
$ sbx rm omp-my-project     # drop the old sandbox (your project files stay)
$ sbx run omp               # the next run creates it from the newest 1.x image
```

To stay on one release instead, pin its full version; see
[Templates](/docs/reference/templates/#versions).

### claude-acp and codex-acp follow upstream

A watcher opens one pull request per new upstream release of
claude-agent-acp, Codex and codex-acp, oldest first. It pins the new
version and the release's checksums, and the pull request merges itself
once CI has built the image, checked its size and run the agent and its
adapter. The merge releases the image as above; its release notes name the
upstream versions inside. A maintainer skips a version by closing its pull
request.

## The CLI

A push to `main` that changes `cli/` runs the tests, and releases the
version in `cli/Cargo.toml` when it has no `cli-v<version>` tag yet:

- a GitHub release with binaries for macOS (arm64, x86_64) and Linux (arm64,
  x86_64), `SHA256SUMS.txt` and build attestations;
- the Homebrew formula in `ricardodantas/homebrew-tap`;
- the `sbx-tools` crate on crates.io.

Check which version you have, and list the releases:

```console
$ sbx-tools --version
$ gh release list --repo ricardodantas/sbx-tools
```

The CLI's releases are tagged `cli-v<version>`; the others are images.
How each install route updates:

| Route | Update with |
| --- | --- |
| Install script | Run it again; it installs the newest `cli-v*` release |
| Homebrew | `brew upgrade sbx-tools` |
| mise | `mise up`; mise waits until a release is a day old |
| Cargo | `cargo binstall sbx-tools` or `cargo install --locked sbx-tools` again |

## Ship a change

You don't tag anything. What you merge decides what is released:

- **An image change.** Merge a change under `kits/` or `templates/` (or
  `shared/`, which reaches every template) to `main`; each changed image
  gets the next minor version. To release an image without a change, such
  as for a newer base image, a maintainer runs the workflow by hand:

  ```console
  $ gh workflow run release.yml -f image=omp     # or mise, rex, agy, claude-acp, codex-acp, all
  ```

- **A CLI change.** Bump `version` in `cli/Cargo.toml` in the same pull
  request as the change. Without a bump, the merge only runs the tests.

## Pull requests

CI runs on every pull request: the checks for any code change, and a build
with the image size budget for each kit or template it changes (all of them
when the shared base changes). One summary check, `ci-ok`, reports on every
pull request. The website builds on pull requests that change it or a file
its content check reads.

The full workflow, with the guards and secrets, is in
[docs/release-workflow.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/release-workflow.md)
on GitHub.
