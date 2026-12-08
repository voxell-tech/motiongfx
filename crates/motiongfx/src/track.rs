use core::time::Duration;

use alloc::boxed::Box;
use alloc::vec::Vec;
use field_path::field::UntypedField;
use hashbrown::{HashMap, HashSet};
use nonempty::NonEmpty;

use crate::action::{ActionClip, ActionId, ActionKey, paths_alias};
use crate::sequence::Sequence;
#[cfg(feature = "diagnostics")]
use crate::time::Range;

pub trait TrackOrdering {
    /// Run all [`TrackFragment`]s one after another.
    fn ord_chain(self) -> TrackFragment;
    fn ord_all(self) -> TrackFragment;
    fn ord_any(self) -> TrackFragment;
    fn ord_flow(self, delay: Duration) -> TrackFragment;
}

impl<T> TrackOrdering for T
where
    T: IntoIterator<Item = TrackFragment>,
{
    fn ord_chain(self) -> TrackFragment {
        chain(self)
    }

    fn ord_all(self) -> TrackFragment {
        all(self)
    }

    fn ord_any(self) -> TrackFragment {
        any(self)
    }

    fn ord_flow(self, delay: Duration) -> TrackFragment {
        flow(delay, self)
    }
}

/// Run all [`TrackFragment`]s one after another.
#[must_use = "This function consumes all the given tracks and returns a modified one."]
pub fn chain(
    tracks: impl IntoIterator<Item = TrackFragment>,
) -> TrackFragment {
    let mut tracks_iter = tracks.into_iter();
    let mut track = tracks_iter.next().unwrap_or_default();

    let mut chain_duration = track.duration;

    for mut other_track in tracks_iter {
        for (key, mut other_sequence) in other_track.sequences.drain()
        {
            other_sequence.delay(chain_duration);
            track = track.upsert_sequence(key, other_sequence);
        }

        chain_duration =
            chain_duration.saturating_add(other_track.duration);
    }

    track.duration = chain_duration;
    track
}

/// Run all [`Track`]s concurrently and wait for all of them to finish.
#[must_use = "This function consumes all the given tracks and returns a modified one."]
pub fn all(
    tracks: impl IntoIterator<Item = TrackFragment>,
) -> TrackFragment {
    let mut tracks_iter = tracks.into_iter();
    let mut track = tracks_iter.next().unwrap_or_default();

    let mut max_duration = track.duration;

    for mut other_track in tracks_iter {
        max_duration = max_duration.max(other_track.duration);

        for (key, other_sequence) in other_track.sequences.drain() {
            track = track.upsert_sequence(key, other_sequence);
        }
    }

    track.duration = max_duration;
    track
}

/// Run all [`Track`]s concurrently and wait for any of them to finish.
#[must_use = "This function consumes all the given tracks and returns a modified one."]
pub fn any(
    tracks: impl IntoIterator<Item = TrackFragment>,
) -> TrackFragment {
    let mut tracks_iter = tracks.into_iter();
    let mut track = tracks_iter.next().unwrap_or_default();

    let mut min_duration = track.duration;

    for mut other_track in tracks_iter {
        min_duration = min_duration.min(other_track.duration);

        for (key, other_sequence) in other_track.sequences.drain() {
            track = track.upsert_sequence(key, other_sequence);
        }
    }

    track.duration = min_duration;
    track
}

/// Run one [`Track`] after another with a fixed delay time.
#[must_use = "This function consumes all the given tracks and returns a modified one."]
pub fn flow(
    delay: Duration,
    tracks: impl IntoIterator<Item = TrackFragment>,
) -> TrackFragment {
    let mut tracks_iter = tracks.into_iter();
    let mut track = tracks_iter.next().unwrap_or_default();

    let mut flow_delay = Duration::ZERO;
    let mut final_duration = track.duration;

    for other_track in tracks_iter {
        flow_delay = flow_delay.saturating_add(delay);
        final_duration = flow_delay
            .saturating_add(other_track.duration)
            .max(final_duration);

        for (key, mut sequence) in other_track.sequences {
            sequence.delay(flow_delay);
            track = track.upsert_sequence(key, sequence);
        }
    }

    track.duration = final_duration;
    track
}

/// Run a [`Track`] after a fixed delay time.
#[must_use = "This function consumes the given track and returns a modified one."]
pub fn delay(
    delay: Duration,
    mut track: TrackFragment,
) -> TrackFragment {
    for sequence in track.sequences.values_mut() {
        sequence.delay(delay);
    }

    track.duration = track.duration.saturating_add(delay);
    track
}

pub struct TrackFragment {
    sequences: HashMap<ActionKey, Sequence>,
    duration: Duration,
}

impl TrackFragment {
    pub fn new() -> Self {
        Self {
            sequences: HashMap::new(),
            duration: Duration::ZERO,
        }
    }

    pub fn single(key: ActionKey, clip: ActionClip) -> Self {
        Self {
            duration: clip.duration,
            sequences: [(key, Sequence::new(clip))].into(),
        }
    }

    /// A fragment with no clips of its own, reserving `duration` of
    /// time - for a slot in the tree nothing resolves into an action
    /// yet.
    pub fn silent(duration: Duration) -> Self {
        Self {
            sequences: HashMap::new(),
            duration,
        }
    }

    /// Updates or inserts a [`Sequence`] in a track.
    ///
    /// If the [`ActionKey`] already exists, this method appends the
    /// clips of the `new_sequence` to the existing sequence.
    /// If the [`ActionKey`] does not exist, a new entry is created
    /// for the `new_sequence`.
    ///
    /// This method consumes `self` and returns a modified instance,
    /// following a builder pattern.
    ///
    /// # Parameters
    ///
    /// * `key`: The unique identifier for the track.
    /// * `new_sequence`: The sequence to be added or extended.
    pub fn upsert_sequence(
        mut self,
        key: ActionKey,
        new_sequence: Sequence,
    ) -> Self {
        match self.sequences.get_mut(&key) {
            Some(sequence) => {
                sequence.extend(new_sequence);
            }
            None => {
                self.sequences.insert(key, new_sequence);
            }
        }

        self
    }

    /// Live timelines: orders each field's clips by start and trims
    /// each one where the next begins, so a new action takes over from
    /// a running one instead of conflicting with it. Of two clips that
    /// start together, the one added later is kept.
    pub fn trim_overlapping_clips(&mut self) {
        for sequence in self.sequences.values_mut() {
            let mut clips: Vec<ActionClip> =
                sequence.clips.iter().copied().collect();
            clips.sort_by_key(|c| c.start);
            let mut kept: Vec<ActionClip> =
                Vec::with_capacity(clips.len());
            for (index, clip) in clips.iter().enumerate() {
                let mut clip = *clip;
                clip.trimmed_at = None;
                match clips.get(index + 1) {
                    // Started together: the later one wins outright.
                    Some(next) if next.start <= clip.start => {
                        continue;
                    }
                    Some(next)
                        if next.start
                            < clip
                                .start
                                .saturating_add(clip.duration) =>
                    {
                        clip.trimmed_at = Some(next.start);
                    }
                    _ => {}
                }
                kept.push(clip);
            }
            if let Some(clips) = NonEmpty::from_vec(kept) {
                sequence.clips = clips;
            }
        }
    }

    /// Drops every clip `keep` refuses, returning their ids; a field
    /// left with none goes.
    pub fn retain_clips(
        &mut self,
        mut keep: impl FnMut(&ActionClip) -> bool,
    ) -> Vec<ActionId> {
        let mut dropped = Vec::new();
        self.sequences.retain(|_, sequence| {
            let mut kept = Vec::with_capacity(sequence.clips.len());
            for clip in sequence.clips.iter() {
                if keep(clip) {
                    kept.push(*clip);
                } else {
                    dropped.push(clip.id);
                }
            }
            match NonEmpty::from_vec(kept) {
                Some(clips) => {
                    sequence.clips = clips;
                    true
                }
                None => false,
            }
        });
        self.duration = self
            .sequences
            .values()
            .map(Sequence::end)
            .max()
            .unwrap_or(Duration::ZERO);
        dropped
    }

    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Adds a sequence's clips to the field's, unordered and maybe
    /// overlapping, without the overlap report: for live timelines,
    /// which put them in order and trim them next
    /// ([`Self::trim_overlapping_clips`]).
    pub fn merge_unordered(
        &mut self,
        key: ActionKey,
        new_sequence: Sequence,
    ) {
        match self.sequences.get_mut(&key) {
            Some(sequence) => {
                sequence.clips.extend(new_sequence.clips)
            }
            None => {
                self.sequences.insert(key, new_sequence);
            }
        }
    }

    /// Its clips, per field.
    pub fn into_sequences(
        self,
    ) -> impl Iterator<Item = (ActionKey, Sequence)> {
        self.sequences.into_iter()
    }

    pub fn compile(self) -> Track {
        let mut sequences =
            self.sequences.into_iter().collect::<Vec<_>>();

        #[cfg(feature = "diagnostics")]
        let conflicts = resolve_conflicts(&mut sequences);
        #[cfg(not(feature = "diagnostics"))]
        resolve_conflicts(&mut sequences);

        if sequences.is_empty() {
            return Track {
                field_lookups: Box::new([]),
                sequence_spans: Box::new([]),
                clip_arena: Box::new([]),
                bake_order: Box::new([]),
                #[cfg(feature = "diagnostics")]
                conflicts,
                duration: self.duration,
            };
        }

        sequences.sort_by_key(|(key, _)| *key.field());

        // The combinators accumulate `duration` independently of the
        // clip offsets, so pin them together here: the clamp in
        // `Timeline::set_target_time` must be able to reach the last
        // clip's end.
        let duration = sequences
            .iter()
            .map(|(_, seq)| seq.end())
            .max()
            .unwrap_or(Duration::ZERO)
            .max(self.duration);

        let mut seq_offset = 0;
        let mut sequence_spans = Vec::with_capacity(sequences.len());

        let mut field = sequences[0].0.field();
        let mut field_offset = 0;
        let mut field_len = 0;
        let mut field_lookups = Vec::new();

        for (key, seq) in sequences.iter() {
            sequence_spans.push((
                *key,
                Span {
                    offset: seq_offset,
                    len: seq.len(),
                },
            ));
            seq_offset += seq.len();

            if key.field() != field {
                field_lookups.push((
                    *field,
                    Span {
                        offset: field_offset,
                        len: field_len,
                    },
                ));

                field = key.field();
                field_offset += field_len;
                field_len = 0;
            }
            field_len += 1;
        }

        // Final field.
        field_lookups.push((
            *field,
            Span {
                offset: field_offset,
                len: field_len,
            },
        ));

        let clip_arena = sequences
            .into_iter()
            .flat_map(|(_, clips)| clips)
            .collect::<Box<[_]>>();

        // `clip_arena` stays grouped by sequence for the per-field
        // spans; `bake_order` is the same clips in start-time order,
        // ties by `ActionId`.
        let mut bake_order =
            (0..clip_arena.len() as u32).collect::<Box<[_]>>();
        bake_order.sort_unstable_by_key(|&i| {
            let clip = &clip_arena[i as usize];
            (clip.start, clip.id)
        });

        Track {
            field_lookups: field_lookups.into_boxed_slice(),
            sequence_spans: sequence_spans.into_boxed_slice(),
            clip_arena,
            bake_order,
            #[cfg(feature = "diagnostics")]
            conflicts,
            duration,
        }
    }
}

impl Default for TrackFragment {
    fn default() -> Self {
        Self::new()
    }
}

/// A clip dropped when the track compiled because a later action on
/// an aliasing field path of the same subject overlapped it.
#[cfg(feature = "diagnostics")]
#[derive(Debug, Clone, Copy)]
pub struct FieldConflict {
    pub dropped: ActionId,
    pub dropped_field: UntypedField,
    /// Time span of the dropped clip.
    pub dropped_span: Range,
    pub winner: ActionId,
    pub winner_field: UntypedField,
    /// Where the two clips overlapped.
    pub overlap: Range,
}

#[cfg(feature = "diagnostics")]
type ConflictReport = Box<[FieldConflict]>;
#[cfg(not(feature = "diagnostics"))]
type ConflictReport = ();

/// Drops any clip that a later-authored action on an aliasing field
/// path of the same subject overlaps in time. The later action wins
/// the whole clip, not just the overlapped span.
fn resolve_conflicts(
    sequences: &mut Vec<(ActionKey, Sequence)>,
) -> ConflictReport {
    let mut removed = HashSet::<ActionId>::new();
    #[cfg(feature = "diagnostics")]
    let mut conflicts = Vec::new();

    for (key_a, seq_a) in sequences.iter() {
        for (key_b, seq_b) in sequences.iter() {
            if key_a.subject_id() != key_b.subject_id()
                || key_a.field().source_id()
                    != key_b.field().source_id()
                || !paths_alias(
                    key_a.field().field_path(),
                    key_b.field().field_path(),
                )
            {
                continue;
            }

            for ca in seq_a.clips.iter() {
                for cb in seq_b.clips.iter() {
                    if cb.id > ca.id
                        && ca.start < cb.end()
                        && cb.start < ca.end()
                        && removed.insert(ca.id)
                    {
                        #[cfg(feature = "diagnostics")]
                        conflicts.push(FieldConflict {
                            dropped: ca.id,
                            dropped_field: *key_a.field(),
                            dropped_span: Range {
                                start: ca.start,
                                end: ca.end(),
                            },
                            winner: cb.id,
                            winner_field: *key_b.field(),
                            overlap: Range {
                                start: ca.start.max(cb.start),
                                end: ca.end().min(cb.end()),
                            },
                        });
                        #[cfg(feature = "tracing")]
                        tracing::warn!(
                            "dropping action on `{}` ({:?}..{:?}): a later action on `{}` overlaps it",
                            key_a.field().field_path(),
                            ca.start,
                            ca.end(),
                            key_b.field().field_path(),
                        );
                    }
                }
            }
        }
    }

    if !removed.is_empty() {
        sequences.retain_mut(|(_, seq)| {
            let kept = seq
                .clips
                .iter()
                .copied()
                .filter(|clip| !removed.contains(&clip.id))
                .collect::<Vec<_>>();

            match NonEmpty::from_vec(kept) {
                Some(clips) => {
                    seq.clips = clips;
                    true
                }
                None => false,
            }
        });
    }

    #[cfg(feature = "diagnostics")]
    {
        conflicts.into_boxed_slice()
    }
}

/// A compiled dense action sequences, optimized for playback and
/// queries.
///
/// A `Track` is created from a [`TrackFragment`] and provides an
/// immutable, space-efficient layout. [`ActionClip`]s are stored
/// in a flat array with spans for quick access.
#[derive(Debug, Clone)]
pub struct Track {
    // TODO: Use this to optimized baking/sampling? (There are no
    // use case for the lookups atm!)
    /// Lookup from each field to the range of actions affecting it.
    ///
    /// Each entry holds an [`UntypedField`] and a [`Span`] into
    /// `clip_spans`.
    field_lookups: Box<[(UntypedField, Span)]>,

    /// [`ActionClip`]s grouped by [`ActionKey`] in sorted order.
    ///
    /// Each entry holds an [`ActionKey`] and a [`Span`] into
    /// `clip_arena`.
    sequence_spans: Box<[(ActionKey, Span)]>,

    /// Contiguous storage of all action clips.
    clip_arena: Box<[ActionClip]>,

    /// `clip_arena` indices in start-time order, ties by `ActionId`.
    bake_order: Box<[u32]>,

    /// Clips this track dropped to resolve overlapping actions on
    /// aliasing field paths.
    #[cfg(feature = "diagnostics")]
    conflicts: Box<[FieldConflict]>,

    /// Total duration of the track.
    ///
    /// Guaranteed to be `>=` the end of every clip in `clip_arena`.
    /// See [`TrackFragment::compile`].
    duration: Duration,
}

impl Track {
    pub fn lookup_field_spans(
        &self,
        field: impl Into<UntypedField>,
    ) -> Option<&[(ActionKey, Span)]> {
        let index = self
            .field_lookups
            .binary_search_by_key(&field.into(), |(f, _)| *f)
            .ok()?;

        let (_, span) = &self.field_lookups[index];

        Some(
            &self.sequence_spans[span.offset..span.offset + span.len],
        )
    }

    #[inline]
    pub fn field_lookups(&self) -> &[(UntypedField, Span)] {
        &self.field_lookups
    }

    #[inline]
    pub fn sequences_spans(&self) -> &[(ActionKey, Span)] {
        &self.sequence_spans
    }

    #[inline]
    pub fn clips(&self, span: Span) -> &[ActionClip] {
        &self.clip_arena[span.offset..span.offset + span.len]
    }

    /// Every clip in start-time order, ties broken by `ActionId`.
    #[inline]
    pub fn bake_clips(
        &self,
    ) -> impl Iterator<Item = &ActionClip> + '_ {
        self.bake_order
            .iter()
            .map(|&i| &self.clip_arena[i as usize])
    }

    #[inline]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Clips this track dropped to resolve overlapping actions on
    /// aliasing field paths.
    #[cfg(feature = "diagnostics")]
    #[inline]
    pub fn conflicts(&self) -> &[FieldConflict] {
        &self.conflicts
    }
}

impl Track {
    /// The fragment this track was compiled from (its clips, per
    /// field), to add to and compile again.
    pub fn to_fragment(&self) -> TrackFragment {
        let mut fragment = TrackFragment::silent(self.duration);
        for (key, span) in self.sequence_spans.iter() {
            let clips = self.clips(*span);
            let Some((first, rest)) = clips.split_first() else {
                continue;
            };
            let mut sequence = Sequence::new(*first);
            for clip in rest {
                sequence.clips.push(*clip);
            }
            fragment = fragment.upsert_sequence(*key, sequence);
        }
        fragment
    }
}

impl IntoIterator for Track {
    type Item = Self;

    type IntoIter = core::array::IntoIter<Self::Item, 1>;

    fn into_iter(self) -> Self::IntoIter {
        [self].into_iter()
    }
}

/// The [`Track`]s a [`Timeline`](crate::timeline::Timeline) plays
/// through, always at least one.
#[derive(Clone, Debug)]
pub struct TrackList(pub NonEmpty<Track>);

impl From<Track> for TrackList {
    fn from(track: Track) -> Self {
        Self::new(track)
    }
}

impl TrackList {
    pub fn new(track: Track) -> Self {
        Self(NonEmpty::new(track))
    }

    pub fn collect(
        tracks: impl IntoIterator<Item = Track>,
    ) -> Option<Self> {
        NonEmpty::collect(tracks).map(Self)
    }

    pub fn add(
        &mut self,
        tracks: impl IntoIterator<Item = Track>,
    ) -> &mut Self {
        self.0.extend(tracks);
        self
    }

    pub fn into_boxed_slice(self) -> Box<[Track]> {
        self.0.into_iter().collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub offset: usize,
    pub len: usize,
}

#[cfg(test)]
mod tests {
    use crate::action::{ActionId, IdRegistry, UntypedSubjectId};
    use crate::time::{cs, ms, s};

    use super::*;

    #[derive(
        Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
    )]
    struct DummyId(u32);

    fn key(path: &'static str) -> ActionKey {
        ActionKey::new(
            UntypedSubjectId::PLACEHOLDER,
            UntypedField::placeholder_with_path(path),
        )
    }

    const fn clip(centis: u64) -> ActionClip {
        ActionClip::new(ActionId::PLACEHOLDER, cs(centis))
    }

    #[test]
    fn track_key_uniqueness() {
        // Sequence with 0 duration to prevent overlaps.
        const DUMMY_SEQ: Sequence = Sequence::new(clip(0));

        let entity1 = DummyId(1);
        let entity2 = DummyId(2);
        let field_u32_a = UntypedField::placeholder_with_path("a");
        let field_u32_b = UntypedField::placeholder_with_path("b");

        let mut id_registry = IdRegistry::new();
        let id1 = id_registry.register_instance(entity1);
        let id2 = id_registry.register_instance(entity2);

        let k1 = ActionKey::new(
            UntypedSubjectId::new::<DummyId>(id1),
            field_u32_a,
        );
        let k2 = ActionKey::new(
            UntypedSubjectId::new::<DummyId>(id2),
            field_u32_a,
        );
        let k3 = ActionKey::new(
            UntypedSubjectId::new::<DummyId>(id1),
            field_u32_b,
        );

        let track = TrackFragment::new()
            .upsert_sequence(k1, DUMMY_SEQ.clone())
            .upsert_sequence(k2, DUMMY_SEQ.clone())
            .upsert_sequence(k3, DUMMY_SEQ.clone())
            // Similar key with the first sequence.
            .upsert_sequence(k1, DUMMY_SEQ.clone());

        assert_eq!(track.sequences.len(), 3);
    }

    #[test]
    fn chain_duration_and_delay() {
        let track1 = TrackFragment::single(key("a"), clip(100));
        let track2 = TrackFragment::single(key("b"), clip(200));

        let track = [track1, track2].ord_chain();

        assert_eq!(track.duration, cs(300));
        let seq_b = &track.sequences[&key("b")];
        // `seq_b` should be delayed by 1.0 (duration of `track1`).
        assert_eq!(seq_b.start(), cs(100));
    }

    #[test]
    fn all_duration_max() {
        let track1 = TrackFragment::single(key("a"), clip(100));
        let track2 = TrackFragment::single(key("b"), clip(300));

        let track = [track1, track2].ord_all();
        assert_eq!(track.duration, cs(300));
    }

    #[test]
    fn any_duration_min() {
        let track1 = TrackFragment::single(key("a"), clip(100));
        let track2 = TrackFragment::single(key("b"), clip(300));

        let track = [track1, track2].ord_any();
        assert_eq!(track.duration, cs(100));
    }

    #[test]
    fn flow_with_delay() {
        let track1 = TrackFragment::single(key("a"), clip(100));
        let track2 = TrackFragment::single(key("b"), clip(100));

        let track = [track1, track2].ord_flow(cs(50));

        // 0.5 delay + 1.0 duration
        assert_eq!(track.duration, cs(150));
        let seq_b = &track.sequences[&key("b")];
        // `seq_b` should be delayed by 0.5
        assert_eq!(seq_b.start(), cs(50));
    }

    #[test]
    fn delay_applies_offset() {
        let track = TrackFragment::single(key("a"), clip(200));

        let track = delay(cs(150), track);
        let seq_a = &track.sequences[&key("a")];

        assert_eq!(seq_a.start(), cs(150));
        assert_eq!(seq_a.end(), cs(350));
        // The delay is part of the fragment's span.
        assert_eq!(track.duration, cs(350));
    }

    /// `delay` shifts every clip but must widen `duration` to match,
    /// or a combinator consuming the fragment places the next clips
    /// using the understated span and overlaps the delayed ones.
    #[test]
    fn delayed_fragment_chains_without_overlapping() {
        let delayed = delay(
            cs(150),
            TrackFragment::single(key("a"), clip(200)),
        );
        let track =
            [delayed, TrackFragment::single(key("a"), clip(100))]
                .ord_chain();

        assert_eq!(track.duration, cs(450));
        assert_eq!(track.sequences[&key("a")].end(), cs(450));
    }

    /// Chaining durations that have no exact `f32` representation used
    /// to leave `TrackFragment::duration` and the clip offsets on
    /// different values, because the two are accumulated separately.
    /// The mismatch tripped the non-overlap assert in `Sequence::push`
    /// and put `Track::duration` out of reach of the last clip's end.
    #[test]
    fn chain_accumulation_matches_clip_offsets() {
        // 0.1s is not representable in binary floating point.
        let tracks: Vec<_> = (0..10)
            .map(|_| TrackFragment::single(key("a"), clip(10)))
            .collect();

        let track = tracks.ord_chain();

        assert_eq!(track.duration, cs(100));
        assert_eq!(track.sequences[&key("a")].end(), cs(100));
    }

    /// `Track::duration` must always be reachable by the playhead, so
    /// that the final clip can resolve to `SampleMode::End`.
    #[test]
    fn compile_duration_covers_last_clip_end() {
        let mut fragment = TrackFragment::single(key("a"), clip(100));
        // Understate the duration the way a combinator would if the
        // two accumulations ever diverged again.
        fragment.duration = ms(999);

        let track = fragment.compile();

        assert_eq!(track.duration(), cs(100));
    }

    /// Combinator arithmetic has to saturate, or a `Duration::MAX`
    /// duration panics inside `chain`, `flow`, or `ActionClip::end`.
    ///
    /// Distinct keys per fragment: saturated clips really do overlap,
    /// and the non-overlap assert is right to say so. Only the duration
    /// arithmetic is under test.
    #[test]
    fn saturated_durations_do_not_overflow_the_combinators() {
        let huge = |path: &'static str| {
            TrackFragment::single(
                key(path),
                ActionClip::new(ActionId::PLACEHOLDER, Duration::MAX),
            )
        };

        assert_eq!(huge("a").duration, Duration::MAX);
        assert_eq!(
            [huge("a"), huge("b")].ord_chain().duration,
            Duration::MAX
        );
        assert_eq!(
            [huge("a"), huge("b")].ord_flow(s(1)).duration,
            Duration::MAX
        );
        assert_eq!(
            [huge("a"), huge("b")].ord_all().duration,
            Duration::MAX
        );
        assert_eq!(
            delay(Duration::MAX, huge("a")).duration,
            Duration::MAX
        );
    }

    #[test]
    fn compile_empty_fragment_is_not_a_panic() {
        let track = TrackFragment::new().compile();

        assert_eq!(track.duration(), Duration::ZERO);
        assert!(track.sequences_spans().is_empty());
    }

    #[test]
    fn field_spans_cover_every_lane() {
        const DUMMY: Sequence = Sequence::new(clip(0));

        let fa = UntypedField::placeholder_with_path("a");
        let fb = UntypedField::placeholder_with_path("b");
        let fc = UntypedField::placeholder_with_path("c");

        let mut ids = IdRegistry::new();
        let s1 = ids.register_instance(DummyId(1));
        let s2 = ids.register_instance(DummyId(2));

        let k = |sid, field| {
            ActionKey::new(
                UntypedSubjectId::new::<DummyId>(sid),
                field,
            )
        };

        let track = TrackFragment::new()
            .upsert_sequence(k(s1, fa), DUMMY.clone())
            .upsert_sequence(k(s2, fa), DUMMY.clone())
            .upsert_sequence(k(s1, fb), DUMMY.clone())
            .upsert_sequence(k(s1, fc), DUMMY.clone())
            .compile();

        // Fields in the order `compile` sorts them into.
        let mut covered = Vec::new();

        for (field, expected) in [(fa, 2), (fb, 1), (fc, 1)] {
            let spans = track
                .lookup_field_spans(field)
                .expect("field was compiled in");

            assert_eq!(spans.len(), expected, "{field:?}");
            assert!(
                spans.iter().all(|(key, _)| *key.field() == field),
                "{field:?} span points at the wrong lanes",
            );

            covered.extend(spans.iter().map(|(key, _)| *key));
        }

        // Every lane, once: a drifted offset repeats one and skips
        // another.
        let lanes = track
            .sequences_spans()
            .iter()
            .map(|(key, _)| *key)
            .collect::<Vec<_>>();

        assert_eq!(
            covered, lanes,
            "field spans must cover every lane"
        );
    }

    mod compile {
        use typarena::id::IdGenerator;

        use crate::action::ActionMarker;

        use super::*;

        /// Distinct, monotonically increasing [`ActionId`]s.
        fn ids(count: usize) -> Vec<ActionId> {
            let mut id_gen = IdGenerator::<ActionMarker>::new();
            (0..count).map(|_| id_gen.new_id()).collect()
        }

        fn clip(id: ActionId, start: u64, dur: u64) -> ActionClip {
            ActionClip {
                id,
                start: cs(start),
                duration: cs(dur),
                trimmed_at: None,
            }
        }

        fn seq(clips: &[ActionClip]) -> Sequence {
            let mut seq = Sequence::new(clips[0]);
            for &clip in &clips[1..] {
                seq.push(clip);
            }
            seq
        }

        /// The order `Track::bake_clips` yields.
        fn baked(track: &Track) -> Vec<ActionId> {
            track.bake_clips().map(|clip| clip.id).collect()
        }

        #[test]
        fn sorts_clips_across_sequences_by_start_time() {
            let id = ids(5);
            let track = TrackFragment::new()
                .upsert_sequence(
                    key("a"),
                    seq(&[
                        clip(id[0], 0, 100),
                        clip(id[3], 200, 100),
                    ]),
                )
                .upsert_sequence(
                    key("b"),
                    seq(&[clip(id[1], 0, 50), clip(id[2], 100, 100)]),
                )
                .upsert_sequence(
                    key("c"),
                    seq(&[clip(id[4], 50, 20)]),
                )
                .compile();

            assert_eq!(
                baked(&track),
                [id[0], id[1], id[4], id[2], id[3]],
            );
        }

        #[test]
        fn breaks_start_ties_by_action_id() {
            let id = ids(3);
            // Three sequences, every clip starting at the same instant.
            let track = TrackFragment::new()
                .upsert_sequence(key("c"), seq(&[clip(id[2], 0, 10)]))
                .upsert_sequence(key("a"), seq(&[clip(id[0], 0, 10)]))
                .upsert_sequence(key("b"), seq(&[clip(id[1], 0, 10)]))
                .compile();

            assert_eq!(baked(&track), [id[0], id[1], id[2]]);
        }

        #[test]
        fn yields_every_clip_exactly_once() {
            let id = ids(4);
            let track = TrackFragment::new()
                .upsert_sequence(
                    key("a"),
                    seq(&[
                        clip(id[0], 0, 100),
                        clip(id[1], 100, 100),
                        clip(id[2], 200, 100),
                    ]),
                )
                .upsert_sequence(
                    key("b"),
                    seq(&[clip(id[3], 50, 20)]),
                )
                .compile();

            let mut baked = baked(&track);
            baked.sort_unstable();
            let mut all = id.clone();
            all.sort_unstable();
            assert_eq!(baked, all);
        }

        #[test]
        fn sequence_clips_stay_in_order() {
            let id = ids(3);
            let track = TrackFragment::new()
                .upsert_sequence(
                    key("a"),
                    seq(&[
                        clip(id[0], 0, 100),
                        clip(id[1], 100, 100),
                        clip(id[2], 200, 100),
                    ]),
                )
                .compile();

            assert_eq!(baked(&track), [id[0], id[1], id[2]]);
        }

        #[test]
        fn empty_track_has_no_bake_order() {
            let track = TrackFragment::new().compile();
            assert_eq!(track.bake_clips().count(), 0);
        }

        #[test]
        fn overlapping_aliasing_actions_drop_the_earlier() {
            let id = ids(2);
            // `""` (the source) aliases `.x`; the later clip overlaps.
            let track = TrackFragment::new()
                .upsert_sequence(key(""), seq(&[clip(id[0], 0, 100)]))
                .upsert_sequence(
                    key(".x"),
                    seq(&[clip(id[1], 50, 100)]),
                )
                .compile();

            assert_eq!(baked(&track), [id[1]]);
        }

        #[test]
        fn overlapping_clips_under_one_key_drop_the_earlier() {
            let id = ids(2);
            // Both clips land on the same `ActionKey` via an upsert
            // append and overlap in time; the later one wins outright.
            let track = TrackFragment::new()
                .upsert_sequence(
                    key(".x"),
                    seq(&[clip(id[0], 0, 100)]),
                )
                .upsert_sequence(
                    key(".x"),
                    seq(&[clip(id[1], 50, 100)]),
                )
                .compile();

            assert_eq!(baked(&track), [id[1]]);
        }

        #[cfg(feature = "diagnostics")]
        #[test]
        fn conflicts_report_the_dropped_and_winning_clips() {
            use crate::time::{Range, cs};

            let id = ids(2);
            let track = TrackFragment::new()
                .upsert_sequence(key(""), seq(&[clip(id[0], 0, 100)]))
                .upsert_sequence(
                    key(".x"),
                    seq(&[clip(id[1], 50, 100)]),
                )
                .compile();

            let conflicts = track.conflicts();
            assert_eq!(conflicts.len(), 1);
            assert_eq!(conflicts[0].dropped, id[0]);
            assert_eq!(conflicts[0].winner, id[1]);
            assert_eq!(
                conflicts[0].dropped_span,
                Range {
                    start: cs(0),
                    end: cs(100)
                },
            );
            assert_eq!(
                conflicts[0].overlap,
                Range {
                    start: cs(50),
                    end: cs(100)
                },
            );
        }
    }
}
