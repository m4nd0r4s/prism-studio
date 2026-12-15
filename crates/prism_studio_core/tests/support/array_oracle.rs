//! The **array oracle**: the maths and the scene edit of the former built-in array tool (I9), kept
//! as the reference the `prism.array-tool` extension is held to (`tests/extensions.rs`). Not part
//! of the Studio any more: copies of the selected entity (or prefab instance) laid out in a grid,
//! around a circle or an arc, or along a path, as **one undo step**.
//!
//! [`cells`] is the layout as plain numbers (where each copy goes, as an offset from the entity),
//! so the viewport's live preview and the edit that [`make`] writes share one source and a unit test
//! needs no window. The entity itself is the first cell (offset zero); the copies follow it as
//! siblings, in order, named `Name 1.2` (grid) or `Name 3`, and a prefab instance is copied with its
//! `of:` and its overrides. [`Numbering`] writes the cell's column, row or index into a number
//! field of each copy (an override of a prefab's field, or the field of a plain entity), which is
//! what a formation's `col` is.

#![allow(dead_code)]

use prism_scene::{Scene, Value};

use prism_studio_core::document::Document;
use prism_studio_core::instance::{Target, set_override};
use prism_studio_core::scene::{self, SceneOpError, TransformEdit};

type Result<T> = std::result::Result<T, SceneOpError>;

/// The most cells one array makes (a typing slip must not write a hundred thousand entities).
pub const MAX_CELLS: usize = 2000;

/// The plane the copies are laid out in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Plane {
    /// X and Y (a 2D game, the front view).
    #[default]
    Xy,
    /// X and Z (the ground of a 3D scene).
    Xz,
}

impl Plane {
    /// The label.
    pub fn label(self) -> &'static str {
        match self {
            Plane::Xy => "XY",
            Plane::Xz => "XZ",
        }
    }

    /// A 2D offset of the plane as a 3D one.
    pub fn lift(self, o: [f32; 2]) -> [f32; 3] {
        match self {
            Plane::Xy => [o[0], o[1], 0.0],
            Plane::Xz => [o[0], 0.0, o[1]],
        }
    }
}

/// How the copies are laid out.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// `rows × cols`, `dx` between columns and `dy` between rows (a negative one goes the other way).
    Grid {
        /// Rows.
        rows: u32,
        /// Columns.
        cols: u32,
        /// Distance between columns.
        dx: f32,
        /// Distance between rows.
        dy: f32,
    },
    /// `count` copies on a circle (a sweep of 360°) or an arc, the entity being the first one.
    Arc {
        /// How many, the entity included.
        count: u32,
        /// The radius.
        radius: f32,
        /// Where the entity is on the circle, degrees from the plane's first axis.
        start_deg: f32,
        /// How far round it goes, degrees (360: the full circle; the last copy does not land on the
        /// first one).
        sweep_deg: f32,
    },
    /// `count` copies spread evenly along a polyline that starts at the entity: `points` are
    /// offsets from it.
    Path {
        /// How many, the entity included.
        count: u32,
        /// The bends after the start, as offsets from the entity.
        points: Vec<[f32; 2]>,
    },
}

impl Shape {
    /// The default grid: 3 × 4.
    pub fn grid() -> Self {
        Shape::Grid {
            rows: 3,
            cols: 4,
            dx: 1.2,
            dy: -0.9,
        }
    }
}

/// One cell of the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// The row (0 for an arc or a path).
    pub row: u32,
    /// The column (the position along an arc or a path).
    pub col: u32,
    /// The position in the order of creation.
    pub index: u32,
    /// Where, as an offset from the entity, in the plane.
    pub offset: [f32; 2],
}

/// The layout as cells: the first is the entity itself (offset zero for a grid; the arc's first
/// point; the path's start).
pub fn cells(shape: &Shape) -> Vec<Cell> {
    match shape {
        Shape::Grid { rows, cols, dx, dy } => {
            let mut out = Vec::new();
            'all: for r in 0..*rows {
                for c in 0..*cols {
                    if out.len() >= MAX_CELLS {
                        break 'all;
                    }
                    out.push(Cell {
                        row: r,
                        col: c,
                        index: out.len() as u32,
                        offset: [c as f32 * dx, r as f32 * dy],
                    });
                }
            }
            out
        }
        Shape::Arc {
            count,
            radius,
            start_deg,
            sweep_deg,
        } => {
            let n = (*count as usize).min(MAX_CELLS);
            let s = start_deg.to_radians();
            let full = sweep_deg.abs() >= 360.0;
            (0..n)
                .map(|k| {
                    let t = if n < 2 {
                        0.0
                    } else if full {
                        k as f32 / n as f32
                    } else {
                        k as f32 / (n - 1) as f32
                    };
                    let a = s + sweep_deg.to_radians() * t;
                    Cell {
                        row: 0,
                        col: k as u32,
                        index: k as u32,
                        offset: [radius * (a.cos() - s.cos()), radius * (a.sin() - s.sin())],
                    }
                })
                .collect()
        }
        Shape::Path { count, points } => {
            let n = (*count as usize).min(MAX_CELLS);
            let mut line = vec![[0.0f32, 0.0]];
            line.extend(points.iter().copied());
            let len: Vec<f32> = line
                .windows(2)
                .map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt())
                .collect();
            let total: f32 = len.iter().sum();
            (0..n)
                .map(|k| {
                    let d = if n < 2 {
                        0.0
                    } else {
                        total * k as f32 / (n - 1) as f32
                    };
                    Cell {
                        row: 0,
                        col: k as u32,
                        index: k as u32,
                        offset: along(&line, &len, d),
                    }
                })
                .collect()
        }
    }
}

/// The point at distance `d` along the polyline.
fn along(line: &[[f32; 2]], len: &[f32], d: f32) -> [f32; 2] {
    let mut left = d;
    for (i, l) in len.iter().enumerate() {
        if left <= *l || i + 1 == len.len() {
            let t = if *l > 1e-6 { (left / l).min(1.0) } else { 0.0 };
            let (a, b) = (line[i], line[i + 1]);
            return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
        }
        left -= l;
    }
    line[0]
}

/// Which number of the cell a [`Numbering`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum By {
    /// The column.
    #[default]
    Col,
    /// The row.
    Row,
    /// The order of creation.
    Index,
}

impl By {
    /// Every choice.
    pub const ALL: [By; 3] = [By::Col, By::Row, By::Index];

    /// The label.
    pub fn label(self) -> &'static str {
        match self {
            By::Col => "Column",
            By::Row => "Row",
            By::Index => "Index",
        }
    }

    fn of(self, c: &Cell) -> i64 {
        i64::from(match self {
            By::Col => c.col,
            By::Row => c.row,
            By::Index => c.index,
        })
    }
}

/// A number field each copy gets from its cell: `Enemy.col` is the column.
#[derive(Clone, Debug, PartialEq)]
pub struct Numbering {
    /// The component (`Enemy`).
    pub component: String,
    /// The field (`col`).
    pub field: String,
    /// Which number.
    pub by: By,
}

impl Numbering {
    /// `Component.field` as typed in the panel, or `None` if it is not that.
    pub fn parse(text: &str, by: By) -> Option<Numbering> {
        let (c, f) = text.trim().split_once('.')?;
        let (c, f) = (c.trim(), f.trim());
        if c.is_empty() || f.is_empty() || f.contains('.') {
            return None;
        }
        Some(Numbering {
            component: c.to_string(),
            field: f.to_string(),
            by,
        })
    }
}

/// Everything one array needs.
#[derive(Clone, Debug, PartialEq)]
pub struct ArraySpec {
    /// The layout.
    pub shape: Shape,
    /// The plane it is laid out in.
    pub plane: Plane,
    /// The name the cells share (`Enemy` gives `Enemy 1.1`, `Enemy 1.2`); `None`: the entity's own
    /// name without its trailing numbers.
    pub name: Option<String>,
    /// A field numbered from the cells.
    pub numbering: Option<Numbering>,
    /// Added to the column (the index of an arc or a path) in the names, the ids and the numbered
    /// field: the second block of a level goes on from the first one's last column.
    pub start: i64,
    /// Added to the row in the names and the ids.
    pub row_start: i64,
    /// The entity's local translation now.
    pub origin: [f32; 3],
}

/// A name without its trailing numbers: `Enemy 1.1` is `Enemy`, `Wall 3` is `Wall`.
pub fn base_name(name: &str) -> String {
    let mut parts: Vec<&str> = name.split(' ').collect();
    while parts.len() > 1
        && parts
            .last()
            .is_some_and(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit() || c == '.'))
    {
        parts.pop();
    }
    parts.join(" ")
}

/// The local translation of an entity of the (resolved) scene, if it has a `Transform` with one.
pub fn translation_of(scene: &Scene, id: &str) -> Option<[f32; 3]> {
    let t = scene.get(id)?.component("Transform")?;
    let Value::Struct(_, fields) = &t.value else {
        return None;
    };
    let (_, v) = fields.iter().find(|(k, _)| k == "translation")?;
    let items = match v {
        Value::Tuple(_, items) | Value::List(items) => items,
        _ => return None,
    };
    let num = |v: &Value| match v {
        Value::Float(f) => Some(*f as f32),
        Value::Int(i) => Some(*i as f32),
        _ => None,
    };
    Some([
        num(items.first()?)?,
        num(items.get(1)?)?,
        num(items.get(2)?)?,
    ])
}

/// The name of a cell, 1-based: `Enemy 2.3` (row 2, column 3) in a grid, `Enemy 3` otherwise.
fn cell_name(base: &str, spec: &ArraySpec, c: &Cell) -> String {
    let col = i64::from(c.col) + spec.start;
    match spec.shape {
        Shape::Grid { .. } => format!(
            "{base} {}.{}",
            i64::from(c.row) + spec.row_start + 1,
            col + 1
        ),
        _ => format!("{base} {}", col + 1),
    }
}

/// The id a cell asks for, 0-based like the numbered field: `enemy_1_2` is row 1, column 2.
fn cell_id(base: &str, spec: &ArraySpec, c: &Cell) -> String {
    let slug = prism_scene::sdm::slug(base);
    let col = i64::from(c.col) + spec.start;
    match spec.shape {
        Shape::Grid { .. } => format!("{slug}_{}_{col}", i64::from(c.row) + spec.row_start),
        _ => format!("{slug}_{col}"),
    }
}

/// Makes the array of the entity `id`: the entity becomes the first cell (renamed, numbered) and the
/// others are copies (the entity's subtree, an instance's `of:` and overrides included) right after
/// it, in order. Returns the ids, the entity first. **One undo step** called `Array <name>`.
pub fn make(doc: &mut Document, id: &str, spec: &ArraySpec) -> Result<Vec<String>> {
    let scene = scene::read(doc)?;
    let source = scene
        .get(id)
        .ok_or_else(|| SceneOpError::NoEntity(id.to_string()))?;
    let cells = cells(&spec.shape);
    if cells.len() < 2 {
        return Err(SceneOpError::Refused(
            "An array needs at least two copies.".into(),
        ));
    }
    let base = spec
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| base_name(&source.name));
    let label = format!("Array {}", source.name);
    let plain = source.instance.is_none();
    let mut ids: Vec<String> = vec![String::new(); cells.len()];
    ids[0] = id.to_string();
    doc.group(&label, |d| {
        // Last first: a copy goes right after the entity, so this leaves them in order.
        for k in (1..cells.len()).rev() {
            ids[k] = scene::duplicate_as(
                d,
                id,
                Some(&cell_name(&base, spec, &cells[k])),
                Some(&cell_id(&base, spec, &cells[k])),
            )?;
        }
        scene::rename(d, id, &cell_name(&base, spec, &cells[0]))?;
        let edits: Vec<TransformEdit> = cells
            .iter()
            .zip(&ids)
            .map(|(c, i)| {
                let o = spec.plane.lift(c.offset);
                TransformEdit {
                    id: i.clone(),
                    translation: Some([
                        spec.origin[0] + o[0],
                        spec.origin[1] + o[1],
                        spec.origin[2] + o[2],
                    ]),
                    rotation: None,
                    scale: None,
                }
            })
            .collect();
        scene::set_transforms(d, &label, &edits)?;
        if let Some(n) = &spec.numbering {
            for (c, i) in cells.iter().zip(&ids) {
                let v = Value::Int(n.by.of(c) + spec.start);
                if plain {
                    scene::set_field(d, i, &n.component, std::slice::from_ref(&n.field), &v, None)?;
                } else {
                    set_override(
                        d,
                        &Target::Entity(i.clone()),
                        &n.component,
                        std::slice::from_ref(&n.field),
                        &v,
                        None,
                    )?;
                }
            }
        }
        Ok::<(), SceneOpError>(())
    })?;
    Ok(ids)
}
