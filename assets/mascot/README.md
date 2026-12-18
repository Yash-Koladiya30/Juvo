# Juvo mascot

Juvo's character: a glossy sky-blue sprite with a white face patch, big dark eyes, small fin
ears and a curl on its head that ends in a glowing dot. The dot is its signature: it lights
up when Juvo listens and dims when it asks before acting. Colours are the brand palette from
`docs/SPEC.md` §8.1.

| File                       | What                                                      |
| -------------------------- | --------------------------------------------------------- |
| `juvo-face.svg`            | the 2D master drawing (glossy style)                      |
| `juvo-face.glb`            | the 3D model (glTF 2.0 binary, +Y up, face towards +Z)    |
| `juvo-face-turnaround.png` | front, three-quarter, side, back and top views in one row |
| `juvo-face-<view>.png`     | each view on its own, 768 × 768                           |

The app icon is the character alone on a transparent background, with no backdrop.
`assets/app-icon.png` (1024 × 1024) is its master and `src-tauri/icons/` holds the generated
sizes. To regenerate them: `pnpm tauri icon assets/app-icon.png`, then delete the `android/`
and `ios/` folders it adds.

The model has one named part per feature (`head`, `face_patch`, `ear_*`, `eye_*` with their
`_reflection` and `_glint`, `cheek_*`, `mouth`, `tongue`, `curl`, `orb`), each with its own
material, so it is easy to recolour or animate in Blender or any glTF tool. The head's
light-to-deep gradient is stored as vertex colours, the shine uses the standard clearcoat
extension (viewers without it show a plain glossy surface), and the orb and eye highlights
glow.

The 3D files are generated. To change them, edit `tools/mascot/build.mjs` and run:

```sh
node tools/mascot/build.mjs
```

The pictures are drawn by the script from the same triangles that go into the GLB, so they
always match the model. The script's own renderer is simple; the model will look glossier in
a real 3D viewer.
