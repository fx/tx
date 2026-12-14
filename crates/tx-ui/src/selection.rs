use crate::{Frame, Glyph, Rect, Size, Spot};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Stream,
    Block,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Spot,
    pub head: Spot,
    pub shape: Shape,
}

fn shows(frame: &Frame, column: u16, row: u16) -> bool {
    match frame.cell(column, row).map(|cell| &cell.glyph) {
        Some(Glyph::Narrow(cluster) | Glyph::Wide(cluster)) => !cluster.trim().is_empty(),
        Some(Glyph::Covered) => column
            .checked_sub(1)
            .is_some_and(|left| shows(frame, left, row)),
        _ => false,
    }
}

impl Selection {
    #[must_use]
    pub fn word(frame: &Frame, at: Spot) -> Option<Self> {
        if !shows(frame, at.column, at.row) {
            return None;
        }
        let shown = |column: &u16| shows(frame, *column, at.row);
        let first = (0..at.column).rev().take_while(shown).last();
        let last = (at.column + 1..frame.size().columns)
            .take_while(shown)
            .last();
        Some(Self {
            anchor: Spot {
                column: first.unwrap_or(at.column),
                row: at.row,
            },
            head: Spot {
                column: last.unwrap_or(at.column),
                row: at.row,
            },
            shape: Shape::Stream,
        })
    }

    #[must_use]
    pub fn row(frame: &Frame, at: Spot) -> Self {
        Self {
            anchor: Spot {
                column: 0,
                row: at.row,
            },
            head: Spot {
                column: frame.size().columns.saturating_sub(1),
                row: at.row,
            },
            shape: Shape::Stream,
        }
    }

    fn spans(self, size: Size) -> Vec<(u16, u16, u16)> {
        let (anchor, head) = (self.anchor, self.head);
        let rows = (anchor.row.min(head.row), anchor.row.max(head.row));
        let (first, last) = if (anchor.row, anchor.column) <= (head.row, head.column) {
            (anchor, head)
        } else {
            (head, anchor)
        };
        let edge = size.columns.saturating_sub(1);
        (rows.0..=rows.1)
            .filter(|row| *row < size.rows && size.columns > 0)
            .map(|row| match self.shape {
                Shape::Stream => (
                    row,
                    if row == first.row { first.column } else { 0 },
                    if row == last.row { last.column } else { edge },
                ),
                Shape::Block => (
                    row,
                    anchor.column.min(head.column),
                    anchor.column.max(head.column),
                ),
            })
            .map(|(row, from, to)| (row, from, to.min(edge)))
            .filter(|(_, from, to)| from <= to)
            .collect()
    }

    #[must_use]
    pub fn cells(self, size: Size) -> Vec<Rect> {
        self.spans(size)
            .into_iter()
            .map(|(row, from, to)| Rect {
                x: u32::from(from),
                y: u32::from(row),
                width: u32::from(to - from) + 1,
                height: 1,
            })
            .collect()
    }

    #[must_use]
    pub fn text(self, frame: &Frame) -> String {
        self.spans(frame.size())
            .into_iter()
            .map(|(row, from, to)| {
                let covered = matches!(
                    frame.cell(from, row).map(|cell| &cell.glyph),
                    Some(Glyph::Covered)
                );
                let from = from.saturating_sub(u16::from(covered));
                let line: String = (from..=to)
                    .filter_map(|column| frame.cell(column, row))
                    .map(|cell| match &cell.glyph {
                        Glyph::Narrow(cluster) | Glyph::Wide(cluster) => cluster.as_str(),
                        Glyph::Blank | Glyph::Line(_) => " ",
                        Glyph::Covered => "",
                    })
                    .collect();
                line.trim_end_matches(' ').to_owned()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
