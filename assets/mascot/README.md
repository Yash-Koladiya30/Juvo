# Juvo mascot face

A cartoon face for Juvo, built from the app icon's idea: a light dot inside a violet-to-teal
ring. In 3D the dot is a round Soft White head with indigo eyes and a smile, and the ring
leans back like a halo. Colours are the brand palette from `docs/SPEC.md` §8.1.

| File                       | What                                                      |
| -------------------------- | --------------------------------------------------------- |
| `juvo-face.glb`            | the 3D model (glTF 2.0 binary, +Y up, face towards +Z)    |
| `juvo-face-turnaround.png` | front, three-quarter, side, back and top views in one row |
| `juvo-face-<view>.png`     | each view on its own, 768 × 768                           |

The model has one named part per feature (`head`, `eye_left`, `eye_right`, their `_glint`
highlights, `cheek_left`, `cheek_right`, `smile`, `halo`), each with its own material, so it
is easy to recolour or animate in Blender or any glTF tool. The halo's gradient is stored as
vertex colours.

Everything here is generated. To change the design, edit `tools/mascot/build.mjs` and run:

```sh
node tools/mascot/build.mjs
```

The pictures are drawn by the script from the same triangles that go into the GLB, so they
always match the model.
