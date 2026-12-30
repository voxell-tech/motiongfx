//! [Scenes](motiongfx_scene) in Bevy: files that are played, and
//! played on when they change.

use alloc::string::String;
use alloc::vec::Vec;
use core::iter;
use core::time::Duration;

use bevy_app::prelude::*;
use bevy_asset::io::Reader;
use bevy_asset::{
    AssetEvent, AssetLoadFailedEvent, AssetLoader, AssetPath,
    LoadContext, LoadState, prelude::*,
};
use bevy_derive::{Deref, DerefMut};
use bevy_ecs::component::Mutable;
use bevy_ecs::prelude::*;
use bevy_math::{EulerRot, Quat, Vec3};
use bevy_platform::collections::{HashMap, HashSet};
use bevy_reflect::TypePath;
use bevy_transform::components::Transform;
use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use tracing::{error, warn};

use crate::MotionGfxSystems;
use crate::player::{BevyPlayhead, Playable, Player, add_playable};
use crate::world::BevyWorld;

pub(crate) struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SceneSubjects>()
            .init_resource::<BevySceneRegistry>()
            .init_asset::<MotionScene>()
            .register_asset_loader(SceneLoader)
            .add_observer(on_add_subject)
            .add_observer(on_remove_subject)
            .add_systems(
                PostUpdate,
                follow_scenes.before(MotionGfxSystems::Advance),
            );
        add_playable::<BevyScene>(app);
    }
}

/// What scenes call an entity.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct SceneSubject(pub SubjectName);

impl SceneSubject {
    pub fn new(name: impl Into<SubjectName>) -> Self {
        Self(name.into())
    }
}

/// The entity of every [`SceneSubject`].
#[derive(Resource, Default)]
pub struct SceneSubjects(HashMap<SubjectName, Vec<Entity>>);

impl SceneSubjects {
    /// Of several that have the same name, the one that had it first.
    pub fn entity(&self, name: &str) -> Option<Entity> {
        self.0.get(name)?.first().copied()
    }
}

fn on_add_subject(
    add: On<Insert<SceneSubject>>,
    subjects: Query<&SceneSubject>,
    mut entities: ResMut<SceneSubjects>,
    players: Query<(&BevyScene, &mut BevyPlayhead)>,
) {
    if let Ok(SceneSubject(name)) = subjects.get(add.entity) {
        let named = entities.0.entry(name.clone()).or_default();
        if let Some(first) = named.first() {
            error!(
                "`{name}` is {first}, and cannot be {} too",
                add.entity
            );
        } else {
            forget_subject(name, players);
        }
        named.push(add.entity);
    }
}

fn on_remove_subject(
    remove: On<Discard<SceneSubject>>,
    subjects: Query<&SceneSubject>,
    mut entities: ResMut<SceneSubjects>,
    players: Query<(&BevyScene, &mut BevyPlayhead)>,
) {
    if let Ok(SceneSubject(name)) = subjects.get(remove.entity)
        && let Some(named) = entities.0.get_mut(name)
    {
        let first = named.first().copied();
        named.retain(|entity| *entity != remove.entity);
        if named.is_empty() {
            entities.0.remove(name);
        } else if first == Some(remove.entity) {
            forget_subject(name, players);
        }
    }
}

/// Another entity has this name now, and has to be moved to where the
/// scenes are, also to where one is at rest.
fn forget_subject(
    name: &SubjectName,
    mut players: Query<(&BevyScene, &mut BevyPlayhead)>,
) {
    for (scene, mut playhead) in &mut players {
        playhead
            .bypass_change_detection()
            .forget_subject(scene.timeline.timeline(), name);
    }
}

impl<S: Component<Mutability = Mutable>> SubjectSource<SubjectName, S>
    for BevyWorld
{
    fn get_source(&self, id: SubjectName) -> Option<&S> {
        let subjects = self.0.get_resource::<SceneSubjects>()?;
        self.0.get(subjects.entity(&id)?)
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut S) -> R,
    ) -> Option<R> {
        let subjects = self.0.get_resource::<SceneSubjects>()?;
        let entity = subjects.entity(&id)?;
        self.0.get_mut::<S>(entity).map(|mut source| f(&mut source))
    }
}

/// The fields scenes can move. It has those of [`Transform`]:
/// `Transform.translation`, `Transform.scale`, the `.x`, `.y` and `.z`
/// of both, and `Transform.rotation` as degrees around x, y and z.
#[derive(Resource, Deref, DerefMut)]
pub struct BevySceneRegistry(pub SceneRegistry<BevyWorld>);

impl Default for BevySceneRegistry {
    fn default() -> Self {
        let mut registry = SceneRegistry::new();
        macro_rules! add {
            ($($name:literal $path:expr,)*) => {
                $(registry
                    .add_field($name, Field::new($path).additive());)*
            };
        }
        add! {
            "Transform.translation.x" path!(Transform.translation.x),
            "Transform.translation.y" path!(Transform.translation.y),
            "Transform.translation.z" path!(Transform.translation.z),
            "Transform.scale.x" path!(Transform.scale.x),
            "Transform.scale.y" path!(Transform.scale.y),
            "Transform.scale.z" path!(Transform.scale.z),
        }
        let translation = Field::new(path!(Transform.translation));
        let scale = Field::new(path!(Transform.scale));
        let rotation = Field::new(path!(Transform.rotation));
        registry
            .add_field_as(
                "Transform.translation",
                translation.additive(),
                Vec3::from_array,
                Vec3::to_array,
            )
            .add_field_as(
                "Transform.scale",
                scale.additive(),
                Vec3::from_array,
                Vec3::to_array,
            )
            .add_field_as(
                "Transform.rotation",
                rotation.with_by(|first, by| *by * *first),
                |[x, y, z]: [f32; 3]| {
                    let [x, y, z] = [x, y, z].map(f32::to_radians);
                    Quat::from_euler(EulerRot::XYZ, x, y, z)
                },
                |rotation| {
                    let angles = rotation.to_euler(EulerRot::XYZ);
                    <[f32; 3]>::from(angles).map(f32::to_degrees)
                },
            );
        Self(registry)
    }
}

/// A [`Scene`] in a `.mgx.json` file.
#[derive(Asset, TypePath, Clone, Default, Deref, DerefMut)]
pub struct MotionScene(pub Scene);

#[derive(Default, TypePath)]
struct SceneLoader;

impl AssetLoader for SceneLoader {
    type Asset = MotionScene;
    type Settings = ();
    type Error = BevyError;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<Self::Asset, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(MotionScene(serde_json::from_slice(&bytes)?))
    }

    fn extensions(&self) -> &[&str] {
        &["mgx.json"]
    }
}

/// Plays a [`MotionScene`], and goes on playing it where it is when it
/// changes.
///
/// A scene in it is the asset with that path. All of them are loaded
/// before it plays. What moves in one that has a `subject` is the
/// entity whose [`SceneSubject`] is the path to it: `door/leaf` for the
/// `leaf` in a `door`.
///
/// For every mark with an event that its [`Player`] reaches there is a
/// [`MarkReached`].
#[derive(Component, Default)]
#[require(BevyPlayhead, Player)]
pub struct BevyScene {
    scene: Handle<MotionScene>,
    /// The scenes in it, and those in them, by their paths.
    inner: HashMap<String, Handle<MotionScene>>,
    timeline: SceneTimeline<BevyWorld>,
    /// Whether the timeline is that of the scene.
    is_loaded: bool,
    /// The time up to which marks were reached, or none before it has
    /// played.
    reached: Option<Duration>,
}

/// A [`Player`] has reached a mark of a [`BevyScene`] that has an
/// event, forward or backward.
#[derive(EntityEvent, Debug, Clone)]
pub struct MarkReached {
    pub entity: Entity,
    pub mark: Mark,
}

impl BevyScene {
    pub fn new(scene: Handle<MotionScene>) -> Self {
        Self {
            scene,
            ..Self::default()
        }
    }

    /// When everything in it happens, and what is wrong with it.
    pub fn timeline(&self) -> &SceneTimeline<BevyWorld> {
        &self.timeline
    }
}

impl Playable for BevyScene {
    fn timeline(&self) -> &Timeline<BevyWorld> {
        self.timeline.timeline()
    }

    fn apply(
        &mut self,
        playhead: &mut Playhead,
        world: &mut BevyWorld,
    ) {
        self.timeline.apply(playhead, world);
    }

    fn is_loaded(&self) -> bool {
        self.is_loaded
    }

    fn say_reached(
        &mut self,
        entity: Entity,
        from: Duration,
        to: Duration,
        commands: &mut Commands,
    ) {
        // One that starts here, or was put here, reaches this too.
        let is_new = self.reached != Some(from);
        self.reached = Some(to);
        let marks = self.timeline.marks().iter();
        let here = marks.filter(|mark| is_new && mark.at == from);
        let next = self.timeline.marks_between(from, to);
        for mark in here.chain(next) {
            let mark = mark.clone();
            commands.trigger(MarkReached { entity, mark });
        }
    }
}

/// The scenes in a [`BevyScene`] that are loaded.
struct Loaded<'a> {
    scenes: &'a Assets<MotionScene>,
    paths: &'a HashMap<String, Handle<MotionScene>>,
}

impl Library for Loaded<'_> {
    fn scene(&self, name: &str) -> Option<&Scene> {
        let scene = self.scenes.get(self.paths.get(name)?)?;
        Some(&scene.0)
    }
}

/// Loads every scene in `scene` and in those that is not in `inner`,
/// and leaves no other there. Returns whether some are still loading.
fn load_inner(
    scene: &Scene,
    inner: &mut HashMap<String, Handle<MotionScene>>,
    scenes: &Assets<MotionScene>,
    server: &AssetServer,
) -> bool {
    let mut old = core::mem::take(inner);
    let mut is_loading = false;
    let mut open = Vec::from([scene]);
    while let Some(scene) = open.pop() {
        for node in scene.nodes.values() {
            let Some(name) = &node.scene else {
                continue;
            };
            if node.kind != Some(Kind::Scene)
                || inner.contains_key(name)
            {
                continue;
            }
            let Some(handle) = old.remove(name).or_else(|| {
                let path = AssetPath::try_parse(name).ok()?;
                // A scene file has nothing with a label in it, and the
                // server would say for good that it is loading.
                path.label()
                    .is_none()
                    .then(|| server.load(path.into_owned()))
            }) else {
                continue;
            };
            match scenes.get(&handle) {
                Some(scene) => open.push(scene),
                None => {
                    is_loading |= matches!(
                        server.get_load_state(&handle),
                        Some(LoadState::Loading)
                    );
                }
            }
            inner.insert(name.clone(), handle);
        }
    }
    is_loading
}

fn follow_scenes(
    mut players: Query<&mut BevyScene>,
    mut changes: MessageReader<AssetEvent<MotionScene>>,
    scenes: Res<Assets<MotionScene>>,
    mut failures: MessageReader<AssetLoadFailedEvent<MotionScene>>,
    registry: Res<BevySceneRegistry>,
    server: Res<AssetServer>,
) {
    let failed = failures.read().map(|failure| failure.id);
    let failed = failed.collect::<HashSet<_>>();
    let changed = changes
        .read()
        .filter_map(|change| match change {
            AssetEvent::Added { id }
            | AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect::<HashSet<_>>();
    for mut player in &mut players {
        // Also one that was written over is another one.
        let is_new = player.is_changed();
        let own = player.bypass_change_detection();
        let id = own.scene.id();
        let mut ids =
            iter::once(id).chain(own.inner.values().map(Handle::id));
        let is_changed =
            is_new || ids.clone().any(|id| changed.contains(&id));
        if !is_changed && !ids.any(|id| failed.contains(&id)) {
            continue;
        }
        let Some(MotionScene(scene)) = scenes.get(id) else {
            continue;
        };
        if is_changed {
            // They may be there by now.
            own.inner.retain(|_, scene| {
                let state = server.get_load_state(&*scene);
                !matches!(state, Some(LoadState::Failed(_)))
            });
        }
        let is_loading =
            load_inner(scene, &mut own.inner, &scenes, &server);
        // One that plays does not wait: a scene that is missing is
        // looked for again at every change.
        if is_loading && !own.is_loaded {
            continue;
        }
        let scene = scene.expanded(&Loaded {
            scenes: &scenes,
            paths: &own.inner,
        });
        own.timeline.update(&scene, &registry);
        own.is_loaded = true;
        if is_loading {
            // It changes again once that is over.
            continue;
        }
        for problem in own.timeline.problems() {
            match server.get_path(id) {
                Some(path) => warn!("{path}: {problem}"),
                None => warn!("{id}: {problem}"),
            }
        }
    }
}
