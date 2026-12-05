# pulley-wire
What a pulley agent tells Gantry about its device.

## What it is
`pulley-wire` holds the report a `pulley` agent sends to Gantry's Pulley section: the agent (host, OS, version, when it started), why it last could not reach Gantry, its configuration files and the state of every job. It also holds the agent API's paths and timings, so the agent and the service cannot disagree about them. No I/O; it builds for the browser.

## Use cases
- Build a report on a device (`pulley`).
- Store and show one (Gantry's service and page).

## Example
```rust
use pulley_wire::{Agent, Report};

let report = Report {
    agent: Agent { hostname: "nas".into(), ..Agent::default() },
    ..Report::default()
};
let json = quench_serde::json::to_string(&report);
```

## Documentation
Full documentation: [libs/pulley-wire](../../docs/libs/pulley-wire/index.md)
