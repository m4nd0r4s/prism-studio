# Changelog

## 1.0.0
- The eight properties (density, hardness, toughness, elasticity, work window, corrosion, affinity, purity; 0 to 10) as data assets: `data/materials/<id>.matter.data.ron`, loaded into the `MaterialTable`.
- The durability formula (`Factors`): type base x material x work x layers x fit x hand x tool. The maker's hand is 0.9 to 1.15 (`hand_factor`), the tool 0.85 to 1.1.
- Wear: what a blow costs the integrity and the edge (`wear::blow`), blocking (`wear::block`), rust and rot by wetness and corrosion (`wear::rust`), sharpening and polishing.
- Gobo module `materials`: the table, the formula pieces, `set_hand`, `set_wet`.
