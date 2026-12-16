#[allow(dead_code)]
#[path = "../src/main.rs"]
mod agenttrace;

use agenttrace::{LoopDetector, ToolError, ToolExecutionEvent, ToolOutcome, write_jsonl};
use serde_json::{Value, json};
use std::{error::Error, fs, path::Path};

fn event(
    sequence: u64,
    tool_name: &str,
    input: Value,
    duration_ms: u64,
    outcome: ToolOutcome,
) -> ToolExecutionEvent {
    ToolExecutionEvent {
        schema_version: 1,
        trace_id: "demo-trace-001".to_owned(),
        sequence,
        timestamp: "2026-12-16T19:00:00Z".to_owned(),
        tool_call_id: Some(format!("demo-call-{sequence}")),
        tool_name: tool_name.to_owned(),
        input,
        duration_ms: Some(duration_ms),
        outcome,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let parse_input = json!({
        "content_type": "application/json",
        "body": "<html>upstream error</html>"
    });
    let parse_failure = || ToolOutcome::Failed {
        error: ToolError {
            message: "Invalid response: expected a JSON object".to_owned(),
            code: Some("INVALID_RESPONSE".to_owned()),
        },
    };

    let events = vec![
        event(
            1,
            "search",
            json!({
                "query": "Rust observability JSONL",
                "limit": 5
            }),
            420,
            ToolOutcome::Succeeded {
                output: json!({
                    "results": [
                        {"title": "JSON Lines overview", "url": "https://example.test/jsonl"},
                        {"title": "Rust tracing guide", "url": "https://example.test/rust-tracing"}
                    ]
                }),
            },
        ),
        event(
            2,
            "fetch_api",
            json!({
                "url": "https://api.example.test/v1/status",
                "method": "GET",
                "headers": {"accept": "application/json"}
            }),
            810,
            ToolOutcome::Succeeded {
                output: json!({
                    "status": 200,
                    "body": {"service": "catalog", "items": 2}
                }),
            },
        ),
        event(
            3,
            "parse_response",
            parse_input.clone(),
            37,
            parse_failure(),
        ),
        event(
            4,
            "parse_response",
            parse_input.clone(),
            42,
            parse_failure(),
        ),
        event(
            5,
            "parse_response",
            parse_input.clone(),
            39,
            parse_failure(),
        ),
        event(
            6,
            "parse_response",
            parse_input.clone(),
            45,
            parse_failure(),
        ),
        event(7, "parse_response", parse_input, 41, parse_failure()),
    ];

    let mut detector = LoopDetector::default();
    for event in &events {
        if let Some(report) = detector.observe(event) {
            println!(
                "Loop detected: {} repeated with identical input in trace {} (events {}–{}).",
                report.tool_name, report.trace_id, report.first_sequence, report.fourth_sequence
            );
        }
    }

    let output_path = Path::new("traces/demo.jsonl");
    fs::create_dir_all(output_path.parent().expect("trace path has a parent"))?;
    write_jsonl(output_path, &events)?;
    println!("Wrote trace to {}", output_path.display());

    Ok(())
}
