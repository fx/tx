use super::cells::{Align, Grid, Layout, PLACEHOLDER, shown};
use crate::{Drawing, Run, Variable, width};

pub const GAP: u32 = 2;

enum Piece<'a> {
    Text(&'a str, Variable),
    Pad(u32),
}

fn trailing(piece: Option<&Piece<'_>>) -> bool {
    matches!(piece, Some(Piece::Pad(_)))
}

fn line(pieces: Vec<Piece<'_>>) -> Vec<Run> {
    let mut merged: Vec<Piece<'_>> = Vec::new();
    for piece in pieces {
        match (merged.last_mut(), piece) {
            (_, Piece::Text("", _) | Piece::Pad(0)) => {}
            (Some(Piece::Pad(held)), Piece::Pad(cells)) => *held += cells,
            (_, piece) => merged.push(piece),
        }
    }
    while trailing(merged.last()) {
        merged.pop();
    }
    merged
        .into_iter()
        .map(|piece| match piece {
            Piece::Text(text, variable) => Run {
                text: text.to_owned(),
                variable,
            },
            Piece::Pad(cells) => Run {
                text: " ".repeat(cells as usize),
                variable: Variable::Content,
            },
        })
        .collect()
}

fn aligned<'a>(
    pieces: &mut Vec<Piece<'a>>,
    text: &'a str,
    variable: Variable,
    align: Align,
    column: u32,
) {
    let spare = column.saturating_sub(width(text));
    match align {
        Align::Start => {
            pieces.push(Piece::Text(text, variable));
            pieces.push(Piece::Pad(spare));
        }
        Align::End => {
            pieces.push(Piece::Pad(spare));
            pieces.push(Piece::Text(text, variable));
        }
    }
}

fn table(grid: &Grid) -> Vec<Vec<Run>> {
    let count = grid.columns();
    let rows: Vec<Vec<(&str, Variable, Align)>> = grid
        .rows
        .iter()
        .map(|row| {
            (0..count)
                .map(|at| {
                    row.get(at)
                        .map_or((PLACEHOLDER, Variable::Content, Align::Start), |cell| {
                            (shown(&cell.text), cell.variable, cell.align)
                        })
                })
                .collect()
        })
        .collect();
    let headers: Vec<&str> = (0..count)
        .map(|at| grid.headers.get(at).map_or("", String::as_str))
        .collect();
    let mut widths = vec![0; count];
    let measured = rows
        .iter()
        .flat_map(|row| row.iter().map(|(text, _, _)| *text))
        .chain(headers.iter().copied());
    for (at, text) in measured.enumerate() {
        let column = &mut widths[at % count];
        *column = (*column).max(width(text));
    }
    let laid = |cells: &[(&str, Variable, Align)]| {
        let mut pieces = Vec::new();
        for (at, (text, variable, align)) in cells.iter().enumerate() {
            if at > 0 {
                pieces.push(Piece::Pad(GAP));
            }
            aligned(&mut pieces, text, *variable, *align, widths[at]);
        }
        line(pieces)
    };
    let mut lines = Vec::new();
    if !grid.headers.is_empty() {
        let strong: Vec<(&str, Variable, Align)> = headers
            .iter()
            .map(|header| (*header, Variable::Strong, Align::Start))
            .collect();
        lines.push(laid(&strong));
    }
    lines.extend(rows.iter().map(|row| laid(row)));
    lines
}

struct Plan<'a> {
    items: Vec<(&'a str, Variable)>,
    widest: u32,
    lines: usize,
}

fn plan(grid: &Grid, available: u32) -> Plan<'_> {
    let items: Vec<(&str, Variable)> = grid
        .rows
        .iter()
        .flatten()
        .map(|cell| (shown(&cell.text), cell.variable))
        .collect();
    let widest = items.iter().map(|(text, _)| width(text)).max().unwrap_or(1);
    let affordable = (available.saturating_add(GAP) / (widest + GAP)).max(1) as usize;
    let lines = items.len().div_ceil(affordable);
    Plan {
        items,
        widest,
        lines,
    }
}

fn flow(plan: &Plan<'_>) -> Vec<Vec<Run>> {
    (0..plan.lines)
        .map(|at| {
            let mut pieces = Vec::new();
            let column = plan.items.iter().skip(at).step_by(plan.lines);
            for (position, (text, variable)) in column.enumerate() {
                if position > 0 {
                    pieces.push(Piece::Pad(GAP));
                }
                aligned(&mut pieces, text, *variable, Align::Start, plan.widest);
            }
            line(pieces)
        })
        .collect()
}

#[must_use]
pub fn lines(grid: &Grid, available: u32) -> Vec<Vec<Run>> {
    let mut lines: Vec<Vec<Run>> = if grid.rows.is_empty() {
        grid.empty
            .iter()
            .map(|empty| line(vec![Piece::Text(empty, Variable::Content)]))
            .collect()
    } else {
        match grid.layout {
            Layout::Table => table(grid),
            Layout::Flow => flow(&plan(grid, available)),
        }
    };
    if let Some(summary) = &grid.summary {
        if !lines.is_empty() {
            lines.push(Vec::new());
        }
        lines.push(line(vec![Piece::Text(summary, Variable::Muted)]));
    }
    lines
}

#[must_use]
pub fn size(grid: &Grid, available: u32) -> (u32, u32) {
    let drawing = Drawing {
        rows: lines(grid, available),
    };
    if grid.layout == Layout::Table {
        return (drawing.width(), drawing.height());
    }
    let mut across = drawing.width().min(available);
    if !grid.rows.is_empty() {
        let plan = plan(grid, available);
        let used = u32::try_from(plan.items.len().div_ceil(plan.lines)).unwrap_or(u32::MAX);
        across = across.max(used * plan.widest + (used - 1) * GAP);
    }
    (across, drawing.height())
}
