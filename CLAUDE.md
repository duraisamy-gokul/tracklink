# CLAUDE.md

Rules for anyone (human or AI) working in this repository.

## Project

`tracklink` is a reusable **trackable-link and attribution** library crate for Rust. It
generates short links that carry UTM parameters, a product, and the identity of whoever
created the link, then records the funnel of events that follow — click, download, demo
install, live activation — and answers analytics questions over them (who generated a
link, and how far down the funnel it converted).

It is part of the same family as [keygate](https://github.com/duraisamy-gokul/key-gate)
(licensing) and [authgate](https://github.com/duraisamy-gokul/authgate) (auth + RBAC), and
is meant to compose with them, not duplicate them: authgate supplies *who* generated a
link, keygate activation becomes the *live-install* event. Nothing in here is app-specific
— no product names, no business logic. See [docs/PLAN.md](docs/PLAN.md) for the design.

## Security & privacy rules (read first)

- **No secrets in the repo, ever.** No `.env`, no real credentials, no real customer data,
  no real device identifiers or phone numbers in code, tests, or fixtures.
- **Store coarse metadata, not personal data.** The crate records attribution events; it
  must not become a PII store. Don't log full IP addresses — hash or truncate if a signal
  is needed. The consuming app decides what it passes in.
- **Reference tokens are random and single-use** for binding a download to a link.
- Keep the privacy model in sync with [docs/PLAN.md](docs/PLAN.md).

## Code style

- **No comments in the codebase.** Write code that explains itself through clear names and
  structure. This covers all source: `//`, `///`, `//!`, `/* */`. Keep prose in docs and
  commit messages, not in code.
- Rust: run `cargo fmt` and `cargo clippy` clean. Every public item is tested.

## Branching

- `release` is the release branch.
- **Never commit or push directly to `release`.** Every change goes through a branch and a
  pull request.
- Branch names: `feat/<short-name>`, `fix/<short-name>`, `chore/<short-name>`.
- Before merging, rebase the branch onto the latest `release` (`git fetch && git rebase origin/release`).
- Merge only with **Rebase and merge**. No merge commits and no squash merges, so history
  stays linear.
- **Keep git clean. The whole workflow is: branch from `release` → rebase onto `release` →
  Rebase and merge to `release`. Nothing else.** No stray branches, no extra git commands.
- **One branch, one PR, one commit.** Squash your work so each PR merges to `release` as a
  single commit — never more than one commit per branch.
- **One PR, one scope.** A PR addresses a single concern — don't bundle unrelated changes;
  separate concerns go in separate PRs.

## Commit messages

Use exactly this format: a summary line, a blank line, then a `-` bullet for each change.

```
feat: short summary of the change

- what changed
- what else changed
- why, if it isn't obvious
```

- Keep the summary line lowercase, imperative, under about 60 characters.
- One bullet per meaningful change.

## Publishing

- Consumed by other projects as a **git dependency** while the API settles:
  `tracklink = { git = "https://github.com/duraisamy-gokul/tracklink", branch = "release" }`.
- `cargo publish` to crates.io only once the API is stable — a published version is
  permanent (yank, never delete).
