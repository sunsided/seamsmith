# Flora examples: credits and licence

Every texture in this folder is licensed under **CC0 1.0 Universal** (public domain
dedication): free to use, modify and redistribute, commercially too, without attribution.
We credit the authors anyway and keep the original file names.

- Poly Haven: <https://polyhaven.com/license>
- ambientCG: <https://docs.ambientcg.com/license/>
- CC0 1.0: <https://creativecommons.org/publicdomain/zero/1.0/>

| Example | Model | Texture | Author | Source |
|---|---|---|---|---|
| `oak-leaf-surface` | Plane (flat view) | [Leaf Set 016](https://ambientcg.com/view?id=LeafSet016) (crop) | ambientCG | ambientCG |
| `birch-leaf-surface` | Plane (flat view) | [Leaf Set 014](https://ambientcg.com/view?id=LeafSet014) (crop) | ambientCG | ambientCG |
| `ivy-leaf-surface` | Plane (flat view) | [Leaf Set 017](https://ambientcg.com/view?id=LeafSet017) (crop) | ambientCG | ambientCG |
| `cushion-moss` | Sphere, no poles (triplanar) | [Moss 004](https://ambientcg.com/view?id=Moss004) | ambientCG | ambientCG |
| `sheet-moss` | Ground plane | [Moss 001](https://ambientcg.com/view?id=Moss001) | ambientCG | ambientCG |
| `pale-bark` | Cylinder | [Bark 009](https://ambientcg.com/view?id=Bark009) | ambientCG | ambientCG |
| `green-stem` | Cylinder | [Bark 005](https://ambientcg.com/view?id=Bark005) | ambientCG | ambientCG |
| `palm-trunk` | Cylinder | [Palm Tree Bark](https://polyhaven.com/a/palm_tree_bark) | Dimitrios Savva, Rico Cilliers | Poly Haven |
| `palm-bark` | Cylinder | [Palm Bark](https://polyhaven.com/a/palm_bark) | Charlotte Baglioni | Poly Haven |
| `leaf-litter` | Ground plane | [Dry Decay Leaves](https://polyhaven.com/a/dry_decay_leaves) | Amal Kumar | Poly Haven |
| `wet-mud` | Ground plane | [Mud Forest](https://polyhaven.com/a/mud_forest) | eye-candy.xyz | Poly Haven |
| `bark-chips` | Ground plane | [Wood Chips](https://polyhaven.com/a/wood_chips) | eye-candy.xyz | Poly Haven |
| `meadow-soil` | Ground plane | [Forest Ground 01](https://polyhaven.com/a/forrest_ground_01) | Rob Tuytel | Poly Haven |

The 1K JPG versions are bundled: colour, OpenGL normal map, displacement, and either a
packed occlusion/roughness/metallic map (Poly Haven `arm`) or separate roughness and
ambient-occlusion maps (ambientCG).

The three `*-leaf-surface` sets are crops of the largest fully opaque square of one leaf
in the 4K ambientCG leaf atlases (colour, normal, roughness, displacement; cut alike). The
displacement is high-passed to drop the bend of the whole leaf. They do **not** tile: a
leaf's veins run one way, so they are meant as one patch per leaf, the midrib along the
leaf. The `.nova` project next to each set is seamsmith's own.
