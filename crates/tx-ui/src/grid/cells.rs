use serde_json::Value;

use crate::{
    Variable,
    description::kind,
    dialog::request::{Reader, reader},
};

pub const PLACEHOLDER: &str = "—";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub variable: Variable,
    pub align: Align,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Table,
    Flow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub(crate) layout: Layout,
    pub(crate) headers: Vec<String>,
    pub(crate) rows: Vec<Vec<Cell>>,
    pub(crate) empty: Option<String>,
    pub(crate) summary: Option<String>,
}

impl Grid {
    pub(crate) fn flows(&self) -> bool {
        self.layout == Layout::Flow
    }

    pub(crate) fn columns(&self) -> usize {
        self.rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(self.headers.len())
    }
}

pub fn sanitised(text: &str) -> String {
    text.chars().filter(|found| !found.is_control()).collect()
}

pub fn shown(text: &str) -> &str {
    if text.is_empty() { PLACEHOLDER } else { text }
}

fn cell(value: &Value, path: &str) -> Result<Cell, String> {
    match value {
        Value::String(text) => Ok(Cell {
            text: sanitised(text),
            variable: Variable::Content,
            align: Align::Start,
        }),
        Value::Object(_) => {
            let reader = reader(value, path)?;
            let text = sanitised(reader.required("text")?);
            let variable = reader
                .string("variable")?
                .and_then(Variable::named)
                .unwrap_or(Variable::Content);
            let align = reader.choice(
                "align",
                &[("start", Align::Start), ("end", Align::End)],
                Align::Start,
            )?;
            Ok(Cell {
                text,
                variable,
                align,
            })
        }
        other => Err(format!("{path} is {}, not a string or a cell", kind(other))),
    }
}

pub fn row(cells: &[Value], path: &str) -> Result<Vec<Cell>, String> {
    if cells.is_empty() {
        return Err(format!("{path} is empty: a row needs a cell"));
    }
    cells
        .iter()
        .enumerate()
        .map(|(index, found)| cell(found, &format!("{path}[{index}]")))
        .collect()
}

pub fn headers(reader: &Reader<'_>) -> Result<Vec<String>, String> {
    Ok(reader
        .strings("headers")?
        .unwrap_or_default()
        .iter()
        .map(|header| sanitised(header))
        .collect())
}

pub fn content(reader: &Reader<'_>) -> Result<Grid, String> {
    let layout = reader.choice(
        "layout",
        &[("table", Layout::Table), ("flow", Layout::Flow)],
        Layout::Table,
    )?;
    let items = reader
        .list("rows")?
        .ok_or_else(|| format!("{} has no rows", reader.path))?;
    let path = reader.at("rows");
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let at = format!("{path}[{index}]");
            item.as_array().map_or_else(
                || Err(format!("{at} is {}, not an array", kind(item))),
                |cells| row(cells, &at),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Grid {
        layout,
        headers: headers(reader)?,
        rows,
        empty: reader.string("empty")?.map(sanitised),
        summary: reader.string("summary")?.map(sanitised),
    })
}

pub fn grid(value: &Value, path: &str) -> Result<Grid, String> {
    content(&reader(value, path)?)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Align, Cell, Grid, Layout, PLACEHOLDER, grid, sanitised, shown};
    use crate::Variable;

    fn read(value: &Value) -> Result<Grid, String> {
        grid(value, "request")
    }

    fn plain(text: &str) -> Cell {
        Cell {
            text: text.to_owned(),
            variable: Variable::Content,
            align: Align::Start,
        }
    }

    #[test]
    fn control_characters_are_removed_and_nothing_else_is_rewritten() {
        assert_eq!(sanitised("\u{1b}[2Jcl\near\r\t\u{7f}\u{9b}"), "[2Jclear");
        assert_eq!(sanitised("  Mixed Case  漢字 "), "  Mixed Case  漢字 ");
    }

    #[test]
    fn an_empty_cell_shows_the_placeholder() {
        assert_eq!(shown(""), PLACEHOLDER);
        assert_eq!(shown(" "), " ");
        assert_eq!(crate::width(PLACEHOLDER), 1);
    }

    #[test]
    fn a_bare_string_is_the_cell_with_no_variable_and_no_alignment() {
        let read = read(&json!({
            "rows": [["a", { "text": "a" }, { "text": "b", "variable": "danger", "align": "end" }, { "text": "c", "variable": "later", "align": "start" }]],
            "headers": ["h\u{1b}"],
            "empty": "e\n",
            "summary": "s\r",
            "unknown": true,
        }))
        .expect("the grid is valid");
        assert_eq!(
            read,
            Grid {
                layout: Layout::Table,
                headers: vec![String::from("h")],
                rows: vec![vec![
                    plain("a"),
                    plain("a"),
                    Cell {
                        text: String::from("b"),
                        variable: Variable::Danger,
                        align: Align::End,
                    },
                    plain("c"),
                ]],
                empty: Some(String::from("e")),
                summary: Some(String::from("s")),
            }
        );
        assert_eq!(read.columns(), 4);
        let flow = self::read(&json!({ "layout": "flow", "rows": [] })).expect("valid");
        assert_eq!(flow.layout, Layout::Flow);
        assert_eq!(flow.columns(), 0);
        assert_eq!((flow.empty, flow.summary), (None, None));
    }

    #[test]
    fn the_column_count_counts_headers_beyond_the_widest_row() {
        let read = read(&json!({ "rows": [["a"], ["b", "c"]], "headers": ["x", "y", "z"] }))
            .expect("valid");
        assert_eq!(read.columns(), 3);
    }

    #[test]
    fn every_mistake_is_named_by_its_path() {
        let cases = [
            (json!(1), "request is a number, not an object"),
            (json!({}), "request has no rows"),
            (
                json!({ "rows": {} }),
                "request.rows is an object, not an array",
            ),
            (
                json!({ "rows": ["a"] }),
                "request.rows[0] is a string, not an array",
            ),
            (
                json!({ "rows": [[]] }),
                "request.rows[0] is empty: a row needs a cell",
            ),
            (
                json!({ "rows": [["a", 1]] }),
                "request.rows[0][1] is a number, not a string or a cell",
            ),
            (json!({ "rows": [[{}]] }), "request.rows[0][0] has no text"),
            (
                json!({ "rows": [[{ "text": "a", "variable": 1 }]] }),
                "request.rows[0][0].variable is a number, not a string",
            ),
            (
                json!({ "rows": [[{ "text": "a", "align": "center" }]] }),
                "request.rows[0][0].align is \"center\", not \"start\" or \"end\"",
            ),
            (
                json!({ "rows": [], "layout": "grid" }),
                "request.layout is \"grid\", not \"table\" or \"flow\"",
            ),
            (
                json!({ "rows": [], "headers": [1] }),
                "request.headers[0] is a number, not a string",
            ),
            (
                json!({ "rows": [], "empty": 1 }),
                "request.empty is a number, not a string",
            ),
            (
                json!({ "rows": [], "summary": false }),
                "request.summary is a boolean, not a string",
            ),
        ];
        for (value, reason) in cases {
            assert_eq!(read(&value), Err(String::from(reason)), "{value}");
        }
    }
}
