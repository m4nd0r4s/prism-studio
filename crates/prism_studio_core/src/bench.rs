//! A generated project of any size, for the budgets of proposal §4.6 (S3): `generate_project`
//! writes `n` assets of eight kinds in about 250 folders, referencing each other the way a real
//! project does (materials use textures and parents, effects use materials, scripts and data
//! assets use both). Used by the budget test and by `PRISM_STUDIO_BUDGET=1`; not part of the API.

use std::fs;
use std::io;
use std::path::Path;

/// What [`generate_project`] made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Generated {
    /// Asset files written.
    pub assets: usize,
    /// Folders under the asset root.
    pub dirs: usize,
    /// References between them.
    pub references: usize,
}

/// Writes a project of `n` assets into `root` (which must not exist yet).
pub fn generate_project(root: &Path, n: usize) -> io::Result<Generated> {
    fs::create_dir_all(root.join("src"))?;
    fs::write(
        root.join("Prism.toml"),
        "format = 1\n[project]\nname = \"big\"\nprism = \"0.9\"\nbevy = \"0.20\"\n",
    )?;
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"big\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )?;
    fs::write(root.join("src/main.rs"), "fn main() {}\n")?;
    let assets = root.join("assets");
    let mut dirs = std::collections::BTreeSet::new();
    let mut refs = 0;
    // 40% textures, 30% materials, then effects, scripts and data in equal parts
    let textures: Vec<usize> = (0..n).filter(|i| i % 10 <= 3).collect();
    let materials: Vec<usize> = (0..n).filter(|i| (4..=6).contains(&(i % 10))).collect();
    let path_of = |kind: &str, i: usize, ext: &str| format!("{kind}/g{:02}/{kind}_{i}{ext}", (i / 10) % 50);
    let mut write = |rel: &str, bytes: &[u8]| -> io::Result<()> {
        let p = assets.join(rel);
        if let Some(d) = p.parent() {
            if dirs.insert(d.to_path_buf()) {
                fs::create_dir_all(d)?;
            }
        }
        fs::write(p, bytes)
    };
    for i in 0..n {
        match i % 10 {
            0..=3 => {
                // a 8x8 PNG whose colour depends on `i`, so no two share a content hash
                let img = image::RgbImage::from_fn(8, 8, |x, y| {
                    image::Rgb([
                        (i % 251) as u8,
                        ((i / 251) % 251) as u8,
                        (x * 31 + y * 7) as u8,
                    ])
                });
                let mut png = Vec::new();
                img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                    .map_err(io::Error::other)?;
                write(&path_of("textures", i, ".png"), &png)?;
            }
            4..=6 => {
                let a = &textures[(i * 7) % textures.len().max(1)];
                let b = &textures[(i * 13 + 5) % textures.len().max(1)];
                let mut text = format!(
                    "// generated material {i}\n(\n    type: \"rock\",\n    params: ( amount: 0.{} ),\n    textures: ( base: \"{}\", detail: \"{}\" ),\n",
                    i % 10,
                    path_of("textures", *a, ".png"),
                    path_of("textures", *b, ".png"),
                );
                refs += 2;
                if i % 3 == 0 && materials.len() > 1 {
                    let p = materials[(i / 3) % materials.len()];
                    if p != i {
                        text.push_str(&format!(
                            "    parent: \"{}\",\n",
                            path_of("materials", p, ".mat.ron")
                        ));
                        refs += 1;
                    }
                }
                text.push_str(")\n");
                write(&path_of("materials", i, ".mat.ron"), text.as_bytes())?;
            }
            7 => {
                let m = materials[(i * 3) % materials.len().max(1)];
                refs += 1;
                write(
                    &path_of("vfx", i, ".vfx.ron"),
                    format!(
                        "(\n    name: \"effect {i}\",\n    material: \"{}\",\n)\n",
                        path_of("materials", m, ".mat.ron")
                    )
                    .as_bytes(),
                )?;
            }
            8 => {
                let t = textures[(i * 11) % textures.len().max(1)];
                refs += 1;
                write(
                    &path_of("scripts", i, ".gobo"),
                    format!(
                        "// generated script {i}\nuse asset \"{}\"\n\nfn start() {{}}\n",
                        path_of("textures", t, ".png")
                    )
                    .as_bytes(),
                )?;
            }
            _ => {
                let m = materials[(i * 5) % materials.len().max(1)];
                refs += 1;
                write(
                    &path_of("data", i, ".data.ron"),
                    format!(
                        "(\n    label: \"data {i}\",\n    look: \"{}\",\n)\n",
                        path_of("materials", m, ".mat.ron")
                    )
                    .as_bytes(),
                )?;
            }
        }
    }
    Ok(Generated {
        assets: n,
        dirs: dirs.len(),
        references: refs,
    })
}
