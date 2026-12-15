use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Terminal {
    pub stdin: bool,
    pub stdout: bool,
    pub stderr: bool,
    pub columns: Option<u16>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Invocation {
    pub args: Vec<String>,
    pub cwd: String,
    pub terminal: Terminal,
}

impl Invocation {
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut terminal = Map::new();
        terminal.insert(String::from("stdin"), Value::from(self.terminal.stdin));
        terminal.insert(String::from("stdout"), Value::from(self.terminal.stdout));
        terminal.insert(String::from("stderr"), Value::from(self.terminal.stderr));
        if let Some(columns) = self.terminal.columns {
            terminal.insert(String::from("columns"), Value::from(columns));
        }
        json!({ "args": self.args, "cwd": self.cwd, "terminal": terminal })
    }
}

pub trait Streams {
    fn out(&mut self, text: &str);

    fn err(&mut self, text: &str);

    fn print(&mut self, request: &Value) -> Result<(), String>;

    fn read(&mut self) -> Option<Vec<u8>>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ending {
    Status(u8),
    Open(Vec<String>),
    Interrupted,
}
