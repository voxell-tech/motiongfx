//! Scenes: documents that change while they play.

use benchmark::Case;
use motiongfx::prelude::*;
use motiongfx_scene::layout::Layout;
use motiongfx_scene::prelude::*;

benchmark::main!(cases());

#[derive(Clone, Default)]
struct Point {
    x: f32,
    y: f32,
}

struct Points(Vec<Point>);

/// Which one a name like `card12` is.
fn number(name: &str) -> usize {
    name["card".len()..].parse().unwrap()
}

impl SubjectSource<SubjectName, Point> for Points {
    fn get_source(&self, id: SubjectName) -> Option<&Point> {
        self.0.get(number(&id))
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut Point) -> R,
    ) -> Option<R> {
        self.0.get_mut(number(&id)).map(f)
    }
}

/// Groups of ten clips one after another, all at the same time.
fn scene(count: usize) -> Scene {
    let groups = (0..count.div_ceil(10)).map(|group| {
        let clips = (0..10).map(|nr| {
            let field = if nr % 2 == 0 { "x" } else { "y" };
            Branch::act(format!("card{group}"), field)
                .to(nr as f32)
                .ease(1.0, "cubic.ease_in_out")
        });
        Branch::chain(clips)
    });
    let mut scene = Scene::default();
    let all = Branch::all(groups);
    scene.insert(None, None, all, &mut Ids::new(1)).unwrap();
    scene
}

fn registry() -> SceneRegistry<Points> {
    let mut registry = SceneRegistry::new();
    registry
        .add_field("x", Field::new(path!(Point.x)))
        .add_field("y", Field::new(path!(Point.y)));
    registry
}

fn cards(count: usize) -> Points {
    Points(vec![Point::default(); count.div_ceil(10)])
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();
    for count in [10, 1_000, 10_000] {
        cases.push(Case::new(
            format!("load a scene/{count}"),
            (count, "clip"),
            move || {
                let file = serde_json::to_string(&scene(count));
                let (file, registry) = (file.unwrap(), registry());
                let mut world = cards(count);
                move || {
                    let scene: Scene =
                        serde_json::from_str(&file).unwrap();
                    let mut timeline =
                        SceneTimeline::new(&scene, &registry);
                    timeline.apply(&mut Playhead::new(), &mut world);
                    (scene, timeline)
                }
            },
        ));
    }
    for count in [10, 1_000, 10_000] {
        cases.push(Case::new(
            format!("lay a scene out/{count}"),
            (count, "clip"),
            move || {
                let (scene, registry) = (scene(count), registry());
                move || Layout::new(&scene, &registry.motions)
            },
        ));
    }
    for count in [10, 1_000, 10_000] {
        cases.push(Case::new(
            format!("change a scene that plays/{count}"),
            (count, "clip"),
            move || {
                let (mut scene, registry) =
                    (scene(count), registry());
                let mut world = cards(count);
                let mut playhead = Playhead::new();
                let mut timeline =
                    SceneTimeline::new(&scene, &registry);
                timeline.apply(playhead.seek(s(5)), &mut world);
                let mut nodes = scene.nodes.iter();
                let changed =
                    nodes.find(|(_, node)| node.to.is_some());
                let changed = changed.unwrap().0.clone();
                let mut goal = 0;
                move || {
                    goal = (goal + 1) % 100;
                    let node = scene.nodes.get_mut(&changed);
                    node.unwrap().to = Some(goal.into());
                    timeline.update(&scene, &registry);
                    timeline.apply(&mut playhead, &mut world);
                }
            },
        ));
    }
    cases
}
