//! A small line diff for the History and the crash-recovery preview: what changed between two
//! texts, as a list of same, added and removed lines.
//!
//! Plain longest-common-subsequence on the lines between the common head and tail. A pair of texts
//! whose differing middle is too big for the table (more than [`MAX_CELLS`] cells) is shown as
//! "everything in the middle removed, everything new added": still correct, just not minimal.

/// What a line of a [`Diff`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// In both texts.
    Same,
    /// Only in the new text.
    Add,
    /// Only in the old text.
    Del,
    /// A run of unchanged lines that [`Diff::hunks`] folded away (the text says how many).
    Gap,
}

/// One line of a diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// What it is.
    pub tag: Tag,
    /// The text (no newline).
    pub text: String,
    /// Its 1-based line number in the old text.
    pub old: Option<usize>,
    /// Its 1-based line number in the new text.
    pub new: Option<usize>,
}

/// The difference between two texts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    /// Every line of both texts, in order.
    pub lines: Vec<Line>,
    /// Lines only in the new text.
    pub added: usize,
    /// Lines only in the old text.
    pub removed: usize,
}

/// The biggest LCS table built (cells); beyond it the middle is shown as replaced.
pub const MAX_CELLS: usize = 4_000_000;

/// Diffs `old` against `new`, by lines.
pub fn diff(old: &str, new: &str) -> Diff {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (ma, mb) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out = Diff::default();
    let mut push = |tag, text: &str, o: Option<usize>, n: Option<usize>| {
        match tag {
            Tag::Add => out.added += 1,
            Tag::Del => out.removed += 1,
            _ => {}
        }
        out.lines.push(Line {
            tag,
            text: text.to_string(),
            old: o,
            new: n,
        });
    };
    for (i, l) in a[..head].iter().enumerate() {
        push(Tag::Same, l, Some(i + 1), Some(i + 1));
    }
    let (oa, ob) = (head, head);
    if ma.len().saturating_mul(mb.len()) <= MAX_CELLS {
        // lcs[i][j]: the length of the LCS of ma[i..] and mb[j..]
        let w = mb.len() + 1;
        let mut lcs = vec![0u32; (ma.len() + 1) * w];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                lcs[i * w + j] = if ma[i] == mb[j] {
                    lcs[(i + 1) * w + j + 1] + 1
                } else {
                    lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() || j < mb.len() {
            if i < ma.len() && j < mb.len() && ma[i] == mb[j] {
                push(Tag::Same, ma[i], Some(oa + i + 1), Some(ob + j + 1));
                i += 1;
                j += 1;
            } else if i < ma.len() && (j == mb.len() || lcs[(i + 1) * w + j] >= lcs[i * w + j + 1])
            {
                push(Tag::Del, ma[i], Some(oa + i + 1), None);
                i += 1;
            } else {
                push(Tag::Add, mb[j], None, Some(ob + j + 1));
                j += 1;
            }
        }
    } else {
        for (i, l) in ma.iter().enumerate() {
            push(Tag::Del, l, Some(oa + i + 1), None);
        }
        for (j, l) in mb.iter().enumerate() {
            push(Tag::Add, l, None, Some(ob + j + 1));
        }
    }
    for k in 0..tail {
        let (oi, ni) = (a.len() - tail + k, b.len() - tail + k);
        push(Tag::Same, a[oi], Some(oi + 1), Some(ni + 1));
    }
    out
}

impl Diff {
    /// Whether the texts are the same.
    pub fn is_empty(&self) -> bool {
        self.added == 0 && self.removed == 0
    }

    /// `+3 −1` (empty: `no changes`).
    pub fn summary(&self) -> String {
        if self.is_empty() {
            "no changes".to_string()
        } else {
            format!("+{} \u{2212}{}", self.added, self.removed)
        }
    }

    /// The changed lines with `context` unchanged lines around them, the rest folded into a
    /// [`Tag::Gap`] line; at most `max` lines (a last gap line says how many were left out).
    pub fn hunks(&self, context: usize, max: usize) -> Vec<Line> {
        let n = self.lines.len();
        let mut keep = vec![false; n];
        for (i, l) in self.lines.iter().enumerate() {
            if l.tag != Tag::Same {
                let lo = i.saturating_sub(context);
                let hi = (i + context + 1).min(n);
                keep[lo..hi].iter_mut().for_each(|k| *k = true);
            }
        }
        let mut out: Vec<Line> = Vec::new();
        let mut i = 0;
        while i < n {
            if keep[i] {
                if out.len() >= max {
                    let left = keep[i..].iter().filter(|k| **k).count();
                    out.push(gap(left, "more lines"));
                    return out;
                }
                out.push(self.lines[i].clone());
                i += 1;
            } else {
                let start = i;
                while i < n && !keep[i] {
                    i += 1;
                }
                out.push(gap(i - start, "unchanged lines"));
            }
        }
        out
    }
}

fn gap(n: usize, what: &str) -> Line {
    Line {
        tag: Tag::Gap,
        text: format!("\u{2026} {n} {what}"),
        old: None,
        new: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_text_has_no_changes() {
        let d = diff("a\nb\n", "a\nb\n");
        assert!(d.is_empty());
        assert_eq!(d.summary(), "no changes");
        assert!(d.hunks(2, 50).iter().all(|l| l.tag == Tag::Gap));
    }

    #[test]
    fn a_changed_line_is_one_removed_and_one_added() {
        let d = diff("a\nb\nc\n", "a\nB\nc\n");
        assert_eq!((d.added, d.removed), (1, 1));
        let tags: Vec<Tag> = d.lines.iter().map(|l| l.tag).collect();
        assert_eq!(tags, [Tag::Same, Tag::Del, Tag::Add, Tag::Same]);
        assert_eq!(d.lines[1].old, Some(2));
        assert_eq!(d.lines[2].new, Some(2));
        assert_eq!(d.summary(), "+1 \u{2212}1");
    }

    #[test]
    fn an_insertion_in_the_middle_keeps_the_rest_aligned() {
        let d = diff("1\n2\n3\n4\n", "1\n2\nx\ny\n3\n4\n");
        assert_eq!((d.added, d.removed), (2, 0));
        let added: Vec<&str> = d
            .lines
            .iter()
            .filter(|l| l.tag == Tag::Add)
            .map(|l| l.text.as_str())
            .collect();
        assert_eq!(added, ["x", "y"]);
    }

    #[test]
    fn hunks_fold_the_unchanged_runs() {
        let old: String = (0..40).map(|i| format!("l{i}\n")).collect();
        let new = old.replace("l20\n", "changed\n");
        let h = diff(&old, &new).hunks(2, 50);
        assert_eq!(h.first().map(|l| l.tag), Some(Tag::Gap));
        assert_eq!(h.last().map(|l| l.tag), Some(Tag::Gap));
        assert_eq!(h.iter().filter(|l| l.tag != Tag::Gap).count(), 6);
    }

    #[test]
    fn a_huge_middle_still_diffs() {
        let a: String = (0..3000).map(|i| format!("a{i}\n")).collect();
        let b: String = (0..3000).map(|i| format!("b{i}\n")).collect();
        let d = diff(&a, &b);
        assert_eq!((d.added, d.removed), (3000, 3000));
    }
}
