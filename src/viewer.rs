use super::{LoopReport, ToolExecutionEvent, ToolOutcome};
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ViewerData<'a> {
    trace_id: &'a str,
    events: &'a [ToolExecutionEvent],
    succeeded: usize,
    failed: usize,
    average_duration_ms: Option<f64>,
    max_duration_ms: u64,
    loops: Vec<LoopHighlight>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LoopHighlight {
    start_index: usize,
    end_index: usize,
    trace_id: String,
    tool_name: String,
    repeated_calls: usize,
    first_sequence: u64,
    last_sequence: u64,
    message: String,
}

fn loop_highlights(events: &[ToolExecutionEvent], reports: &[LoopReport]) -> Vec<LoopHighlight> {
    reports
        .iter()
        .filter_map(|report| {
            let start_index = events.iter().position(|event| {
                event.trace_id == report.trace_id
                    && event.sequence == report.first_sequence
                    && event.tool_name == report.tool_name
                    && event.input == report.input
            })?;
            let end_index = events[start_index..]
                .iter()
                .position(|event| {
                    event.trace_id != report.trace_id
                        || event.tool_name != report.tool_name
                        || event.input != report.input
                })
                .map_or(events.len() - 1, |offset| start_index + offset - 1);
            let first_sequence = events[start_index].sequence;
            let last_sequence = events[end_index].sequence;
            let repeated_calls = end_index - start_index + 1;

            Some(LoopHighlight {
                start_index,
                end_index,
                trace_id: report.trace_id.clone(),
                tool_name: report.tool_name.clone(),
                repeated_calls,
                first_sequence,
                last_sequence,
                message: format!(
                    "Loop detected: {} called {}× with identical input (events #{}–#{}).",
                    report.tool_name, repeated_calls, first_sequence, last_sequence
                ),
            })
        })
        .collect()
}

pub fn render_html(
    events: &[ToolExecutionEvent],
    reports: &[LoopReport],
) -> Result<String, serde_json::Error> {
    let succeeded = events
        .iter()
        .filter(|event| matches!(event.outcome, ToolOutcome::Succeeded { .. }))
        .count();
    let failed = events.len() - succeeded;
    let durations = events
        .iter()
        .filter_map(|event| event.duration_ms)
        .collect::<Vec<_>>();
    let duration_sum = durations
        .iter()
        .map(|duration| u128::from(*duration))
        .sum::<u128>();
    let average_duration_ms =
        (!durations.is_empty()).then(|| duration_sum as f64 / durations.len() as f64);
    let max_duration_ms = durations.iter().copied().max().unwrap_or(0);
    let trace_id = events
        .first()
        .map_or("No trace", |event| event.trace_id.as_str());

    let data = ViewerData {
        trace_id,
        events,
        succeeded,
        failed,
        average_duration_ms,
        max_duration_ms,
        loops: loop_highlights(events, reports),
    };
    let data_json = serde_json::to_string(&data)?;
    let safe_data_json = data_json
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");

    Ok(format!(
        r#"<!doctype html>
<html lang="en" data-theme="light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>AgentTrace report</title>
<style>
:root{{color-scheme:light;--bg:#f4f6fb;--surface:#fff;--text:#172033;--muted:#647089;--border:#dce2ed;--accent:#4f46e5;--success:#16834a;--success-bg:#e8f7ee;--failure:#c03535;--failure-bg:#fff0ee;--loop:#8255c7;--loop-bg:#f3edff;--bar:#7890ee}}
[data-theme="dark"]{{color-scheme:dark;--bg:#111827;--surface:#1d2738;--text:#e7edf7;--muted:#a4b0c5;--border:#354257;--accent:#aaa1ff;--success:#63d995;--success-bg:#183c30;--failure:#ff8b83;--failure-bg:#492a30;--loop:#c3a0ff;--loop-bg:#35284a;--bar:#9cafff}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 system-ui,-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif}}
main{{max-width:1000px;margin:0 auto;padding:32px 20px 60px}}header{{display:flex;align-items:flex-start;justify-content:space-between;gap:20px;margin-bottom:24px}}
h1{{font-size:1.75rem;margin:0}}.brand{{color:var(--accent)}}.trace-id,.muted{{color:var(--muted);overflow-wrap:anywhere}}
button{{border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text);padding:8px 12px;cursor:pointer}}
.cards{{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:12px;margin:22px 0}}
.card,.event{{background:var(--surface);border:1px solid var(--border);border-radius:12px}}.card{{padding:16px}}.metric{{font-size:1.5rem;font-weight:700}}.label{{color:var(--muted);font-size:.88rem}}
.loop-banner{{border:1px solid var(--loop);background:var(--loop-bg);color:var(--text);padding:12px 16px;border-radius:10px;margin:20px 0}}
.timeline{{display:grid;gap:12px}}.event{{padding:16px}}.event.in-loop{{border:2px solid var(--loop);background:var(--loop-bg)}}
.event-head{{display:flex;align-items:center;gap:10px;flex-wrap:wrap}}.event-head h2{{font-size:1.05rem;margin:0 auto 0 0}}
.badge{{font-size:.78rem;font-weight:700;border-radius:999px;padding:3px 9px}}.badge.success{{color:var(--success);background:var(--success-bg)}}.badge.failed{{color:var(--failure);background:var(--failure-bg)}}
.duration{{display:flex;align-items:center;gap:10px;margin-top:12px;color:var(--muted);font-size:.85rem}}.track{{height:8px;flex:1;background:var(--bg);border-radius:9px;overflow:hidden}}.bar{{height:100%;background:var(--bar);border-radius:9px}}
details{{margin-top:12px;border-top:1px solid var(--border);padding-top:10px}}summary{{cursor:pointer;font-weight:600}}pre{{white-space:pre-wrap;overflow-wrap:anywhere;background:var(--bg);padding:12px;border-radius:8px;max-height:360px;overflow:auto}}
@media(max-width:640px){{.cards{{grid-template-columns:repeat(2,minmax(0,1fr))}}header{{align-items:center}}}}
</style>
</head>
<body>
<main>
<header><div><h1><span class="brand">AgentTrace</span> trace report</h1><div class="trace-id">Trace ID: <span id="trace-id"></span></div></div><button id="theme-toggle" type="button">Dark theme</button></header>
<section class="cards" id="summary" aria-label="Trace summary"></section>
<div class="loop-banner" id="loop-banner" role="status" hidden></div>
<section><h2>Timeline</h2><div class="timeline" id="timeline"></div></section>
</main>
<script id="trace-data" type="application/json">{safe_data_json}</script>
<script>
"use strict";
const data = JSON.parse(document.getElementById("trace-data").textContent);
const make = (tag, className, text) => {{
  const element = document.createElement(tag);
  if (className) element.className = className;
  if (text !== undefined) element.textContent = String(text);
  return element;
}};
document.getElementById("trace-id").textContent = data.traceId;
const average = data.averageDurationMs === null ? "N/A" : `${{data.averageDurationMs.toFixed(1)}} ms`;
[
  ["Total calls", data.events.length],
  ["Succeeded", data.succeeded],
  ["Failed", data.failed],
  ["Average duration", average]
].forEach(([label, value]) => {{
  const card = make("div", "card");
  card.append(make("div", "metric", value), make("div", "label", label));
  document.getElementById("summary").append(card);
}});
const loopEvents = new Set();
data.loops.forEach(loop => {{
  for (let index = loop.startIndex; index <= loop.endIndex; index++) loopEvents.add(index);
}});
if (data.loops.length) {{
  const banner = document.getElementById("loop-banner");
  banner.hidden = false;
  data.loops.forEach(loop => banner.append(make("p", "", loop.message)));
}}
const maximum = data.maxDurationMs || 1;
data.events.forEach((event, index) => {{
  const outcome = event.outcome;
  const succeeded = outcome.status === "succeeded";
  const duration = event.duration_ms;
  const article = make("article", `event${{loopEvents.has(index) ? " in-loop" : ""}}`);
  const head = make("div", "event-head");
  head.append(
    make("h2", "", `#${{event.sequence}} · ${{event.tool_name}}`),
    make("span", `badge ${{succeeded ? "success" : "failed"}}`, succeeded ? "Succeeded" : "Failed")
  );
  article.append(head);
  const durationRow = make("div", "duration");
  durationRow.append(make("span", "", duration === null ? "Duration unavailable" : `${{duration}} ms`));
  const track = make("div", "track");
  const bar = make("div", "bar");
  bar.style.width = duration === null ? "0%" : `${{Math.min(100, duration / maximum * 100)}}%`;
  track.append(bar);
  durationRow.append(track);
  article.append(durationRow);
  const inputDetails = make("details");
  inputDetails.append(make("summary", "", "Input"));
  inputDetails.append(make("pre", "", JSON.stringify(event.input, null, 2)));
  article.append(inputDetails);
  const resultDetails = make("details");
  resultDetails.append(make("summary", "", succeeded ? "Output" : "Error"));
  resultDetails.append(make("pre", "", JSON.stringify(succeeded ? outcome.output : outcome.error, null, 2)));
  article.append(resultDetails);
  document.getElementById("timeline").append(article);
}});
document.getElementById("theme-toggle").addEventListener("click", event => {{
  const dark = document.documentElement.dataset.theme !== "dark";
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  event.currentTarget.textContent = dark ? "Light theme" : "Dark theme";
}});
</script>
</body>
</html>"#
    ))
}

#[cfg(test)]
mod tests {
    use super::render_html;
    use crate::{LoopDetector, ToolError, ToolExecutionEvent, ToolOutcome};
    use serde_json::{Value, json};

    fn event(sequence: u64, outcome: ToolOutcome) -> ToolExecutionEvent {
        ToolExecutionEvent {
            schema_version: 1,
            trace_id: "viewer-trace".to_owned(),
            sequence,
            timestamp: "2026-12-17T12:00:00Z".to_owned(),
            tool_call_id: Some(format!("call-{sequence}")),
            tool_name: "test_tool".to_owned(),
            input: json!({"query": "example"}),
            duration_ms: Some(sequence * 100),
            outcome,
        }
    }

    fn viewer_data(html: &str) -> Value {
        let start = html
            .find("<script id=\"trace-data\" type=\"application/json\">")
            .unwrap()
            + "<script id=\"trace-data\" type=\"application/json\">".len();
        let end = html[start..].find("</script>").unwrap() + start;
        serde_json::from_str(&html[start..end]).unwrap()
    }

    fn reports(events: &[ToolExecutionEvent]) -> Vec<crate::LoopReport> {
        let mut detector = LoopDetector::default();
        events
            .iter()
            .filter_map(|event| detector.observe(event))
            .collect()
    }

    #[test]
    fn html_contains_success_failure_and_computed_summary() {
        let events = vec![
            event(
                1,
                ToolOutcome::Succeeded {
                    output: json!({"value": 7}),
                },
            ),
            event(
                2,
                ToolOutcome::Failed {
                    error: ToolError {
                        message: "invalid response".to_owned(),
                        code: Some("INVALID_RESPONSE".to_owned()),
                    },
                },
            ),
        ];

        let html = render_html(&events, &[]).unwrap();
        let data = viewer_data(&html);

        assert!(html.contains("AgentTrace"));
        assert_eq!(data["traceId"], "viewer-trace");
        assert_eq!(data["events"].as_array().unwrap().len(), 2);
        assert_eq!(data["succeeded"], 1);
        assert_eq!(data["failed"], 1);
        assert_eq!(data["averageDurationMs"], 150.0);
        assert_eq!(data["maxDurationMs"], 200);
        assert_eq!(data["loops"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn detected_loop_has_a_highlight_group() {
        let events = (3..=7)
            .map(|sequence| {
                let mut event = event(
                    sequence,
                    ToolOutcome::Failed {
                        error: ToolError {
                            message: "repeat".to_owned(),
                            code: None,
                        },
                    },
                );
                event.tool_name = "parse_response".to_owned();
                event
            })
            .collect::<Vec<_>>();
        let reports = reports(&events);

        let html = render_html(&events, &reports).unwrap();
        let data = viewer_data(&html);

        assert_eq!(reports.len(), 1);
        assert_eq!(data["loops"].as_array().unwrap().len(), 1);
        assert_eq!(data["loops"][0]["startIndex"], 0);
        assert_eq!(data["loops"][0]["endIndex"], 4);
        assert_eq!(data["loops"][0]["toolName"], "parse_response");
        assert_eq!(data["loops"][0]["repeatedCalls"], 5);
        assert_eq!(data["loops"][0]["firstSequence"], 3);
        assert_eq!(data["loops"][0]["lastSequence"], 7);
        assert_eq!(
            data["loops"][0]["message"],
            "Loop detected: parse_response called 5× with identical input (events #3–#7)."
        );
        assert!(html.contains(".event.in-loop"));
        assert!(html.contains("loopEvents.has(index)"));
    }

    #[test]
    fn banner_messages_describe_multiple_detected_loops() {
        let mut events = Vec::new();
        for sequence in 1..=4 {
            let mut matching = event(
                sequence,
                ToolOutcome::Succeeded {
                    output: Value::Null,
                },
            );
            matching.tool_name = "first_tool".to_owned();
            matching.input = json!({"value": "first"});
            events.push(matching);
        }

        let mut separator = event(
            5,
            ToolOutcome::Succeeded {
                output: Value::Null,
            },
        );
        separator.tool_name = "separator".to_owned();
        events.push(separator);

        for sequence in 6..=9 {
            let mut matching = event(
                sequence,
                ToolOutcome::Failed {
                    error: ToolError {
                        message: "failed".to_owned(),
                        code: None,
                    },
                },
            );
            matching.tool_name = "second_tool".to_owned();
            matching.input = json!({"value": "second"});
            events.push(matching);
        }

        let reports = reports(&events);
        let html = render_html(&events, &reports).unwrap();
        let loops = viewer_data(&html)["loops"].clone();

        assert_eq!(reports.len(), 2);
        assert_eq!(loops.as_array().unwrap().len(), 2);
        assert_eq!(
            loops[0]["message"],
            "Loop detected: first_tool called 4× with identical input (events #1–#4)."
        );
        assert_eq!(
            loops[1]["message"],
            "Loop detected: second_tool called 4× with identical input (events #6–#9)."
        );
        assert!(html.contains(
            "data.loops.forEach(loop => banner.append(make(\"p\", \"\", loop.message)))"
        ));
    }

    #[test]
    fn empty_trace_renders_with_empty_summary() {
        let html = render_html(&[], &[]).unwrap();
        let data = viewer_data(&html);

        assert_eq!(data["traceId"], "No trace");
        assert!(data["events"].as_array().unwrap().is_empty());
        assert_eq!(data["succeeded"], 0);
        assert_eq!(data["failed"], 0);
        assert!(data["averageDurationMs"].is_null());
        assert_eq!(data["maxDurationMs"], 0);
    }

    #[test]
    fn trace_input_cannot_escape_embedded_json_or_create_markup() {
        let mut malicious = event(
            1,
            ToolOutcome::Succeeded {
                output: Value::Null,
            },
        );
        malicious.input = json!("</script><script>alert(1)</script>");

        let html = render_html(&[malicious], &[]).unwrap();

        assert!(!html.contains("</script><script>alert(1)</script>"));
        assert!(
            html.contains("\\u003c/script\\u003e\\u003cscript\\u003ealert(1)\\u003c/script\\u003e")
        );
        assert!(html.contains(".textContent"));
        assert!(!html.contains("innerHTML"));
    }
}
