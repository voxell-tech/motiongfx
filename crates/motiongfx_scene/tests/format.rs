//! What FORMAT.md shows is so.

use motiongfx_scene::motions::Motions;
use motiongfx_scene::prelude::*;
use serde_json::{Deserializer, Value};

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

/// The examples can be made in the scene that the page begins with,
/// one after another.
#[test]
fn every_example_makes_sense() {
    let blocks = motiongfx_scene::FORMAT.split("```").skip(1);
    let blocks = blocks.step_by(2).map(|block| {
        let json = block.strip_prefix("json").unwrap();
        Deserializer::from_str(json)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    });
    let mut scene = Scene::default();
    let mut ids = Ids::new(1);
    let mut kinds = [0; 3];
    for example in blocks.flatten() {
        let has = |name: &str| example.get(name).is_some();
        if has("nodes") {
            scene = read(&example);
            kinds[0] += 1;
        } else if has("edit") {
            let edit = read::<Edit>(&example);
            scene.apply(edit, &mut ids).unwrap();
            kinds[1] += 1;
        } else {
            let branch = read::<Branch>(&example);
            scene.insert(None, None, branch, &mut ids).unwrap();
            kinds[2] += 1;
        }
        let layout = Layout::new(&scene, &Motions::default());
        let mut problems = layout.problems.iter();
        // There is no other scene to be played.
        let other = |problem: &&Problem| {
            !problem.what.contains("`opens` is no scene")
        };
        assert_eq!(problems.find(other), None, "{example}");
    }
    assert_eq!(kinds, [1, 6, 2]);
}

#[test]
fn every_motion_is_there() {
    let motions = Motions::default();
    let inline = motiongfx_scene::FORMAT.split('`');
    let motion = |text: &&str| {
        ["{ \"response\"", "{ \"secs\""]
            .iter()
            .any(|start| text.starts_with(start))
    };
    let mut count = 0;
    for text in inline.filter(motion) {
        let motion = serde_json::from_str(text).unwrap();
        motions.find(Some(&motion)).unwrap();
        count += 1;
    }
    assert_eq!(count, 2);

    let is_said = |name: &str| {
        motiongfx_scene::FORMAT.contains(&format!("`{name}`"))
    };
    for name in motions.springs().keys() {
        assert!(is_said(&format!("\"{name}\"")), "{name}");
    }
    for name in motions.eases().keys() {
        let mut parts = name.split('.');
        let curve = parts.next().unwrap();
        assert!(is_said(curve), "{name}");
        let kind = parts.next().map(|kind| format!(".{kind}"));
        assert!(kind.is_none_or(|kind| is_said(&kind)), "{name}");
    }
}
