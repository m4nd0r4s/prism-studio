//! A deterministic random walk of edits, checked against a model.
//!
//! The model is a plain tree of what the document should mean (`Node`). Every step picks an edit,
//! applies it to the document **and** to the model, then checks that
//!
//! 1. the document still parses,
//! 2. the tree read back from the new text equals the model (nothing else changed),
//! 3. the text changed by at most one line (an insert adds one, a remove removes its own lines),
//! 4. comments were only lost when a removed or replaced value had them,
//! 5. every tenth edit undoes and redoes byte for byte.
//!
//! The same walk runs on every fixture, with LF and CRLF line ends, and the total number of
//! successful edits is asserted to be at least 3,000.

use prism_doc::{Kind, RonDoc, Seg, diff_lines};

const HALL: &str = include_str!("fixtures/hall.scene.ron");
const MESSY: &str = include_str!("fixtures/messy.ron");
const CRLF: &str = include_str!("fixtures/crlf_source.ron");
const ROCK: &str = include_str!("fixtures/rock.mat.ron");
const DD_ALL: &str = include_str!("fixtures/dd_all.mat.ron");
const MOSSY: &str = include_str!("fixtures/moss_stone_mat.mat.ron");

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Leaf(String),
    Cont(Kind, Vec<(String, Node)>),
}

/// "#" stands for a positional list item, so a shifted index is not a difference.
fn label(seg: &Seg, label: &str) -> String {
    match seg {
        Seg::Index(_) => "#".into(),
        _ => label.to_string(),
    }
}

fn read(doc: &RonDoc, path: &[Seg]) -> Node {
    let (kind, rows) = doc.entries(path).unwrap();
    if kind == Kind::Leaf {
        return Node::Leaf(doc.get(path).unwrap().to_string());
    }
    let kids = rows
        .iter()
        .map(|r| {
            let mut p = path.to_vec();
            p.push(r.seg.clone());
            (label(&r.seg, &r.label), read(doc, &p))
        })
        .collect();
    Node::Cont(kind, kids)
}

struct Rng(u64);
impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

const VALUES: [&str; 8] = [
    "7",
    "-2.5",
    "\"s\\\"x\"",
    "true",
    "None",
    "Some(1)",
    "'c'",
    "1e3",
];

fn comments(s: &str) -> usize {
    s.matches("//").count() + s.matches("/*").count()
}

/// A random node of the model, as the doc path and the model position. With `containers_only` the
/// node is a container (possibly the root); otherwise it is never the root.
fn pick(
    doc: &RonDoc,
    model: &Node,
    rng: &mut Rng,
    containers_only: bool,
) -> Option<(Vec<Seg>, Vec<usize>)> {
    let mut path = vec![];
    let mut pos: Vec<usize> = vec![];
    let mut cur = model;
    loop {
        let Node::Cont(_, kids) = cur else {
            return None;
        };
        let candidates: Vec<usize> = (0..kids.len())
            .filter(|i| !containers_only || matches!(kids[*i].1, Node::Cont(..)))
            .collect();
        if containers_only && (candidates.is_empty() || rng.next(3) == 0) {
            return Some((path, pos));
        }
        if candidates.is_empty() {
            return None;
        }
        let i = candidates[rng.next(candidates.len())];
        let (_, rows) = doc.entries(&path).unwrap();
        path.push(rows[i].seg.clone());
        pos.push(i);
        cur = &kids[i].1;
        if !containers_only && (matches!(cur, Node::Leaf(_)) || rng.next(3) == 0) {
            return Some((path, pos));
        }
    }
}

fn node_at<'a>(m: &'a mut Node, pos: &[usize]) -> &'a mut Node {
    let mut cur = m;
    for &i in pos {
        let Node::Cont(_, kids) = cur else {
            unreachable!()
        };
        cur = &mut kids[i].1;
    }
    cur
}

/// Walks one fixture. Returns the number of successful edits.
fn walk(src: &str, seed: u64, steps: usize) -> usize {
    let mut doc = RonDoc::parse(src).unwrap();
    let mut model = read(&doc, &[]);
    let mut rng = Rng(seed);
    let mut done = 0;
    let mut unique = 0;
    for step in 0..steps {
        let before = doc.text().to_string();
        let model_before = model.clone();
        let op = rng.next(12);
        let mut expect_lines: (usize, usize) = (1, 1);
        let mut may_lose_comments = false;
        let edit = match op {
            // Replace a value (a leaf, or a whole container).
            0..=4 | 11 => {
                let Some((path, pos)) = pick(&doc, &model, &mut rng, false) else {
                    continue;
                };
                if path.last() == Some(&Seg::key("id")) {
                    continue; // an item's label is its id: the model does not follow renames
                }
                let v = VALUES[rng.next(VALUES.len())];
                let was_container = matches!(node_at(&mut model, &pos), Node::Cont(..));
                may_lose_comments = was_container;
                if was_container {
                    expect_lines = (usize::MAX, 1);
                }
                let e = doc
                    .set(&path, v)
                    .unwrap_or_else(|e| panic!("step {step} set {path:?}: {e}"));
                // A positional item under a list stays positional; an `id`'d item that stops being
                // a struct loses its id.
                let slot = node_at(&mut model, &pos);
                *slot = Node::Leaf(v.to_string());
                if let Some((last, parent)) = pos.split_last()
                    && let Node::Cont(Kind::List, kids) = node_at(&mut model, parent)
                {
                    kids[*last].0 = "#".into();
                }
                e
            }
            // Add a field or an entry.
            5..=7 => {
                let Some((path, pos)) = pick(&doc, &model, &mut rng, true) else {
                    continue;
                };
                let Node::Cont(kind, _) = node_at(&mut model, &pos).clone() else {
                    continue;
                };
                if !matches!(kind, Kind::Struct | Kind::Map) {
                    continue;
                }
                unique += 1;
                let key = format!("k{unique}_{}", rng.next(1000));
                let v = VALUES[rng.next(VALUES.len())];
                expect_lines = (1, 2);
                let e = doc
                    .set_entry(&path, &key, v)
                    .unwrap_or_else(|e| panic!("step {step}: {e}"));
                let Node::Cont(_, kids) = node_at(&mut model, &pos) else {
                    unreachable!()
                };
                kids.push((key, Node::Leaf(v.to_string())));
                e
            }
            // Append a list item.
            8 | 9 => {
                let Some((path, pos)) = pick(&doc, &model, &mut rng, true) else {
                    continue;
                };
                if !matches!(node_at(&mut model, &pos), Node::Cont(Kind::List, _)) {
                    continue;
                }
                let v = VALUES[rng.next(VALUES.len())];
                expect_lines = (1, 2);
                let e = doc
                    .push_item(&path, v)
                    .unwrap_or_else(|e| panic!("step {step}: {e}"));
                let Node::Cont(_, kids) = node_at(&mut model, &pos) else {
                    unreachable!()
                };
                kids.push(("#".into(), Node::Leaf(v.to_string())));
                e
            }
            // Remove a field, entry or item.
            _ => {
                let Some((path, pos)) = pick(&doc, &model, &mut rng, false) else {
                    continue;
                };
                if path.last() == Some(&Seg::key("id")) {
                    continue;
                }
                let (last, parent) = pos.split_last().unwrap();
                let pkind = match node_at(&mut model, parent) {
                    Node::Cont(k, _) => *k,
                    Node::Leaf(_) => unreachable!(),
                };
                if pkind == Kind::Tuple {
                    assert!(doc.remove(&path).is_err(), "tuples keep their length");
                    assert_eq!(doc.text(), before);
                    continue;
                }
                may_lose_comments = true;
                expect_lines = (usize::MAX, 1);
                let e = doc
                    .remove(&path)
                    .unwrap_or_else(|e| panic!("step {step} remove {path:?}: {e}"));
                let Node::Cont(_, kids) = node_at(&mut model, parent) else {
                    unreachable!()
                };
                kids.remove(*last);
                e
            }
        };
        done += 1;
        // 1 and 2: parses, and means what the model says.
        ron::from_str::<ron::Value>(doc.text()).unwrap();
        let now = read(&doc, &[]);
        if now != model {
            panic!(
                "step {step} (op {op}): the document and the model disagree\n--- before\n{before}\n--- after\n{}\n--- model\n{model:?}\n--- read\n{now:?}\n--- was\n{model_before:?}",
                doc.text()
            );
        }
        // 3: the line budget.
        let (rm, add) = diff_lines(&before, doc.text());
        assert!(
            rm <= expect_lines.0 && add <= expect_lines.1,
            "step {step} op {op}: -{rm} +{add}"
        );
        // 4: comments.
        if may_lose_comments {
            assert!(comments(doc.text()) <= comments(&before), "step {step}");
        } else {
            assert_eq!(
                comments(doc.text()),
                comments(&before),
                "step {step} op {op}"
            );
        }
        // 5: undo and redo.
        if step % 10 == 0 {
            let after = doc.text().to_string();
            doc.apply_edit(&edit.invert()).unwrap();
            assert_eq!(doc.text(), before, "step {step}: undo");
            doc.apply_edit(&edit).unwrap();
            assert_eq!(doc.text(), after, "step {step}: redo");
        }
    }
    done
}

#[test]
fn random_walk_over_every_fixture() {
    let crlf = CRLF.replace('\n', "\r\n");
    let hall_crlf = HALL.replace('\n', "\r\n");
    let mut total = 0;
    for (name, src, seed, steps) in [
        ("hall", HALL, 0x9e3779b97f4a7c15u64, 900),
        ("hall crlf", hall_crlf.as_str(), 0x1234_5678_9abc_def1, 400),
        ("messy", MESSY, 0xdead_beef_cafe_f00d, 900),
        ("crlf", crlf.as_str(), 0x0bad_c0de_0bad_c0de, 400),
        ("rock", ROCK, 0x5eed_5eed_5eed_5eed, 400),
        ("dd_all", DD_ALL, 0xfeed_face_feed_face, 600),
        ("moss", MOSSY, 0x7777_7777_1111_1111, 200),
    ] {
        let n = walk(src, seed, steps);
        println!("{name}: {n} edits");
        total += n;
    }
    assert!(total >= 3000, "only {total} successful edits");
}
