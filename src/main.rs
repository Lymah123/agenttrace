use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    error::Error,
    fmt,
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolExecutionEvent {
    pub schema_version: u8,
    pub trace_id: String,
    pub sequence: u64,
    pub timestamp: String,
    pub tool_call_id: Option<String>,
    pub tool_name: String,
    pub input: Value,
    pub duration_ms: Option<u64>,
    pub outcome: ToolOutcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ToolOutcome {
    Succeeded { output: Value },
    Failed { error: ToolError },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolError {
    pub message: String,
    pub code: Option<String>,
}

#[derive(Debug)]
pub enum JsonlError {
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },
    Serialization(serde_json::Error),
    Deserialization {
        line: usize,
        source: serde_json::Error,
    },
}

impl fmt::Display for JsonlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io {
                operation,
                path,
                source,
            } => write!(
                f,
                "failed to {operation} trace file {}: {source}",
                path.display()
            ),
            Self::Serialization(source) => {
                write!(f, "failed to serialize trace event: {source}")
            }
            Self::Deserialization { line, source } => {
                write!(f, "invalid JSONL event on line {line}: {source}")
            }
        }
    }
}

impl Error for JsonlError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Serialization(source) | Self::Deserialization { source, .. } => Some(source),
        }
    }
}

fn io_error(path: &Path, operation: &'static str, source: io::Error) -> JsonlError {
    JsonlError::Io {
        operation,
        path: path.to_owned(),
        source,
    }
}

pub fn write_jsonl(
    path: impl AsRef<Path>,
    events: &[ToolExecutionEvent],
) -> Result<(), JsonlError> {
    let path = path.as_ref();
    let file = File::create(path).map_err(|source| io_error(path, "create", source))?;
    let mut writer = BufWriter::new(file);

    for event in events {
        let line = serde_json::to_string(event).map_err(JsonlError::Serialization)?;
        writer
            .write_all(line.as_bytes())
            .map_err(|source| io_error(path, "write", source))?;
        writer
            .write_all(b"\n")
            .map_err(|source| io_error(path, "write", source))?;
    }

    writer
        .flush()
        .map_err(|source| io_error(path, "flush", source))
}

pub fn read_jsonl(path: impl AsRef<Path>) -> Result<Vec<ToolExecutionEvent>, JsonlError> {
    let path = path.as_ref();
    let file = File::open(path).map_err(|source| io_error(path, "open", source))?;
    let reader = BufReader::new(file);
    let mut events = Vec::new();

    for (index, line) in reader.lines().enumerate() {
        let line = line.map_err(|source| io_error(path, "read", source))?;
        if line.is_empty() {
            continue;
        }
        let event = serde_json::from_str(&line).map_err(|source| JsonlError::Deserialization {
            line: index + 1,
            source,
        })?;
        events.push(event);
    }

    Ok(events)
}

fn main() {
    println!("Hello, world!");
}

#[cfg(test)]
mod tests {
    use super::{JsonlError, ToolError, ToolExecutionEvent, ToolOutcome, read_jsonl, write_jsonl};
    use serde_json::{Value, json};
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    static NEXT_TEMP_FILE_ID: AtomicU64 = AtomicU64::new(0);

    struct TemporaryFile(PathBuf);

    impl TemporaryFile {
        fn new() -> Self {
            let id = NEXT_TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
            Self(std::env::temp_dir().join(format!("agenttrace-{}-{id}.jsonl", std::process::id())))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TemporaryFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    fn event(outcome: ToolOutcome) -> ToolExecutionEvent {
        ToolExecutionEvent {
            schema_version: 1,
            trace_id: "trace-7f2".to_owned(),
            sequence: 12,
            timestamp: "2026-12-16T06:29:49Z".to_owned(),
            tool_call_id: Some("call-42".to_owned()),
            tool_name: "read_file".to_owned(),
            input: json!({"path": "src/main.rs"}),
            duration_ms: Some(3),
            outcome,
        }
    }

    #[test]
    fn successful_event_serializes_and_deserializes() {
        let expected = event(ToolOutcome::Succeeded {
            output: json!({"content": "fn main() {}"}),
        });

        let serialized = serde_json::to_string(&expected).unwrap();
        let deserialized: ToolExecutionEvent = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized, expected);
        assert_eq!(
            serde_json::from_str::<Value>(&serialized).unwrap()["outcome"]["status"],
            "succeeded"
        );
    }

    #[test]
    fn failed_event_serializes_and_deserializes() {
        let expected = event(ToolOutcome::Failed {
            error: ToolError {
                message: "File not found".to_owned(),
                code: Some("NOT_FOUND".to_owned()),
            },
        });

        let serialized = serde_json::to_string(&expected).unwrap();
        let deserialized: ToolExecutionEvent = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized, expected);
        assert_eq!(
            serde_json::from_str::<Value>(&serialized).unwrap()["outcome"]["status"],
            "failed"
        );
    }

    #[test]
    fn optional_call_id_and_duration_serialize_as_null_and_deserialize_to_none() {
        let mut expected = event(ToolOutcome::Succeeded {
            output: Value::Null,
        });
        expected.tool_call_id = None;
        expected.duration_ms = None;

        let serialized = serde_json::to_value(&expected).unwrap();
        assert_eq!(serialized["tool_call_id"], Value::Null);
        assert_eq!(serialized["duration_ms"], Value::Null);

        let deserialized: ToolExecutionEvent = serde_json::from_value(serialized).unwrap();

        assert_eq!(deserialized, expected);
    }

    #[test]
    fn successful_event_can_have_null_output() {
        let expected = event(ToolOutcome::Succeeded {
            output: Value::Null,
        });

        let serialized = serde_json::to_string(&expected).unwrap();
        let deserialized: ToolExecutionEvent = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized, expected);
        assert_eq!(
            serde_json::from_str::<Value>(&serialized).unwrap()["outcome"]["output"],
            Value::Null
        );
    }

    #[test]
    fn arbitrary_json_input_and_output_are_preserved() {
        let mut expected = event(ToolOutcome::Succeeded {
            output: json!({
                "items": [1, null, {"enabled": true}],
                "metadata": {"source": "test"}
            }),
        });
        expected.input = json!({
            "options": {"depth": 3, "include_hidden": false},
            "paths": ["src", "tests"]
        });

        let serialized = serde_json::to_string(&expected).unwrap();
        let deserialized: ToolExecutionEvent = serde_json::from_str(&serialized).unwrap();

        assert_eq!(deserialized, expected);
    }

    #[test]
    fn jsonl_round_trip_preserves_multiple_events_in_order() {
        let file = TemporaryFile::new();
        let events = vec![
            event(ToolOutcome::Succeeded {
                output: json!({"content": ["one", {"nested": true}]}),
            }),
            event(ToolOutcome::Failed {
                error: ToolError {
                    message: "tool failed".to_owned(),
                    code: Some("FAILED".to_owned()),
                },
            }),
        ];

        write_jsonl(file.path(), &events).unwrap();
        let contents = fs::read_to_string(file.path()).unwrap();

        assert!(contents.ends_with('\n'));
        assert_eq!(contents.lines().count(), events.len());
        assert_eq!(read_jsonl(file.path()).unwrap(), events);
    }

    #[test]
    fn jsonl_reader_handles_final_line_without_trailing_newline() {
        let file = TemporaryFile::new();
        let expected = event(ToolOutcome::Succeeded {
            output: json!({"content": "complete"}),
        });
        let serialized = serde_json::to_string(&expected).unwrap();
        fs::write(file.path(), serialized).unwrap();

        let events = read_jsonl(file.path()).unwrap();

        assert_eq!(events.len(), 1);
        assert_eq!(events[0], expected);
    }

    #[test]
    fn empty_jsonl_file_returns_no_events() {
        let file = TemporaryFile::new();
        fs::write(file.path(), "").unwrap();

        assert!(read_jsonl(file.path()).unwrap().is_empty());
    }

    #[test]
    fn malformed_json_reports_its_line_number() {
        let file = TemporaryFile::new();
        let valid_event = serde_json::to_string(&event(ToolOutcome::Succeeded {
            output: Value::Null,
        }))
        .unwrap();
        fs::write(file.path(), format!("{valid_event}\n\n{{malformed}}\n")).unwrap();

        let error = read_jsonl(file.path()).unwrap_err();

        assert!(matches!(error, JsonlError::Deserialization { line: 3, .. }));
        assert!(error.to_string().contains("line 3"));
    }

    #[test]
    fn missing_file_returns_an_io_error() {
        let file = TemporaryFile::new();

        let error = read_jsonl(file.path()).unwrap_err();

        assert!(matches!(
            error,
            JsonlError::Io {
                operation: "open",
                ..
            }
        ));
        assert!(error.to_string().contains("failed to open trace file"));
    }
}
