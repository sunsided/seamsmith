# seamsmith

[![Built with game-toolkit](https://img.shields.io/badge/built%20with-game--toolkit-ffb85c)](https://game-toolkit.dev/)

A texture editor that makes photos tile, for textures sampled in shaders.

![A mossy boulder material on a sphere in the 3D preview](docs/screenshots/model-boulder.jpg)

- Tiling ops: offset, delighting, edge blend, toroidal quilting, graph-cut seam repair, and
  mix, uniform or by height (moss in the gaps, sand between stones).
- Edit them as a stack or as a node graph.
- Preview tiled, stochastically tiled (Heitz–Neyret, as the exported shader samples it), or
  as a PBR material on a 3D model with derived height, normal and ORM maps, UV-mapped or
  triplanar.
- Export a 16-bit PNG, the stochastic bundle (texture, LUT, WGSL shader), or the material maps.
- Opening a colour file picks up its material maps by name (ambientCG and Poly Haven
  naming); every op moves the maps exactly like the colour.
- Projects are saved as [novafile](https://crates.io/crates/novafile) `.nova` files.

| Height blend in the node graph | Stochastic tiling | 3D preview |
|---|---|---|
| ![Cobbles and moss blended by height, with their node graph](docs/screenshots/height-blend-graph.jpg) | ![River pebbles through the stochastic tiling shader](docs/screenshots/stochastic.jpg) | ![Medieval blocks on a cube](docs/screenshots/model-castle.jpg) |

## Run

```sh
task run -- photo.jpg
```

## Examples

Thirty-seven example projects over CC0 materials from Poly Haven and ambientCG, each
with its maps and a project set up on a fitting model. Open them from **File → Examples**.

- `examples/forest/`: bark on trunks, mossy stone on a boulder and a wall, moss on a ring,
  forest floors on the ground plane.
- `examples/village/`: a brick tower, stone and block walls, barn planks, a rusty pipe
  (shipped metalness), a cobbled square.
- `examples/coast/`: a dry boulder, a cliff face, rippled sand and river pebbles.
- `examples/flora/`: material for plants: leaf-surface patches (oak, birch-like, ivy;
  one per leaf, not tiling), cushion and sheet moss, pale bark, green stem, palm trunks,
  and leaf litter, wet mud, bark chips and meadow soil.
- `examples/graphs/`: node graphs over those textures: a cropped, non-tiling photo made
  tileable (delight, seam repair, quilt), two barks quilted and mixed, and moss and sand
  height-blended into cobbles and pebbles.

Credits and licence are in each folder's `CREDITS.md`. The textures are stored with
[Git LFS](https://git-lfs.com/): run `git lfs install` before cloning, or `git lfs pull`
after, or they load as pointer files.

## Checks

`task ci` checks formatting, lints and tests. `task tile -- photo.jpg out/` runs every op
headless on one image.

## License

Licensed under any of, at your option:

- [European Union Public Licence v. 1.2](LICENSE-EUPL-1.2) (`EUPL-1.2`)
- [MIT License](LICENSE-MIT) (`MIT`)
- [Apache License, Version 2.0](LICENSE-APACHE-2.0) (`Apache-2.0`)

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
this work by you shall be licensed as above, without any additional terms or conditions.

The example textures under `examples/` are CC0 1.0 and keep their own credits; see the
`CREDITS.md` in each collection.
