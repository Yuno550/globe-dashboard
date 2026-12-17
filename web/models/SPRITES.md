# Plane and ship sprites

`plane-sprites.png` and `ship-sprites.png` are the straight-down views of
God's Eye View's aircraft classes and vessel kinds, cut from its view sheets
`public/sprites/aircraft-views.webp` and `public/sprites/vessel-views.webp`
(https://github.com/bilawalsidhu/gods-eye-view, commit 27a4f9c). That project
renders those sheets from its own procedural fleet models and releases them under
the MIT license, Copyright (c) 2026 Bilawal Sidhu (see LICENSE-GEV.txt).

`tools/gev_sprites.py` makes both strips: 64 px cells, grey and alpha, nose up,
in the order of `PLANE_CLASSES` and `SHIP_KINDS` in `crates/globe/src/gev.rs`.
No pixels were changed; the globe tints them when it draws them.
