# A MotionGfx scene

A scene is an object with a `stage` and `nodes`:

```json
{
  "stage": {
    "title": { "opacity": 0, "position": [0, 40, 0] }
  },
  "nodes": {
    "intro":    { "kind": "chain" },
    "title-in": { "kind": "all", "in": "intro", "order": "a" },
    "fade":     { "kind": "act", "in": "title-in", "order": "a",
                  "subject": "title", "field": "opacity", "to": 1 },
    "rise":     { "kind": "act", "in": "title-in", "order": "b",
                  "subject": "title", "field": "position", "by": [0, -40, 0],
                  "motion": { "secs": 0.6, "ease": "cubic.ease_out" } },
    "logo":     { "kind": "pause", "in": "intro", "order": "b",
                  "secs": 1, "name": "the logo goes here" }
  }
}
```

`stage` is what fields are before anything moves them. A field that is
not on it starts as what it is in the world.

`nodes` is every part of the animation by its id. An id is any text and
stays the same for as long as the node is there. All times are in
seconds. `null` is the same as leaving something out.

## Every node

| Property | |
|---|---|
| `kind` | What it is: see below. |
| `in` | The id of the group it is in. Without one it starts with the scene. |
| `order` | Where it is among the nodes of its group: they are sorted by this text. |
| `delay` | Starts this much later than it would. A negative one starts earlier, so it overlaps what comes before. |
| `name` | What people call it. |

## Groups

| `kind` | |
|---|---|
| `chain` | One after another, done when the last of them is. |
| `all` | Together, done when all of them are. |
| `any` | Together, done when the first of them is. The others go on. |
| `flow` | Each starts `every` seconds after the one before it. |

## Acts

An `act` moves one field of one subject.

| Property | |
|---|---|
| `subject` | What moves, by its name in the app. |
| `field` | What of it moves, by its name in the app. |
| `to` | What the field becomes, or |
| `by` | how much it changes. |
| `motion` | How it gets there. Without one it is `"smooth"`. |
| `repeat` | How many times it plays, or `"forever"`: until another act takes over. |
| `alternate` | `true` if every second time goes backward. |

An act starts from what the field is then. If another act still moves
the field, this one takes over from where it is, at the speed it has:
there is no jump, and nothing has to be cut or timed around.

`motion` is one of

- the name of a spring: `"smooth"`, `"snappy"` (quicker) or `"bouncy"`
  (swings past its target). It takes the time it needs.
- a spring of its own: `{ "response": 0.5, "damping": 0.8 }`. A smaller
  response is quicker; a damping below 1 overshoots.
- a curve in a given time: `{ "secs": 0.6, "ease": "cubic.ease_out" }`.
  Curves are `linear` and `sine`, `quad`, `cubic`, `quart`, `quint`,
  `expo`, `circ`, `back`, `elastic` and `bounce`, each with `.ease_in`,
  `.ease_out` and `.ease_in_out`. Without an `ease` it is
  `cubic.ease_in_out`.

## Pauses and marks

A `pause` is nothing for `secs`: a rest, or the place of something
still to be made, with a `name` that says what.

A `mark` is a named moment. With `"stop": true` playing rests there
until someone goes on, like the slides of a talk. With an `event` the
app is told when playing reaches it, and what is in `data` with it: what
happens then is up to the app, such as a sound.

```json
{ "kind": "mark", "name": "it shuts", "event": "play", "data": "slam.ogg" }
```

## Other scenes

A `scene` plays another one, whose name is in `scene`. With a `subject`
the subjects of that scene are parts of it: a scene in which a `leaf`
turns opens the `left-door` and the `right-door`. In the app its subjects
are then called `left-door/leaf` and `right-door/leaf`.

```json
{ "kind": "scene", "scene": "opens", "subject": "left-door" }
```

It takes as long as the other scene does. What that one has on its
stage is set as it starts.

## Changing one

An edit is one of

```json
{ "edit": "insert", "in": "intro", "at": { "after": "title-in" }, "node": {
    "kind": "flow", "every": 0.1, "id": "points", "children": [
      { "kind": "act", "subject": "point-1", "field": "opacity", "to": 1 },
      { "kind": "act", "subject": "point-2", "field": "opacity", "to": 1 }
    ] } }
{ "edit": "set", "id": "rise", "properties": { "delay": 0.2, "motion": null } }
{ "edit": "move", "id": "logo", "in": "intro", "at": "start" }
{ "edit": "remove", "id": "logo" }
{ "edit": "stage", "subject": "title", "field": "opacity", "value": 0 }
{ "edit": "batch", "edits": [] }
```

A node that is inserted can have `children`, and needs neither `in` nor
`order`. If it has an `in`, that has to be where the edit puts it, or the
edit has none. One without an `id` is given one. `at` is `"start"`, `"end"`
(which it is without), `{ "before": id }` or `{ "after": id }`. `null`
takes a property away.

An edit that makes no sense is refused, and the answer says why. The
scene stays as it is then.

What takes an edit back is an edit too, a `restore`. It has the values
that were there and is never refused, not even if they were wrong or if
others have changed the scene since then. It sets back only the
properties that the edit has set: others that somebody else has set stay.
A node that was inserted goes again, and what others have put into it by
then is where that node was. Nobody needs to write one by hand.
