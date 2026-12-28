# 0001. Rust, and the unsafe rule

- Status: Accepted
- Date: 2026-12-28

## Context

Outbench will be a service that runs on a development machine and builds and runs commits for a
remote caller (see the [README](../../README.md)). It targets Windows, macOS and Linux, starting
with Windows. It runs job code, so its own code sits on a security boundary. It has to manage
process trees and accounts, which needs operating system calls, for example Windows job objects
and running a job under a second account. A safe wrapper may not exist for every such call.

There is no service code yet, so the language and its rules can be set now.

## Decision

We will write everything in Rust: the product, tooling, tests, stub servers and spike code.

- Shell or PowerShell is used only as thin glue that calls command line tools.
- Another language is used only when a needed library exists only there. The reason is stated.
- We use edition 2024 on the stable toolchain, with clippy's pedantic lints denied.

The unsafe rule:

- Unsafe code is denied across the workspace with `unsafe_code = "deny"`, not `forbid`. An
  item-level `allow` cannot override `forbid`, and the service may need unsafe OS calls.
- Unsafe is allowed only in small platform modules, on the single item that needs it, with
  `#[allow(unsafe_code)]` and a comment that says why it is safe.
- `clippy::undocumented_unsafe_blocks` is denied, so a missing `// SAFETY:` comment fails the
  check.
- Where a good safe wrapper crate exists, we prefer it to our own unsafe code.

## Alternatives considered

| Option | What it would have given us | Why not chosen |
| --- | --- | --- |
| `unsafe_code = "forbid"` | A guarantee from the compiler that our crates hold no unsafe code. | No item can lift it. An OS call without a safe wrapper would force us to loosen the rule for a whole crate, or move the call elsewhere. |
| Allow unsafe by default | No friction when calling the OS. | Unsafe code could spread without anyone deciding that it should. |
| A separate crate that alone may use unsafe | A clear boundary. All other crates could use `forbid`. | It needs a crate split before we know which OS calls we need. It stays an option if the platform modules grow. |
| Go | A simple language, quick builds, easy cross-compiling, and OS calls through `golang.org/x/sys`. | A strong choice for a small service. Rust's ownership and stronger types are preferred for code on a security boundary. |
| C#/.NET | Good access to Windows APIs and mature tooling. | The strongest fit is on Windows, and we also target macOS and Linux. It adds a runtime to ship or bundle. |

## Consequences

Easier:

- One language for the product and everything around it.
- Ownership and strong typing rule out many memory and concurrency bugs in safe code.
- Each use of unsafe is visible in the source and has a stated reason.

Harder, and risks:

- `deny` is weaker than `forbid`. Any item can add an `allow`. Review has to keep the allows few,
  small and inside the platform modules. The lints do not check where an `allow` sits.
- A `SAFETY` comment can be present and still be wrong. The lint checks only that it exists.
- Some OS features may have thin or young Rust wrappers, so we may write unsafe code ourselves.
- Pedantic lints add work, and sometimes need a local `allow`.
- Compile times are longer and the learning curve for contributors is steeper.
