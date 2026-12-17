# AgentTrace

**A local-first Rust tool for recording AI agent tool calls, detecting repeated calls, and generating HTML trace reports.**

AgentTrace records structured tool execution events in local JSONL files, detects consecutive repeated calls, and generates self-contained HTML reports for inspection.

## Features

- **Structured tool execution events:** Records trace and call IDs, sequence numbers, timestamps, tool names, inputs, durations, and successful outputs or errors.
- **Local JSONL trace storage:** Stores each event as a line in a local JSON Lines file.
- **Consecutive repeated-call detection:** Flags runs of four or more consecutive events with the same trace ID, tool name, and input. Both successful and failed calls count.
- **Self-contained HTML viewer:** Generates a report with summary statistics, an ordered timeline, duration bars, expandable input/output/error details, a light/dark theme toggle, and loop banners and highlighting.
- **Safe trace rendering:** Treats trace values as untrusted data and displays HTML-like values as text rather than markup.
- **No external services:** Trace storage and report generation run locally.

## Quickstart

```bash
cargo run --example demo_agent
cargo run -- view traces/demo.jsonl -o report.html
open report.html
```

The demo creates `traces/demo.jsonl` by simulating successful and failed tool executions. The generated HTML report is self-contained and can be opened locally in a browser.

## How loop detection works

AgentTrace tracks events in order. It reports a loop when four or more consecutive events share the same trace ID, tool name, and input. Outcome does not affect matching, so failed executions count too. A changed trace ID, tool name, or input starts a new run.

The current detector is intentionally simple: it identifies repeated patterns, not every possible form of agent looping.

## HTML viewer

![AgentTrace overview](screenshots/agenttrace-overview.png)

![Expanded event details](screenshots/agenttrace-event-details.png)

## Project status

The included demo deterministically simulates tool executions without sleeping or making network requests. Live-agent framework instrumentation is not yet implemented.

## Built with

- Rust
- Serde
- serde_json

## License

MIT