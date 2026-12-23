use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;
use std::time::Instant;

use super::payload_queue::PayloadQueue;
use super::pending_queue::PendingQueue;
use crate::association::path::Snapshot;
use crate::chunk::chunk_payload_data::ChunkPayloadData;
use crate::util::sna32lt;

#[cfg(test)]
#[path = "outbound_queue_test.rs"]
mod tests;

/// Coordinates the existing flat pending queue and TSN-indexed flight queue.
/// Message tags identify siblings without retaining a per-message allocation
/// or requiring their TSNs to be consecutive. Only abandonment scans siblings.
#[derive(Debug, Default)]
pub(crate) struct OutboundQueue {
    pending: PendingQueue,
    inflight: PayloadQueue,
    next_message_id: u64,
    next_unstarted_message_id: u64,
    /// Whether a chunk with a deadline ever entered the flight queue. Until one
    /// does, nothing in flight can expire and `expired_inflight` has no scan to make.
    timed_inflight: bool,
    /// Chunks that count as lost, in the order to send them again. Ones that arrived or
    /// were abandoned meanwhile are skipped when their turn comes.
    lost: VecDeque<u32>,
}

impl OutboundQueue {
    pub(crate) fn next_message_id(&self) -> u64 {
        self.next_message_id
    }

    pub(crate) fn push(&mut self, chunks: Vec<ChunkPayloadData>) {
        if chunks.is_empty() {
            return;
        }
        let message_id = self.next_message_id;
        // Never alias a still-queued message, even on counter exhaustion.
        self.next_message_id = message_id.checked_add(1).expect("message ID exhausted");
        for mut chunk in chunks {
            chunk.message_id = message_id;
            self.pending.push(chunk);
        }
    }

    pub(crate) fn peek_pending(&self) -> Option<&ChunkPayloadData> {
        self.pending.peek()
    }

    pub(crate) fn start_timed_messages(&mut self, now: Instant) {
        if self.next_unstarted_message_id != self.next_message_id {
            self.pending
                .start_timed_messages(self.next_unstarted_message_id, now);
            self.next_unstarted_message_id = self.next_message_id;
        }
    }

    /// Discard an expired, entirely unsent head message without allocating a TSN.
    pub(crate) fn expire_pending(&mut self, now: Instant) -> Option<(u16, bool, usize)> {
        let chunk = self.pending.peek()?;
        if !chunk.beginning_fragment
            || chunk.user_data.is_empty()
            || chunk.payload_type == crate::PayloadProtocolIdentifier::Dcep
            || !chunk.deadline.is_some_and(|deadline| now >= deadline)
        {
            return None;
        }
        let stream = chunk.stream_identifier;
        let unordered = chunk.unordered;
        let message_id = chunk.message_id;
        let bytes = self.pending.remove_message(message_id, |_| {});
        if !unordered {
            self.pending.compact_ordered_ssns(stream);
        }
        Some((stream, unordered, bytes))
    }

    /// Assign the next TSN and retain the chunk in the hash-indexed flight queue.
    pub(crate) fn send_next(
        &mut self,
        next_tsn: &mut u32,
        now: Instant,
        snapshot: Snapshot,
    ) -> Option<ChunkPayloadData> {
        self.start_timed_messages(now);
        let c = self.pending.peek()?;
        let mut chunk = self.pending.pop(c.beginning_fragment, c.unordered)?;
        chunk.tsn = *next_tsn;
        *next_tsn = next_tsn.wrapping_add(1);
        chunk.since = Some(now);
        chunk.nsent = 1;
        chunk.snapshot = snapshot;
        self.push_inflight(chunk.clone());
        Some(chunk)
    }

    /// The one way into the flight queue. A chunk that has a deadline got it while
    /// pending, so whether anything in flight can expire is known from here.
    fn push_inflight(&mut self, chunk: ChunkPayloadData) {
        self.timed_inflight |= chunk.deadline.is_some();
        self.inflight.push_no_check(chunk);
    }

    pub(crate) fn get(&self, tsn: u32) -> Option<&ChunkPayloadData> {
        self.inflight.get(tsn)
    }

    pub(crate) fn get_mut(&mut self, tsn: u32) -> Option<&mut ChunkPayloadData> {
        self.inflight.get_mut(tsn)
    }

    pub(crate) fn pop(&mut self, tsn: u32) -> Option<ChunkPayloadData> {
        self.inflight.pop(tsn)
    }

    pub(crate) fn mark_as_acked(&mut self, tsn: u32) -> usize {
        self.inflight.mark_as_acked(tsn)
    }

    pub(crate) fn is_abandoned(&self, tsn: u32) -> bool {
        self.inflight.get(tsn).is_some_and(|c| c.abandoned)
    }

    /// Mark every sibling, irrespective of its TSN, and release pending payload.
    /// Reserve a terminal TSN for the unsent tail so FORWARD-TSN advances even if every
    /// transmitted fragment arrived but its SACK was lost. Return buffer credit
    /// to release; TSN reservation and cursor advancement happen together here.
    pub(crate) fn abandon(&mut self, tsn: u32, next_tsn: &mut u32) -> Option<(u16, usize)> {
        let chunk = self.inflight.get(tsn)?;
        let stream = chunk.stream_identifier;
        let message_id = chunk.message_id;
        if chunk.abandoned {
            return Some((stream, 0));
        }
        self.abandon_message(message_id, stream, next_tsn)
    }

    /// A cumulatively acknowledged prefix may no longer have an inflight anchor.
    pub(crate) fn expire_pending_tail(
        &mut self,
        now: Instant,
        next_tsn: &mut u32,
    ) -> Option<(u16, u64, usize)> {
        let chunk = self.pending.peek()?;
        if chunk.beginning_fragment
            || chunk.payload_type == crate::PayloadProtocolIdentifier::Dcep
            || !chunk.deadline.is_some_and(|deadline| now >= deadline)
        {
            return None;
        }
        let message_id = chunk.message_id;
        self.abandon_message(message_id, chunk.stream_identifier, next_tsn)
            .map(|(id, bytes)| (id, message_id, bytes))
    }

    fn abandon_message(
        &mut self,
        message_id: u64,
        stream: u16,
        next_tsn: &mut u32,
    ) -> Option<(u16, usize)> {
        let inflight_bytes = self.inflight.abandon_message(message_id);
        let mut terminal = None;
        let bytes = self.pending.remove_message(message_id, |mut chunk| {
            chunk.user_data.clear();
            terminal = Some(chunk);
        });
        if let Some(mut chunk) = terminal {
            // These bytes have never been assigned TSNs or transmitted. One
            // empty terminal marker suffices to skip the whole tail, avoiding
            // an inflight map entry for every discarded fragment.
            chunk.tsn = *next_tsn;
            *next_tsn = next_tsn.wrapping_add(1);
            chunk.beginning_fragment = false;
            chunk.ending_fragment = true;
            chunk.abandoned = true;
            chunk.retransmit = false;
            self.push_inflight(chunk);
        }
        Some((stream, bytes + inflight_bytes))
    }

    /// Expired messages with outstanding DATA or an unsent tail. Fully delivered
    /// messages are excluded. Collect before abandonment mutates the queues so
    /// expiry is independent of send limits.
    pub(crate) fn expired_inflight(&self, now: Instant) -> Vec<u32> {
        if !self.timed_inflight {
            return Vec::new();
        }
        self.inflight
            .sorted
            .iter()
            .copied()
            .filter(|tsn| {
                self.inflight.get(*tsn).is_some_and(|c| {
                    !c.abandoned
                        && c.deadline.is_some_and(|deadline| now >= deadline)
                        && (!c.acked || self.pending.contains_message(c.message_id))
                })
            })
            .collect()
    }

    /// Everything under way counts as lost.
    pub(crate) fn mark_all_to_retransmit(&mut self) {
        self.lost.clear();
        let inflight = &mut self.inflight;
        for i in 0..inflight.sorted.len() {
            let tsn = inflight.sorted[i];
            inflight.mark_lost(tsn);
            if inflight.get(tsn).is_some_and(|c| c.retransmit) {
                self.lost.push_back(tsn);
            }
        }
    }

    /// One chunk counts as lost. Returns its size.
    pub(crate) fn mark_lost(&mut self, tsn: u32) -> usize {
        let bytes = self.inflight.mark_lost(tsn);
        self.lost.push_back(tsn);
        bytes
    }

    /// The next lost chunk to send again.
    pub(crate) fn next_lost(&mut self) -> Option<u32> {
        while let Some(tsn) = self.lost.front() {
            if self.inflight.get(*tsn).is_some_and(|c| c.retransmit) {
                return Some(*tsn);
            }
            self.lost.pop_front();
        }
        None
    }

    /// Send a lost chunk again.
    pub(crate) fn send_again(
        &mut self,
        tsn: u32,
        now: Instant,
        snapshot: Snapshot,
    ) -> Option<ChunkPayloadData> {
        let c = self.inflight.unmark_lost(tsn)?;
        c.since = Some(now);
        c.nsent += 1;
        c.snapshot = snapshot;
        Some(c.clone())
    }

    /// The chunks which were sent before the chunk `newest` (sent at `sent`) and have not
    /// arrived `patience` after they were sent, and when the next one will be that late.
    pub(crate) fn sent_before(
        &self,
        sent: Instant,
        newest: u32,
        now: Instant,
        patience: Duration,
    ) -> (Vec<u32>, Option<Instant>) {
        let mut lost = vec![];
        let mut wake: Option<Instant> = None;
        for &tsn in &self.inflight.sorted {
            let Some(c) = self.inflight.get(tsn) else {
                continue;
            };
            let Some(since) = c.since else {
                continue;
            };
            if since > sent || (since == sent && !sna32lt(tsn, newest)) {
                if c.nsent == 1 {
                    break; // all that follow were sent later still
                }
                continue;
            }
            if c.acked || c.abandoned || c.retransmit {
                continue;
            }
            let late = since + patience;
            if late <= now {
                lost.push(tsn);
            } else {
                wake = Some(wake.map_or(late, |w| w.min(late)));
            }
        }
        (lost, wake)
    }

    /// Bytes on their way: neither arrived nor lost.
    pub(crate) fn pipe(&self) -> usize {
        self.inflight.pipe()
    }

    pub(crate) fn pending_contains_stream(&self, stream: u16) -> bool {
        self.pending.contains_stream(stream)
    }

    pub(crate) fn contains_stream(&self, stream: u16) -> bool {
        self.pending_contains_stream(stream) || self.inflight.contains_stream(stream)
    }

    pub(crate) fn pending_len(&self) -> usize {
        self.pending.len()
    }

    pub(crate) fn pending_bytes(&self) -> usize {
        self.pending.get_num_bytes()
    }

    pub(crate) fn earliest_outstanding_tsn(&self) -> Option<u32> {
        self.inflight.sorted.iter().copied().find(|tsn| {
            self.inflight
                .get(*tsn)
                .is_some_and(|c| !c.acked && !c.abandoned)
        })
    }

    pub(crate) fn inflight_len(&self) -> usize {
        self.inflight.len()
    }

    pub(crate) fn inflight_bytes(&self) -> usize {
        self.inflight.get_num_bytes()
    }
}
