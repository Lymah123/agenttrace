use serde::{Deserialize, Serialize};
use serde_json::Value;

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

fn main() {
    println!("Hello, world!");
}

#[cfg(test)]
mod tests {
    use super::{ToolError, ToolExecutionEvent, ToolOutcome};
    use serde_json::{Value, json};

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
}
