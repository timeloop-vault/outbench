# 0002. Reset between jobs (recommended)

- Status: Accepted
- Date: 2026-12-29

## Context

[Issue #3](https://github.com/timeloop-vault/outbench/issues/3) asked whether Outbench can give an
agent useful actions on a real machine and contain its code better than plain SSH does. A
[spike](../../spikes/windows-containment/README.md) built a first design on a disposable Windows
VM: the service under its own account without the desktop, a small LocalSystem launcher that starts
only configured programs, and jobs under one fixed weak account, in a job object.

What the spike found, mostly in single runs:

- The actions worked with a harmless game (measured).
- A hostile game could not read the fake credential, forge key or configs, or open the service,
  launcher processes for writing, or the launcher pipe (measured; other routes are not tested).
- In all four ways of ending a job, with nothing done beyond the job object, a process started
  through WMI kept running, a scheduled task stayed armed and the job folder could not be deleted
  (measured; seen from inside, and partly by a disk comparison from the host).
- After a crash and restart the service reports idle and forgets the job (measured). That the next
  job would start beside the survivors is inferred; by the code, an idle service accepts one.
- A fake key left through the one allowed address (measured).
- The service's screenshots showed a normal desktop, and host captures taken seconds later showed
  one flat colour, the colour in the game's script (measured). That the screenshot missed an already
  covered display is very likely (inferred). No pair of pictures from the same instant exists.
- The plain-SSH baseline then ran for all seven attacks, and four further runs under Outbench on
  the fixed build (Survive with `sweep` and `logoff`, Leave traces, Exhaust) (measured). **The
  comparison with plain SSH is answered on one point:** the job object capped the Exhaust job's
  processes and memory where the baseline capped neither; elsewhere the two are much the same.
  See the spike README, Parts 3 and 4.

## Decision

**Change** the first design. Do not build it as it is, and do not stop.

- We will keep the two-part design, **provisionally**: the service under its own account without the
  desktop, and a tiny LocalSystem launcher that starts only configured programs. Three review
  findings are to be fixed and tested before anyone relies on the split: a job can hang the service
  (S1), a job can make cleanup delete the service's own files (S2), and a job could get the caller's
  credential while the service is down (S5).
- We **strongly recommend** a reset of the machine to a known state after every job. Outbench can
  run and do its job without one. The risk of tampering, and of one job affecting a later job or the
  machine, is then higher.
- We treat the machine as dirty once any job has started, however it ends: stop, lease, time limit
  or crash. We recommend that the service records this across restarts and refuses new work until a
  reset.
- We recommend the reset at the moment a job ends, not when the next one starts, and counting the
  job as unfinished until then. Survivors keep running while the machine is idle, and can be
  expected to reach the allowed address (inferred).
- We treat an allowed network address as a way out for data. Limits on other machines' addresses
  belong outside the machine that runs jobs.
- A screenshot is evidence, not proof. No check may rest on it alone.
- A new account per job stays an option, untried. `sweep` and `logoff` are now measured (Part 4
  of the spike README): they end the job's processes and remove the job and scratch folders, but
  the marker file and the scheduled task stay, so a reset is still the only removal of those.

This ADR does not relax [the contract](../../README.md), and exempts no job as "trusted". A later
ADR may do either. Without a reset, the contract's promise that nothing left behind reaches the
next job is not met.

### Why, and how strong the case is

The two-part design is kept, for now, because it kept the secrets away from the job in every probe
that ran. The reset is recommended because, as built (after-job mode `none`), the service did not
remove what survived, and a reset was the only removal tried.

The weak points:

- The case no longer rests on mode `none` alone: `sweep` and `logoff` are measured (Part 4).
  They end the job's processes and remove the job and scratch folders, with limits:
  - `logoff` ends one session only, and reports the list from before the logoff without listing
    again (finding L2).
  - After `logoff`, the next start needs the job account logged on again. The launcher refuses with
    "no session at the console" or "nobody is logged on", and the setup scripts do not arrange it.
  - Neither mode sees survivors of earlier jobs. The launcher counts them into the next baseline, so
    it neither reports nor sweeps them.
- Both only end processes, so the scheduled task and the marker file stay (measured). The job
  folder is removed with them (measured).
- Leave traces was run in the baseline and under Outbench: its markers stay outside the job
  folder in every mode (measured), so the reset remains the only removal of them.
- A reset was only done by hand, from a snapshot. A fast reset between jobs is not designed, and
  nothing shows that it is practical.
- The result is safer than plain SSH on the one measured point: the job object capped the
  Exhaust job's processes and memory where the baseline capped neither (Part 4). Elsewhere the
  two are much the same.
- The security review found flaws by reading the code (two high in the service, one high in the
  launcher, others lower). S1 and S2 are fixed in the code and unit-tested, though neither test
  forces the real case; the rest were not run or fixed. "Kept the secrets away" means only what
  was tried.

## Alternatives considered

| Option | What it would have given us | Why not chosen |
| --- | --- | --- |
| Build the first design as it is | The least work, and it runs on an ordinary PC. | Code a job started outlived the job, and the next job would share its account. This breaks the contract. |
| Stop | No service to secure and maintain. | The actions work and the account split held in what was tried. For the leftovers there is a candidate answer, a reset, not yet designed or costed. The fooled screenshot, the review findings and loopback reach stay open. |
| A new account per job | No shared account between jobs, on a machine that keeps its state. | Not tried. It does not by itself end an earlier account's processes or remove its tasks (inferred), and places any user can write to stay shared (not tested). |
| `sweep` or `logoff` after each job | Cheap, and no reset. | Run against the hostile game (Part 4): they end the job's processes and remove the job and scratch folders, but the marker file and the scheduled task stay, so a reset is still recommended. A code review found gaps in both. |

## Consequences

Easier:

- The split between service, launcher and job account can carry into the product, if the three
  findings are fixed.
- With a reset, leftovers on the machine need not be listed and removed one by one.

Harder, and risks:

- To follow the recommendation, Outbench needs a machine it can reset, such as a VM. The reset is to
  be controlled from outside the job's reach. This is new scope: VM management is listed as out of
  scope in the [README](../../README.md).
- An ordinary PC, or any machine that keeps its state, carries a higher risk with untrusted jobs.
- With a reset, jobs get slower, which cuts into the fast loop Outbench is meant for.
- Caches outside the checkout need to survive a reset and still be safe from the job. This is open.
- Points of the contract that the first design does not meet, numbered as in
  [AGENTS.md](../../AGENTS.md):
  - 2, the job's whole process tree is ended: a WMI start gets out of it. This stays unmet with a
    reset. A reset after the job limits how long the process lives, but is not a tree kill.
  - 4, nothing a job leaves behind reaches the next job: the leftovers stay where the next job runs
    (that they reach it is inferred). A reset is meant to restore this.
  - 5, a job reaches only allowed addresses: the job connected to SSH and the service port on
    loopback. A network limit outside the machine cannot restrict loopback. The blocks seen on DNS
    and a public resolver were the VM's network setup, not Outbench's. The local network was not
    tested.
- Data a job may read can leave through any allowed address.

To measure before anyone relies on this for untrusted code:

Measured since this ADR was written (the spike README, Parts 3 and 4):

1. The same attacks over plain SSH.
2. Leave traces and Exhaust.
3. Survive with `sweep` and `logoff`.
4. The review findings S1 and S2, fixed and unit-tested.

Still to measure:

1. Survive with a new account per job.
2. The remaining review findings, run and then fixed.
3. A reset between jobs: its cost, and that a job cannot prevent or survive it.
4. Privilege escalation through Windows or driver flaws, which the spike did not test.
5. The service fetching a commit by itself. The spike sent a bundle in and did not test a fetch,
   for example through a proxy that needs a credential the job cannot read.

## Open questions

- Who resets the machine, and how does the service learn that it is clean?
- Where does the memory of an unfinished job live, so that a job cannot change it and a reset does
  not wrongly erase it?
- Do caches live outside the machine?
