---
title: How releases work
description: How images and the CLI are versioned, released and reach you.
---

Releases are automatic. A merge to `main` ships whatever it changed; nobody
tags or publishes by hand.

## Images

A push to `main` that changes a kit or template releases that image with the
next **minor** version (`1.0.0`, `1.1.0`, `1.2.0`, ...). A change to the
shared base releases both templates. For `omp` released as `1.2.0`:

| Thing | Value |
| --- | --- |
| Image tags | `ghcr.io/ricardodantas/sbx-tools/omp:1.2.0`, `:1.2`, `:1`, `:latest` |
| Git tag | `omp-v1.2.0` |
| Attestation | Build provenance, pushed to the registry |

`sbx-tools` uses the `:1` tags, so a new image reaches you in the next
sandbox you create. An existing sandbox keeps the image it was created with;
`sbx rm` it to pick up the new one. An image over its size budget is never
tagged.

## The CLI

A push to `main` that changes `cli/` runs the tests, and releases the
version in `cli/Cargo.toml` when it has no `cli-v<version>` tag yet:

- a GitHub release with binaries for macOS (arm64, x86_64) and Linux (arm64,
  x86_64), `SHA256SUMS.txt` and build attestations;
- the Homebrew formula in `ricardodantas/homebrew-tap`;
- the `sbx-tools` crate on crates.io.

How each install route updates:

| Route | Update with |
| --- | --- |
| Install script | Run it again; it installs the newest `cli-v*` release |
| Homebrew | `brew upgrade sbx-tools` |
| mise | `mise up`; mise waits until a release is a day old |
| Cargo | `cargo binstall sbx-tools` or `cargo install sbx-tools` again |

## Pull requests

CI builds and checks every pull request that changes a kit, template or the
shared base, with the image size budgets. The website builds on pull
requests that change it or a file its content check reads.

The full workflow, with the guards and secrets, is in
[docs/release-workflow.md](https://github.com/ricardodantas/sbx-tools/blob/main/docs/release-workflow.md)
on GitHub.
