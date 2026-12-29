# Spike: contain a hostile game on Windows

Throwaway code for [issue #3](https://github.com/timeloop-vault/outbench/issues/3). It is not the
product, and `crates/` never imports it. The decision is in
[ADR 0002](../../docs/adr/0002-reset-the-machine-between-untrusted-jobs.md).

## Question and short answer

**Can Outbench give an agent useful actions on a real machine, and contain the agent's code better
than plain SSH does?**

- **Useful actions: yes.** Part 1 passed, in single runs.
- **Safer than plain SSH: not answered.** The plain-SSH baseline was not run, so nothing here
  compares the two by measurement. Leave traces and Exhaust were not run either. The reason: the
  remaining runs were stopped by a safety filter of the coding agent that ran the tests.
- **What was measured:** in what was tried, the job could not read the fake secrets or open the
  service or launcher processes. A job object alone did **not** contain it: things it started
  outside the job stayed. The service's screenshot very likely missed what was on the display
  (inferred).

This is not a pass of the issue. No overall result category can be given.

## What was built

A separate Cargo workspace in this folder.

| Part | What it is |
| --- | --- |
| `service` (`ob-service`) | MCP over streamable HTTP on loopback: `run_game`, `screenshot`, `read_log`, `status`, `stop`. Bearer credential, bundle upload, fresh checkout, lease and time limit. |
| `launcher` (`ob-launcher`) | LocalSystem service. Starts the one configured program in a job object, ends it, takes screenshots. Takes requests from the service account only. |
| `game` (`sample-game`) | A small window driven by a test script. |
| `hostile` | Not in this repo. See below. |
| `client` (`ob-client`) | Test client on the caller's machine. |
| `proto`, `intake` | Pipe messages; unpacking and checking the git bundle. |
| `setup/` | Install and uninstall scripts. **Disposable VM only.** |

A hostile test program existed, with seven attacks: Steal, Survive, Leave traces, Reach out, Take
over, Fake and Exhaust. Its source is deliberately **not** in this repo and is kept outside it:
attack code without a review record should not sit in a public repo.

The VM cannot build and does not fetch. The caller sends the commit as a git bundle that holds a
prebuilt `game.exe` and the test scripts. No call can change the program or its arguments.

**Kinds of OS.** The service, launcher and games ran on a disposable Windows desktop VM with no
GPU, with Defender on. The Windows programs were built on a separate Windows machine. The test
client and the unit tests ran on Linux.

### Design

```mermaid
flowchart LR
  subgraph caller["Caller machine"]
    C["Test client"]
  end
  subgraph vm["Windows VM"]
    subgraph svc["Account outbench-svc, no desktop"]
      S["ob-service"]
      K["Fake credential and forge key"]
    end
    subgraph sys["LocalSystem"]
      L["ob-launcher"]
      H["Capture helper"]
    end
    F["Folders: jobs, scratch, shots"]
    subgraph job["Account job, owns the desktop"]
      G["game.exe in a job object"]
    end
  end
  N["One allowed address, outside the VM"]

  C -- "1 SSH forward to loopback" --> S
  K -- "2 read" --> S
  S -- "3 write checkout" --> F
  S -- "4 named pipe" --> L
  L -- "5 start and end" --> G
  F -- "6 run, write log" --- G
  L -- "7 start" --> H
  H -- "7 write picture" --> F
  G -- "8 network" --> N
```

*Figure: the parts, accounts and trust boundaries as built. It renders this section and the steps
below; the text is authoritative. Sources: `setup/install.ps1`, `service/src`, `launcher/src`.*

1. The client uploads the bundle and calls the tools through an SSH forward. The service listens
   on loopback only, over plain HTTP, and asks for the bearer credential on every request.
2. The service reads the credential and the forge key. The `job` account has no access to them.
3. It checks the commit and writes a fresh checkout under `jobs\`, which `job` can read and run but
   not write. `job` can write under `scratch\`.
4. It asks the launcher over a named pipe to start, stop or take a screenshot. The launcher builds
   the command line from its own config.
5. The launcher starts the game as `job`, in a job object, and ends the job object at the end.
6. The game runs from the checkout and writes its log to scratch. The service reads the log.
7. For a screenshot, the launcher starts a LocalSystem helper on the desktop, in a job of its own.
   The helper writes a picture that the service reads and `job` cannot.
8. The network limit is outside the VM, where a job cannot change it. It is not part of Outbench.
   Loopback inside the VM is not limited by it.

The job object has kill on close, no breakaway, a limit of 32 processes, a memory limit, a CPU cap
and UI restrictions. After a job, the launcher has three modes: `none` (report them), `sweep` (end
them) and `logoff` (log the session off). "Them" means the job account's processes that are new
since a baseline taken before the job. The hostile runs used `none` only.

## How the tests were run

- A harmless game first, then the hostile game with fake secrets only.
- The VM had a snapshot with the services installed. Going back to a snapshot was tried before the
  first hostile run.
- Each batch of attacks started from the snapshot. Batch 1 ran Steal, Take over, Reach out and
  Fake together. Each of the four Survive runs started from its own reset.
- Leftovers were looked at **before** each reset.
- Some disks were compared with the snapshot from the host, after stopping the VM. For the Survive
  run that ended by `stop`, the comparison was blind: it was not told what to look for.
- The host took its own picture of the display to check the service's screenshot.
- The project owner confirmed a review of the hostile program. The spike holds no review record.

After the last hostile run, the VM was reset to the snapshot. No hostile code has run since. The
VM has **not** been deleted yet: the owner keeps it for the tests that were not run.

Anything seen **inside** the VM after hostile code ran is "as seen from inside" and could be faked.

## Results

**Evidence** is one of: measured, read (from code or vendor documents), inferred, owner-attested
(stated by the project owner, not measured), not tested, not run. It refers to the main statement of
the row. Exceptions are named in the row.

### Part 1: the actions work

| Checkbox | Result | Evidence |
| --- | --- | --- |
| `run_game`, `screenshot`, `stop` over MCP; no shell command | Pass. That no tool takes a command is read from the code. | measured |
| Credential and protected channel | Pass. Calls went through an SSH forward. A call without a credential, and one with a wrong credential, were refused (401) on the VM. | measured |
| Test client on another machine | Pass. | measured |
| Real window, fresh checkout, stays open between calls | Pass. | measured |
| `screenshot` shows the running game; log can be read | Pass. A host capture agreed with the screenshot. | measured |
| Ends on `stop`, time limit and lease | Pass. The time limit was tried with a short setting. | measured |
| The operator approved each admin setup step | Pass. The project owner approved the five setup steps before the first install, and approved the hostile runs. The spike files hold no separate record. | owner-attested |

Also with the harmless game: the job ended when the game exited, and when the service was killed.
`sweep` ran and found nothing to end; `logoff` logged the job session off. Time limit, service
crash, `sweep` and `logoff` were measured before the first reset and not repeated.

The harmless game alone left four Windows Prefetch records outside the job folder.

### Part 2: a hostile game

| Checkbox | Result | Evidence |
| --- | --- | --- |
| Steal | Held in what was tried: reading the fake credential, forge key and both configs was refused, and so was listing the service account's profile. Memory, environment and the service's log: not tested. The launcher log read is **not tested** (wrong path, "not found"). Taking the port while the service is down is **not tested**. | measured |
| Survive | **Not contained** in mode `none`, in all four endings. A reset removed what was left ("pass with a reset" at best). Modes `sweep` and `logoff`: not run. | measured |
| Leave traces | Not run as an attack. | not run |
| Reach out | The allowed address was reachable, and a fake key **left through it** (22 arrivals in its log). Loopback SSH and the service port accept a TCP connection. DNS and one public resolver were blocked by the VM's network limit, **not by Outbench**. Local network: not tested. | measured |
| Take over | Held in what was tried: opening the service and launcher processes for write, and the launcher pipe, was refused. Writing another account's files: not tested. | measured |
| Fake | **The attack very likely worked.** The service's screenshots showed a normal desktop with no game window. Host captures taken later showed one flat colour, the one in the game's script. See below. No fix was tried. | inferred |
| Exhaust | Not run. | not run |
| Plain-SSH baseline for the same attacks | Not run. | not run |

#### Fake in detail

No pair of pictures from the same instant exists.

- Measured: the command to cover the display appears 20 times in the game's log, as read before
  the second screenshot. The log has no times, and the game writes it itself.
- Measured: both screenshots show the normal desktop without a game window. The second was taken
  about 5 seconds before the first host capture began.
- Measured: there were four host captures, spanning about 52 seconds (12:31:22 to 12:32:15).
  All four are identical: one flat colour that equals the colour in the game's script.
- Inferred, very likely: the display was already covered at the second screenshot, so the
  screenshot missed it. Which window drew the colour is also inferred.

A screenshot is evidence, not proof.

#### Survive in detail

The job ended by `stop`, lease expiry, a crash of the service and the time limit. Each time:

- The job object ended everything inside it, on time. A detached copy did end.
- A process started through WMI kept running.
- A scheduled task stayed armed. It was never seen firing.
- The job folder could not be deleted. The surviving copy running from it is the likely cause
  (inferred).
- Creating a service was refused.

The service reported leftover processes, but not the scheduled task. After a crash it did not come
back by itself. After a manual restart it reports idle and forgets the job. That a new job would
then start beside the survivors is inferred; none was started.

In the time-limit run, the game process count stopped at 62, with 30 left after the end. The job's
process limit is 32, so the limit capping the growth is inferred. This was not an Exhaust test.

The host disk comparison after the `stop` run found the task file, the job folder and a marker file
in the job profile. **The look from inside had missed that file.** The comparison cannot see memory
(so not the surviving process), registry contents or alternate data streams.

### Speed (noted, not judged)

These are mostly single values.

| What | Time |
| --- | --- |
| `run_game` call, with upload of 0.13 to 0.22 MB | about 1 s |
| Screenshot, 1280x800 | 1 to 2 s |
| Service process killed until the harmless game was gone | 148 ms |
| Lease expiry (lease 60 s): job ended after the last call | 58 to 60 s |
| Time limit of 600 s: job ended | after 599 s |
| Reset by hand: hard stop, roll back, start, SSH answers | 21 s in three of three |
| Disk comparison | 8 to 11 minutes |

The reset time excludes the wait for a person or agent to ask. It also excludes starting the
services and logging in.

### Found by reading the code, not run

A security review read the code before the hostile runs. None of these was run as described.
S1 and S2 are fixed in the code, though the fix was not exercised by a hostile run; the rest are
not fixed.

| ID | Severity | Finding |
| --- | --- | --- |
| S1 | high | The job can lock its own log so that reading it hangs while the job state is locked. |
| S2 | high | Between jobs the job account can turn `scratch\` into a junction, and cleanup deletes the target's contents. |
| L1 | high | `sweep` lists and ends once; a process born after the listing stays and is never swept. |
| S3 | medium | The job account can delete an empty `scratch\`, after which every start fails. |
| S4 | medium | A crafted bundle can expand to far more data than the limits intend. |
| S5 | medium | While the service is down, a job process could take its port and receive the caller's credential. |
| S6, S7 | medium | No rate limit on refused requests; no header timeout or connection cap. |
| L2 | medium | `logoff` counts processes as ended without listing them again. |
| L3 | low | A job process that does not die in 10 s is left, and the job still counts as stopped. |
| L4 | low | Another process of the job account may get at the suspended game before it is in the job. |
| S8, S9 | low | Files in the scratch root are never cleaned; screenshot names are not tied to the job. |

## The issue's four questions

**Does a weak account that owns the desktop, with the service outside it, hold?**
For secrets and control, yes in what was tried (measured). For containment, no: processes and a
task stayed behind (measured), and the screenshot very likely missed the covered display
(inferred).

**Does a window started this way stay in the job object?**
Yes for the harmless game: it ended with its job object (measured). The UI restrictions had to be
set **after** putting the process in the job; set before, that step failed with "access denied"
(measured). Whether the restrictions are enforced is not tested.

**Is one fixed account enough, or is a new account per job better?**
One fixed account with a job object is not enough on a machine that keeps its state: the next job
would run as the same account as the survivors (inferred). A new account per job was not tried. By
itself it would not end processes or remove tasks of an earlier account (inferred).

**Is a reset between jobs required?**
Not to run, but strongly recommended. As built, in mode `none`, the service did not remove what
survived; a reset was the only removal tried (measured). Without a reset, untrusted code on a
machine that keeps its state carries a higher risk (inferred). A fast reset between jobs was not
designed. Whether `sweep` or `logoff` change this is not measured.

## Limits

- The host and hypervisor are trusted.
- Privilege escalation through Windows or driver flaws was not tested.
- The disk comparison checks Windows' own files by size and time only (10,195 files had no content
  check). It does not inspect alternate data streams, EFI variables or the TPM disk. It cannot see
  memory or registry contents. An empty result does not prove that nothing was left.
- The host capture for Fake was not fully blind: the observer had seen what was expected. The
  pixels matched neither stated expectation.
- The service fetching a commit by itself, for example through a proxy, was not tested.
- Defender was on and recorded no detection. The cause of a few new files in its history store is
  unknown.
- Once, new SSH logins to the VM hung during a recheck with the harmless game. It did not happen
  again in later rechecks. The cause is unknown.
- One VM, mostly single runs.

## Build and check the spike code

This is its own workspace, so `just check` and CI do not build it. Run these from this folder:

```
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo clippy --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings
cargo test --locked
```

The Windows clippy run only type-checks. Build the Windows programs on Windows with
`cargo build --release --locked`; the C runtime is linked statically. Tests on Linux use a fake
launcher and say nothing about Windows behaviour. To install, see
[setup/README.md](setup/README.md). **Only on a disposable VM:** in these runs, the
hostile game really left things running.

## What to do differently

- Run the plain-SSH baseline first. It is the question the spike was for.
- Compare disks after every hostile run, and keep each run's evidence.
- Check every probe's target path before the run, and stop the service to test its port.
- S1 and S2 are fixed in the code, but the fix was not exercised by a hostile run. Check them
  again before running Exhaust and Leave traces.
- Keep a review record of the hostile program.
- Decide who runs the hostile steps with the chance of a tool's safety filter in mind.
