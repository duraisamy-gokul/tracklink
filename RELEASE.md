# Releasing to crates.io

How every crate in this family (keygate, authgate, tracklink, and any future ones) is
published. The same [`Jenkinsfile`](Jenkinsfile) drops into each repo **unchanged** — it
reads the crate name and version from `Cargo.toml`, so nothing is hard-coded per repo.

## The model: version-change gate

You do **not** get a release on every merge. You get one only when the version changes.

- To cut a release: bump `version` in `Cargo.toml` in your PR (to match the change you
  made), and merge to `release` the usual way (branch → rebase → **Rebase and merge**).
- On a build of the `release` branch, Jenkins:
  1. runs `cargo fmt --check`, `cargo check`, `cargo clippy -D warnings`, `cargo build`,
     and `cargo test`,
  2. checks crates.io for that exact version,
  3. if it is **new** → `cargo publish`, then pushes a lightweight `vX.Y.Z` git tag,
  4. if it **already exists** → does nothing (so re-running a build is always safe).
- A merge that does not touch `version` is a no-op for release. Automatic, but intentional.

Versions on crates.io are **immutable** — you can yank one but never overwrite it. The gate
exists so the pipeline never tries to republish an existing version and fails the build.

The full check suite (build + check + fmt + clippy + test) runs on **every branch**, so a
branch stays green before it is ever merged. On non-`release` branches the pipeline also
runs `cargo publish --dry-run`, so packaging problems surface in the PR, not at release time.

## Prerequisites (one-time, per Jenkins)

- Credential **`crates-io-token`** (Secret text): a crates.io API token with publish scope.
- Credential **`git-ssh-key`** (SSH key): able to push tags to the personal remote.
- A **multibranch pipeline** per repo, pointed at the GitHub repo, building `release` (and
  PR branches, for the checks).

## Adopting it in a repo

1. Copy `Jenkinsfile` into the repo root (verbatim — it is repo-agnostic).
2. Create the multibranch pipeline in Jenkins pointing at the repo.
3. Done. Bump the version in a PR to `release` to ship.

## Dependency order (matters once crates depend on each other)

Today keygate / authgate / tracklink are independent, so order does not matter. The moment
one depends on another:

- crates.io requires published **version** dependencies, not git/path ones — switch the
  dependency in `Cargo.toml` from `{ git = "..." }` to `"x.y"` before publishing.
- Publish the dependency first, then the crate that uses it (e.g. publish `wallet`, then
  anything that imports it).

## Identity

- Code commits are authored as **`duraisamy-gokul <dgokulbecs@gmail.com>`** (the personal
  account). This is set as a **local** `user.name`/`user.email` in each repo, because the
  machine's global git identity is a different (work) account. Before the first commit in a
  new repo, run `git config --get user.email` inside it and confirm it is the personal one.
- Release tags are **lightweight** (`vX.Y.Z`), so CI needs no committer identity to create
  them.

## Environment caveats (this network)

- **Proxy + custom CA:** the Jenkins agent must reach `crates.io` and `static.crates.io`. If
  it routes through the MITM proxy, set `HTTPS_PROXY` and point cargo/curl at the proxy CA
  (`CARGO_HTTP_CAINFO`, `SSL_CERT_FILE`). The simplest setup is an agent with direct egress
  to crates.io.
- **GitGuardian push hook:** if the agent carries the org pre-push hook
  (`core.hooksPath=/etc/git-guardian/hooks`), tag pushes can be blocked the same way normal
  pushes are. The agent needs network to that hook's endpoint, or the hook disabled for CI.

## What the pipeline does NOT do

- It never bumps the version for you — that is your decision in the PR.
- It never merges anything.
- It never force-pushes or deletes tags.
