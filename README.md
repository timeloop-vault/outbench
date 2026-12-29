# outbench

> **Status: an early idea. There is no product code yet**, only this description, the project's
> rules, a placeholder crate and a [throwaway spike](spikes/windows-containment/README.md).
> Everything below may change.

Outbench will be a small service that runs on a development machine and offers **named actions**.
The machine's operator sets them up, for example `build`, `run_game`, `screenshot`, `send_input`
and `stop`. A caller asks for an action by name. It cannot send a shell command.

- The callers are programs such as [Workcell](https://github.com/timeloop-vault/workcell). An agent
  step calls the actions over MCP. A workflow step without an agent calls the same actions over
  HTTP.
- The call goes through a gateway that adds the credential. An agent never sees it.
- To have code built or run, the caller pushes a commit to a forge and names it in the call.
- The service returns compile errors, logs and artifacts such as screenshots.
- It serves one job at a time, under a lease.

It is meant for the fast loop inside one agent session, with many calls. Despite the name it is not
a benchmark tool: the name means a workbench *outside* the cell, the Linux container the agent runs
in.

## How it works

```mermaid
flowchart TD
  C["Caller: agent step (MCP) or workflow step (HTTP)"]
  G["Gateway: adds the credential"]
  O["Outbench: service account"]
  J["Job: separate account"]
  C -- "1" --> G
  G -- "2" --> O
  O -- "3" --> J
  J -- "4" --> O
  O -- "5" --> G
  G -- "6" --> C
```

*Figure: one call. This is the plan, nothing here is built. It renders the steps below; the
text is authoritative.*

1. The caller asks for an action.
2. The gateway adds the credential and passes the call to Outbench, which runs under its own
   service account.
3. Outbench starts a job on a fresh checkout of the named commit, or acts on the job that is open.
   Job code runs under another account, not the service's.
4. Outbench collects what the job produced: errors, logs and artifacts.
5. It sends the result to the gateway.
6. The gateway passes the result to the caller.

### Actions and jobs

An action such as `run_game` starts a job on a named commit. The job can stay open: the game keeps
running while `screenshot`, `send_input` and reading the log act on it. An open job ends on `stop`
or another cancel, at a time limit or when the lease ends.

### An example agent step

This only illustrates the idea. It is not a fixed API.

1. The agent's commit is pushed to the forge.
2. The agent calls `run_game` with that commit and the name of a test script in it.
3. It calls `screenshot` while the game runs.
4. It reads the log.
5. It calls `stop`.

### How it differs from SSH and CI

- **SSH** runs any command the caller sends. Outbench runs only the actions the operator set up.
- **A CI runner** runs one script and gives one result. An Outbench job can stay open and take more
  calls. A one-shot build and test of a commit is a CI runner's work. `build` is still a useful
  action as one part of an interactive loop.

### What named actions do not protect against

Named actions restrict what a caller can ask for. They do **not** restrict what the agent's own code
does once an action runs it.

The protection under every action is the job contract below: a separate account, a lease, the
process-tree kill and the rest. It is not the product, but the actions depend on it. If Outbench
were no safer than plain SSH, there would be no point in it. That is still to be shown.

## Why

[Workcell](https://github.com/timeloop-vault/workcell) runs coding agents in Linux containers. Some work needs a real machine: a Windows build, a GPU, a device or a desktop.

- Workcell decided to build only the route to a service like this, not the service itself: [ADR-0038](https://github.com/timeloop-vault/workcell/blob/main/docs/adr/0038-remote-tools-workcell-builds-the-route.md).
- Desk research for Workcell found no existing program that offers the whole job contract of ADR-0038. CI runners, editor tool servers and UI drivers each cover a part: [Dev machines](https://github.com/timeloop-vault/workcell/blob/main/docs/dev-machines.md).

## Platforms

Windows, macOS and Linux, starting with Windows. Linux is included because a job may need a GPU, a device or a desktop that a container does not have.

## The contract

What the service should promise its caller. It builds on the expectations in ADR-0038.

- Named actions over MCP and HTTP, set up by the machine's operator. No action accepts a shell
  command.
- Start, ask, cancel and result over MCP and HTTP, on a named commit.
- One job at a time. The desktop, the GPU and ports are exclusive resources.
- A lease: asking renews it, and the job ends when the caller goes away.
- A time limit per step and for the whole job.
- The result names the commit that was built and gives a digest per artifact.
- It ends the job's whole process tree (a job object on Windows, a process group or cgroup elsewhere).
- Its own credential, and any key it uses to read from the forge, are kept from the account that runs jobs.
- A fresh checkout per job, with caches kept outside it.
- Nothing a job leaves behind reaches the next job. This includes caches: a job cannot change what a
  later job reads from one.
- A job reaches only the network addresses it is allowed to reach.
- A job cannot control the service, another account's files or other windows on the desktop.
- A protected channel: TLS or an SSH forward.
- It says whether the machine has a logged-in desktop session.

## Not in scope

- Build logic, UI automation, editor knowledge, VM management and signing.
- Replacing existing tools. An action is set up by the operator and may be backed by one. Outbench
  starts that tool inside a job and stops it with the job.
- One-shot CI jobs. A CI runner does those.

## Suggested order

1. A spike, [issue #3](https://github.com/timeloop-vault/outbench/issues/3): `run_game`,
   `screenshot` and `stop` over MCP on Windows with a real window. Then the same with a hostile
   game, to see whether it is contained.
2. Windows, first without a window: named actions over MCP, commit, fresh checkout, second account,
   network limits, nothing left for the next job, full process-tree kill, lease, limits, digests.
3. HTTP for callers without an agent.
4. A helper in the logged-in desktop session, for work that needs a window. Then `send_input`.
5. Start an editor's or a UI driver's tool server inside a job, and pass calls to it.
6. macOS, then Linux.

## Open questions

For a prototype to settle:

- Which account owns the desktop when job code runs under a second account?
- Does each job get a new account, or do jobs use a fixed one?
- Does a job need a VM of its own?
- Does a window started through the helper stay in the job's process group?
- Does the chosen design really keep the service's credential from job code?
- macOS: how should the one-time screen capture consent be handled, and work started over SSH into
  the GUI session?

## Contributing

- [AGENTS.md](AGENTS.md): the rules for everyone who changes this repo, human or agent.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to contribute.
- [SECURITY.md](SECURITY.md): how to report a vulnerability.
- [Architecture decision records](docs/adr/README.md): what was decided and why.

## Licence

[MIT](LICENSE)
