# AGENTS.md

Canonical guidelines for everyone who changes this repo, human or coding agent. Read it before
you start.

## What this repo is

Outbench will be a small service that runs on a development machine and offers named actions, set
up by the machine's operator, to a caller somewhere else: a coding agent over MCP, or a workflow
step over HTTP. No action accepts a shell command. The repo is early: there is no product code
yet, only a placeholder binary crate, a throwaway spike, the project setup and these rules.

- What it is: [README.md](README.md). Decisions: [docs/adr/README.md](docs/adr/README.md).
- How to contribute: [CONTRIBUTING.md](CONTRIBUTING.md). Vulnerabilities:
  [SECURITY.md](SECURITY.md).

## Repo layout

```
Cargo.toml  rustfmt.toml  justfile  .gitleaks.toml
.github/workflows/ci.yml  CI
.githooks/                pre-commit and pre-push hooks
crates/outbench/          binary crate `outbench`; a placeholder, no service code
docs/adr/                 README.md (index), template.md, NNNN-title.md
spikes/<name>/            throwaway code
```

## Build, test, lint

- `just check` = build, test, fmt check and clippy with warnings denied. It must pass before you
  call any change done.
- `just leaks` = [gitleaks](https://github.com/gitleaks/gitleaks) on the full git history. Not
  part of `just check`. Run it before you push or land on `main`.
- `just shellcheck` = [shellcheck](https://github.com/koalaman/shellcheck) on the tracked shell
  scripts and hooks, spikes left out. Not part of `just check`. Run it when you change one. A
  `# shellcheck disable=` needs its reason on the same line.
- gitleaks and shellcheck are installed separately.

## Git hooks

`just hooks` sets `core.hooksPath`, which all worktrees of a clone share.

- pre-commit: gitleaks scan of the staged changes, fmt check, clippy.
- pre-push: gitleaks scan of the full history.
- Enable the hooks in every clone you commit from. Never bypass them (`--no-verify` or similar).
- Hooks do not replace `just check`. Tests are not in the hooks.

## Languages

- Rust for everything: the service, scripts, tooling, tests, stub servers and spike code.
- Shell or PowerShell only as thin glue that calls CLIs, with no logic of its own. `justfile`
  recipes count as glue.
- Another language only when a library the work needs exists only there. State the reason in the
  README or the commit message.

## Rust conventions

- Edition 2024, stable toolchain.
- A Rust file has at most 1,000 lines, tests included. Aim for at most 600. One concern per file.
  No tool checks this.
- `cargo fmt` clean. Clippy with warnings denied.
- Workspace lints deny `clippy::pedantic`, `unsafe_code` and
  `clippy::undocumented_unsafe_blocks`. Every crate inherits them with `[lints] workspace = true`.
- Fix the code rather than allow a lint. No crate-, module- or workspace-level allows. When an
  allow is truly needed, put it on the one item, with a comment giving the reason.
- Libraries return typed errors. Use `anyhow` only in binary crates.
- No `unwrap` or `expect` outside tests, unless a comment says why it cannot fail.
- No new dependency without a stated reason in the commit message or an ADR.

### Unsafe

`unsafe` is denied workspace-wide. It is allowed only in small platform modules, with the allow on
the single item and a comment saying why it is safe. See
[ADR 0001](docs/adr/0001-rust-and-the-unsafe-rule.md).

## Cross-platform

- Windows comes first, then macOS and Linux.
- Platform code sits behind `cfg` in small modules with a shared interface. The rest of the code
  has no `cfg`.
- A change must build on Windows and Linux.
- From Linux you can type-check and lint Windows code. Run
  `rustup target add x86_64-pc-windows-msvc` once, then `cargo check` or `cargo clippy` with
  `--target x86_64-pc-windows-msvc`.
  - This does not link or run tests.
  - It may fail when a dependency compiles C code.
  - It does not replace a run on Windows.
- To check another system, prefer a real local machine. CI comes in addition.
- Test desktop, GPU and second-account behaviour on a real machine. A hosted runner cannot stand
  in for it.
- In the handover, say what was run and on which OS. Never give the machine's name.

## The contract

These are requirements, not things already built. They come from "The contract" in
[README.md](README.md). No change may weaken one without an accepted ADR.

The six most important:

1. Job code can never read the service's credential or its forge key. Both are kept from the
   account that runs jobs.
2. A job's whole process tree is ended when the job ends, whatever the reason (a job object on
   Windows, a process group or cgroup elsewhere).
3. Every job gets a fresh checkout. Caches are kept outside it.
4. Nothing a job leaves behind reaches the next job. This includes caches: a job cannot change what
   a later job reads from one.
5. A job reaches only the network addresses it is allowed to reach.
6. A job cannot control the service, another account's files or other windows on the desktop.

The others:

- Named actions over MCP and HTTP, set up by the machine's operator. No action accepts a shell
  command.
- Start, ask, cancel and result over MCP and HTTP, on a named commit.
- One job at a time. The desktop, the GPU and ports are exclusive resources.
- A lease: asking renews it, and the job ends when the caller goes away.
- A time limit per step and for the whole job.
- The result names the commit that was built and gives a digest per artifact.
- A protected channel: TLS or an SSH forward.
- The service says whether the machine has a logged-in desktop session.

## Testing

- Unit tests sit next to the code in `#[cfg(test)]` modules.
- Integration tests go in each crate's `tests/` directory.
- New behaviour comes with tests.
- A test that needs something a machine may lack is `#[ignore = "reason"]`, never an early return
  that passes. It fails when run without that thing.
- Fixtures never contain real secrets.

### No flaky tests

- A test's result must not depend on the wall clock, CPU speed, scheduling order, or a resource
  it shares with another test or process.
- Tests carry no time limits of their own: no timeout, deadline or elapsed-time upper bound that
  can decide a result. Only the CI job timeout stops a hang.
- Wait on an explicit signal: a channel, a line of output, a process exit, a file. Never sleep to
  let something happen. A sleep inside an unbounded poll loop is fine, because it cannot change
  the result. Every wait also ends on the failure signal (the child exited, the stream closed).
- Each test takes resources of its own: a unique temp directory, a claimed port, no environment
  variables set, no executable written at run time (commit it as a fixture).
- Tests that need a real process stay in the normal suite and follow the same rules.

### Testing leases and time limits

The contract is full of time limits. Their tests follow one rule:

- A timeout under test either surely fires (the other side never answers) or cannot fire (hours,
  through a test-only setter).
- A test may assert a lower bound on elapsed time, never an upper bound.

## Change size

A change is the whole branch against `main`. One change stays within all of these limits:

| Kind | Limit per change |
|---|---|
| Code: product, tools, shell | 800 added lines |
| Tests | 1,200 added lines |
| Docs | 500 added lines |
| Code files (not tests, not docs) | 12 |
| Crates | 2 |

- Count added lines. Deletions, pure moves, lock files and `spikes/` are free.
- No tool checks this. Measure the branch, starting from `git diff --numstat -M main...HEAD`, and
  state the numbers at handover. Inline `#[cfg(test)]` modules count as tests.

Stop and split:

1. Before you start, list the slices. If the estimate is over a limit, take only the first.
2. After each commit, measure the branch. At 75% of a limit, start nothing new.
3. At the limit, stop. Hand over the largest part that works alone, passes `just check` and has
   its tests and docs.
4. Write down what is left, why it was cut and where to start. Do not build it in the same branch.
5. Review fixes may go over the limit. New features found in review go to a follow-up.
6. Never meet a limit by dropping tests or docs, or by compressing code. A change that cannot be
   split needs the owner's yes before it starts. Moves go in a change of their own.

## Commits

- Short imperative subject, about 72 characters at most, then a blank line, then a body that says
  why.
- One logical change per commit.
- Do not commit generated files or `target/`.

## Branches and landing

- The GitHub repository `timeloop-vault/outbench` is canonical.
- Work on a branch, never directly on `main`.
- `main` is linear. Rebase your branch on the latest `main`, then fast-forward. Never a merge
  commit.
- Every change gets a pull request against `main`, since CI does not run on a branch without one.
- Before landing: `just check`, `just leaks`, and green CI on both Linux and Windows.
- Never force-push `main`.
- The maintainer lands a pull request by rebase and fast-forward from a clone, not with GitHub's
  merge button. The button makes a merge commit or rewrites the commits.

## CI

`.github/workflows/ci.yml` runs on every push to `main` and every pull request.

- Linux and Windows: build, test and clippy.
- Linux only: fmt check, shellcheck and gitleaks over the full history.
- Keep it so: actions pinned by full commit SHA (tag in a comment), read-only permissions, a
  timeout on every job, `--locked` on cargo commands (`cargo fmt` has no such flag).

## Decisions and ADRs

A change that makes or alters an architectural decision writes an ADR in the same change. Follow
[docs/adr/README.md](docs/adr/README.md): copy [docs/adr/template.md](docs/adr/template.md), fill
in every section and add it to the index.

- A new ADR starts as `Proposed`. Only the project owner makes it `Accepted`.
- Accepted ADRs are not rewritten. A new ADR supersedes the old one.

## Spikes

Spikes answer open questions with throwaway code. The first is
[windows-containment](spikes/windows-containment/README.md).

- A spike lives in `spikes/<name>/` and ends with a proposed ADR that records what it found.
- It is exempt from the testing expectations, not from the security rules.
- `crates/` never imports code from `spikes/`.

## Docs

- A change in behaviour or design updates the docs, and any diagram, in the same change.
- Wrap markdown near 100 columns. Plain English, short sentences.
- Files in the repo are person-neutral: no person's names, preferences or machines.

## Security rules

- No secrets, tokens or credentials anywhere: not in code, configs, docs, test fixtures, commit
  messages, issues or pull requests.
- No personal or environment details in code, docs, commit messages, issues or pull requests:
  machine, host or device names, IP addresses, locations, time zones, email addresses, home
  paths, usernames in paths, private remotes.
- Use example values (`example.com`, `/home/user/...`, `192.0.2.x` from the documentation range).
  A fake key must be clearly fake, such as `sk-test-not-a-real-key`.
- Report vulnerabilities as [SECURITY.md](SECURITY.md) says, not in public issues.

## Hard rule: no employer or client details

No employer-internal or client-internal details ever go into this repo. This covers code, docs,
commit messages, issues, pull requests and examples. It applies to any employer or client of a
contributor.

Use public, general knowledge only. If in doubt, leave it out and ask.
