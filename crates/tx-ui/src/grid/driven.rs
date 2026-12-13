use serde_json::{Map, Value};
use tx_plugin::UNDEFINED;

use super::cells::{PLACEHOLDER, headers, row, sanitised, shown};
use crate::dialog::{
    Outcome,
    request::{Choice, Filter, SelectRequest, Shape, Sub, reader},
};

fn selection(members: &[(&str, Option<&Value>)]) -> Value {
    let mut selection = Map::new();
    let mut undefined = Vec::new();
    for (name, member) in members {
        match member {
            Some(member) => {
                selection.insert((*name).to_owned(), (*member).clone());
            }
            None => undefined.push(Value::from(*name)),
        }
    }
    if !undefined.is_empty() {
        selection.insert(String::from(UNDEFINED), Value::Array(undefined));
    }
    Value::Object(selection)
}

fn choice(shape: Shape, value: Option<Value>, dialog: Option<Sub>) -> Choice {
    Choice {
        shape,
        value,
        fields: None,
        dialog,
        selected: false,
    }
}

struct Row {
    cells: Vec<String>,
    value: Option<Value>,
    actions: Vec<(String, Option<Value>)>,
}

fn parsed(item: &Value, path: &str) -> Result<Row, String> {
    let fields = reader(item, path)?;
    let cells = fields
        .list("cells")?
        .ok_or_else(|| format!("{path} has no cells"))?;
    let cells = row(cells, &fields.at("cells"))?
        .into_iter()
        .map(|cell| cell.text)
        .collect();
    let at = fields.at("actions");
    let actions = fields
        .list("actions")?
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let action = reader(action, &format!("{at}[{index}]"))?;
            Ok((
                sanitised(action.required("label")?),
                action.object.get("value").cloned(),
            ))
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Row {
        cells,
        value: fields.object.get("value").cloned(),
        actions,
    })
}

pub fn request(value: &Value) -> Result<(SelectRequest, Vec<Value>), String> {
    let reader = reader(value, "request")?;
    let message = sanitised(reader.required("message")?);
    let mut headers = headers(&reader)?;
    let items = reader
        .list("rows")?
        .ok_or_else(|| String::from("request has no rows"))?;
    if items.is_empty() {
        return Err(String::from(
            "request.rows is empty: a driven grid needs a row to select",
        ));
    }
    let path = reader.at("rows");
    let rows = items
        .iter()
        .enumerate()
        .map(|(index, item)| parsed(item, &format!("{path}[{index}]")))
        .collect::<Result<Vec<_>, _>>()?;
    let count = rows
        .iter()
        .map(|row| row.cells.len())
        .max()
        .unwrap_or(0)
        .max(headers.len());
    if !headers.is_empty() {
        headers.resize(count, String::new());
    }
    let mut table = Vec::new();
    let mut options = Vec::new();
    for row in rows {
        let cells: Vec<String> = (0..count)
            .map(|at| {
                row.cells
                    .get(at)
                    .map_or(PLACEHOLDER, |text| shown(text))
                    .to_owned()
            })
            .collect();
        if row.actions.is_empty() {
            let index = Value::from(table.len());
            table.push(selection(&[("value", row.value.as_ref())]));
            options.push(choice(Shape::Cells(cells), Some(index), None));
            continue;
        }
        let mut actions = Vec::new();
        for (label, action) in &row.actions {
            let index = Value::from(table.len());
            table.push(selection(&[
                ("action", action.as_ref()),
                ("value", row.value.as_ref()),
            ]));
            actions.push(choice(Shape::Label(label.clone()), Some(index), None));
        }
        let sub = SelectRequest {
            message: cells[0].clone(),
            options: actions,
            cells: None,
            headers: Vec::new(),
            filter: Filter::Typed,
            multiple: false,
        };
        options.push(choice(Shape::Cells(cells), None, Some(Sub::Select(sub))));
    }
    let request = SelectRequest {
        message,
        options,
        cells: Some(count),
        headers,
        filter: Filter::Typed,
        multiple: false,
    };
    Ok((request, table))
}

pub fn picked(outcome: Outcome, table: &[Value]) -> Outcome {
    match outcome {
        Outcome::Submit(result) => Outcome::Submit(
            result
                .get("value")
                .and_then(Value::as_u64)
                .and_then(|index| usize::try_from(index).ok())
                .and_then(|index| table.get(index))
                .cloned()
                .unwrap_or_default(),
        ),
        Outcome::Cancel => Outcome::Cancel,
    }
}
