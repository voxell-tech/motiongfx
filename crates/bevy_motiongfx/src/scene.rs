//! [Scenes](motiongfx_scene) in Bevy: files that are played, and
//! played on when they change.

use alloc::vec::Vec;

use bevy_app::prelude::*;
use bevy_asset::io::Reader;
use bevy_asset::{AssetEvent, AssetLoader, LoadContext, prelude::*};
use bevy_derive::{Deref, DerefMut};
use bevy_ecs::component::Mutable;
use bevy_ecs::prelude::*;
use bevy_math::{EulerRot, Quat, Vec3};
use bevy_platform::collections::HashMap;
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
) {
    if let Ok(SceneSubject(name)) = subjects.get(add.entity) {
        let named = entities.0.entry(name.clone()).or_default();
        if let Some(first) = named.first() {
            error!(
                "`{name}` is {first}, and cannot be {} too",
                add.entity
            );
        }
        named.push(add.entity);
    }
}

fn on_remove_subject(
    remove: On<Discard<SceneSubject>>,
    subjects: Query<&SceneSubject>,
    mut entities: ResMut<SceneSubjects>,
) {
    if let Ok(SceneSubject(name)) = subjects.get(remove.entity)
        && let Some(named) = entities.0.get_mut(name)
    {
        named.retain(|entity| *entity != remove.entity);
        if named.is_empty() {
            entities.0.remove(name);
        }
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
#[derive(Component, Default)]
#[require(BevyPlayhead, Player)]
pub struct BevyScene {
    scene: Handle<MotionScene>,
    timeline: SceneTimeline<BevyWorld>,
}

impl BevyScene {
    pub fn new(scene: Handle<MotionScene>) -> Self {
        Self {
            scene,
            timeline: SceneTimeline::default(),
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
}

fn follow_scenes(
    mut players: Query<&mut BevyScene>,
    mut changes: MessageReader<AssetEvent<MotionScene>>,
    scenes: Res<Assets<MotionScene>>,
    registry: Res<BevySceneRegistry>,
) {
    let changed = changes
        .read()
        .filter_map(|change| match change {
            AssetEvent::Added { id }
            | AssetEvent::Modified { id } => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>();
    for mut player in &mut players {
        let id = player.scene.id();
        if (player.is_added() || changed.contains(&id))
            && let Some(MotionScene(scene)) = scenes.get(id)
        {
            player.timeline.update(scene, &registry);
            for problem in player.timeline.problems() {
                warn!("{id}: {problem}");
            }
        }
    }
}
