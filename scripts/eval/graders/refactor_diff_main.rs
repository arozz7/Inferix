//! Runs the original and a rewritten `try_parse_tool_call` on the same inputs.
//! `graders/refactor.py` copies this beside `shared.rs`, `original.rs` and `candidate.rs`.

mod candidate;
mod original;
mod shared;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use tracing::field::{Field, Visit};
use tracing_subscriber::layer::{Context, Layer, SubscriberExt};

const RANDOM_INPUTS: u64 = 600_000;

thread_local!(static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) });

#[derive(Default)]
struct Fields(BTreeMap<String, String>);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.0.insert(field.name().to_string(), format!("{value:?}"));
    }
}

struct Capture;

impl<S: tracing::Subscriber> Layer<S> for Capture {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let line = format!("{} {:?}", event.metadata().level(), fields.0);
        EVENTS.with(|events| events.borrow_mut().push(line));
    }
}

type Parser = fn(&str) -> Option<shared::ParsedEvent>;

fn observe(parser: Parser, input: &str) -> (String, Vec<String>) {
    EVENTS.with(|events| events.borrow_mut().clear());
    let result = match catch_unwind(AssertUnwindSafe(|| parser(input))) {
        Ok(value) => format!("{value:?}"),
        Err(_) => "panic".to_string(),
    };
    (result, EVENTS.with(|events| events.borrow().clone()))
}

const WRITTEN: &[&str] = &[
    "",
    "   ",
    "not json at all",
    r#"{"name": "Read", "arguments": {"file_path": "/foo.rs"}}"#,
    r#"  {"function": "bash", "parameters": {"command": "ls"}}  "#,
    r#"{"name": "bash", "input": {"command": "ls"}}"#,
    r#"{"name": "bash"}"#,
    r#"{"name": "bash", "arguments": "{\"command\": \"ls\"}"}"#,
    r#"{"name": "bash", "arguments": "not json"}"#,
    r#"{"name": "bash", "arguments": "5"}"#,
    r#"{"name": "bash", "arguments": null, "parameters": {"a": 1}}"#,
    r#"{"name": 5, "function": "bash", "arguments": {}}"#,
    r#"{"name": null, "arguments": {"a": 1}}"#,
    r#"{"function": "a", "name": "b"}"#,
    r#"{"arguments": {"a": 1}}"#,
    r#"[{"name": "bash"}]"#,
    r#"{"name="bash", "arguments": {"command":"true"}}"#,
    r#"{"function=read", "arguments": {"limit": 1, "path": "/p"}}"#,
    r#"{"bash", "arguments": {"command": "ls -la"}}"#,
    r#"{"bash": {"command": "ls"}}"#,
    r#"<function_name>Write</function_name>{"file_path": "a", "content": "b"}"#,
    r#"<function_name> Write </function_name>"#,
    r#"<function_name>Write {"a": 1}"#,
    r#"<Write>{"file_path": "a"}</Write>"#,
    r#"</Write>{"a": 1}"#,
    r#"<a b>{"a": 1}"#,
    r#"<br/><Write>{"a": 1}"#,
    r#"<>{"a": 1}"#,
    r#"<Write {"a": 1}"#,
    r#"> then < {"bash", 1}"#,
    r#""name": "x" {"name": "x"}"#,
    r#""name": "x" {"name": "x", "extra": 1}"#,
    r#""name": "x" {"name": "x", "command": "c"}"#,
    r#""name": "x" {"name": "x", "extra": 1, "more": 2}"#,
    r#""name": "x" {"command": "c"} {"arguments": {"b": 2}}"#,
    r#""name": "x" {broken {"arguments": [1, 2]}}"#,
    r#""name": "x" {"a": "}"} tail"#,
    r#""name": "x" {"a": "\"}"} tail"#,
    r#"é日本 "name": "x" {"command": "ü"} {"arguments": {}}"#,
    r#"ééééééééé{"name": "x" {"arguments": {"p": "é"}}}"#,
    r#"{"name": "x", "arguments": {"a": 1}"#,
    r#""name"#,
    r#""name": "#,
    r#""function" = "y" {}"#,
];

const PIECES: &[&str] = &[
    "{", "}", "{", "}", "\"", "\"name\"", "\"function\"", "\"name", "name", ":", ": ", "=", " ",
    "\n", ",", "\"bash\"", "\"arguments\"", "\"parameters\"", "\"input\"", "\"command\"",
    "\"a\"", "<function_name>", "</function_name>", "<Write>", "</Write>", "<", ">", "/", "é",
    "日本", "\\", "1", "[", "]", "null", "true", "\"{\\\"a\\\":1}\"",
];

const KEYS: &[&str] = &["name", "function", "arguments", "parameters", "input", "command", "a"];

struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }

    fn pick(&mut self, list: &[&'static str]) -> &'static str {
        list[self.below(list.len())]
    }

    fn value(&mut self, depth: usize) -> String {
        match self.below(if depth > 2 { 5 } else { 8 }) {
            0 => "\"bash\"".to_string(),
            1 => "3".to_string(),
            2 => "null".to_string(),
            3 => "\"{\\\"a\\\": 2}\"".to_string(),
            4 => "\"é } {\"".to_string(),
            5 => format!("[{}]", self.value(depth + 1)),
            _ => self.object(depth + 1),
        }
    }

    fn object(&mut self, depth: usize) -> String {
        let fields: Vec<String> = (0..self.below(4))
            .map(|_| {
                let key = self.pick(KEYS);
                format!("\"{key}\": {}", self.value(depth))
            })
            .collect();
        format!("{{{}}}", fields.join(", "))
    }

    fn input(&mut self, number: u64) -> String {
        if number % 2 == 0 {
            return (0..self.below(24)).map(|_| self.pick(PIECES)).collect();
        }
        let mut text = self.object(0);
        for _ in 0..self.below(4) {
            let mut at = self.below(text.len() + 1);
            while !text.is_char_boundary(at) {
                at -= 1;
            }
            match self.below(3) {
                0 => text.insert_str(at, self.pick(PIECES)),
                1 if at < text.len() => {
                    text.remove(at);
                }
                _ => text = format!("{} {text}", self.pick(PIECES)),
            }
        }
        text
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let subscriber = tracing_subscriber::registry().with(Capture);
    tracing::subscriber::set_global_default(subscriber)?;
    std::panic::set_hook(Box::new(|_| {}));

    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let written = WRITTEN.iter().map(|text| text.to_string());
    let made = (0..RANDOM_INPUTS).map(|number| random.input(number));
    let (mut total, mut results, mut logs, mut calls, mut panics) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut examples = Vec::new();
    for input in written.chain(made) {
        let old = observe(original::try_parse_tool_call, &input);
        let new = observe(candidate::try_parse_tool_call, &input);
        total += 1;
        calls += u64::from(old.0.starts_with("Some"));
        panics += u64::from(old.0 == "panic");
        if old.0 != new.0 {
            results += 1;
        } else if old.1 != new.1 {
            logs += 1;
        }
        if old != new && examples.len() < 6 {
            examples.push(serde_json::json!({"input": input, "original": old, "new": new}));
        }
    }
    let report = serde_json::json!({
        "inputs": total,
        "inputs_giving_a_tool_call": calls,
        "inputs_where_the_original_panics": panics,
        "different_results": results,
        "same_result_different_logs": logs,
        "examples": examples,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
