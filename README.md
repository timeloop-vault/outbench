# outbench

> **Status: an early idea. There is no service code yet**, only this description, the project's rules and a placeholder crate. Everything below may change.

Outbench will be a small service that runs on a development machine and does work for a coding agent, or a workflow step, that lives somewhere else.

- The caller pushes a commit to a forge and asks the service to build and run it.
- The service returns compile errors, logs and artifacts such as screenshots.
- It serves one job at a time, under a lease.

It is meant for the fast loop inside one agent session, with many calls. It is not a CI runner, and despite the name it is not a benchmark tool: the name means a workbench *outside* the cell, the Linux container the agent runs in.

## Why

[Workcell](https://github.com/timeloop-vault/workcell) runs coding agents in Linux containers. Some work needs a real machine: a Windows build, a GPU, a device or a desktop.

- Workcell decided to build only the route to a service like this, not the service itself: [ADR-0038](https://github.com/timeloop-vault/workcell/blob/main/docs/adr/0038-remote-tools-workcell-builds-the-route.md).
- Desk research for Workcell found no existing program that offers the whole job contract of ADR-0038. CI runners, editor tool servers and UI drivers each cover a part: [Dev machines](https://github.com/timeloop-vault/workcell/blob/main/docs/dev-machines.md).

## Platforms

Windows, macOS and Linux, starting with Windows. Linux is included because a job may need a GPU, a device or a desktop that a container does not have.

## The contract

What the service should promise its caller. It builds on the expectations in ADR-0038.

- Start, ask, cancel and result over HTTP, on a named commit.
- One job at a time. The desktop, the GPU and ports are exclusive resources.
- A lease: asking renews it, and the job ends when the caller goes away.
- A time limit per step and for the whole job.
- The result names the commit that was built and gives a digest per artifact.
- It ends the job's whole process tree (a job object on Windows, a process group or cgroup elsewhere).
- Its own credential, and any key it uses to read from the forge, are kept from the account that runs jobs.
- A fresh checkout per job, with caches kept outside it.
- A protected channel: TLS or an SSH forward.
- It says whether the machine has a logged-in desktop session.

## Not in scope

- Build logic, UI automation, editor knowledge, VM management and signing.
- Outbench starts existing tools inside a job and stops them with it. It does not replace them.

## Suggested order

1. Windows, without a window: commit, fresh checkout, second account, full process-tree kill, lease, limits, digests.
2. A helper in the logged-in desktop session, for work that needs a window.
3. Start an editor's or a UI driver's tool server inside a job, and pass calls to it.
4. macOS, then Linux.

## Open questions

For a prototype to settle:

- Which account owns the desktop when job code runs under a second account?
- Does a window started through the helper stay in the job's process group?
- Can job code read the service's credential?
- macOS: how should the one-time screen capture consent be handled, and work started over SSH into the GUI session?

Before it grows, one cheaper alternative should be tried: a single long CI job that holds the tool servers.

## Contributing

- [AGENTS.md](AGENTS.md): the rules for everyone who changes this repo, human or agent.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to contribute.
- [SECURITY.md](SECURITY.md): how to report a vulnerability.
- [Architecture decision records](docs/adr/README.md): what was decided and why.

## Licence

[MIT](LICENSE)
