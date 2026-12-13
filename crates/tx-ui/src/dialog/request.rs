use std::collections::HashSet;

use serde_json::{Map, Value};

use crate::description::{kind, quoted};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Typed,
    Always,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expand {
    Enter,
    Tab,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub message: String,
    pub initial: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Label(String),
    Cells(Vec<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Sub {
    Select(SelectRequest),
    Text(Field),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub shape: Shape,
    pub value: Option<Value>,
    pub fields: Option<Vec<Field>>,
    pub dialog: Option<Sub>,
    pub selected: bool,
}

impl Choice {
    pub fn runs(&self) -> &[String] {
        match &self.shape {
            Shape::Label(label) => std::slice::from_ref(label),
            Shape::Cells(cells) => cells,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SelectRequest {
    pub message: String,
    pub options: Vec<Choice>,
    pub cells: Option<usize>,
    pub headers: Vec<String>,
    pub filter: Filter,
    pub multiple: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InputRequest {
    pub message: String,
    pub initial: String,
}

pub struct Reader<'a> {
    pub object: &'a Map<String, Value>,
    pub path: String,
}

pub fn reader<'a>(value: &'a Value, path: &str) -> Result<Reader<'a>, String> {
    value.as_object().map_or_else(
        || Err(format!("{path} is {}, not an object", kind(value))),
        |object| {
            Ok(Reader {
                object,
                path: path.to_owned(),
            })
        },
    )
}

impl<'a> Reader<'a> {
    pub fn at(&self, name: &str) -> String {
        format!("{}.{name}", self.path)
    }

    pub fn wrong(&self, name: &str, value: &Value, expected: &str) -> String {
        format!("{} is {}, not {expected}", self.at(name), kind(value))
    }

    pub fn string(&self, name: &str) -> Result<Option<&'a str>, String> {
        match self.object.get(name) {
            None => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(other) => Err(self.wrong(name, other, "a string")),
        }
    }

    pub fn required(&self, name: &str) -> Result<&'a str, String> {
        self.string(name)?
            .ok_or_else(|| format!("{} has no {name}", self.path))
    }

    pub fn boolean(&self, name: &str) -> Result<bool, String> {
        Ok(self.flag(name)?.unwrap_or(false))
    }

    pub fn flag(&self, name: &str) -> Result<Option<bool>, String> {
        match self.object.get(name) {
            None => Ok(None),
            Some(Value::Bool(held)) => Ok(Some(*held)),
            Some(other) => Err(self.wrong(name, other, "a boolean")),
        }
    }

    pub fn list(&self, name: &str) -> Result<Option<&'a [Value]>, String> {
        match self.object.get(name) {
            None => Ok(None),
            Some(Value::Array(items)) => Ok(Some(items)),
            Some(other) => Err(self.wrong(name, other, "an array")),
        }
    }

    pub fn strings(&self, name: &str) -> Result<Option<Vec<String>>, String> {
        let Some(items) = self.list(name)? else {
            return Ok(None);
        };
        items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                item.as_str().map(str::to_owned).ok_or_else(|| {
                    format!("{}[{index}] is {}, not a string", self.at(name), kind(item))
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }

    pub fn choice<T: Copy>(
        &self,
        name: &str,
        choices: &[(&str, T)],
        absent: T,
    ) -> Result<T, String> {
        let Some(text) = self.string(name)? else {
            return Ok(absent);
        };
        choices
            .iter()
            .find(|(spelled, _)| *spelled == text)
            .map(|(_, chosen)| *chosen)
            .ok_or_else(|| {
                let allowed: Vec<String> =
                    choices.iter().map(|(spelled, _)| quoted(spelled)).collect();
                format!(
                    "{} is {}, not {}",
                    self.at(name),
                    quoted(text),
                    allowed.join(" or ")
                )
            })
    }
}

fn field(value: &Value, path: &str) -> Result<Field, String> {
    let reader = reader(value, path)?;
    let kind = reader.required("type")?;
    if kind != "text" {
        return Err(format!(
            "{} is {}, not \"text\"",
            reader.at("type"),
            quoted(kind)
        ));
    }
    Ok(Field {
        name: reader.required("name")?.to_owned(),
        message: reader.required("message")?.to_owned(),
        initial: reader
            .string("initialValue")?
            .unwrap_or_default()
            .to_owned(),
    })
}

fn fields(reader: &Reader<'_>) -> Result<Option<Vec<Field>>, String> {
    let Some(items) = reader.list("fields")? else {
        return Ok(None);
    };
    let path = reader.at("fields");
    if items.is_empty() {
        return Err(format!(
            "{path} is empty: an option that collects input needs a field to collect"
        ));
    }
    let mut names = HashSet::new();
    let mut declared = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let parsed = field(item, &format!("{path}[{index}]"))?;
        if !names.insert(parsed.name.clone()) {
            return Err(format!(
                "{path}[{index}] repeats the field name {}",
                quoted(&parsed.name)
            ));
        }
        declared.push(parsed);
    }
    Ok(Some(declared))
}

fn shape(reader: &Reader<'_>) -> Result<Shape, String> {
    let label = reader.string("label")?;
    let cells = reader.strings("cells")?.filter(|cells| !cells.is_empty());
    match (label, cells) {
        (Some(label), None) => Ok(Shape::Label(label.to_owned())),
        (None, Some(cells)) => Ok(Shape::Cells(cells)),
        (Some(_), Some(_)) => Err(format!("{} declares both a label and cells", reader.path)),
        (None, None) => Err(format!(
            "{} declares neither a label nor cells",
            reader.path
        )),
    }
}

fn option(value: &Value, path: &str, multiple: bool) -> Result<Choice, String> {
    let reader = reader(value, path)?;
    let shape = shape(&reader)?;
    let fields = fields(&reader)?;
    let dialog = match reader.object.get("dialog") {
        None => None,
        Some(dialog) if dialog.get("options").is_some() => {
            Some(Sub::Select(select_at(dialog, &reader.at("dialog"))?))
        }
        Some(dialog) => Some(Sub::Text(field(dialog, &reader.at("dialog"))?)),
    };
    let selected = reader.boolean("selected")?;
    if selected && !multiple {
        return Err(format!(
            "{path} is selected in a column that does not declare multiple"
        ));
    }
    Ok(Choice {
        shape,
        value: reader.object.get("value").cloned(),
        fields,
        dialog,
        selected,
    })
}

fn columns(options: &[Choice], path: &str) -> Result<Option<usize>, String> {
    let mut cells = None;
    for (index, choice) in options.iter().enumerate() {
        let count = match &choice.shape {
            Shape::Label(_) => None,
            Shape::Cells(cells) => Some(cells.len()),
        };
        if index == 0 {
            cells = count;
            continue;
        }
        match (cells, count) {
            (Some(first), Some(this)) if first != this => {
                return Err(format!(
                    "{path}.options[{index}] declares {this} cells, and {path}.options[0] declares {first}"
                ));
            }
            (Some(_), None) | (None, Some(_)) => {
                return Err(format!(
                    "{path}.options mixes options declaring a label with options declaring cells"
                ));
            }
            _ => {}
        }
    }
    Ok(cells)
}

fn select_at(value: &Value, path: &str) -> Result<SelectRequest, String> {
    let reader = reader(value, path)?;
    let message = reader.required("message")?.to_owned();
    let multiple = reader.boolean("multiple")?;
    let items = reader
        .list("options")?
        .ok_or_else(|| format!("{path} has no options"))?;
    if items.is_empty() {
        return Err(format!(
            "{path}.options is empty: a select needs an option to select"
        ));
    }
    let options = items
        .iter()
        .enumerate()
        .map(|(index, item)| option(item, &format!("{path}.options[{index}]"), multiple))
        .collect::<Result<Vec<_>, _>>()?;
    let cells = columns(&options, path)?;
    let headers = reader.strings("headers")?.unwrap_or_default();
    match cells {
        _ if headers.is_empty() => {}
        None => {
            return Err(format!(
                "{path}.headers are declared on a column of labels, and only a column of cells has headers"
            ));
        }
        Some(count) if count != headers.len() => {
            return Err(format!(
                "{path}.headers names {} fields, and its options declare {count} cells",
                headers.len()
            ));
        }
        Some(_) => {}
    }
    Ok(SelectRequest {
        message,
        options,
        cells,
        headers,
        filter: reader.choice(
            "filter",
            &[("typed", Filter::Typed), ("always", Filter::Always)],
            Filter::Typed,
        )?,
        multiple,
    })
}

pub fn select(value: &Value) -> Result<(SelectRequest, Expand), String> {
    let request = select_at(value, "request")?;
    let expand = reader(value, "request")?.choice(
        "expand",
        &[("enter", Expand::Enter), ("tab", Expand::Tab)],
        Expand::Enter,
    )?;
    Ok((request, expand))
}

pub fn input(value: &Value) -> Result<InputRequest, String> {
    let reader = reader(value, "request")?;
    Ok(InputRequest {
        message: reader.required("message")?.to_owned(),
        initial: reader
            .string("initialValue")?
            .unwrap_or_default()
            .to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        Choice, Expand, Field, Filter, InputRequest, SelectRequest, Shape, Sub, input, select,
    };

    fn refused(request: &Value) -> String {
        select(request).expect_err("the request is invalid")
    }

    fn plain(label: &str) -> Value {
        json!({ "label": label, "value": label })
    }

    #[test]
    fn a_request_is_read_with_every_member() {
        let (request, expand) = select(&json!({
            "message": "Pick",
            "expand": "tab",
            "filter": "always",
            "multiple": true,
            "headers": ["name", "size"],
            "unknown": 1,
            "options": [
                { "cells": ["a", "1"], "value": { "n": 1 }, "selected": true, "fields": [
                    { "type": "text", "name": "other", "message": "Other?", "initialValue": "x" },
                ] },
                { "cells": ["b", "2"], "selected": false, "dialog": { "type": "text", "name": "tag", "message": "Tag?" } },
                { "cells": ["c", "3"], "value": 3, "dialog": { "message": "Nested", "expand": 7, "options": [{ "label": "d", "value": 4 }] } },
            ],
        }))
        .expect("the request is valid");
        assert_eq!(expand, Expand::Tab);
        let nested = SelectRequest {
            message: String::from("Nested"),
            options: vec![Choice {
                shape: Shape::Label(String::from("d")),
                value: Some(json!(4)),
                fields: None,
                dialog: None,
                selected: false,
            }],
            cells: None,
            headers: Vec::new(),
            filter: Filter::Typed,
            multiple: false,
        };
        assert_eq!(
            request,
            SelectRequest {
                message: String::from("Pick"),
                options: vec![
                    Choice {
                        shape: Shape::Cells(vec![String::from("a"), String::from("1")]),
                        value: Some(json!({ "n": 1 })),
                        fields: Some(vec![Field {
                            name: String::from("other"),
                            message: String::from("Other?"),
                            initial: String::from("x"),
                        }]),
                        dialog: None,
                        selected: true,
                    },
                    Choice {
                        shape: Shape::Cells(vec![String::from("b"), String::from("2")]),
                        value: None,
                        fields: None,
                        dialog: Some(Sub::Text(Field {
                            name: String::from("tag"),
                            message: String::from("Tag?"),
                            initial: String::new(),
                        })),
                        selected: false,
                    },
                    Choice {
                        shape: Shape::Cells(vec![String::from("c"), String::from("3")]),
                        value: Some(json!(3)),
                        fields: None,
                        dialog: Some(Sub::Select(nested)),
                        selected: false,
                    },
                ],
                cells: Some(2),
                headers: vec![String::from("name"), String::from("size")],
                filter: Filter::Always,
                multiple: true,
            }
        );
        assert_eq!(
            request.options[0].runs(),
            [String::from("a"), String::from("1")]
        );
        let (defaults, expand) =
            select(&json!({ "message": "m", "options": [plain("a")], "headers": [] }))
                .expect("valid");
        assert_eq!(expand, Expand::Enter);
        assert_eq!(defaults.filter, Filter::Typed);
        assert!(!defaults.multiple);
        assert_eq!(defaults.options[0].runs(), [String::from("a")]);
    }

    #[test]
    fn an_empty_cell_list_beside_a_label_declares_only_the_label() {
        let (request, _) = select(&json!({
            "message": "m",
            "options": [{ "label": "a", "cells": [] }, plain("b")],
        }))
        .expect("an empty cell list is not a list of cells");
        assert_eq!(request.cells, None);
        assert_eq!(request.options[0].runs(), [String::from("a")]);
        assert_eq!(request.options[1].runs(), [String::from("b")]);
    }

    #[test]
    fn an_input_request_is_read() {
        assert_eq!(
            input(&json!({ "message": "Name", "initialValue": "main" })),
            Ok(InputRequest {
                message: String::from("Name"),
                initial: String::from("main"),
            })
        );
        assert_eq!(
            input(&json!({ "message": "Name" })).map(|request| request.initial),
            Ok(String::new())
        );
        assert_eq!(
            input(&json!({ "initialValue": "x" })),
            Err(String::from("request has no message"))
        );
        assert_eq!(
            input(&json!("Name")),
            Err(String::from("request is a string, not an object"))
        );
    }

    #[test]
    fn every_mistake_in_a_request_is_named_by_its_path() {
        let cases = [
            (json!(null), "request is null, not an object"),
            (json!({ "options": [plain("a")] }), "request has no message"),
            (
                json!({ "message": 1, "options": [plain("a")] }),
                "request.message is a number, not a string",
            ),
            (json!({ "message": "m" }), "request has no options"),
            (
                json!({ "message": "m", "options": {} }),
                "request.options is an object, not an array",
            ),
            (
                json!({ "message": "m", "options": [] }),
                "request.options is empty: a select needs an option to select",
            ),
            (
                json!({ "message": "m", "options": [1] }),
                "request.options[0] is a number, not an object",
            ),
            (
                json!({ "message": "m", "options": [{ "value": 1 }] }),
                "request.options[0] declares neither a label nor cells",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": [] }] }),
                "request.options[0] declares neither a label nor cells",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "cells": ["a"] }] }),
                "request.options[0] declares both a label and cells",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": ["a", 1] }] }),
                "request.options[0].cells[1] is a number, not a string",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": ["a"] }, { "cells": ["b", "c"] }] }),
                "request.options[1] declares 2 cells, and request.options[0] declares 1",
            ),
            (
                json!({ "message": "m", "options": [plain("a"), { "cells": ["b"] }] }),
                "request.options mixes options declaring a label with options declaring cells",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": ["b"] }, plain("a")] }),
                "request.options mixes options declaring a label with options declaring cells",
            ),
            (
                json!({ "message": "m", "options": [plain("a")], "headers": ["h"] }),
                "request.headers are declared on a column of labels, and only a column of cells has headers",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": ["a"] }], "headers": ["h", "i"] }),
                "request.headers names 2 fields, and its options declare 1 cells",
            ),
            (
                json!({ "message": "m", "options": [{ "cells": ["a"] }], "headers": [1] }),
                "request.headers[0] is a number, not a string",
            ),
            (
                json!({ "message": "m", "options": [plain("a")], "filter": "never" }),
                "request.filter is \"never\", not \"typed\" or \"always\"",
            ),
            (
                json!({ "message": "m", "options": [plain("a")], "expand": "space" }),
                "request.expand is \"space\", not \"enter\" or \"tab\"",
            ),
            (
                json!({ "message": "m", "options": [plain("a")], "multiple": "yes" }),
                "request.multiple is a string, not a boolean",
            ),
        ];
        for (request, reason) in cases {
            assert_eq!(refused(&request), reason, "{request}");
        }
    }

    #[test]
    fn every_mistake_in_a_field_or_a_nested_request_is_named_by_its_path() {
        let cases = [
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [] }] }),
                "request.options[0].fields is empty: an option that collects input needs a field to collect",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [
                { "type": "text", "name": "x", "message": "X" },
                { "type": "text", "name": "x", "message": "Y" },
            ] }] }),
                "request.options[0].fields[1] repeats the field name \"x\"",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [{ "name": "x", "message": "X" }] }] }),
                "request.options[0].fields[0] has no type",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [{ "type": "number", "name": "x", "message": "X" }] }] }),
                "request.options[0].fields[0].type is \"number\", not \"text\"",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [{ "type": "text", "message": "X" }] }] }),
                "request.options[0].fields[0] has no name",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "fields": [{ "type": "text", "name": "x", "message": "X", "initialValue": 1 }] }] }),
                "request.options[0].fields[0].initialValue is a number, not a string",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "selected": true }] }),
                "request.options[0] is selected in a column that does not declare multiple",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "selected": 1 }] }),
                "request.options[0].selected is a number, not a boolean",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "dialog": { "message": "n", "options": [] } }] }),
                "request.options[0].dialog.options is empty: a select needs an option to select",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "dialog": { "message": "n", "options": [{ "label": "b", "selected": true }] } }] }),
                "request.options[0].dialog.options[0] is selected in a column that does not declare multiple",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "dialog": { "message": "n", "options": [{ "label": "b", "fields": [] }] } }] }),
                "request.options[0].dialog.options[0].fields is empty: an option that collects input needs a field to collect",
            ),
            (
                json!({ "message": "m", "options": [{ "label": "a", "dialog": "tag" }] }),
                "request.options[0].dialog is a string, not an object",
            ),
        ];
        for (request, reason) in cases {
            assert_eq!(refused(&request), reason, "{request}");
        }
    }
}
