//! Bones that are entities of the scene: a script (or a tween) moves them by their `Transform`. For animals, plants and machines.
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::prelude::*;

/// The mesh of this entity follows the named entities under it. A mesh skinned to bone 0 follows the first name, and so on.
/// Where they stand in the scene is their rest.
#[derive(Component, Reflect, Default, Clone, Debug)]
#[reflect(Component, Default)]
pub struct ChildBones {
    pub names: Vec<String>,
}

pub(crate) fn bind(
    mut commands: Commands,
    mut poses: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    bodies: Query<(Entity, &ChildBones), Without<SkinnedMesh>>,
    children: Query<&Children>,
    bones: Query<(&Name, &Transform)>,
) {
    for (body, wanted) in &bodies {
        let mut found: Vec<Option<(Entity, Mat4)>> = vec![None; wanted.names.len()];
        let mut open = vec![(body, Mat4::IDENTITY)];
        while let Some((entity, from_body)) = open.pop() {
            for child in children.get(entity).into_iter().flatten().copied() {
                let Ok((name, at)) = bones.get(child) else { continue };
                let place = from_body * at.to_matrix();
                if let Some(i) = wanted.names.iter().position(|n| n == name.as_str()) {
                    found[i] = Some((child, place));
                }
                open.push((child, place));
            }
        }
        // the children may come a frame later
        let Some(found) = found.into_iter().collect::<Option<Vec<_>>>().filter(|f| !f.is_empty()) else { continue };
        let inverse = found.iter().map(|(_, place)| place.inverse()).collect::<Vec<_>>();
        commands.entity(body).insert(SkinnedMesh {
            inverse_bindposes: poses.add(SkinnedMeshInverseBindposes::from(inverse)),
            joints: found.iter().map(|(bone, _)| *bone).collect(),
        });
    }
}
