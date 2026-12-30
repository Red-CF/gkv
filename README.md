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

Under development. The current code implements the milestone plan
through M4: the command contract with fixtures (`docs/COMMANDS.md`),
the terminal shell, the process runner with gcloud and kubectl
sources, the navigable route with pickers and refresh, the relation tree with
per-object events, and the Artifact Registry versions screen
(repositories, packages and versions loaded on demand, tags joined by
the API version reference, and the Pod-to-digest evidence labels).
See Status for the full list.

## Why

Alternating between `gcloud` and `kubectl` output to answer a question
like "what resource is failing, in which cluster, and what image version
does it run" costs context switches and increases the risk of reading
the wrong cluster. This project exists to test whether a single view of
Google Cloud and Kubernetes answers that question faster.

## Prerequisites

- `gcloud` installed and authenticated (gkv calls `projects list`,
  `container clusters list` and the `artifacts` commands). At least
  read access to the projects involved.
- `kubectl` installed, with at least one GKE context already prepared
  (gkv calls `config get-contexts`, `get <resources>` and
  `get events`). gkv does not run `get-credentials`, `use-context` or
  `set-context`: prepare the contexts outside of gkv, with kubectl's
  own flow, before starting.
- macOS or Linux.

When a source fails, the footer names it and proposes an action:
install the missing binary, review the IAM role behind a 403, or
retry with a longer `--timeout`.

## Run

If you have `gkv` on crates.io's published version and a Rust
toolchain, install it and the binary joins your PATH:

```sh
cargo install gkv
```

For this repository's code instead, build and install locally:

```sh
cargo install --locked --path .
```

Either way the executable is `gkv`. While developing, a plain
`cargo run` also works without installing anything.

```sh
gkv                          # uses the active gcloud project,
                             # the current kubectl context, all namespaces
gkv --project my-project     # explicit Google Cloud project
gkv --context gke_x_y_z      # explicit kubectl context
gkv --namespace production   # read only that namespace
gkv --timeout 10             # seconds per source process (default 15)
gkv --refresh 30             # auto-refresh every 30 s; 0 disables it
```

Inside the app, `a` opens the Artifact Registry screen: repositories
of the active gcloud project, then packages of the selected Docker
repository, then versions with their tags and the number of observed
Pods. `u` lists the evidence for the selected version (`DIGEST MATCH`
when the runtime's imageID carries the digest). Repositories that are
not Docker standard are listed with their mode and cannot be opened.

The flags only choose what gkv reads inside its own invocation. They
never run `use-context` or any other kubeconfig mutation.

## Keys

| Key | Action |
|-----|--------|
| `j/k`, arrows, PgUp/PgDn, Home/End | Move the selection |
| `Tab` / `Shift-Tab` | Next / previous panel |
| `j/k` with the types panel focused | Move the type cursor; `Enter` filters by that kind |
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

## Scope and performance

gkv reads one namespace at a time. The first snapshot uses the
namespace that your kubeconfig already assigns to the current context
(or `default`, as kubectl does), `--namespace` overrides it, and `n`
switches it, which triggers a new read scoped to the new namespace.
Reading every namespace of the cluster happens only when you pick
`(todos los namespaces)` in the namespace picker. This keeps the
responses small on shared clusters, and it also works when your RBAC
role only covers your own namespaces: cluster-wide reads such as
`get namespaces` may be forbidden, and then the picker falls back to
the namespaces your kubeconfig lists for the same cluster.

The identity of the current context (cluster, GKE project, location
and default namespace) comes from `kubectl config get-contexts`, which
touches no network and carries no credentials. It shows up in the
header before any cluster call answers. The parts derived from the
`gke_PROJECT_LOCATION_CLUSTER` naming are labelled as inferred.

`cargo test --test perf -- --nocapture` measures the internal cost of
the pipeline. The suite uses 20,000 synthetic pods on purpose: that is
the worst case of the explicit all-namespaces read, not the normal
scoped one. Numbers from 2026-12-19 on the development machine:

| Phase (20,000 synthetic pods, 7 MiB of JSON) | Time |
|---|---|
| Parse the JSON list | 308 ms |
| Map items to partial resource views | 100 ms |
| Count resources for the types panel | 6 ms |
| One runner cycle (spawn and bounded read) | 11 ms |
| Stdout cap per source | 32 MiB |

When the app feels slow, the wait is almost always the control plane:
an unreachable cluster makes each kubectl call spend its `--timeout`
before it fails with a visible error, and an expired gcloud token
fails right away with a message that asks you to run
`gcloud auth login`.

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
