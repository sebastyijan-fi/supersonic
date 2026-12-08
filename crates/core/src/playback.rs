//! What a player fetches of a track, and when (ADR 0020).
//!
//! A listener who skips after a few seconds should not have cost anyone
//! the whole track; a listener who stays should not make a phone's radio
//! wake every ten seconds to top a buffer up. So a player keeps a window
//! ahead of the playhead until the listener has stayed for a while, and
//! then takes the rest of the track in one go. The start of the next
//! queued track is fetched ahead, so that it starts at once.
//!
//! Everything here is arithmetic on a rendition's size, duration and seek
//! table. Byte positions in a variable-bitrate file are estimates unless
//! the seek table gives them; the functions err on the side of fetching a
//! little more.

use std::ops::Range;

use crate::chunk::CHUNK_SIZE;
use crate::manifest::SEEK_INTERVAL_MS;

/// How far ahead of the playhead a player keeps fetched while the
/// listener may still skip, in milliseconds.
pub const FETCH_WINDOW_MS: u64 = 35_000;
/// Once the listener has listened to this much of a track, the rest of
/// it is fetched at once, in milliseconds.
pub const BURST_AFTER_MS: u64 = 30_000;
/// How much of the start of the next queued track is fetched ahead, in
/// bytes: two verification chunks.
pub const PREFETCH_BYTES: u64 = 2 * CHUNK_SIZE;

/// What is known of one rendition of a track, for the arithmetic here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeline<'a> {
    /// Size of the file in bytes.
    pub size: u64,
    /// Duration of the track in milliseconds.
    pub duration_ms: u64,
    /// The rendition's seek table, or empty.
    pub seek: &'a [u64],
}

impl Timeline<'_> {
    /// The seek table as far as it can be trusted: entries in ascending
    /// order and inside the file. A manifest that core has validated has
    /// only such entries; this makes the functions here total for any
    /// input.
    fn table(&self) -> &[u64] {
        let ordered = self
            .seek
            .windows(2)
            .position(|pair| pair[0] >= pair[1])
            .map_or(self.seek.len(), |at| at + 1);
        let inside = self.seek[..ordered]
            .iter()
            .position(|offset| *offset >= self.size)
            .unwrap_or(ordered);
        &self.seek[..inside]
    }

    /// Where the audio at `at_ms` would be if the bitrate were constant.
    fn proportional(&self, at_ms: u64) -> u64 {
        if self.duration_ms == 0 {
            return self.size;
        }
        let at = u128::from(at_ms.min(self.duration_ms));
        (u128::from(self.size) * at / u128::from(self.duration_ms)) as u64
    }

    /// A byte position at or before the audio at `at_ms`: where a player
    /// starts reading to play from there. The seek table's entry for the
    /// ten seconds `at_ms` falls in, if there is one; otherwise an
    /// estimate, moved back by one chunk to allow for a bitrate that
    /// varies.
    pub fn start_of(&self, at_ms: u64) -> u64 {
        if at_ms == 0 {
            return 0;
        }
        if at_ms >= self.duration_ms {
            return self.size;
        }
        let entry = (at_ms / SEEK_INTERVAL_MS) as usize;
        let table = self.table();
        match table.get(entry) {
            // Entry 0 is the first audio page; what precedes it (the
            // headers) is needed to play anything.
            Some(_) if entry == 0 => 0,
            Some(offset) => *offset,
            // Past the end of the table: an estimate, but not before the
            // table's last entry, which is known to come earlier.
            None => self
                .proportional(at_ms)
                .saturating_sub(CHUNK_SIZE)
                .max(table.last().copied().unwrap_or(0)),
        }
    }

    /// A byte position at or after the audio at `at_ms`: how far a player
    /// must have fetched to play up to there. The seek table's next entry
    /// if there is one; otherwise an estimate, moved on by one chunk.
    pub fn end_of(&self, at_ms: u64) -> u64 {
        if at_ms >= self.duration_ms {
            return self.size;
        }
        let entry = (at_ms / SEEK_INTERVAL_MS) as usize + 1;
        let estimate = self.proportional(at_ms).saturating_add(CHUNK_SIZE);
        let table = self.table();
        let end = match table.get(entry) {
            // The table and the estimate are both hints. Take the larger.
            Some(offset) => estimate.max(*offset),
            None if (entry as u64).saturating_mul(SEEK_INTERVAL_MS) >= self.duration_ms => {
                self.size
            }
            // Past the end of the table: an estimate, but beyond the
            // table's last entry, which is known to come earlier.
            None => estimate.max(
                table
                    .last()
                    .map_or(0, |last| last.saturating_add(CHUNK_SIZE)),
            ),
        };
        end.min(self.size)
    }

    /// The bytes a player should hold now, when the playhead is at
    /// `playhead_ms` and the listener has listened to `listened_ms` of
    /// this play of the track: a window ahead of the playhead, or
    /// everything from the playhead on once the listener has stayed for
    /// [`BURST_AFTER_MS`].
    ///
    /// The range always lies inside the file, and is empty only at the
    /// end of the track.
    pub fn wanted(&self, playhead_ms: u64, listened_ms: u64) -> Range<u64> {
        let start = self.start_of(playhead_ms);
        let end = if listened_ms >= BURST_AFTER_MS {
            self.size
        } else {
            self.end_of(playhead_ms.saturating_add(FETCH_WINDOW_MS))
        };
        start.min(self.size)..end.clamp(start.min(self.size), self.size)
    }

    /// The bytes of the next queued track to fetch ahead: its start.
    pub fn prefetch(&self) -> Range<u64> {
        0..PREFETCH_BYTES.min(self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Three minutes at 128 kbit/s, constant: 16 000 bytes a second.
    const SIZE: u64 = 2_880_000;
    const DURATION: u64 = 180_000;

    fn plain() -> Timeline<'static> {
        Timeline {
            size: SIZE,
            duration_ms: DURATION,
            seek: &[],
        }
    }

    #[test]
    fn a_window_first_then_the_rest() {
        let track = plain();
        // At the start: the first 35 seconds and a chunk to spare.
        assert_eq!(track.wanted(0, 0), 0..35 * 16_000 + CHUNK_SIZE);
        // Ten seconds in, still deciding: the window has moved on.
        let window = track.wanted(10_000, 10_000);
        assert_eq!(window, 160_000 - CHUNK_SIZE..45 * 16_000 + CHUNK_SIZE);
        // Just before the threshold, and at it.
        assert!(track.wanted(29_999, 29_999).end < SIZE);
        assert_eq!(track.wanted(30_000, 30_000).end, SIZE);
        // The listener's time is what counts, not the position: a seek
        // far into the track does not by itself fetch the rest.
        let seeked = track.wanted(120_000, 2_000);
        assert_eq!(seeked.end, 155 * 16_000 + CHUNK_SIZE);
        assert_eq!(seeked.start, 120 * 16_000 - CHUNK_SIZE);
        // Near the end the window stops at the end.
        assert_eq!(track.wanted(170_000, 5_000).end, SIZE);
        assert_eq!(track.wanted(DURATION, 0), SIZE..SIZE);
        assert_eq!(track.wanted(u64::MAX, u64::MAX), SIZE..SIZE);
    }

    #[test]
    fn a_short_track_is_fetched_whole_at_once() {
        let jingle = Timeline {
            size: 320_000,
            duration_ms: 20_000,
            seek: &[],
        };
        assert_eq!(jingle.wanted(0, 0), 0..320_000);
        assert_eq!(jingle.prefetch(), 0..PREFETCH_BYTES);
        let tiny = Timeline {
            size: 1_000,
            duration_ms: 500,
            seek: &[],
        };
        assert_eq!(tiny.prefetch(), 0..1_000);
        assert_eq!(tiny.wanted(0, 0), 0..1_000);
    }

    #[test]
    fn the_seek_table_is_used_where_it_says_something() {
        // A track that is quiet for its first half: the bytes come late.
        let seek = [
            900, 40_000, 80_000, 120_000, 160_000, 200_000, 240_000, 280_000, 320_000, 600_000,
            900_000, 1_200_000, 1_500_000, 1_800_000, 2_100_000, 2_400_000, 2_600_000, 2_800_000,
        ];
        let track = Timeline {
            size: SIZE,
            duration_ms: DURATION,
            seek: &seek,
        };
        // Playing from 25 s starts at the entry for 20 s.
        assert_eq!(track.start_of(25_000), 80_000);
        assert_eq!(track.start_of(20_000), 80_000);
        // From anywhere in the first ten seconds: from the very start,
        // because the headers are before the first audio page.
        assert_eq!(track.start_of(5_000), 0);
        // To have 35 s takes the entry for 40 s, or the estimate if that
        // is larger; here the estimate is (the table says the bytes come
        // late, the estimate does not know).
        assert_eq!(track.end_of(35_000), 35 * 16_000 + CHUNK_SIZE);
        // Where the table is ahead of the estimate, the table wins.
        assert_eq!(track.end_of(165_000), 2_800_000);
        // Past the table's last entry: the end.
        assert_eq!(track.end_of(175_000), SIZE);
        assert_eq!(track.start_of(175_000), 2_800_000);

        // A table that stops early is used as far as it goes.
        let short = Timeline {
            seek: &seek[..3],
            ..track
        };
        assert_eq!(short.start_of(25_000), 80_000);
        assert_eq!(short.start_of(60_000), 60 * 16_000 - CHUNK_SIZE);
        // A table core would never have let through is not followed.
        let nonsense = [900, 800, u64::MAX];
        let broken = Timeline {
            seek: &nonsense,
            ..track
        };
        assert_eq!(broken.start_of(15_000), 15 * 16_000 - CHUNK_SIZE);
        assert!(broken.end_of(15_000) <= SIZE);
    }

    proptest! {
        /// Whatever the numbers, the range wanted is inside the file, in
        /// order, and never empty before the end of the track.
        #[test]
        fn wanted_is_always_a_range_inside_the_file(
            size in 1u64..=u64::MAX / 2,
            duration_ms in 0u64..=u64::MAX,
            seek in proptest::collection::vec(any::<u64>(), 0..12),
            playhead_ms in any::<u64>(),
            listened_ms in any::<u64>(),
        ) {
            let track = Timeline { size, duration_ms, seek: &seek };
            let wanted = track.wanted(playhead_ms, listened_ms);
            prop_assert!(wanted.start <= wanted.end);
            prop_assert!(wanted.end <= size);
            if playhead_ms < duration_ms {
                prop_assert!(wanted.start < wanted.end, "{wanted:?}");
            }
            prop_assert!(track.prefetch().end <= size);
            prop_assert!(track.start_of(playhead_ms) <= track.end_of(playhead_ms));
        }

        /// With a valid table, both ends move forward with the playhead,
        /// and staying longer never asks for less.
        #[test]
        fn the_window_moves_forward(
            size in 100_000u64..50_000_000,
            duration_ms in 1_000u64..3_600_000,
            entries in 0usize..40,
            a in 0u64..3_600_000,
            b in 0u64..3_600_000,
            listened in 0u64..60_000,
        ) {
            let count = entries.min((duration_ms / SEEK_INTERVAL_MS + 1) as usize);
            let seek: Vec<u64> = (0..count as u64)
                .map(|n| 500 + n * (size - 500) / (count as u64 + 1))
                .collect();
            let track = Timeline { size, duration_ms, seek: &seek };
            let (early, late) = (a.min(b), a.max(b));
            prop_assert!(track.start_of(early) <= track.start_of(late));
            prop_assert!(track.end_of(early) <= track.end_of(late));
            prop_assert!(track.wanted(early, listened).end <= track.wanted(early, BURST_AFTER_MS).end);
        }
    }
}
