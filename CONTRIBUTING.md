# Contributing

Thanks for helping with Outbench. The rules for humans and coding agents are in
[AGENTS.md](AGENTS.md). It is the canonical source. Read it before you start. This file is the
short version.

## Issues

- Open an issue for bugs and ideas.
- Discuss larger changes in an issue before you write code.
- Security issues do not go in issues. See [SECURITY.md](SECURITY.md).

## Pull requests

Fork the repo, create a branch and open a PR against `main`. The maintainer lands PRs by rebase and
fast-forward, so keep your commits clean and rebased on `main`.

## Before you open a PR

- `just check` runs build, test, fmt check and clippy with warnings denied.
- `just leaks` scans the full history with gitleaks.
- `just shellcheck` checks the shell scripts and hooks. Run it when you change one.
- `just hooks` enables the git hooks. Never bypass them.
- A change must build on Windows and Linux. Say which OS you ran it on.

CI checks every PR on Linux and Windows.

## Commits

- One logical change per commit.
- A short imperative subject (about 72 characters), a blank line, then a body that says why.
- A new dependency needs a stated reason in the commit message or an ADR.

## Architectural changes

A change that makes or alters an architectural decision needs an ADR. A change that weakens the
contract needs an accepted one. See [docs/adr/README.md](docs/adr/README.md).

## Rules that matter most

No secrets, no details of your own environment and no employer or client details, ever. See
"Security rules" and "Hard rule" in [AGENTS.md](AGENTS.md).

## Tools and licence

Rust stable (edition 2024), [just](https://github.com/casey/just),
[gitleaks](https://github.com/gitleaks/gitleaks#installing) and
[shellcheck](https://github.com/koalaman/shellcheck#installing). Contributions are under the
repo's MIT licence, see [LICENSE](LICENSE).
