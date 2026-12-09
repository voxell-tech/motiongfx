// The MotionGfx logo, on a 160 × 160 canvas.
//
// One stroke, two cubic Béziers joined at the x: it rises, rounds the
// top, and bends down through the x, where it straightens for an instant
// (zero curvature on both sides, so the curvature is continuous), then
// bends the other way into the arrow, arriving at 45°. A straight bar
// crosses it there to make the italic x; the arrowhead's two barbs lie
// flat and plumb. One colour: a neutral grey from monokai_vox's dark
// palette, a different step for each background.
//
//   typst compile --input v=dark  logo.typ motiongfx-logo-dark.svg
//   typst compile --input v=light logo.typ motiongfx-logo-light.svg
//   typst compile --input v=icon  logo.typ motiongfx-icon.svg
//
// dark: base8 #FCFCFA, for black backgrounds; light: base1 #111012, for
// white backgrounds; icon: the base8 mark on a black rounded square.
// Transparent background otherwise.

#let v = sys.inputs.at("v", default: "dark")
#let ink = rgb(if v == "light" { "#111012" } else { "#FCFCFA" })
#let tile = black
#set page(width: 160pt, height: 160pt, margin: 0pt, fill: none)

#let P(p) = (p.at(0) * 1pt, p.at(1) * 1pt)
#let st = stroke(paint: ink, thickness: 9pt, cap: "butt", join: "miter", miter-limit: 6)

// The two Béziers: start, handle, handle, end.
#let seg1 = ((28, 58), (50.1, 12.8), (62.1, 42.7), (76, 77))
#let seg2 = ((76, 77), (89.9, 111.3), (98.4, 132.6), (136, 95))
#let x = seg1.last()
#let tip = seg2.last()
// The stroke stops 3 short of the tip, along its last handle, so the
// arrowhead's mitre is clean.
#let end = (tip.at(0) - 3 / calc.sqrt(2), tip.at(1) + 3 / calc.sqrt(2))
// The bar: 80 long at 45° through the x.
#let bar = 40 / calc.sqrt(2)

#if v == "icon" {
  place(top + left, rect(width: 160pt, height: 160pt, radius: 36pt, fill: tile))
}
#place(top + left, curve(
  stroke: st,
  curve.move(P(seg1.at(0))),
  curve.cubic(P(seg1.at(1)), P(seg1.at(2)), P(seg1.at(3))),
  curve.cubic(P(seg2.at(1)), P(seg2.at(2)), P(end)),
))
#place(top + left, curve(
  stroke: st,
  curve.move(P((tip.at(0) - 18, tip.at(1)))),
  curve.line(P(tip)),
  curve.line(P((tip.at(0), tip.at(1) + 32))),
))
#place(top + left, curve(
  stroke: st,
  curve.move(P((x.at(0) - bar, x.at(1) + bar))),
  curve.line(P((x.at(0) + bar, x.at(1) - bar))),
))
