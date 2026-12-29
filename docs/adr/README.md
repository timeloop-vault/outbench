# Architecture decision records

An architecture decision record (ADR) is a short document that captures one significant decision:
the situation that forced it, what was decided, what else was considered, and what follows from
it. The log is append-only history. It lets a later reader see why the project looks the way it
does, not only what it looks like.

## Format

We use a trimmed [MADR](https://adr.github.io/madr/) format. It is lightweight, plain markdown,
and it always shows the alternatives that were weighed. A decision without its rejected options
is hard to revisit, because the reader cannot tell whether an option was ignored or rejected for
good reasons. The template is in [template.md](template.md).

## Index

| ADR | Title | Status | Date |
| --- | --- | --- | --- |
| 0001 | [Rust, and the unsafe rule](0001-rust-and-the-unsafe-rule.md) | Accepted | 2026-12-28 |
| 0002 | [Reset between jobs (recommended)](0002-reset-the-machine-between-untrusted-jobs.md) | Proposed | 2026-12-29 |

## Status vocabulary

- **Proposed**: written, not yet accepted by the project owner. Not binding.
- **Accepted**: in force.
- **Superseded**: replaced by a later ADR. The status line names it, for example
  `Superseded by ADR-0012`.
- **Rejected**: considered and turned down. Kept so the question is not reopened blindly.

"Amended" is not a status. It is a dated line in the header of an ADR that stays in force. It names
the later ADR, or the finding, that changed a part of it.

## How to add an ADR

1. Copy `template.md` to `NNNN-short-title.md`. Use the next free four-digit number and a
   kebab-case title.
2. Fill in every section. Name real alternatives and the honest downsides of the choice.
3. Set the status to Proposed. It becomes Accepted only when the project owner accepts it.
4. Add a row to the index table above.
5. Never rewrite the decision of an accepted ADR. If the decision changes, write a new ADR that
   supersedes it, and mark the old one `Superseded by ADR-NNNN`. Small fixes to wording or links
   are fine.

Every spike under `spikes/<name>/` ends with a proposed ADR that records what the spike found
and what it recommends.
