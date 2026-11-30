# CI

What each workflow covers, how a release image is promoted, and the failure
patterns worth checking first. Workflow files are the authority; this page is
the map and the incident record.

## Workflows

| Workflow | Trigger | Purpose |
| --- | --- | --- |
| `frontend-check.yml` | push, pull request | Frontend checks |
| `rust-check.yml` | push, pull request, dispatch | Rust Check |
| `rust-db.yml` | push, pull request, dispatch | Rust cross-database check |
| `rust-nightly.yml` | nightly schedule, dispatch | Rust nightly acceptance |
| `visual-regression.yml` | push, pull request, dispatch | Visual regression |
| `ci-docker.yml` | **tag push** (`*.*.*`), dispatch | Build and publish images; a release tag also moves `latest` |
| `promote.yml` | dispatch | Re-alias an existing dev/staging image to a release, without rebuilding |
| `perf.yml` | nightly schedule, dispatch | k6 smoke and load thresholds |
| `e2e.yml` | nightly schedule, dispatch | Core and extension acceptance |
| `cache-warm.yml` | push, dispatch | Warm the cargo caches release builds restore |

## Tags and image promotion

The tag name is the release version; no source file carries it.

- Shapes: `X.Y.Z` (release, the only shape that may move `latest`),
  `X.Y.Z-dev` / `X.Y.Z-dev.N`, `X.Y.Z-stg` / `X.Y.Z-stg.N`. The ordinal uses a
  dot: `0.9.1-dev.1` is published, `0.9.1-dev-1` is rejected.
- Keep one tag per commit. Two tags on one commit make `git describe --tags`
  pick arbitrarily, and that value is the local build version.
- **Promoting a build**: run `Promote Docker Image` with `source=1.0.1-dev.3`,
  `target=1.0.1`. It copies the existing multi-architecture manifest to the
  release tag and to `latest`, then pushes the release git tag itself. Nothing
  is compiled, and because the tag is pushed with `GITHUB_TOKEN` it does not
  start `ci-docker.yml`.
- **Pushing a release tag by hand** still triggers `ci-docker.yml` and rebuilds
  the commit from scratch (about four minutes, cold cache on a release ref).
  Use the promote workflow when the artifact already exists.

Promotion refuses to overwrite an image that a release version already
publishes; re-releasing the same version requires a new version number.

## Diagnosing a red run

1. `gh run view <id>` lists the failed step. If it only says
   `Process completed with exit code 1`, the step body decided to fail.
2. Shell steps run under `set -eu`. An unset variable aborts the step before
   anything else runs, and the annotation does not name it. Reproduce the step
   body locally with the same environment; the shell error names the variable.
3. Job logs are downloaded from an Azure Blob endpoint that may be unreachable
   from some networks (`EOF` on TLS). When that happens, diagnose from the
   workflow source, the step's own shell, and the commit history rather than
   from the log.
4. Check whether the failure predates the change under review:
   `gh run list --workflow <name> --limit 10`. A failure that repeats every
   schedule is a defect in the workflow, not a flaky test.

## Incident: unset variable after the layout refactor

**Symptom.** `Performance Baseline` and `E2E Acceptance` failed every scheduled
run from 2026-11-26, both at `Process completed with exit code 1` in the first
shell step, so neither suite ever ran.

**Cause.** `a86f7ca refactor(repo): standardize the layout under backend, docker
and docs` moved `runtime/lang` to `backend/resources/lang` with a bulk
replacement. The replacement also rewrote the *destination* argument:

```diff
- ln -s "$CORE_ROOT/runtime/lang" "$runtime/lang"
+ ln -s "$CORE_ROOT/backend/resources/lang" "$backend/resources/lang"
```

`$backend` is never defined, and `set -eu` aborts the step immediately.

**Detection.** The logs were unavailable, so the failing line was found by
diffing the workflow against its pre-refactor revision and by reproducing the
step locally, where bash named the unbound variable.

**Fix.** `f9f06b0` restored the destination to `$runtime/lang`. Both suites then
passed on a manual dispatch (runs 46356495542 and 46356499168).

**Prevention.** After a bulk path replacement, run `bash -n` over every `run:`
block and grep the block for variables that are not assigned inside it and are
not declared in the job or step `env`. The `run` blocks in this repository are
plain shell; `bash -n` catches syntax but not unset variables, so the grep is
the part that matters.

## Checklist before changing a workflow

- Read the trigger: `push` on this repository means every branch push unless the
  workflow filters by tag, path or branch.
- Every `run:` block that starts with `set -eu` must only use variables that are
  assigned in that block or exported by the job/step `env`.
- Do not move a published image tag; use `promote.yml` and bump the version.
- Keep a commit to a single tag.
- Validate before pushing: `python3 -c 'import yaml,sys; yaml.safe_load(open(sys.argv[1]))' <file>`
  and `bash -n` on each extracted `run` block.
