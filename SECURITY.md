# Security policy

Outbench will run code that a remote caller asks for, on a development machine. We want to hear
about flaws in how it keeps that safe.

## Report a vulnerability

Report privately through GitHub private vulnerability reporting. Open the Security tab of the
repo and press "Report a vulnerability", or go straight to
<https://github.com/timeloop-vault/outbench/security/advisories/new>.

Never open a public issue, pull request or discussion for a vulnerability.

Please include:

- The affected commit (a hash from `main`).
- Steps to reproduce.
- The impact: what an attacker gains, and what they need to start.

## Supported versions

There are no releases yet. Only the latest `main` is supported. Fixes land on `main`.

There is no product code yet. Design flaws in the contract in the [README](README.md) and in the
[ADRs](docs/adr/README.md) are welcome.

## In scope

These are requirements for the service, not a description of what is built.

- Job code must not be able to read the service's credential or its forge key.
- No process may outlive its job.
- One job must not affect a later job, through its checkout, a cache or anything else it leaves
  behind.
- A job must not reach a network address it is not allowed to reach.
- A job must not control the service, another account's files or other windows on the desktop.
- The caller-facing API and its channel must be protected.
- Secrets must not appear in logs, results or the repo.

## Out of scope

- `spikes/`. It is throwaway code. A leaked secret there still counts.
- Vulnerabilities in third-party tools themselves. Report those upstream.
- Findings that need an already compromised host.

## What to expect

This is a small project. We handle reports on a best-effort basis and make no promise on timing.
We use coordinated disclosure through a GitHub security advisory. There is no bounty.

For general contribution rules, see [CONTRIBUTING.md](CONTRIBUTING.md).
