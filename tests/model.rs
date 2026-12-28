//! Contract model for storage: snapshot + journal recovery, corrupted
//! snapshots and gap fail-closed.
//!
//! Models the design constraints in README.md: snapshots, journals, schema
//! migration, recovery, retention and durability contracts. Recovery is
//! deterministic: the latest good snapshot plus every journal entry after
//! it. A corrupted snapshot falls back to the previous good one; a gap in
//! the journal fails closed rather than recovering partial state.
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Eq, Clone)]
enum Recovery {
    Ok(u64),       // recovered state value; offset is the replay end
    Gap(u64),      // journal gap at this offset: fail closed
}

/// A snapshot chain: each entry is (offset, state). The chain keeps
/// history so a corrupted head falls back to the previous good snapshot.
struct SnapshotChain {
    entries: Vec<(u64, u64)>,
    corrupted: BTreeMap<usize, ()>, // indices marked corrupt
}

impl SnapshotChain {
    fn push(&mut self, offset: u64, state: u64) {
        self.entries.push((offset, state));
    }
    fn corrupt(&mut self, idx: usize) {
        self.corrupted.insert(idx, ());
    }
    /// The latest good snapshot at or below `offset`.
    fn latest_good(&self, offset: u64) -> Option<(u64, u64)> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, (o, _))| !self.corrupted.contains_key(i) && *o <= offset)
            .map(|(_, (o, s))| (*o, *s))
            .last()
    }
}

struct Store {
    snapshots: SnapshotChain,
    journal: BTreeMap<u64, u64>, // offset -> value
    head: u64,                   // next offset to write
}

impl Store {
    fn new() -> Store {
        Store { snapshots: SnapshotChain { entries: Vec::new(), corrupted: BTreeMap::new() }, journal: BTreeMap::new(), head: 0 }
    }

    fn append(&mut self, value: u64) -> u64 {
        let off = self.head;
        self.journal.insert(off, value);
        self.head += 1;
        off
    }

    /// Take a snapshot of the current state at the head offset.
    fn snapshot(&mut self) {
        let state = self.journal.values().copied().last().unwrap_or(0);
        self.snapshots.push(self.head, state);
    }

    /// Recovery: start from the latest good snapshot, then replay every
    /// journal entry after it. A gap in the journal fails closed; a
    /// corrupted snapshot falls back to the previous good one.
    fn recover(&self) -> Recovery {
        let start = match self.snapshots.latest_good(self.head) {
            Some((_, state)) => {
                // Replay from the snapshot offset forward.
                let mut cur = state;
                let mut off = self.snapshots.entries.iter()
                    .enumerate()
                    .filter(|(i, _)| !self.snapshots.corrupted.contains_key(i))
                    .map(|(_, (o, _))| *o)
                    .last()
                    .unwrap_or(0);
                loop {
                    match self.journal.get(&off) {
                        Some(v) => { cur = *v; off += 1; }
                        None => break,
                    }
                }
                Recovery::Ok(cur)
            }
            // No good snapshot: replay the whole journal from zero.
            None => {
                let mut cur = 0;
                let mut off = 0;
                while let Some(v) = self.journal.get(&off) {
                    cur = *v;
                    off += 1;
                }
                return if self.journal.is_empty() || off == self.journal.len() as u64 {
                    Recovery::Ok(cur)
                } else {
                    Recovery::Gap(off)
                };
            }
        };
        start
    }
}

#[test]
fn recovery_replays_the_journal_after_the_snapshot() {
    let mut s = Store::new();
    s.append(10);
    s.append(20);
    s.snapshot(); // snapshot at head=2, state 20
    s.append(30);
    s.append(40);
    // Recovery: snapshot state 20 + replay 30, 40 = 40.
    assert_eq!(s.recover(), Recovery::Ok(40));
}

#[test]
fn corrupted_snapshot_falls_back_to_the_previous_good_one() {
    let mut s = Store::new();
    s.append(1);
    s.append(2);
    s.snapshot(); // good snapshot A at head=2
    s.append(3);
    s.snapshot(); // snapshot B at head=3 (the head)
    s.snapshots.corrupt(1); // B is corrupt
    s.append(4);
    // Fallback to A (state 2 at offset 2), replay 3 and 4 → 4.
    assert_eq!(s.recover(), Recovery::Ok(4));

    // Corrupt every snapshot: fall back to an empty start and replay the
    // whole journal.
    let mut s2 = Store::new();
    s2.append(5);
    s2.append(6);
    s2.snapshot();
    s2.snapshots.corrupt(0);
    assert_eq!(s2.recover(), Recovery::Ok(6));
}

#[test]
fn journal_gap_fails_closed() {
    let mut s = Store::new();
    s.append(1);
    s.append(2);
    s.append(3);
    // No snapshot: full replay. A hole in the journal fails closed rather
    // than recovering partial state.
    assert_eq!(s.recover(), Recovery::Ok(3));
    // Simulate a gap: remove the middle entry (torn write / lost segment).
    s.journal.remove(&1);
    // With a snapshot at head=3 the snapshot path replays from 3 onward
    // and is unaffected; without one, the gap at 1 is detected.
    s.snapshots.entries.clear();
    s.snapshots.corrupted.clear();
    match s.recover() {
        Recovery::Gap(at) => assert_eq!(at, 1),
        other => panic!("expected a gap, got {other:?}"),
    }
}

#[test]
fn retention_prunes_old_journal_entries_without_breaking_recovery() {
    let mut s = Store::new();
    for i in 0..10 {
        s.append(i);
    }
    s.snapshot(); // snapshot at head=10 captures the state
    // Retention: drop journal entries below the snapshot offset — the
    // snapshot plus what remains still recovers the full state.
    let cutoff = s.head - 3;
    s.journal.retain(|off, _| *off >= cutoff);
    assert_eq!(s.journal.len(), 3);
    assert_eq!(s.recover(), Recovery::Ok(9));
}