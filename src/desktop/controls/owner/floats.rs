use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};
use tokio::time::Instant;

const FLOAT_GAP: Duration = Duration::from_millis(45);

#[derive(Default)]
pub(super) struct FloatQueue {
    next: HashMap<u16, Instant>,
    pending: BTreeMap<u16, (f32, Instant)>,
}

impl FloatQueue {
    pub fn clear(&mut self) {
        self.next.clear();
        self.pending.clear();
    }

    pub fn push(&mut self, slot: u16, value: f32, now: Instant) -> bool {
        let due = self.next.get(&slot).copied().unwrap_or(now);
        if now >= due {
            self.pending.remove(&slot);
            self.next.insert(slot, now + FLOAT_GAP);
            true
        } else {
            self.pending.insert(slot, (value, due));
            false
        }
    }

    pub fn next_due(&self) -> Option<Instant> {
        self.pending.values().map(|(_, due)| *due).min()
    }

    pub fn take_due(&mut self, now: Instant) -> Vec<(u16, f32)> {
        let ready: Vec<u16> = self
            .pending
            .iter()
            .filter_map(|(&slot, &(_, due))| (due <= now).then_some(slot))
            .collect();
        let mut out = Vec::with_capacity(ready.len());
        for slot in ready {
            if let Some((value, _)) = self.pending.remove(&slot) {
                self.next.insert(slot, now + FLOAT_GAP);
                out.push((slot, value));
            }
        }
        out
    }
}
