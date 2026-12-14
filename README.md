# gkv

[![CI](https://github.com/Red-CF/gkv/actions/workflows/ci.yml/badge.svg)](https://github.com/Red-CF/gkv/actions/workflows/ci.yml)
[![coverage](https://raw.githubusercontent.com/Red-CF/gkv/gh-pages/coverage.svg)](https://github.com/Red-CF/gkv/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/gkv.svg)](https://crates.io/crates/gkv)
[![license: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

Read-only TUI in Rust that bridges Google Cloud projects, GKE clusters,
Kubernetes resources and Docker image versions in Artifact Registry.
Project, context, namespace and the origin of every snapshot stay visible
while you navigate. It never modifies the kubeconfig, the active context,
cluster resources or the local credentials.

Under development. Implemented so far: the M0 command contract with
fixtures (`docs/COMMANDS.md`), the M1 terminal shell with static sample
data, and the M2 process runner plus the gcloud and kubectl sources
with parsers and fake-binary tests. The TUI does not call those sources
yet: the connection arrives with M3.

## Why

Alternating between `gcloud` and `kubectl` output to answer a question
like "what resource is failing, in which cluster, and what image version
does it run" costs context switches and increases the risk of reading
the wrong cluster. This project exists to test whether a single view of
Google Cloud and Kubernetes answers that question faster.

## Prerequisites

- `gcloud` installed and authenticated, with at least read access to the
  projects involved.
- `kubectl` installed, with at least one GKE context already prepared.
  gkv does not run `get-credentials`, `use-context` or `set-context`.
  Prepare contexts outside of gkv.
- macOS or Linux.

## Build and run

```sh
cargo build --release
./target/release/gkv
```

Flags: `--project`, `--context`, `--namespace`, `--timeout` (seconds per
source process, default 30).

## Keys

| Key | Action |
|-----|--------|
| `j/k`, arrows, PgUp/PgDn, Home/End | Move the selection |
| `Tab` / `Shift-Tab` | Next / previous panel |
| `p` / `c` / `n` | Choose project / context / namespace |
| `t` / `e` | Tree of relations / events of the selection |
| `/` | Open the filter. `Enter` applies it, `Esc` cancels |
| `r` | Refresh |
| `?` or F1 | Help overlay |
| `q` or Ctrl-C | Quit |

## Limits

- The M1/M2 demo snapshot published to crates.io still shows sample
  data; the current code loads projects, contexts, namespaces and
  workloads from the real CLIs.
- gkv executes read commands only. It never runs `apply`, `edit`,
  `patch`, `delete`, `scale`, `rollout`, `exec`, `port-forward`,
  `get-credentials`, `use-context` or `set-context`. It never reads
  Secrets, ConfigMaps or `kubectl config view --raw`.
- The `docs/COMMANDS.md` status table tracks which upstream shapes are
  validated. Shapes marked UNVALIDATED must not be trusted for parsing
  decisions until a real authorized response is captured.

## Development

```sh
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
```

Setting `GKV_PANIC_PROBE=1` makes the program panic right after entering
the terminal. It exists to verify that the terminal is restored when gkv
crashes.

Status of the milestone plan (M0 contract, M1 shell, M2 processes and
parsers, M3 navigable route, M4 tree and events, M5 Artifact Registry
versions, M6 packaging, M7 real validation): M0, M1 and M2 done, M3
next. Real-cluster validation is pending because the GKE control planes
observed in the local kubeconfig were unreachable during the M0 session.

## Crates.io

The crate `gkv` on crates.io was first published by hand as an early
demo of the terminal shell. That is the only manual release: publication
of every later version lives in the `release` CI job, which runs on a
merge to master with a version that is new to crates.io and never in a
developer terminal. `gkv` 0.1.0 navigates with sample data and cannot
load gcloud or kubectl output yet; the sources connect in the next
versions.
