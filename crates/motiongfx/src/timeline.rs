use core::cmp::Ordering;
use core::marker::PhantomData;
use core::time::Duration;

use alloc::boxed::Box;
use field_path::path::Path;
use hashbrown::{DefaultHashBuilder, HashMap};
use indexmap::IndexMap;
use motiongfx_interp::interpolation::Interpolation;

use crate::ThreadSafe;
use crate::action::{
    Action, ActionBuilder, ActionClip, ActionId, ActionKey,
    ActionTable, InterpActionBuilder, SampleMode,
};
use crate::pipeline::bake::{BakeClipCtx, BakeScratch};
use crate::pipeline::sample::SampleCtx;
use crate::pipeline::{PipelineKey, Range};
use crate::registry::Registry;
use crate::subject::SubjectId;
use crate::track::{Track, TrackFragment, TrackList};
use crate::world::SubjectSource;

pub struct Timeline<W> {
    action_table: ActionTable,
    /// Track length is guaranteed to be at least 1 by construction.
    /// See [`TimelineBuilder::compile()`].
    tracks: Box<[Track]>,
    /// Fields to sample this frame, deduped per field and ordered so
    /// overlapping writes to aliasing memory resolve deterministically.
    queue: IndexMap<ActionKey, QueuedSample, DefaultHashBuilder>,
    /// The current time of the current track.
    curr_time: Duration,
    /// The target time of the target track.
    target_time: Duration,
    /// The index of the current track.
    curr_index: usize,
    /// The index of the target track.
    target_index: usize,
    /// Clips were added or dropped since the last bake
    /// ([`Timeline::live`]).
    needs_bake: bool,
    _marker: PhantomData<fn() -> W>,
}

/// A track switch only ever samples a sequence's first or last clip,
/// never mid-clip.
#[derive(Clone, Copy)]
enum BoundaryMode {
    Start,
    End,
}

impl From<BoundaryMode> for SampleMode {
    fn from(mode: BoundaryMode) -> Self {
        match mode {
            BoundaryMode::Start => Self::Start,
            BoundaryMode::End => Self::End,
        }
    }
}

/// One field's resolved sample for the current frame.
#[derive(Debug, Clone, Copy)]
struct QueuedSample {
    id: ActionId,
    mode: SampleMode,
    /// The instant this sample represents.
    ///
    /// The clip's start for [`SampleMode::Start`] or end for
    /// [`SampleMode::End`], the playhead itself for
    /// [`SampleMode::Interp`].
    keyframe: Duration,
}

impl<W: 'static> Timeline<W> {
    /// Bakes every clip's [`Segment`](crate::action::Segment). Clips
    /// are visited in start-time order over a per-track working copy
    /// of each source, so an action composes on top of every earlier
    /// one.
    pub fn bake_actions(
        &mut self,
        registry: &Registry,
        subject_world: &W,
    ) {
        for track in self.tracks.iter() {
            let mut scratch = BakeScratch::default();

            for clip in track.bake_clips() {
                let Some(key) =
                    self.action_table.key(&clip.id).copied()
                else {
                    continue;
                };
                let pkey = PipelineKey::from_action_key::<W>(key);
                let ok = registry.pipeline.bake_clip(
                    &pkey,
                    BakeClipCtx {
                        world: subject_world,
                        subject: *key.subject_id(),
                        field: *key.field(),
                        action_id: clip.id,
                        progress_at_trim: clip.progress_at_trim(),
                        scratch: &mut scratch,
                        action_table: &mut self.action_table,
                        lens_registry: &registry.lens,
                    },
                );
                debug_assert!(
                    ok,
                    "pipeline not found for key {pkey:?}"
                );
            }
        }
    }

    /// Determines which actions are active at the current target time
    /// and marks them for sampling.
    ///
    /// This step is intentionally separate from
    /// [`Self::sample_queued_actions`] so that multiple timelines can
    /// queue concurrently. Queuing only requires `&mut self`, whereas
    /// sampling requires `&mut W`, which would prevent parallel
    /// execution across timelines sharing the same world.
    pub fn queue_actions(&mut self) {
        if self.tracks.is_empty() {
            return;
        }

        self.queue.clear();
        // Current time will change if the track index changes.
        let mut curr_time = self.curr_time();

        // Handle index changes.
        if self.target_index() != self.curr_index() {
            let (boundary, track_range) = if self.target_index()
                > self.curr_index()
            {
                // From the start.
                curr_time = Duration::ZERO;
                (
                    BoundaryMode::End,
                    self.curr_index()..self.target_index(),
                )
            } else {
                // From the end.
                curr_time = self.tracks[self.target_index].duration();
                (
                    BoundaryMode::Start,
                    (self.target_index() + 1)
                        ..(self.curr_index() + 1),
                )
            };

            for i in track_range {
                for (key, span) in self.tracks[i].sequences_spans() {
                    if span.len == 0 {
                        continue;
                    }

                    let clips = self.tracks[i].clips(*span);

                    let entry = match boundary {
                        BoundaryMode::Start => clips
                            .first()
                            .map(|c| (c, SampleMode::Start, c.start)),
                        BoundaryMode::End => clips.last().map(|c| {
                            (c, end_sample_mode(c), c.end())
                        }),
                    };
                    let Some((clip, mode, keyframe)) = entry else {
                        continue;
                    };

                    self.queue.insert(
                        *key,
                        QueuedSample {
                            id: clip.id,
                            mode,
                            keyframe,
                        },
                    );
                }
            }

            self.curr_index = self.target_index;
        }

        let time_range = Range {
            start: curr_time.min(self.target_time()),
            end: curr_time.max(self.target_time()),
        };

        for (key, span) in
            self.tracks[self.curr_index].sequences_spans()
        {
            if span.len == 0 {
                continue;
            }

            let clips = self.tracks[self.curr_index].clips(*span);

            let (Some(first), Some(last)) =
                (clips.first(), clips.last())
            else {
                continue;
            };
            let clips_range = Range {
                start: first.start,
                end: last.end(),
            };

            if !time_range.overlap(&clips_range) {
                continue;
            }

            // If the returned `index` is `Ok`, the target time is
            // within `span[index]`.
            //
            // If the returned `index` is `Err`, the target time is
            // before the sequence if `index == 0`, otherwise,
            // after `span[index - 1]`
            let index = clips.binary_search_by(|clip| {
                if self.target_time() < clip.start {
                    Ordering::Greater
                } else if self.target_time() > clip.end() {
                    Ordering::Less
                } else {
                    Ordering::Equal
                }
            });

            match index {
                // `target_time` is within a segment.
                Ok(index) => {
                    let clip = &clips[index];

                    self.queue.insert(
                        *key,
                        QueuedSample {
                            id: clip.id,
                            mode: SampleMode::Interp(
                                clip.progress(self.target_time),
                            ),
                            keyframe: self.target_time,
                        },
                    );
                }
                // `target_time` is out of bounds.
                Err(index) => {
                    let clip = &clips[index.saturating_sub(1)];

                    // Target time before the sequence -> Start,
                    // otherwise it is past `index - 1` -> End (the
                    // saturating sub above handles the indexing).
                    let (sample_mode, keyframe) = if index == 0 {
                        (SampleMode::Start, clip.start)
                    } else {
                        (end_sample_mode(clip), clip.end())
                    };

                    self.queue.insert(
                        *key,
                        QueuedSample {
                            id: clip.id,
                            mode: sample_mode,
                            keyframe,
                        },
                    );
                }
            }
        }

        // Farthest keyframe first, closest last, so overlapping
        // writes to aliasing memory land on the value nearest the
        // playhead every frame. `Interp` sits exactly on the playhead
        // (distance zero), so it always sorts last on its own.
        let target_time = self.target_time;
        self.queue.sort_unstable_by(|_, a, _, b| {
            target_time
                .abs_diff(b.keyframe)
                .cmp(&target_time.abs_diff(a.keyframe))
        });

        self.curr_time = self.target_time;
    }

    /// Writes every sample marked by [`Self::queue_actions`] into the
    /// world.
    pub fn sample_queued_actions(
        &self,
        registry: &Registry,
        subject_world: &mut W,
    ) {
        for (key, queued) in &self.queue {
            let pkey = PipelineKey::from_action_key::<W>(*key);
            let ok = registry.pipeline.sample(
                &pkey,
                SampleCtx {
                    world: subject_world,
                    action_table: &self.action_table,
                    lens_registry: &registry.lens,
                    samples: &[(queued.id, queued.mode)],
                },
            );
            debug_assert!(ok, "pipeline not found for key {pkey:?}");
        }
    }
}

/// Holds `a` until the clip ends, then jumps to `b`.
fn step<T: Clone>(a: &T, b: &T, t: f32) -> T {
    if t < 1.0 { a.clone() } else { b.clone() }
}

/// How a clip is sampled once the playhead has passed it: its end
/// value, or, if it was trimmed, the value it had reached.
fn end_sample_mode(clip: &ActionClip) -> SampleMode {
    match clip.progress_at_trim() {
        Some(progress) => SampleMode::Interp(progress),
        None => SampleMode::End,
    }
}

/// Live timelines: a single track that keeps growing while it plays,
/// for motion that is decided as it happens.
///
/// - Add actions with [`Self::act`], then [`Self::append`] the
///   fragment its `play` returns, delayed to when it starts.
/// - A later clip on a field trims the one running there and starts
///   from wherever that one got to.
/// - [`Self::truncate_after`] drops what was planned past a moment.
/// - [`Self::queue_all_actions`] samples every field at any time, so
///   a world rebuilt from scratch can be filled in at any moment.
impl<W: 'static> Timeline<W> {
    /// An empty timeline to add to while it plays.
    pub fn live() -> Self {
        Timeline {
            action_table: ActionTable::new(),
            tracks: Box::new([TrackFragment::new().compile()]),
            queue: IndexMap::default(),
            curr_time: Duration::ZERO,
            target_time: Duration::ZERO,
            curr_index: 0,
            target_index: 0,
            needs_bake: false,
            _marker: PhantomData,
        }
    }

    /// Adds an [`Action`] interpolated with [`Interpolation::interp`];
    /// `play` the returned builder and [`Self::append`] the fragment.
    pub fn act<I, S, T, M>(
        &mut self,
        registry: &mut Registry,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.act_builder(registry, target, path, action)
            .with_interp(T::interp)
    }

    /// Adds an [`Action`] that steps to its value at the clip's end.
    pub fn act_step<I, S, T>(
        &mut self,
        registry: &mut Registry,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        self.act_builder(registry, target, path, action)
            .with_interp(step)
    }

    /// Adds an [`Action`] without interpolation.
    pub fn act_builder<I, S, T>(
        &mut self,
        registry: &mut Registry,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = path.field;
        registry.register::<W, I, S, T>(path);
        self.action_table.add(target, field, action)
    }

    /// Adds the clips of `fragment` (already delayed to when they
    /// start) to the last track. Each field's clips are ordered by
    /// start and each is trimmed where the next begins. Bake
    /// again ([`Self::bake_if_needed`]) before sampling.
    pub fn append(&mut self, fragment: TrackFragment) {
        let last = self.tracks.len() - 1;
        let mut merged = self.tracks[last].to_fragment();
        for (key, sequence) in fragment.into_sequences() {
            merged.merge_unordered(key, sequence);
        }
        merged.trim_overlapping_clips();
        self.tracks[last] = merged.compile();
        self.needs_bake = true;
    }

    /// Drops every clip of the last track that starts after `after`
    /// (what was planned but has not happened yet), and its action.
    /// A clip they had trimmed runs to its end again.
    pub fn truncate_after(&mut self, after: Duration) {
        let last = self.tracks.len() - 1;
        let mut fragment = self.tracks[last].to_fragment();
        let dropped =
            fragment.retain_clips(|clip| clip.start <= after);
        if dropped.is_empty() {
            return;
        }
        for id in dropped {
            self.action_table.remove(id);
        }
        fragment.trim_overlapping_clips();
        self.tracks[last] = fragment.compile();
        self.needs_bake = true;
    }

    /// Bakes again if clips were added or dropped since the last bake.
    pub fn bake_if_needed(
        &mut self,
        registry: &Registry,
        subject_world: &W,
    ) {
        if self.needs_bake {
            self.bake_actions(registry, subject_world);
            self.needs_bake = false;
        }
    }

    /// Queues every field of the current track at the target time,
    /// whatever was sampled before (for a world rebuilt from scratch).
    pub fn queue_all_actions(&mut self) {
        self.queue.clear();
        self.curr_index = self.target_index;
        let target_time = self.target_time;
        let track = &self.tracks[self.curr_index];
        for (key, span) in track.sequences_spans() {
            let clips = track.clips(*span);
            if clips.is_empty() {
                continue;
            }
            let index = clips
                .partition_point(|clip| clip.start <= target_time);
            let (clip, mode, keyframe) = if index == 0 {
                (&clips[0], SampleMode::Start, clips[0].start)
            } else {
                let clip = &clips[index - 1];
                if target_time < clip.end() {
                    (
                        clip,
                        SampleMode::Interp(
                            clip.progress(target_time),
                        ),
                        target_time,
                    )
                } else {
                    (clip, end_sample_mode(clip), clip.end())
                }
            };
            self.queue.insert(
                *key,
                QueuedSample {
                    id: clip.id,
                    mode,
                    keyframe,
                },
            );
        }
        self.curr_time = target_time;
    }

    /// The end of the last clip.
    pub fn duration(&self) -> Duration {
        self.tracks[self.tracks.len() - 1].duration()
    }
}

// Getter methods.
impl<W> Timeline<W> {
    /// Returns the current playback time.
    #[inline]
    pub fn curr_time(&self) -> Duration {
        self.curr_time
    }

    /// Returns the target playback time.
    #[inline]
    pub fn target_time(&self) -> Duration {
        self.target_time
    }

    /// Returns the current track index.
    #[inline]
    pub fn curr_index(&self) -> usize {
        self.curr_index
    }

    /// Returns the target track index.
    #[inline]
    pub fn target_index(&self) -> usize {
        self.target_index
    }

    /// Returns a reference slice to all tracks.
    #[inline]
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }

    /// Every clip dropped across the tracks to resolve overlapping
    /// actions on aliasing field paths.
    #[cfg(feature = "diagnostics")]
    pub fn conflicts(
        &self,
    ) -> impl Iterator<Item = &crate::track::FieldConflict> {
        self.tracks.iter().flat_map(Track::conflicts)
    }

    /// Returns a reference to the current playing track.
    #[inline]
    pub fn curr_track(&self) -> &Track {
        // SAFETY: Track length is guaranteed to be at least 1.
        &self.tracks[self.curr_index]
    }

    /// Get the index of the last track. This is essentially the largest
    /// index you can provide in [`Timeline::set_target_track`].
    #[inline]
    pub fn last_track_index(&self) -> usize {
        // SAFETY: Track length is guaranteed to be at least 1.
        self.tracks.len() - 1
    }

    /// Returns `true` if the current track is the last track.
    #[inline]
    pub fn is_last_track(&self) -> bool {
        self.curr_index == self.last_track_index()
    }

    /// Has [`Self::curr_time()`] reached the end of the track at
    /// [`Self::curr_index()`]?
    #[inline]
    pub fn is_track_end(&self) -> bool {
        // SAFETY: Track length is guaranteed to be at least 1.
        self.curr_time >= self.tracks[self.curr_index()].duration()
    }

    /// Is [`Self::is_last_track()`] and [`Self::is_track_end()`].
    #[inline]
    pub fn is_complete(&self) -> bool {
        self.is_last_track() && self.is_track_end()
    }
}

// Setter methods.
impl<W> Timeline<W> {
    /// Set the target time of the target track, clamping the value
    /// within \[0.0..=track.duration\]
    pub fn set_target_time(
        &mut self,
        target_time: Duration,
    ) -> &mut Self {
        let duration = self.tracks[self.target_index].duration();

        self.target_time = target_time.min(duration);
        self
    }

    /// Steps forward, clamping at the track's end.
    pub fn advance_time(&mut self, time: Duration) -> &mut Self {
        let target_time = self.target_time.saturating_add(time);

        self.set_target_time(target_time)
    }

    /// Steps backward, saturating at [`Duration::ZERO`].
    ///
    /// [`Duration`] carries no sign, hence a separate method.
    pub fn rewind_time(&mut self, time: Duration) -> &mut Self {
        let target_time = self.target_time.saturating_sub(time);

        self.set_target_time(target_time)
    }

    /// Set the target track index, clamping the value within
    /// \[0..=track_count - 1\].
    pub fn set_target_track(
        &mut self,
        target_index: usize,
    ) -> &mut Self {
        let max_index = self.last_track_index();

        self.target_index = target_index.clamp(0, max_index);
        self
    }
}

pub struct TimelineBuilder<'a, W> {
    registry: &'a mut Registry,
    action_table: ActionTable,
    pipeline_counts: HashMap<PipelineKey, u32>,
    _marker: PhantomData<fn() -> W>,
}

impl<'a, W: 'static> TimelineBuilder<'a, W> {
    /// Creates an empty timeline builder.
    pub fn new(registry: &'a mut Registry) -> Self {
        Self {
            registry,
            action_table: ActionTable::new(),
            pipeline_counts: HashMap::new(),
            _marker: PhantomData,
        }
    }

    /// Access the underlying runtime registry (needed by the scene
    /// compile step to look up typed lenses).
    pub fn registry(&self) -> &Registry {
        self.registry
    }

    /// Add an [`Action`] with interpolation using
    /// [`Interpolation::interp`].
    pub fn act<I, S, T, M>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Interpolation<M> + Clone + ThreadSafe,
    {
        self.act_builder(target, path, action)
            .with_interp(T::interp)
    }

    /// Add an [`Action`] using step interpolation.
    pub fn act_step<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> InterpActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        self.act_builder(target, path, action).with_interp(step)
    }

    /// Add an [`Action`] without interpolation, returning an
    /// [`ActionBuilder`] for manual configuration.
    pub fn act_builder<I, S, T>(
        &mut self,
        target: I,
        path: Path<S, T>,
        action: impl Action<T>,
    ) -> ActionBuilder<'_, T>
    where
        W: SubjectSource<I, S> + 'static,
        I: SubjectId,
        S: Clone + ThreadSafe,
        T: Clone + ThreadSafe,
    {
        let field = path.field;
        self.registry.register::<W, I, S, T>(path);
        let key = PipelineKey::new::<W, I, S, T>();

        match self.pipeline_counts.get_mut(&key) {
            Some(count) => *count += 1,
            None => {
                self.pipeline_counts.insert(key, 1);
            }
        }

        self.action_table.add(target, field, action)
    }

    /// Remove an [`Action`].
    pub fn unact(&mut self, id: ActionId) -> bool {
        if let Some(key) = self.action_table.remove(id) {
            let pipeline_key = PipelineKey::from_action_key::<W>(key);

            let count = self
                .pipeline_counts
                .get_mut(&pipeline_key)
                .unwrap_or_else(|| {
                    panic!(
                        "Field counts not registered for {:?}!",
                        key.field()
                    )
                });

            *count -= 1;
            if *count == 0 {
                self.pipeline_counts.remove(&pipeline_key);
            }

            return true;
        }

        false
    }

    /// Compile into a [`Timeline`].
    pub fn compile(
        self,
        tracks: impl Into<TrackList>,
    ) -> Timeline<W> {
        // `pipeline_counts` is builder-only; baking resolves a
        // pipeline per clip.
        Timeline {
            action_table: self.action_table,
            tracks: tracks.into().into_boxed_slice(),
            queue: IndexMap::default(),
            curr_time: Duration::ZERO,
            target_time: Duration::ZERO,
            curr_index: 0,
            target_index: 0,
            needs_bake: false,
            _marker: PhantomData,
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use motiongfx_interp::ease;

    use super::*;
    use crate::time::ms;
    use crate::track::delay;

    /// One number per subject.
    #[derive(Default)]
    struct NumberWorld(Vec<f32>);

    impl SubjectSource<u32, f32> for NumberWorld {
        fn get_source(&self, id: u32) -> Option<&f32> {
            self.0.get(id as usize)
        }

        fn apply_source<R>(
            &mut self,
            id: u32,
            apply: impl FnOnce(&mut f32) -> R,
        ) -> Option<R> {
            self.0.get_mut(id as usize).map(apply)
        }
    }

    struct LiveFixture {
        registry: Registry,
        timeline: Timeline<NumberWorld>,
    }

    impl LiveFixture {
        fn new() -> Self {
            Self {
                registry: Registry::new(),
                timeline: Timeline::live(),
            }
        }

        /// Glides subject 0 to `target` from `start_ms` over
        /// `duration_ms`, with `easing` if given.
        fn glide(
            &mut self,
            start_ms: u64,
            duration_ms: u64,
            target: f32,
            easing: Option<ease::EaseFn>,
        ) {
            let builder = self.timeline.act(
                &mut self.registry,
                0u32,
                crate::path!(f32),
                move |_: &f32| target,
            );
            let builder = match easing {
                Some(easing) => builder.with_ease(easing),
                None => builder,
            };
            let fragment = builder.play(ms(duration_ms));
            self.timeline.append(delay(ms(start_ms), fragment));
        }

        /// Subject 0's value at `time_ms`, sampled into a fresh world.
        fn value_at(&mut self, time_ms: u64) -> f32 {
            let mut world = NumberWorld(alloc::vec![0.0]);
            self.timeline.bake_if_needed(&self.registry, &world);
            self.timeline.set_target_time(ms(time_ms));
            self.timeline.queue_all_actions();
            self.timeline
                .sample_queued_actions(&self.registry, &mut world);
            world.0[0]
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_live_clip_plays_where_it_was_appended() {
        let mut fixture = LiveFixture::new();
        fixture.glide(1_000, 1_000, 10.0, None);

        assert!(close(fixture.value_at(0), 0.0));
        assert!(close(fixture.value_at(1_500), 5.0));
        assert!(close(fixture.value_at(5_000), 10.0));
    }

    /// A move arriving mid-glide starts from where the first one had
    /// got to; the first is trimmed and never reaches its end.
    #[test]
    fn a_later_clip_trims_the_running_one() {
        let mut fixture = LiveFixture::new();
        fixture.glide(0, 1_000, 10.0, None);
        fixture.glide(500, 1_000, 20.0, None);

        assert!(close(fixture.value_at(500), 5.0));
        assert!(close(fixture.value_at(1_000), 12.5));
        assert!(close(fixture.value_at(1_500), 20.0));
        // Sampled in any order: the world is rebuilt each time.
        assert!(close(fixture.value_at(250), 2.5));
    }

    /// A trimmed clip keeps its easing curve up to the trim.
    #[test]
    fn a_trimmed_clip_keeps_its_easing() {
        let mut fixture = LiveFixture::new();
        fixture.glide(0, 1_000, 10.0, Some(ease::quad::ease_in));
        fixture.glide(500, 1_000, 20.0, None);

        // quad::ease_in(0.5) is 0.25.
        assert!(close(fixture.value_at(500), 2.5));
        assert!(close(fixture.value_at(1_000), 2.5 + 17.5 * 0.5));
    }

    /// Truncating drops what was planned; the first glide runs to its
    /// end again.
    #[test]
    fn truncating_drops_the_planned_future() {
        let mut fixture = LiveFixture::new();
        fixture.glide(0, 1_000, 10.0, None);
        fixture.glide(500, 1_000, 20.0, None);
        fixture.timeline.truncate_after(ms(400));

        assert!(close(fixture.value_at(1_000), 10.0));
        assert_eq!(fixture.timeline.duration(), ms(1_000));
    }

    /// Two clips starting together: the one added later wins.
    #[test]
    fn of_two_clips_starting_together_the_later_wins() {
        let mut fixture = LiveFixture::new();
        fixture.glide(0, 0, 3.0, None);
        fixture.glide(0, 0, 7.0, None);

        assert!(close(fixture.value_at(10), 7.0));
    }
}
