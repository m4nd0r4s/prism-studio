//! Turns layers into meshes: one merged `Mesh` per chunk and tile kind, children of the layer.
//!
//! [`build_chunks`] is pure (cells and palette in, meshes out) so it is tested without an app. The
//! system [`rebuild`] runs it for each layer whose cells, map or palette changed, and replaces the
//! [`TileChunk`] children of that layer.

use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::Indices;
use bevy::prelude::*;

use crate::cells::{Cell, parse_cells};
use crate::palette::{Tile, TilePalette};
use crate::{TileLayer, TileMap};

/// A chunk's mesh of one kind of tile; a child of its [`TileLayer`] entity.
#[derive(Component, Clone, Debug)]
pub struct TileChunk {
    /// The chunk column and row.
    pub chunk: (i32, i32),
    /// The tile index in the palette.
    pub tile: u16,
}

/// What [`build_chunks`] made.
pub struct ChunkMesh {
    /// The chunk column and row.
    pub chunk: (i32, i32),
    /// The tile index in the palette.
    pub tile: u16,
    /// How many cells it holds.
    pub cells: usize,
    /// The merged mesh, in the layer's space.
    pub mesh: Mesh,
}

/// The six faces of a box, one position/normal/uv/index set appended to `out`.
fn push_box(out: &mut MeshData, centre: Vec3, half: Vec3) {
    // (normal, tangent u, tangent v)
    const FACES: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ];
    for (n, u, v) in FACES {
        let n = Vec3::from(n);
        let u = Vec3::from(u);
        let v = Vec3::from(v);
        let base = out.positions.len() as u32;
        let c = centre + n * half;
        for (su, sv, uv) in [
            (-1.0, -1.0, [0.0, 1.0]),
            (1.0, -1.0, [1.0, 1.0]),
            (1.0, 1.0, [1.0, 0.0]),
            (-1.0, 1.0, [0.0, 0.0]),
        ] {
            let p = c + u * half * su + v * half * sv;
            out.positions.push(p.to_array());
            out.normals.push(n.to_array());
            out.uvs.push(uv);
        }
        out.indices
            .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[derive(Default)]
struct MeshData {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshData {
    fn into_mesh(self) -> Mesh {
        Mesh::new(
            bevy::mesh::PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

/// The meshes of a layer: cells grouped by chunk and tile. A cell whose tile is not in the palette
/// is left out. Sorted by chunk then tile, so the result is stable.
pub fn build_chunks(cells: &[Cell], palette: &[Tile], cell: f32, chunk: u32) -> Vec<ChunkMesh> {
    let chunk = chunk.max(1) as i32;
    let mut groups: BTreeMap<((i32, i32), u16), MeshData> = BTreeMap::new();
    let mut counts: BTreeMap<((i32, i32), u16), usize> = BTreeMap::new();
    for c in cells {
        let Some(tile) = palette.get(c.tile as usize) else {
            continue;
        };
        let key = ((c.x.div_euclid(chunk), c.z.div_euclid(chunk)), c.tile);
        let half = Vec3::from(tile.size) * 0.5;
        // The box sits on the floor of the layer: its bottom is y = offset.y.
        let centre = Vec3::new(
            (c.x as f32 + 0.5) * cell + tile.offset[0],
            tile.offset[1] + half.y,
            (c.z as f32 + 0.5) * cell + tile.offset[2],
        );
        push_box(groups.entry(key).or_default(), centre, half);
        *counts.entry(key).or_default() += 1;
    }
    groups
        .into_iter()
        .map(|(key, data)| ChunkMesh {
            chunk: key.0,
            tile: key.1,
            cells: counts[&key],
            mesh: data.into_mesh(),
        })
        .collect()
}

/// The material of a tile kind.
pub fn tile_material(tile: &Tile) -> StandardMaterial {
    let [r, g, b] = tile.color;
    let mut m = StandardMaterial {
        base_color: Color::srgb(r, g, b),
        metallic: tile.metallic,
        perceptual_roughness: tile.roughness,
        ..default()
    };
    if let Some([r, g, b]) = tile.emissive {
        m.emissive = Color::srgb(r, g, b).into();
    }
    m
}

/// The palette handle of each map, loaded from `TileMap.palette`.
#[derive(Component)]
struct PaletteHandle {
    path: String,
    handle: Handle<TilePalette>,
}

/// Loads a map's palette when its path changes.
fn load_palettes(
    mut commands: Commands,
    assets: Res<AssetServer>,
    maps: Query<(Entity, &TileMap, Option<&PaletteHandle>)>,
) {
    for (e, map, loaded) in &maps {
        if map.palette.is_empty() {
            continue;
        }
        if loaded.is_some_and(|l| l.path == map.palette) {
            continue;
        }
        commands.entity(e).insert(PaletteHandle {
            path: map.palette.clone(),
            handle: assets.load(map.palette.clone()),
        });
    }
}

/// Rebuilds the chunks of every layer that changed, or whose map or palette did.
#[allow(clippy::too_many_arguments)]
fn rebuild(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    palettes: Res<Assets<TilePalette>>,
    mut palette_events: MessageReader<AssetEvent<TilePalette>>,
    maps: Query<(Ref<TileMap>, Option<&PaletteHandle>, Option<&Children>)>,
    layers: Query<(Entity, Ref<TileLayer>, &ChildOf, Option<&Children>)>,
    chunks: Query<(), With<TileChunk>>,
    maps_changed: Query<Entity, Changed<PaletteHandle>>,
) {
    let changed_palettes: Vec<AssetId<TilePalette>> = palette_events
        .read()
        .filter_map(|e| match e {
            AssetEvent::Added { id }
            | AssetEvent::Modified { id }
            | AssetEvent::LoadedWithDependencies { id } => Some(*id),
            _ => None,
        })
        .collect();
    let fresh_palette: Vec<Entity> = maps_changed.iter().collect();
    for (layer, cells, parent, children) in &layers {
        let Ok((map, handle, _)) = maps.get(parent.parent()) else {
            continue;
        };
        let Some(handle) = handle else { continue };
        let palette_changed = changed_palettes.contains(&handle.handle.id())
            || fresh_palette.contains(&parent.parent());
        let missing_chunks = children.is_none_or(|c| !c.iter().any(|k| chunks.contains(k)));
        if !(cells.is_changed() || map.is_changed() || palette_changed || missing_chunks) {
            continue;
        }
        let Some(palette) = palettes.get(&handle.handle) else {
            continue;
        };
        if let Some(children) = children {
            for k in children.iter() {
                if chunks.contains(k) {
                    commands.entity(k).despawn();
                }
            }
        }
        let cell_list = parse_cells(&cells.cells);
        if cell_list.is_empty() {
            continue;
        }
        let mats: Vec<Handle<StandardMaterial>> = palette
            .tiles
            .iter()
            .map(|t| materials.add(tile_material(t)))
            .collect();
        for built in build_chunks(&cell_list, &palette.tiles, map.cell, map.chunk) {
            let name = format!("Chunk {},{} #{}", built.chunk.0, built.chunk.1, built.tile);
            commands.spawn((
                Name::new(name),
                TileChunk {
                    chunk: built.chunk,
                    tile: built.tile,
                },
                Mesh3d(meshes.add(built.mesh)),
                MeshMaterial3d(mats[built.tile as usize].clone()),
                Transform::default(),
                Visibility::default(),
                ChildOf(layer),
            ));
        }
    }
}

pub(crate) fn add(app: &mut App) {
    app.add_systems(Update, (load_palettes, rebuild).chain());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tile(size: [f32; 3]) -> Tile {
        Tile {
            name: "t".into(),
            size,
            offset: [0.0; 3],
            color: [1.0; 3],
            metallic: 0.0,
            roughness: 0.5,
            emissive: None,
        }
    }

    #[test]
    fn cells_become_one_mesh_per_chunk_and_tile() {
        let palette = [tile([1.0, 0.2, 1.0]), tile([1.0, 2.0, 1.0])];
        let cells = [
            Cell {
                x: 0,
                z: 0,
                tile: 0,
            },
            Cell {
                x: 1,
                z: 0,
                tile: 0,
            },
            Cell {
                x: 17,
                z: 0,
                tile: 0,
            },
            Cell {
                x: 0,
                z: 0,
                tile: 1,
            },
            Cell {
                x: -1,
                z: 0,
                tile: 1,
            },
            Cell {
                x: 2,
                z: 2,
                tile: 9,
            },
        ];
        let built = build_chunks(&cells, &palette, 1.0, 16);
        let keys: Vec<_> = built.iter().map(|b| (b.chunk, b.tile, b.cells)).collect();
        assert_eq!(
            keys,
            vec![
                ((-1, 0), 1, 1),
                ((0, 0), 0, 2),
                ((0, 0), 1, 1),
                ((1, 0), 0, 1),
            ]
        );
        // 24 vertices and 36 indices a box.
        let two = &built[1].mesh;
        assert_eq!(two.count_vertices(), 48);
        assert_eq!(two.indices().unwrap().len(), 72);
    }

    #[test]
    fn a_tile_sits_on_the_layer_floor_in_its_cell() {
        let palette = [tile([1.0, 2.0, 1.0])];
        let built = build_chunks(
            &[Cell {
                x: 2,
                z: -1,
                tile: 0,
            }],
            &palette,
            2.0,
            16,
        );
        let positions = built[0]
            .mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .to_vec();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in positions {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        // cell 2 wide: x 2 -> centre 5, z -1 -> centre -1; box 1 x 2 x 1 from y 0.
        assert_eq!(lo, [4.5, 0.0, -1.5]);
        assert_eq!(hi, [5.5, 2.0, -0.5]);
    }
}
