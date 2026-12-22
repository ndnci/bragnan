# ADR-0112: A 3D scene is data an answer plays back, and physics runs in a kit

Status: Accepted · Date: 2026-12-22

Amends ADR-0093 (views of an answer) and ADR-0100 (science kits).

## Context
The workshop makes 3D parts, and could compute how things move, but an answer could only show a picture of
them. A part has to be turned around to be understood, and a simulation has to be seen moving. The model
could write a web page with a 3D library in it: that is a program from a model in the person's session, which
[ADR-0093](0093-views-of-an-answer.md) refused, and a phone or a chat app cannot show it.

## Decision

### A view like the others
`view:scene` holds bodies (box, ball, cylinder, capsule, cone, ground) with their size, their colour and,
when they move, where they are at each frame. Metres, z up, quaternions written w, x, y, z: what MuJoCo and CAD
programs use. It says what is there, never how it is drawn: no camera, no light, no code.

A long movement, a robot or a part does not fit in an answer. The view then names a file of Files, whose
first bytes say what it is:

- `.scene.json`, the same bodies with up to 20,000 frames and meshes of their own;
- `.glb`, binary glTF, with the movement it holds;
- `.stl`, a part.

The same files open in Files. A file is at most 40 MB, is read by the browser and checked before
anything is drawn. A model that names something outside itself never makes the browser fetch it.

### Four places, one geometry
Where a body is at a moment, how a scene is framed and which faces are seen is computed in one place,
`packages/client/src/scene.ts`, without any library.

- **The web** gives the scene to the graphics card with `three`, already there for the home screen, loaded by
  the first scene. A canvas exists only near the screen, since browsers keep a few of them, and draws only when
  something changes.
- **A browser without WebGL, and the phone**, draw the faces as SVG, up to 6,000 of them. That is enough for
  bodies and most printed parts, and adds no native module to the phone app. Past that, and for glTF, the
  phone offers another app.
- **Chat apps** get a picture drawn by the server (`crates/views/src/scene.rs`): the bodies where they end and
  the way they went.

It is turned with the pointer, a finger or the arrow keys, brought closer with buttons, and played with a
button and a slider. It never starts by itself, so nothing changes for people who asked for less motion.
A wheel over it scrolls the page.

The view holds the whole scene. When something made of several parts crosses a ground much larger than itself,
a robot that walks thirty metres, it would be a speck: the view then goes along with it, and the ground is
drawn in squares, so that one sees how fast it goes. A ball that is thrown is not followed: the way it goes is
what there is to see.

### Physics in a kit
MuJoCo is a kit like the others (`simulation`), with Gymnasium and Stable-Baselines3 for robots that learn.
It runs on the processor in the workshop, without a screen, and records positions; it never renders. Its
skill has the few lines that write a `.scene.json`, and says to check the result (energy, time step) before
believing it.

## Consequences
- A scene that is not true to life looks as convincing as one that is. The skill makes the assistant say what is
  assumed and what a simulation cannot tell.
- Shadows, textures on bodies and joints are not in the format. A model that needs them is a `.glb`.
- The geometry of the bodies exists in TypeScript and, for pictures, in Rust. Each has a test that its faces are
  turned outwards.
- The Content Security Policy lets the page read `blob:` addresses, which only the page itself can make: the
  pictures inside a `.glb` are read that way.
