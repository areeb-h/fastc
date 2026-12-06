# ADR 0001: Decision records

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

Helix changed `/`, `std` and name resolution after release, because their
semantics were settled by the code that happened to be written first.
fastc's design doc (§13) asks for an ADR for every semantic decision; this
one sets how they are kept.

## Decision

- ADRs live in `docs/adr/`, numbered from 0001, named `NNNN-short-title.md`.
- Each has Status, Date, Context, Decision, Rejected alternatives and
  Consequences. Helix's ADRs are cited as "Helix ADR n", with the lesson
  stated, so the reader doesn't need the Helix repo.
- An ADR is written and accepted before the code it governs. A changed
  decision gets a new ADR that supersedes the old one; the old one's status
  says so, and its text stays as it was.
- `docs/roadmap.md` says which ADRs each phase needs.

## Rejected alternatives

- **Continuing Helix's numbering.** fastc is a separate language; mixed
  numbering would make "ADR 20" ambiguous.
- **Decisions only in `design.md`.** The design doc describes the current
  language; ADRs record why, including what was rejected.

## Consequences

The design doc may summarize a decision but links its ADR for the reasons.
