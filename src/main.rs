use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    env,
    error::Error,
    fmt,
    fs::{self, File},
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

mod viewer;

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

const LOOP_THRESHOLD: u8 = 4;

#[derive(Debug, Default)]
pub struct LoopDetector {
    active_run: Option<ActiveRun>,
}

#[derive(Debug)]
struct ActiveRun {
    trace_id: String,
    tool_name: String,
    input: Value,
    first_sequence: u64,
    consecutive_events: u8,
}

impl ActiveRun {
    fn new(event: &ToolExecutionEvent) -> Self {
        Self {
            trace_id: event.trace_id.clone(),
            tool_name: event.tool_name.clone(),
            input: event.input.clone(),
            first_sequence: event.sequence,
            consecutive_events: 1,
        }
    }

    fn matches(&self, event: &ToolExecutionEvent) -> bool {
        self.trace_id == event.trace_id
            && self.tool_name == event.tool_name
            && self.input == event.input
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoopReport {
    pub trace_id: String,
    pub tool_name: String,
    pub input: Value,
    pub first_sequence: u64,
    pub fourth_sequence: u64,
}

impl LoopDetector {
    pub fn observe(&mut self, event: &ToolExecutionEvent) -> Option<LoopReport> {
        if let Some(run) = self.active_run.as_mut()
            && run.matches(event)
        {
            if run.consecutive_events == LOOP_THRESHOLD {
                return None;
            }

            run.consecutive_events += 1;
            if run.consecutive_events == LOOP_THRESHOLD {
                return Some(LoopReport {
                    trace_id: run.trace_id.clone(),
                    tool_name: run.tool_name.clone(),
                    input: run.input.clone(),
                    first_sequence: run.first_sequence,
                    fourth_sequence: event.sequence,
                });
            }
            return None;
        }

        self.active_run = Some(ActiveRun::new(event));
        None
    }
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
    if let Err(error) = run() {
        eprintln!("agenttrace: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let usage = "usage: agenttrace view <trace.jsonl> -o <report.html>";
    let mut args = env::args().skip(1);
    if args.next().as_deref() != Some("view") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, usage).into());
    }

    let trace_path = args
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, usage))?;
    if args.next().as_deref() != Some("-o") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, usage).into());
    }
    let output_path = args
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, usage))?;
    if args.next().is_some() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, usage).into());
    }

    let events = read_jsonl(&trace_path)?;
    let mut detector = LoopDetector::default();
    let reports = events
        .iter()
        .filter_map(|event| detector.observe(event))
        .collect::<Vec<_>>();
    let html = viewer::render_html(&events, &reports)?;

    let output_path = Path::new(&output_path);
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "failed to create output directory {}: {error}",
                    parent.display()
                ),
            )
        })?;
    }
    fs::write(output_path, html).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("failed to write report {}: {error}", output_path.display()),
        )
    })?;
    println!("Generated trace report at {}", output_path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        JsonlError, LoopDetector, LoopReport, ToolError, ToolExecutionEvent, ToolOutcome,
        read_jsonl, write_jsonl,
    };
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

    fn event_at(sequence: u64) -> ToolExecutionEvent {
        let mut event = event(ToolOutcome::Succeeded {
            output: Value::Null,
        });
        event.sequence = sequence;
        event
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

    #[test]
    fn three_matching_events_do_not_trigger_detection() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }
    }

    #[test]
    fn fourth_matching_event_returns_a_loop_report() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }

        let fourth = event_at(4);
        assert_eq!(
            detector.observe(&fourth),
            Some(LoopReport {
                trace_id: fourth.trace_id.clone(),
                tool_name: fourth.tool_name.clone(),
                input: fourth.input.clone(),
                first_sequence: 1,
                fourth_sequence: 4,
            })
        );
    }

    #[test]
    fn matching_events_after_fourth_do_not_trigger_another_report() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=4 {
            detector.observe(&event_at(sequence));
        }
        for sequence in 5..=8 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }
    }

    #[test]
    fn changed_tool_name_resets_the_run() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }

        let mut changed = event_at(4);
        changed.tool_name = "write_file".to_owned();
        assert!(detector.observe(&changed).is_none());
        for sequence in 5..=6 {
            let mut matching = event_at(sequence);
            matching.tool_name = changed.tool_name.clone();
            assert!(detector.observe(&matching).is_none());
        }
        let mut fourth = event_at(7);
        fourth.tool_name = changed.tool_name;
        assert!(detector.observe(&fourth).is_some());
    }

    #[test]
    fn changed_input_resets_the_run() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }

        let mut changed = event_at(4);
        changed.input = json!({"path": "other.rs"});
        assert!(detector.observe(&changed).is_none());
        for sequence in 5..=6 {
            let mut matching = event_at(sequence);
            matching.input = changed.input.clone();
            assert!(detector.observe(&matching).is_none());
        }
        let mut fourth = event_at(7);
        fourth.input = changed.input;
        assert!(detector.observe(&fourth).is_some());
    }

    #[test]
    fn changed_trace_id_resets_the_run() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            assert!(detector.observe(&event_at(sequence)).is_none());
        }

        let mut changed = event_at(4);
        changed.trace_id = "trace-other".to_owned();
        assert!(detector.observe(&changed).is_none());
        for sequence in 5..=6 {
            let mut matching = event_at(sequence);
            matching.trace_id = changed.trace_id.clone();
            assert!(detector.observe(&matching).is_none());
        }
        let mut fourth = event_at(7);
        fourth.trace_id = changed.trace_id;
        assert!(detector.observe(&fourth).is_some());
    }

    #[test]
    fn failed_events_count_toward_detection() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            let mut failed = event_at(sequence);
            failed.outcome = ToolOutcome::Failed {
                error: ToolError {
                    message: "tool failed".to_owned(),
                    code: None,
                },
            };
            assert!(detector.observe(&failed).is_none());
        }

        let mut fourth = event_at(4);
        fourth.outcome = ToolOutcome::Failed {
            error: ToolError {
                message: "tool failed".to_owned(),
                code: None,
            },
        };
        assert!(detector.observe(&fourth).is_some());
    }

    #[test]
    fn object_key_order_does_not_affect_input_equality() {
        let mut detector = LoopDetector::default();
        let first_input = json!({"outer": {"a": 1, "b": 2}, "other": true});

        for sequence in 1..=3 {
            let mut matching = event_at(sequence);
            matching.input = first_input.clone();
            assert!(detector.observe(&matching).is_none());
        }

        let mut reordered = event_at(4);
        reordered.input = json!({"other": true, "outer": {"b": 2, "a": 1}});
        assert!(detector.observe(&reordered).is_some());
    }

    #[test]
    fn array_order_affects_input_equality() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            let mut matching = event_at(sequence);
            matching.input = json!({"items": ["first", "second"]});
            assert!(detector.observe(&matching).is_none());
        }

        let mut changed = event_at(4);
        changed.input = json!({"items": ["second", "first"]});
        assert!(detector.observe(&changed).is_none());
        for sequence in 5..=6 {
            let mut matching = event_at(sequence);
            matching.input = changed.input.clone();
            assert!(detector.observe(&matching).is_none());
        }
        let mut fourth = event_at(7);
        fourth.input = changed.input;
        assert!(detector.observe(&fourth).is_some());
    }

    #[test]
    fn integer_and_float_inputs_are_distinct() {
        let mut detector = LoopDetector::default();

        for sequence in 1..=3 {
            let mut matching = event_at(sequence);
            matching.input = json!(1);
            assert!(detector.observe(&matching).is_none());
        }

        let mut changed = event_at(4);
        changed.input = json!(1.0);
        assert!(detector.observe(&changed).is_none());
        for sequence in 5..=6 {
            let mut matching = event_at(sequence);
            matching.input = json!(1.0);
            assert!(detector.observe(&matching).is_none());
        }
        let mut fourth = event_at(7);
        fourth.input = json!(1.0);
        assert!(detector.observe(&fourth).is_some());
    }
}
