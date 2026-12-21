//! Use the same rectangles for drawing, spatial navigation and scroll reveal.
use super::*;
use rmux_core::layout::{Direction, focus_neighbor};

#[derive(Clone, Copy, Debug)]
pub(super) struct Rect(pub f32, pub f32, pub f32, pub f32);
impl Rect {
    fn split(self, axis: SplitAxis, weights: &[f32]) -> Vec<Self> {
        let sum: f32 = weights.iter().sum();
        let columns = axis == SplitAxis::Columns;
        let available =
            (if columns { self.2 } else { self.3 }) - 6. * weights.len().saturating_sub(1) as f32;
        let mut offset = 0.;
        weights
            .iter()
            .map(|w| {
                let span = available * w / sum;
                let mut r = self;
                if columns {
                    r.0 += offset;
                    r.2 = span;
                } else {
                    r.1 += offset;
                    r.3 = span;
                }
                offset += span + 6.;
                r
            })
            .collect()
    }
}

fn leaves(tree: &PaneTree<EntityId>, bounds: Rect, out: &mut Vec<(EntityId, Rect)>) {
    match tree {
        PaneTree::Pane(id) => out.push((*id, bounds)),
        PaneTree::Split {
            axis,
            children,
            weights,
        } => {
            for (node, area) in children.iter().zip(bounds.split(*axis, weights)) {
                leaves(node, area, out)
            }
        }
    }
}

fn pane_cells(
    tree: &PaneTree<EntityId>,
    bounds: &mut Rect,
    rows: bool,
    preview: bool,
) -> Vec<(EntityId, Rect)> {
    let mut area = *bounds;
    let base = area.3;
    let mut cells = Vec::new();
    leaves(tree, area, &mut cells);
    // When a deep split would make a pane unclickable, keep its
    // tab and reading order, and wrap thumbnails within that tab.
    if rows || cells.iter().any(|(_, r)| r.2 < 88. || r.3 < 41.) {
        let n = cells.len();
        if n == 0 {
            return cells;
        }
        let across = ((area.2 / if rows { 142. } else { 115. }).floor() as usize).clamp(1, n);
        let lines = n.div_ceil(across);
        area.3 = base.max((if preview { 90. } else { 48. }) * lines as f32);
        for (items, line) in cells
            .chunks_mut(across)
            .zip(area.split(SplitAxis::Rows, &vec![1.; lines]))
        {
            let parts = line.split(SplitAxis::Columns, &vec![1.; items.len()]);
            for ((_, r), part) in items.iter_mut().zip(parts) {
                *r = part;
            }
        }
    }

    *bounds = area;
    cells
}

pub(super) struct Plan<'a> {
    pub height: f32,
    pub projects: Vec<(&'a Project, Rect)>,
    pub tabs: Vec<(&'a Tab, Rect)>,
    pub panes: Vec<(&'a Pane, Rect)>,
    pub side_label: bool,
}

impl<'a> Plan<'a> {
    pub fn new(board: &'a Overview, width: f32, height: f32, preview: bool) -> Self {
        let rows = board.mode == Mode::Rows;
        let focus = board.mode == Mode::Focus;
        let selected = board.target().map(|t| t.workspace);
        let projects: Vec<_> = board
            .projects
            .iter()
            .filter(|p| !focus || Some(p.id) == selected)
            .collect();
        let cols = if board.mode == Mode::Map && projects.len() > 1 {
            (width / 460.).floor().clamp(1., 3.) as usize
        } else {
            1
        };
        let mut plan = Self {
            height: 0.,
            projects: vec![],
            tabs: vec![],
            panes: vec![],
            side_label: rows && width >= 690.,
        };
        let w = (width + 12.) / cols as f32 - 12.;
        let mut y = 0.;
        for group in projects.chunks(cols) {
            let mut bottom = y;
            for (col, p) in group.iter().enumerate() {
                let x = col as f32 * (w + 12.);
                let indent = if plan.side_label { 172. } else { 10. };
                let body = w - indent - 10.;
                let mut top = y + if plan.side_label { 10. } else { 42. };
                let per_row = ((body
                    / if rows {
                        180.
                    } else if focus {
                        290.
                    } else {
                        194.
                    })
                .floor() as usize)
                    .max(1);
                for tabs in p.tabs.chunks(per_row) {
                    let tab_width = (body + 8.) / tabs.len() as f32 - 8.;
                    let mut end = top;
                    for (i, tab) in tabs.iter().enumerate() {
                        let left = x + indent + i as f32 * (tab_width + 8.);
                        let base = if !preview {
                            50.
                        } else if rows {
                            92.
                        } else if focus {
                            (height - 282.).clamp(240., 670.)
                        } else {
                            ((height - 348.) / 2.).clamp(154., 300.)
                        };
                        let mut area = Rect(left + 7., top + 32., (tab_width - 14.).max(1.), base);
                        let cells = pane_cells(&tab.tree, &mut area, rows, preview);
                        for (id, r) in cells {
                            if let Some(pane) = tab.panes.iter().find(|p| p.target.pane == id) {
                                plan.panes.push((pane, r));
                            }
                        }
                        let h = area.3 + 39.;
                        plan.tabs.push((tab, Rect(left, top, tab_width, h)));
                        end = end.max(top + h);
                    }
                    top = end + 8.;
                }
                let h = top - y + 2.;
                plan.projects.push((p, Rect(x, y, w, h)));
                bottom = bottom.max(y + h);
            }
            y = bottom + 12.;
        }
        plan.height = y;
        plan
    }
}
impl Overview {
    pub(super) fn navigate(&mut self, key: &str) {
        let Some(i) = self
            .nav
            .iter()
            .position(|(id, _)| Some(*id) == self.selected)
        else {
            return;
        };
        let next = match key {
            "home" => Some(0),
            "end" => Some(self.nav.len() - 1),
            _ => {
                let direction = match key {
                    "left" => Direction::Left,
                    "right" => Direction::Right,
                    "up" => Direction::Up,
                    _ => Direction::Down,
                };
                let bounds: Vec<_> = self.nav.iter().map(|(_, r)| [r.0, r.1, r.2, r.3]).collect();
                focus_neighbor(&bounds, i, direction)
            }
        };
        if let Some(index) = next {
            self.choose(self.nav[index].0);
        }
    }
}

#[::core::prelude::v1::test]
fn mission_nested_splits_preserve_weights_and_wrap_in_reading_order() {
    let leaf = |id: u64| PaneTree::Pane(EntityId::from(id));
    let tree = PaneTree::Split {
        axis: SplitAxis::Columns,
        weights: vec![2., 1.],
        children: vec![
            leaf(1),
            PaneTree::Split {
                axis: SplitAxis::Rows,
                weights: vec![1., 1.],
                children: vec![leaf(2), leaf(3)],
            },
        ],
    };
    let mut bounds = Rect(0., 0., 606., 206.);
    let map = pane_cells(&tree, &mut bounds, false, true);
    assert_eq!(map[0].1.2, 400.);
    assert_eq!(map[1].1.0, 406.);
    assert_eq!(map[2].1.1, 106.);
    let rows = pane_cells(&tree, &mut bounds, true, true);
    assert!(rows.iter().all(|(_, r)| r.1 == 0.));
    let mut narrow = Rect(0., 0., 140., 90.);
    let wrapped = pane_cells(&tree, &mut narrow, false, true);
    assert_eq!(wrapped.len(), 3);
    assert!(wrapped.iter().all(|(_, r)| r.2 == 140. && r.3 > 80.));
    assert!(wrapped.windows(2).all(|pair| pair[1].1.1 > pair[0].1.1));
    assert_eq!(narrow.3, 270.);
}
