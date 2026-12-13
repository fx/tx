use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    iter,
    rc::Rc,
    time::Duration,
};

use serde_json::{Map, Value, json};
use tx_plugin::UNDEFINED;

use super::{
    Act, FLASH, Look, Outcome, Space,
    entry::{
        self, DOUBLE, Edge, Escape, caret, columns, edge, framed, hint, inner, panel, panel_width,
        title,
    },
    next_blink, on,
    request::{Choice, Expand, Field, Filter, SelectRequest, Shape, Sub},
    text::{Line, padded, run, runs_width},
};
use crate::{Drawing, Run, Variable, width};

const MOST_ROWS: u32 = 10;
const MARKER: &str = " ▸";
const MARKER_WIDTH: u32 = 2;
const TICK_WIDTH: u32 = 2;
const DIVIDER: &str = " │ ";
const DIVIDER_WIDTH: u32 = 3;
const GAP: &str = "  ";
const GAP_WIDTH: u32 = 2;
const NO_MATCH: &str = "no match";
const PROMPT: &str = " › ";
const TRAIL: &str = " › ";
const ELIDED: &str = "…";
const ABOVE: &str = "▲";
const BELOW: &str = "▼";
const TICKED: &str = "■";
const UNTICKED: &str = "□";

#[derive(Clone, Debug, PartialEq)]
struct Column {
    path: Vec<usize>,
    request: Rc<SelectRequest>,
    filter: Line,
    active: usize,
    start: Cell<usize>,
}

impl Column {
    fn new(path: Vec<usize>, request: Rc<SelectRequest>) -> Self {
        Self {
            path,
            request,
            filter: Line::default(),
            active: 0,
            start: Cell::new(0),
        }
    }

    fn visible(&self) -> Vec<(usize, &Choice)> {
        let filter = self.filter.text.to_lowercase();
        let terms: Vec<&str> = filter.split_whitespace().collect();
        self.request
            .options
            .iter()
            .enumerate()
            .filter(|(_, choice)| {
                choice.fields.is_some()
                    || terms.iter().all(|term| {
                        choice
                            .runs()
                            .iter()
                            .any(|run| run.to_lowercase().contains(term))
                    })
            })
            .collect()
    }

    fn chosen(&self) -> Option<(usize, &Choice)> {
        self.visible().get(self.active).copied()
    }

    fn filter_shown(&self) -> bool {
        self.request.filter == Filter::Always || !self.filter.text.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Ticks {
    request: Rc<SelectRequest>,
    ticked: BTreeSet<usize>,
}

impl Ticks {
    fn seeded(request: &Rc<SelectRequest>) -> Self {
        Self {
            request: Rc::clone(request),
            ticked: request
                .options
                .iter()
                .enumerate()
                .filter(|(_, choice)| choice.selected)
                .map(|(index, _)| index)
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Entry {
    Field {
        value: Option<Value>,
        fields: Vec<Field>,
        at: usize,
        collected: Vec<(String, String)>,
        line: Line,
    },
    Leaf {
        value: Option<Value>,
        field: Field,
        line: Line,
    },
}

impl Entry {
    fn line(&mut self) -> &mut Line {
        match self {
            Self::Field { line, .. } | Self::Leaf { line, .. } => line,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Confirmed {
    at: Duration,
    result: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Select {
    expand: Expand,
    root: Column,
    opened: Vec<Column>,
    ticks: BTreeMap<Vec<usize>, Ticks>,
    entry: Option<Entry>,
    confirmed: Option<Confirmed>,
    settled: bool,
    epoch: Duration,
    page: Cell<usize>,
    hidden: Cell<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Window {
    count: usize,
    remembered: usize,
    shown: usize,
    above: usize,
    below: usize,
}

fn option_rows(visible: usize, affordable: u32, header: bool) -> usize {
    if visible == 0 || affordable == 0 {
        return 0;
    }
    let header = u32::from(header && affordable > 1);
    let rows = (MOST_ROWS - header).min(affordable - header) as usize;
    rows.min(visible).max(1)
}

fn window(visible: usize, active: usize, start: usize, affordable: u32, header: bool) -> Window {
    let count = option_rows(visible, affordable, header);
    let mut remembered = start.min(visible - count);
    if count > 0 && active < remembered {
        remembered = active;
    } else if count > 0 && active >= remembered + count {
        remembered = active + 1 - count;
    }
    let shown = if count > 0 { remembered } else { 0 };
    Window {
        count,
        remembered,
        shown,
        above: shown,
        below: visible - shown - count,
    }
}

fn fields_width(fields: &[u32]) -> u32 {
    fields.iter().sum::<u32>()
        + GAP_WIDTH * u32::try_from(fields.len().saturating_sub(1)).unwrap_or(0)
}

fn fit_fields(fields: &[u32], room: u32) -> Vec<u32> {
    let total = fields_width(fields);
    let mut fitted = fields.to_vec();
    if total <= room {
        fitted
            .last_mut()
            .into_iter()
            .for_each(|last| *last += room - total);
        return fitted;
    }
    let mut deficit = total - room;
    for field in fitted.iter_mut().rev() {
        let taken = (*field).min(deficit);
        *field -= taken;
        deficit -= taken;
    }
    fitted
}

fn columns_width(widths: &[u32]) -> u32 {
    widths.iter().sum::<u32>()
        + DIVIDER_WIDTH * u32::try_from(widths.len().saturating_sub(1)).unwrap_or(0)
}

fn marker_room(width: u32, marked: bool) -> u32 {
    if marked && width > MARKER_WIDTH {
        MARKER_WIDTH
    } else {
        0
    }
}

fn cell(text: &str, width: u32, marked: bool, variable: Variable) -> Vec<Run> {
    let held = marker_room(width, marked);
    let mut runs = vec![run(padded(text, width - held), variable)];
    if held > 0 {
        let annotation = if variable == Variable::Cursor {
            Variable::Cursor
        } else {
            Variable::Marker
        };
        runs.push(run(MARKER, annotation));
    }
    runs
}

fn cells_row(
    texts: &[String],
    fields: &[u32],
    width: u32,
    marked: bool,
    variable: Variable,
) -> Vec<Run> {
    let joined: Vec<String> = fields
        .iter()
        .enumerate()
        .map(|(at, field)| padded(texts.get(at).map_or("", String::as_str), *field))
        .collect();
    cell(&joined.join(GAP), width, marked, variable)
}

fn hint_line(multiple: bool, expandable: bool, nested: bool, expand: Expand) -> String {
    let mut phrases = vec!["↑↓ move"];
    if multiple {
        phrases.push("Space tick");
    }
    if expandable {
        phrases.push(match expand {
            Expand::Tab => "→/Tab open",
            Expand::Enter => "→/Enter open",
        });
    }
    if !(expandable && expand == Expand::Enter) {
        phrases.push("Enter select");
    }
    if nested {
        phrases.push("←/Esc back");
    }
    phrases.push("type to filter");
    if !nested {
        phrases.push("Esc cancel");
    }
    phrases.join(" · ")
}

struct Laid<'a> {
    column: &'a Column,
    visible: Vec<(usize, &'a Choice)>,
    fields: Option<Vec<u32>>,
    expandable: bool,
    width: u32,
    window: Window,
}

impl<'a> Laid<'a> {
    fn new(column: &'a Column, affordable: u32) -> Self {
        let request = &column.request;
        let visible = column.visible();
        let expandable = visible.iter().any(|(_, choice)| choice.dialog.is_some());
        let fields = request.cells.map(|count| {
            let mut widths = vec![0; count];
            let rows = iter::once(request.headers.as_slice())
                .filter(|headers| !headers.is_empty())
                .chain(visible.iter().map(|(_, choice)| choice.runs()));
            for row in rows {
                for (field, text) in widths.iter_mut().zip(row) {
                    *field = (*field).max(width(text));
                }
            }
            widths
        });
        let content = fields.as_deref().map_or_else(
            || {
                visible
                    .iter()
                    .map(|(_, choice)| choice.runs().iter().map(String::as_str).map(width).sum())
                    .max()
                    .unwrap_or(0)
            },
            fields_width,
        );
        let mut width = content
            + MARKER_WIDTH * u32::from(expandable)
            + TICK_WIDTH * u32::from(request.multiple);
        if visible.is_empty() {
            width = width.max(crate::width(NO_MATCH));
        }
        let window = window(
            visible.len(),
            column.active,
            column.start.get(),
            affordable,
            !request.headers.is_empty(),
        );
        Self {
            column,
            visible,
            fields,
            expandable,
            width: width.max(1),
            window,
        }
    }

    fn band(&self, affordable: u32) -> (u32, bool) {
        let drawn = if self.visible.is_empty() {
            u32::from(affordable >= 1)
        } else {
            u32::try_from(self.window.count).unwrap_or(0)
        };
        let header = drawn > 0 && !self.column.request.headers.is_empty() && drawn < affordable;
        (drawn + u32::from(header), header)
    }

    fn cells(
        &self,
        ticks: Option<&Ticks>,
        width: u32,
        band: u32,
        header: bool,
        bar: bool,
    ) -> Vec<Vec<Run>> {
        let request = &self.column.request;
        let tick_room = if request.multiple {
            width.min(TICK_WIDTH)
        } else {
            0
        };
        let room = width - tick_room;
        let fields = self.fields.as_deref().map_or_else(Vec::new, |fields| {
            fit_fields(fields, room - marker_room(room, self.expandable))
        });
        let ticked = |runs: Vec<Run>, glyph: &str, variable: Variable| {
            let mut row = Vec::new();
            if request.multiple {
                let cell: String = format!("{glyph} ")
                    .chars()
                    .take(tick_room as usize)
                    .collect();
                row.push(run(cell, variable));
            }
            row.extend(runs);
            row
        };
        let mut rows = Vec::new();
        if header {
            rows.push(ticked(
                cells_row(&request.headers, &fields, room, false, Variable::Chrome),
                " ",
                Variable::Chrome,
            ));
        }
        if self.visible.is_empty() {
            rows.push(cell(NO_MATCH, width, false, Variable::Content));
        }
        let shown = self
            .visible
            .iter()
            .enumerate()
            .skip(self.window.shown)
            .take(self.window.count);
        for (position, (index, choice)) in shown {
            let barred = position == self.column.active && bar;
            let variable = if barred {
                Variable::Cursor
            } else {
                Variable::Content
            };
            let marked = choice.dialog.is_some();
            let runs = match &choice.shape {
                Shape::Label(label) => cell(label, room, marked, variable),
                Shape::Cells(texts) => cells_row(texts, &fields, room, marked, variable),
            };
            let glyph = if ticks.is_some_and(|ticks| ticks.ticked.contains(index)) {
                TICKED
            } else {
                UNTICKED
            };
            let tick = if barred {
                Variable::Cursor
            } else {
                Variable::Marker
            };
            rows.push(ticked(runs, glyph, tick));
        }
        rows.truncate(band as usize);
        rows.resize_with(band as usize, || {
            vec![run(" ".repeat(width as usize), Variable::Content)]
        });
        rows
    }
}

impl Select {
    pub fn new(request: SelectRequest, expand: Expand, now: Duration) -> Self {
        let request = Rc::new(request);
        let mut ticks = BTreeMap::new();
        if request.multiple {
            ticks.insert(Vec::new(), Ticks::seeded(&request));
        }
        Self {
            expand,
            root: Column::new(Vec::new(), request),
            opened: Vec::new(),
            ticks,
            entry: None,
            confirmed: None,
            settled: false,
            epoch: now,
            page: Cell::new(MOST_ROWS as usize),
            hidden: Cell::new(0),
        }
    }

    fn driven(&self) -> &Column {
        self.opened.last().unwrap_or(&self.root)
    }

    fn driven_mut(&mut self) -> &mut Column {
        self.opened.last_mut().unwrap_or(&mut self.root)
    }

    pub fn consumes(&self, act: &Act) -> bool {
        match act {
            Act::Tab => self.expand == Expand::Tab,
            Act::Other => false,
            _ => true,
        }
    }

    pub fn act(&mut self, act: &Act, now: Duration) -> Option<Outcome> {
        if self.settled || self.confirmed.is_some() {
            return None;
        }
        self.epoch = now;
        if let Some(entry) = self.entry.take() {
            return self.entry_act(entry, act, now);
        }
        match act {
            Act::Escape => return self.escape(),
            Act::Enter => return self.choose(now),
            Act::Left => drop(self.opened.pop()),
            Act::Right => self.open(),
            Act::Tab if self.expand == Expand::Tab => self.open(),
            Act::Space if self.driven().request.multiple => self.toggle(),
            Act::Up | Act::Down | Act::Home | Act::End | Act::PageUp | Act::PageDown => {
                self.go(act);
            }
            other => {
                let column = self.driven_mut();
                if entry::edit(&mut column.filter, other) {
                    column.active = 0;
                }
            }
        }
        None
    }

    fn escape(&mut self) -> Option<Outcome> {
        if self.opened.pop().is_some() {
            return None;
        }
        self.settled = true;
        Some(Outcome::Cancel)
    }

    fn go(&mut self, act: &Act) {
        let page = self.page.get();
        let column = self.driven_mut();
        let Some(last) = column.visible().len().checked_sub(1) else {
            return;
        };
        let active = column.active;
        column.active = match act {
            Act::Up => active.saturating_sub(1),
            Act::Down => (active + 1).min(last),
            Act::Home => 0,
            Act::End => last,
            Act::PageUp => active.saturating_sub(page),
            _ => (active + page).min(last),
        };
    }

    fn toggle(&mut self) {
        let column = self.driven();
        let Some((index, _)) = column.chosen() else {
            return;
        };
        let path = column.path.clone();
        if let Some(ticks) = self.ticks.get_mut(&path)
            && !ticks.ticked.remove(&index)
        {
            ticks.ticked.insert(index);
        }
    }

    fn open(&mut self) {
        let column = self.driven();
        let Some((index, choice)) = column.chosen() else {
            return;
        };
        let (dialog, value) = (choice.dialog.clone(), choice.value.clone());
        let mut path = column.path.clone();
        match dialog {
            Some(Sub::Select(nested)) => {
                path.push(index);
                let request = Rc::new(nested);
                if request.multiple {
                    self.ticks
                        .entry(path.clone())
                        .or_insert_with(|| Ticks::seeded(&request));
                }
                self.opened.push(Column::new(path, request));
            }
            Some(Sub::Text(field)) => {
                self.entry = Some(Entry::Leaf {
                    value,
                    line: Line::new(&field.initial),
                    field,
                });
            }
            None => {}
        }
    }

    fn choose(&mut self, now: Duration) -> Option<Outcome> {
        let (_, choice) = self.driven().chosen()?;
        let (opens, fields, value) = (
            choice.dialog.is_some() && self.expand == Expand::Enter,
            choice.fields.clone(),
            choice.value.clone(),
        );
        if opens {
            self.open();
            return None;
        }
        if let Some(fields) = fields {
            self.entry = Some(Entry::Field {
                value,
                line: Line::new(&fields[0].initial),
                fields,
                at: 0,
                collected: Vec::new(),
            });
            return None;
        }
        let result = self.result(value.as_ref(), Vec::new());
        self.confirm(result, now)
    }

    fn entry_act(&mut self, entry: Entry, act: &Act, now: Duration) -> Option<Outcome> {
        match (act, entry) {
            (Act::Escape, Entry::Field { .. }) if self.opened.is_empty() => {
                self.settled = true;
                Some(Outcome::Cancel)
            }
            (Act::Escape, _) => None,
            (Act::Enter, Entry::Leaf { value, field, line }) => {
                let result = self.result(
                    value.as_ref(),
                    vec![(field.name.clone(), line.text.clone())],
                );
                self.entry = Some(Entry::Leaf { value, field, line });
                self.confirm(result, now)
            }
            (
                Act::Enter,
                Entry::Field {
                    value,
                    fields,
                    at,
                    mut collected,
                    line,
                },
            ) => {
                collected.push((fields[at].name.clone(), line.text));
                if let Some(next) = fields.get(at + 1) {
                    self.entry = Some(Entry::Field {
                        value,
                        line: Line::new(&next.initial),
                        fields,
                        at: at + 1,
                        collected,
                    });
                    return None;
                }
                self.settled = true;
                Some(Outcome::Submit(self.result(value.as_ref(), collected)))
            }
            (other, mut kept) => {
                entry::edit(kept.line(), other);
                self.entry = Some(kept);
                None
            }
        }
    }

    fn confirm(&mut self, result: Value, now: Duration) -> Option<Outcome> {
        if self.page.get() == 0 {
            self.settled = true;
            return Some(Outcome::Submit(result));
        }
        self.confirmed = Some(Confirmed { at: now, result });
        None
    }

    fn result(&self, value: Option<&Value>, values: Vec<(String, String)>) -> Value {
        let mut selected: Vec<Option<&Value>> = self
            .ticks
            .values()
            .flat_map(|ticks| {
                ticks
                    .ticked
                    .iter()
                    .filter_map(|index| ticks.request.options.get(*index))
                    .map(|choice| choice.value.as_ref())
            })
            .collect();
        if selected.is_empty() {
            selected.push(value);
        }
        let mut undefined: Vec<Value> = Vec::new();
        if value.is_none() {
            undefined.push(Value::from("value"));
        }
        let selected = selected
            .into_iter()
            .enumerate()
            .map(|(at, value)| {
                value.cloned().unwrap_or_else(|| {
                    undefined.push(json!(["selected", at]));
                    Value::Null
                })
            })
            .collect();
        let mut result = Map::new();
        result.insert(String::from("selected"), Value::Array(selected));
        if let Some(value) = value {
            result.insert(String::from("value"), value.clone());
        }
        let values: Map<String, Value> = values
            .into_iter()
            .map(|(name, text)| (name, Value::String(text)))
            .collect();
        result.insert(String::from("values"), Value::Object(values));
        if !undefined.is_empty() {
            result.insert(String::from(UNDEFINED), Value::Array(undefined));
        }
        Value::Object(result)
    }

    pub fn tick(&mut self, now: Duration) -> Option<Outcome> {
        let confirmed = self
            .confirmed
            .take_if(|confirmed| now >= confirmed.at + FLASH)?;
        self.settled = true;
        Some(Outcome::Submit(confirmed.result))
    }

    fn accepting(&self, look: Look) -> bool {
        look.focused && !self.settled && self.confirmed.is_none()
    }

    fn animated(&self, look: Look) -> bool {
        self.accepting(look)
            && (self.entry.is_some() || self.driven().filter_shown() || self.hidden.get() > 0)
    }

    pub fn settles(&self) -> Option<Duration> {
        self.confirmed
            .as_ref()
            .map(|confirmed| confirmed.at + FLASH)
    }

    pub fn due(&self, look: Look) -> Option<Duration> {
        if let Some(confirmed) = &self.confirmed {
            let half = confirmed.at + FLASH / 2;
            return Some(if look.now < half {
                half
            } else {
                confirmed.at + FLASH
            });
        }
        self.animated(look)
            .then(|| next_blink(look.now, self.epoch))
    }

    fn bar(&self, now: Duration) -> bool {
        self.confirmed.as_ref().is_none_or(|confirmed| {
            let elapsed = now.saturating_sub(confirmed.at);
            elapsed < FLASH / 2 || elapsed >= FLASH
        })
    }

    fn fit(widths: &[u32], available: u32) -> (usize, Vec<u32>) {
        let mut dropped = 0;
        while widths.len() - dropped > 1 && columns_width(&widths[dropped..]) > available {
            dropped += 1;
        }
        let mut fitted = widths[dropped..].to_vec();
        if columns_width(&fitted) > available {
            fitted = vec![available];
        }
        (dropped, fitted)
    }

    fn heading(shown: &[Laid<'_>], dropped: usize) -> String {
        let mut trail: Vec<&str> = shown
            .iter()
            .map(|laid| laid.column.request.message.as_str())
            .collect();
        if dropped > 0 {
            trail.insert(0, ELIDED);
        }
        trail.join(TRAIL)
    }

    fn filter_edge(&self, column: &Column, look: Look) -> Vec<Run> {
        if !column.filter_shown() {
            return Vec::new();
        }
        let accepting = self.accepting(look) && self.entry.is_none();
        vec![
            run(PROMPT, Variable::Chrome),
            run(
                format!(
                    "{}{}",
                    column.filter.text,
                    caret(accepting && on(look.now, self.epoch))
                ),
                Variable::Content,
            ),
            run(" ", Variable::Chrome),
        ]
    }

    fn overflow(&self, glyph: &str, count: usize, look: Look) -> Vec<Run> {
        if count == 0 {
            return Vec::new();
        }
        let pulsed = if self.accepting(look) && !on(look.now, self.epoch) {
            Variable::Content
        } else {
            Variable::Chrome
        };
        vec![
            run(" ", Variable::Chrome),
            run(format!("{glyph} {count}"), pulsed),
            run(" ", Variable::Chrome),
        ]
    }

    fn band(
        &self,
        shown: &[Laid<'_>],
        fitted: &[u32],
        affordable: u32,
        now: Duration,
    ) -> Vec<Vec<Run>> {
        let bands: Vec<(u32, bool)> = shown.iter().map(|laid| laid.band(affordable)).collect();
        let band = bands.iter().map(|(rows, _)| *rows).max().unwrap_or(0);
        let driven_at = shown.len() - 1;
        let cells: Vec<Vec<Vec<Run>>> = shown
            .iter()
            .zip(fitted)
            .zip(&bands)
            .enumerate()
            .map(|(at, ((laid, width), (_, header)))| {
                let bar = at != driven_at || self.bar(now);
                laid.cells(
                    self.ticks.get(&laid.column.path),
                    *width,
                    band,
                    *header,
                    bar,
                )
            })
            .collect();
        (0..band as usize)
            .map(|row| {
                let mut content = Vec::new();
                for (at, column) in cells.iter().enumerate() {
                    if at > 0 {
                        content.push(run(DIVIDER, Variable::Chrome));
                    }
                    content.extend(column[row].iter().cloned());
                }
                content
            })
            .collect()
    }

    fn entry_panel(&self, entry: &Entry, space: Space, look: Look) -> Vec<Vec<Run>> {
        let (message, line, escape) = match entry {
            Entry::Field {
                fields, at, line, ..
            } => (
                fields[*at].message.as_str(),
                line,
                if self.opened.is_empty() {
                    Escape::Cancel
                } else {
                    Escape::Back
                },
            ),
            Entry::Leaf { field, line, .. } => (field.message.as_str(), line, Escape::Back),
        };
        let shown = self.accepting(look) && on(look.now, self.epoch);
        panel(message, line, shown, escape, space, look.hints).rows
    }

    pub fn draw(&self, space: Space, look: Look, persist: bool) -> Drawing {
        let columns = columns(space);
        let own_hint = look.hints && self.entry.is_none();
        let entry_rows = if self.entry.is_some() {
            3 + u32::from(look.hints)
        } else {
            0
        };
        let affordable = space
            .height
            .saturating_sub(2 + entry_rows + u32::from(own_hint));
        let all: Vec<&Column> = iter::once(&self.root).chain(&self.opened).collect();
        let laid: Vec<Laid<'_>> = all
            .iter()
            .map(|column| Laid::new(column, affordable))
            .collect();
        let widths: Vec<u32> = laid.iter().map(|laid| laid.width).collect();
        let (dropped, mut fitted) = Self::fit(&widths, inner(columns));
        let shown = &laid[dropped..];
        let heading = Self::heading(shown, dropped);
        let driven = &laid[laid.len() - 1];
        let hidden = driven.visible.len() - driven.window.count;
        if persist {
            driven.column.start.set(driven.window.remembered);
            self.page.set(driven.window.count);
            self.hidden.set(hidden);
        }
        let reserve = if hidden > 0 {
            width(&format!(" {ABOVE} {hidden} "))
        } else {
            0
        };
        let filter = self.filter_edge(driven.column, look);
        let edges = (width(&heading) + 2).max(runs_width(&filter)) + reserve;
        let frame = panel_width(&heading, columns_width(&fitted), edges, columns);
        let slack = inner(frame).saturating_sub(columns_width(&fitted));
        fitted
            .last_mut()
            .into_iter()
            .for_each(|last| *last += slack);
        let top_right = self.overflow(ABOVE, driven.window.above, look);
        let held = reserve.max(runs_width(&top_right));
        let mut rows = vec![edge(
            frame,
            Edge {
                open: DOUBLE.open,
                close: DOUBLE.close,
                fill: DOUBLE.fill,
                left: title(&heading, frame, held),
                right: top_right,
                reserve,
                tail: false,
            },
        )];
        rows.extend(
            self.band(shown, &fitted, affordable, look.now)
                .into_iter()
                .map(|content| framed(&DOUBLE, frame, content, false)),
        );
        rows.push(edge(
            frame,
            Edge {
                open: DOUBLE.base,
                close: DOUBLE.end,
                fill: DOUBLE.fill,
                left: filter,
                right: self.overflow(BELOW, driven.window.below, look),
                reserve,
                tail: true,
            },
        ));
        if own_hint {
            let expandable = driven
                .column
                .chosen()
                .is_some_and(|(_, choice)| choice.dialog.is_some());
            let wording = hint_line(
                driven.column.request.multiple,
                expandable,
                !self.opened.is_empty(),
                self.expand,
            );
            rows.push(hint(&wording, frame, columns));
        }
        if let Some(entry) = &self.entry {
            rows.extend(self.entry_panel(entry, space, look));
        }
        Drawing { rows }
    }
}

#[cfg(test)]
mod tests {
    use super::{cell, cells_row};
    use crate::Variable;

    fn texts(runs: &[crate::Run]) -> Vec<&str> {
        runs.iter().map(|run| run.text.as_str()).collect()
    }

    #[test]
    fn a_cell_too_narrow_for_its_marker_drops_it() {
        assert_eq!(texts(&cell("xyz", 1, true, Variable::Content)), ["…"]);
        assert_eq!(texts(&cell("x", 2, true, Variable::Content)), ["x "]);
        assert_eq!(texts(&cell("x", 3, true, Variable::Content)), ["x", " ▸"]);
        let marked = cell("x", 3, true, Variable::Cursor);
        assert_eq!(marked[1].variable, Variable::Cursor);
        let fields = cells_row(&[String::from("abc")], &[1, 2], 3, false, Variable::Content);
        assert_eq!(texts(&fields), ["… …"]);
    }
}
