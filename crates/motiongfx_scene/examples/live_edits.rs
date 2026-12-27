//! A scene that two agents change while it plays.
//!
//! Run with `cargo run -p motiongfx_scene --example live_edits`.

use std::time::Instant;

use motiongfx::prelude::*;
use motiongfx_scene::prelude::*;
use serde_json::json;

#[derive(Clone, Debug)]
struct Card {
    x: f32,
    opacity: f32,
}

#[derive(Debug)]
struct Cards(Vec<(SubjectName, Card)>);

impl SubjectSource<SubjectName, Card> for Cards {
    fn get_source(&self, id: SubjectName) -> Option<&Card> {
        let mut cards = self.0.iter();
        cards.find(|(name, _)| *name == id).map(|(_, card)| card)
    }

    fn apply_source<R>(
        &mut self,
        id: SubjectName,
        f: impl FnOnce(&mut Card) -> R,
    ) -> Option<R> {
        let mut cards = self.0.iter_mut();
        cards.find(|(name, _)| *name == id).map(|(_, card)| f(card))
    }
}

fn main() {
    // What the names in a scene mean.
    let mut registry = SceneRegistry::new();
    registry
        .add_field("x", Field::new(path!(Card.x)).additive())
        .add_field("opacity", Field::new(path!(Card.opacity)));

    let mut scene = Scene::default();
    let mut ids = Ids::new(1);
    let intro = Branch::chain([
        Branch::act("title", "opacity").to(1).id("title-in"),
        Branch::pause(0.5).name("the logo goes here"),
    ]);
    scene
        .insert(None, None, intro.id("intro"), &mut ids)
        .unwrap();
    scene
        .stage
        .entry("title".into())
        .or_default()
        .insert("opacity".into(), 0.into());

    let mut timeline = SceneTimeline::new(&scene, &registry);
    let mut playhead = Playhead::new();
    let card = |x| Card { x, opacity: 1.0 };
    let mut cards = Cards(vec![
        ("title".into(), card(0.0)),
        ("logo".into(), card(-9.0)),
    ]);
    timeline.apply(playhead.seek(ms(200)), &mut cards);

    // What two agents send while it plays.
    let edits = [
        json!({
            "edit": "insert", "in": "intro", "at": { "after": "title-in" },
            "node": {
                "kind": "act", "id": "logo-in",
                "subject": "logo", "field": "x", "by": 9,
                "motion": "bouncy", "delay": -0.4
            }
        }),
        json!({
            "edit": "set", "id": "title-in",
            "properties": { "motion": { "secs": 0.4 } }
        }),
        json!({
            "edit": "set", "id": "logo-in", "properties": { "dealy": 1 }
        }),
    ];
    for edit in edits {
        println!("> {edit}");
        let edit = serde_json::from_value(edit).unwrap();
        match scene.apply(edit, &mut ids) {
            Ok(back) => println!(
                "  taken back by {}",
                serde_json::to_string(&back).unwrap(),
            ),
            Err(why) => println!("  refused: {why}"),
        }
    }
    let start = Instant::now();
    timeline.update(&scene, &registry);
    println!("\nPlays on after {:?}\n", start.elapsed());
    timeline.apply(playhead.seek(ms(300)), &mut cards);
    println!("{}", timeline.layout().outline(&scene));
    println!("At 0.3 s: {:?}", cards.0);
}
