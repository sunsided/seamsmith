# seamsmith

[![Built with game-toolkit](https://img.shields.io/badge/built%20with-game--toolkit-ffb85c)](https://game-toolkit.dev/)

A texture editor that makes photos tile, for textures sampled in shaders.

- Tiling ops: offset, delighting, edge blend, toroidal quilting, graph-cut seam repair, mix.
- Edit them as a stack or as a node graph.
- Preview tiled, stochastically tiled (Heitz–Neyret, as the exported shader samples it), or
  as a PBR material on a 3D model with derived height, normal and ORM maps, UV-mapped or
  triplanar.
- Export a 16-bit PNG, the stochastic bundle (texture, LUT, WGSL shader), or the material maps.
- Opening a colour file picks up its material maps by name (ambientCG and Poly Haven
  naming); every op moves the maps exactly like the colour.
- Projects are saved as [novafile](https://crates.io/crates/novafile) `.nova` files.

## Run

```sh
task run -- photo.jpg
```

## Examples

Twenty CC0 materials from Poly Haven and ambientCG, each with its maps and a project set
up on a fitting model. Open them from **File → Examples**.

- `examples/forest/`: bark on trunks, mossy stone on a boulder and a wall, moss on a ring,
  forest floors on the ground plane.
- `examples/village/`: a brick tower, stone and block walls, barn planks, a rusty pipe
  (shipped metalness), a cobbled square.
- `examples/coast/`: a dry boulder, a cliff face, rippled sand and river pebbles.

Credits and licence are in each folder's `CREDITS.md`.

## Checks

`task ci` checks formatting, lints and tests. `task tile -- photo.jpg out/` runs every op
headless on one image.
