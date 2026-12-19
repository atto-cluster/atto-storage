# Testing

This repo is qualified by a Rust contract model plus an Atto fixture, per
the mandatory language policy in README.md: Rust and Atto are the only
implementation and testing languages, negative cases are required, skipped
cases never count as passing, and runs record exact revisions and outcomes.

## How to run

```bash
cargo test --all-targets
```

The CI contract workflow (`.github/workflows/contract.yml`) runs the same
command on every push and pull request.

## Rust contract model — `tests/model.rs`

A std-only model of the storage contract: durable-before-ack writes,
read-your-writes, corruption detection and compaction preservation. Each
rule carries a positive and a negative case:

- `a_write_is_durable_before_its_ack` — the ack is a durability promise.
- `reads_observe_their_writes` — read-your-writes on any replica.
- `a_corrupt_segment_is_detected` — a checksum mismatch quarantines.
- `compaction_preserves_live_data` — dead entries go, live keys stay.

Seeded tests use a deterministic LCG so a failure is replayable from the
same seed.

## Atto fixture — `atto/storage.atto`

The same rules expressed in Atto. Marked NOT_EXECUTED: the Atto backend
for this repo is not yet verified, so the fixture is a written contract,
not a passing test, until a backend runs it. Outcomes will be recorded
here with the exact revision.

## Qualification areas

Derived from the README mission: durable storage, recovery and
compaction. Covered today by the durability and corruption cases;
crash-recovery point-in-time semantics are tracked as an issue.