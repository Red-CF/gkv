# GKV command contract (M0)

Validated 2026-12-14 against Google Cloud SDK 594.0.1, kubectl 1.35.2,
Rust 1.99.0. Every command below runs with explicit `--format=json`
(or `-o json` for kubectl) and is executed as a process with separate
arguments, never through a shell.

## Status legend

- VALIDATED: shape captured from real authorized output this session.
- SEEN-ERROR: real error shape captured (exit status, stderr).
- UNVALIDATED: not confirmed against a real source. Fixture shape comes
  from public API examples. Must not be trusted for parsing decisions
  until a real authorized response is captured.

## gcloud (sequential only; parallel execution is not supported)

| Purpose       | Command | Status |
|---------------|---------|--------|
| Projects      | `gcloud projects list --quiet --format=json` | VALIDATED |
| Clusters      | `gcloud container clusters list --project=<ID> --quiet --format=json` | VALIDATED (see notes) |
| Repositories  | `gcloud artifacts repositories list --project=<ID> --location=all --format=json` | VALIDATED |
| Packages      | `gcloud artifacts packages list --project=<ID> --location=<LOC> --repository=<REPO> --format=json` | UNVALIDATED. Fixture: artifact_packages.json |
| Versions      | `gcloud artifacts versions list --project=<ID> --location=<LOC> --repository=<REPO> --package=<PACKAGE> --format=json` | UNVALIDATED. Fixture: artifact_versions.json |
| Tags          | `gcloud artifacts tags list --project=<ID> --location=<LOC> --repository=<REPO> --package=<PACKAGE> --format=json` | UNVALIDATED. Fixture: artifact_tags.json |

Notes captured from real runs:

- `projects list` against the connected organization returned 7244
  projects. The runner must support `--limit` and must label partial
  results as partial. Never treat one page as a complete inventory.
- `container clusters list` on a project lacking IAM
  `container.clusters.list` exits non-zero with stderr:
  `ERROR: (gcloud.container.clusters.list) ResponseError: code=403,
  message=Required "container.clusters.list" permission(s) for
  "projects/<ID>"...`. The runner must surface this exit status and
  stderr per project instead of treating the source as broken.
- `artifacts repositories list` exposes per repository:
  `createTime`, `description`, `format` (`DOCKER`), `mode`
  (`STANDARD_REPOSITORY`), `name`
  (`projects/<ID>/locations/<LOC>/repositories/<NAME>`), `updateTime`,
  `vulnerabilityScanningConfig`. Location `all` works and the project
  name embedded in `name` carries the location prefix
  (e.g. `asia.gcr.io`).

## kubectl

| Purpose       | Command | Status |
|---------------|---------|--------|
| Current context | `kubectl config current-context` | VALIDATED |
| Contexts      | `kubectl config get-contexts -o name` | VALIDATED |
| Namespaces    | `kubectl --context=<CTX> get namespaces -o json` | UNVALIDATED (network) |
| Workloads     | `kubectl --context=<CTX> get deployments,replicasets,pods,services,ingresses,hpas --namespace=<NS> -o json`. `--all-namespaces` replaces `--namespace` only after an explicit "(todos los namespaces)" choice. | UNVALIDATED (network) |
| Nodes         | `kubectl --context=<CTX> get nodes -o json` | UNVALIDATED (network) |
| Events        | `kubectl --context=<CTX> --namespace=<NS> get events --field-selector=involvedObject.uid=<UID> -o json` | UNVALIDATED (network). Fixture: events.json |

Network note captured from real runs: the GKE control-plane endpoints
observed in the local kubeconfig are not reachable from this machine
right now (`dial tcp 34.175.x.x:443: i/o timeout`, kubectl memcache
error `couldn't get current server API group list`). kubectl fixture
shapes therefore come from public Kubernetes API examples.
Real-cluster validation is explicitly pending and is a requirement
for M7. Per-source timeouts in the runner must be short enough that an
unreachable control plane does not freeze the TUI.

## Implementation notes (M2)

- `src/sources/process.rs` runs one command at a time with
  `tokio::process::Command` (no shell), kills the child on timeout,
  reads stdout and stderr concurrently (a full stdout drain before
  stderr can deadlock a chatty child), caps stdout at 32 MiB and stderr
  at 256 KiB, and treats exit != 0 as an error even when partial JSON is
  present, which stays available for diagnosis.
- `src/sources/gcloud.rs` builds arguments as separate values, so a
  project id containing spaces, semicolons or quotes travels as one
  argument; a recorded-argv integration test proves no shell
  interpolation occurs.
- `src/sources/kubectl.rs` runs `config current-context` and
  `config get-contexts -o name` through the same runner.
- Integration tests use fake bash binaries written into a tempdir, so
  no test touches a real gcloud or kubectl install and no test performs
  a write operation on anything outside its tempdir.

## Fixtures

(M2-M5). The M7 UI rework changed the loader protocol: each snapshot
part (namespaces, workloads, nodes) travels as its own message, so
the three concurrent kubectl calls paint as they finish instead of
waiting for the slowest one.

`tests/fixtures/*.json` are sanitized and synthetic. No real project
IDs, cluster names, hosts, certificates or tokens. Where this document
says VALIDATED, the fixture keys mirror the real response envelope;
values are invented. Where it says UNVALIDATED, keys come from the
public API examples and may still change.

## Errors the runner must distinguish

- Binary not installed (ENOENT on the lookup path).
- Exit status non-zero with stderr (permission denial as above).
- Timeout: child killed; partial output discarded.
- JSON parse failure.
- Non-JSON output followed by exit 0 with stderr set.
- Empty result list (present and not an error).

## Namespace scope and failure classes (M7)

- Workloads are read for one namespace: the context's kubeconfig
  namespace by default, `default` when the context has none, the
  `--namespace` flag when given, or the namespace picked with `n`.
  Changing the namespace issues a new scoped read.
- `get namespaces` and `get nodes` are cluster-scoped. A namespace-only
  RBAC role gets `Forbidden` for them; the app shows that per source and
  the namespace picker falls back to the namespaces the kubeconfig
  assigns to contexts of the same cluster.
- `Forbidden` maps to the permission-denied state. The GKE credential
  plugin error `Reauthentication failed` (expired gcloud token) maps to
  its own state that asks for `gcloud auth login`.
- Context identity comes from the table output of
  `kubectl config get-contexts` (name, cluster, namespace). It needs no
  network and no `--raw`.
