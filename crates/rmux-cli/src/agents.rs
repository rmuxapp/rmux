//! A read-only view of the current program reports, including non-Claude tools.
use super::{Request, follow};
use serde_json::{Value, json};
use std::io::{ErrorKind, Write};

#[derive(Clone, Copy)]
pub(super) struct Output {
    pub text: bool,
    pub names: bool,
}

// Labels can come from any terminal program. Keep each on one line and
// prevent terminal escapes or bidirectional overrides from obscuring IDs.
fn label(text: &str) -> String {
    let mut chars = text.chars().map(|c| {
        if c.is_control()
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' |
            '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        {
            ' '
        } else {
            c
        }
    });
    let mut label: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        label.push('…');
    }
    label
}

impl Output {
    pub fn write(self, reply: &Value, output: &mut impl Write) -> std::io::Result<()> {
        if !self.text {
            writeln!(output, "{reply}")?;
        } else if let Some(error) = reply.get("error") {
            writeln!(
                output,
                "Agent list unavailable · {}",
                label(error["message"].as_str().unwrap_or("RPC error"))
            )?;
        } else {
            let result = &reply["result"];
            if !result["gap"].is_null() {
                writeln!(output, "Event gap · Refreshed from current reports")?;
            }
            let rows = result["agents"].as_array().expect("validated list");
            let width = rows
                .iter()
                .filter_map(|r| r["surface_id"].as_str())
                .map(str::len)
                .max()
                .unwrap_or(0)
                .clamp(8, 48);
            if rows.is_empty() {
                writeln!(output, "No matching agents")?;
            } else {
                writeln!(output, "{:<width$} STATUS     APP · LOCATION", "SURFACE")?;
            }
            for row in rows {
                let state = match (row["state"].as_str(), row["kind"].as_str()) {
                    (Some("blocked"), Some("permission")) => "approval",
                    (Some("blocked"), Some("question")) => "question",
                    (Some("blocked"), Some("auth")) => "auth",
                    (Some(state), _) => state,
                    _ => unreachable!("validated state"),
                };
                let id = label(row["surface_id"].as_str().unwrap());
                let app = row["app"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Program");
                write!(output, "{id:<width$} {state:<11}{}", label(app))?;
                if let Some(percent) = row["progress"].as_u64() {
                    write!(output, " {percent}%")?;
                }
                if let Some(count) = row["count"].as_u64().filter(|n| *n > 1) {
                    write!(output, " +{}", count - 1)?;
                }
                let workspace = row["workspace_id"].as_str().unwrap_or("?");
                write!(output, " · ws {}", label(workspace))?;
                if self.names {
                    for key in ["workspace_name", "tab_name"] {
                        if let Some(name) = row[key].as_str() {
                            write!(output, " · {}", label(name))?;
                        }
                    }
                }
                writeln!(output)?;
            }
        }
        output.flush()
    }
}

pub(super) fn watch(
    snapshot: Request,
    output: &mut impl Write,
    mut exchange: impl FnMut(Request) -> Result<Value, String>,
) -> Result<i32, String> {
    // Take the first checkpoint before listing so a change during the list
    // is covered by the next read. Workspace filters apply only to the list:
    // surface events have no workspace ID and moves can cross the filter.
    let mut wire = json!({"jsonrpc":"2.0","id":1,"method":"events.read","params":{
        "wait_ms":0, "kinds":[
            "surface.created", "surface.closed", "surface.exited",
            "surface.status_changed", "surface.focus_changed",
            "surface.location_invalidated", "workspace.location_invalidated", "workspace.renamed"
        ]
    }});
    let format = snapshot.agent_output.ok_or("expected agent list request")?;
    if format.names {
        wire["params"]["kinds"]
            .as_array_mut()
            .unwrap()
            .push(json!("surface.title_changed"));
    }
    let mut previous = None;
    loop {
        let mut events = snapshot.clone();
        events.body = serde_json::to_vec(&wire).map_err(|e| e.to_string())?;
        events.body.push(b'\n');
        let batch = exchange(events)?;
        let reply = if batch.get("error").is_some() {
            batch
        } else {
            let cursor = follow::batch_cursor(&batch)?;
            let result = &batch["result"];
            wire["params"]["after"] = json!(cursor);
            wire["params"]["wait_ms"] = json!(3000);
            let gap = !result["gap"].is_null();
            if previous.is_some() && !gap && result["events"].as_array().unwrap().is_empty() {
                continue;
            }
            let mut reply = exchange(snapshot.clone())?;
            validate(&reply)?;
            if !gap && previous.as_ref() == Some(&reply) {
                continue;
            }
            if gap && reply.get("error").is_none() {
                reply["result"]["gap"] = result["gap"].clone();
            }
            reply
        };
        if let Err(error) = format.write(&reply, output) {
            if error.kind() == ErrorKind::BrokenPipe {
                return Ok(0);
            }
            return Err(format!("agent output: {error}"));
        }
        if reply.get("error").is_some() {
            return Ok(1);
        }
        let mut clean = reply;
        clean["result"].as_object_mut().unwrap().remove("gap");
        previous = Some(clean);
    }
}

pub(super) fn validate(reply: &Value) -> Result<(), String> {
    if reply.get("error").is_some() {
        return Ok(());
    }
    let rows = reply["result"]["agents"]
        .as_array()
        .ok_or("missing agent list")?;
    for row in rows {
        if !row["surface_id"].is_string()
            || !matches!(
                row["state"].as_str(),
                Some("blocked" | "error" | "done" | "working" | "idle")
            )
        {
            return Err("invalid agent report".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    #[test]
    fn watch_checkpoints_before_listing_and_reconciles_gaps() {
        let request = parse(
            [
                "--socket",
                "x",
                "list-agents",
                "--attention",
                "--follow",
                "--workspace",
                "42",
            ]
            .map(Into::into),
            None,
        )
        .unwrap()
        .unwrap();
        assert!(request.follow);
        let mut output = Vec::new();
        let mut calls = 0;
        let mut cursor = Value::Null;
        let code = watch(request, &mut output, |request| {
            let wire: Value = serde_json::from_slice(&request.body).unwrap();
            let params = &wire["params"];
            calls += 1;
            match calls {
                2 | 5 | 7 | 9 => {
                    assert_eq!(wire["method"],"agent.list");
                    assert_eq!(params, &json!({"workspace_id":"42","attention":true}));
                    let agents = if calls < 7 { json!([{"surface_id":"1","state":"blocked"}]) } else { json!([]) };
                    Ok(json!({"result":{"agents":agents}}))
                }
                1 | 3 | 4 | 6 | 8 | 10 => {
                    assert_eq!(wire["method"],"events.read");
                    assert_eq!(params["after"],cursor);
                    assert_eq!(params["wait_ms"],if calls == 1 {0} else {3000});
                    assert!(params.get("workspace_id").is_none());
                    let kinds = params["kinds"].as_array().unwrap();
                    for kind in kinds {
                        assert!(rmux_protocol::EVENT_KINDS.contains(&kind.as_str().unwrap()));
                    }
                    assert!(kinds.contains(&json!("surface.location_invalidated")));
                    if calls == 10 { return Ok(json!({"error":{"code":-32000}})); }
                    cursor = json!(format!("checkpoint:{calls}"));
                    let events = match calls {
                        4 => json!([{"kind":"surface.location_invalidated"}]),
                        6 => json!([{"kind":"surface.status_changed"}]),
                        _ => json!([]),
                    };
                    Ok(json!({"result":{"cursor":cursor,"events":events,"has_more":false,"gap":if calls == 8 {Some("restart")} else {None}}}))
                }
                _ => panic!("unexpected retry"),
            }
        }).unwrap();
        assert_eq!(code, 1);
        let lines = String::from_utf8(output).unwrap();
        let replies: Vec<Value> = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(replies.len(), 4);
        assert_eq!(replies[0]["result"]["agents"][0]["surface_id"], "1");
        assert_eq!(replies[1]["result"]["agents"], json!([]));
        assert_eq!(replies[2]["result"]["gap"], "restart");
        assert_eq!(replies[3]["error"]["code"], -32000);
    }

    #[test]
    fn forwards_only_agent_filters() {
        let request = parse(
            [
                "--socket",
                "/tmp/example",
                "list-agents",
                "--workspace",
                "7",
                "--attention",
                "--window",
                "4",
                "--names",
                "--text",
            ]
            .map(Into::into),
            None,
        )
        .unwrap()
        .unwrap();
        let wire: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(wire["method"], "agent.list");
        assert_eq!(
            wire["params"],
            json!({"workspace_id":"7","window_id":"4","attention":true,"include_names":true})
        );
        assert!(request.agent_output.unwrap().text);
        assert!(
            parse(
                ["--socket", "x", "list-agents", "--attention", "--attention"].map(Into::into),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn compact_rows_are_single_line_and_names_are_opt_in() {
        let reply = json!({"result":{"agents":[{
            "surface_id":"42949672977", "state":"blocked", "kind":"question", "workspace_id":"7",
            "workspace_name":"Deploy\nprod", "tab_name":"Review 世界", "app":"App\u{1b}]52\u{7}\u{202e}",
            "progress":30,"count":3
        }],"gap":"restart"}});
        for names in [false, true] {
            let mut output = Vec::new();
            Output { text: true, names }
                .write(&reply, &mut output)
                .unwrap();
            let text = String::from_utf8(output).unwrap();
            assert_eq!(text.lines().count(), 3);
            assert!(text.contains("Event gap"));
            assert!(text.contains("42949672977 question"));
            assert!(text.contains("30% +2 · ws 7"));
            assert_eq!(text.contains("Deploy prod · Review 世界"), names);
            assert!(!text.contains(['\u{1b}', '\u{7}', '\u{202e}']));
        }
    }

    #[test]
    fn text_follow_reports_empty_queues_and_errors() {
        let request = parse(
            [
                "--socket",
                "x",
                "list-agents",
                "--text",
                "--follow",
                "--names",
            ]
            .map(Into::into),
            None,
        )
        .unwrap()
        .unwrap();
        let mut output = Vec::new();
        let mut calls = 0;
        let code = watch(request, &mut output, |request| {
            calls += 1;
            let wire: Value = serde_json::from_slice(&request.body).unwrap();
            match calls {
                1 => {
                    assert!(
                        wire["params"]["kinds"]
                            .as_array()
                            .unwrap()
                            .contains(&json!("surface.title_changed"))
                    );
                    Ok(json!({"result":{"cursor":"c:1","events":[],"has_more":false,"gap":null}}))
                }
                2 => Ok(json!({"result":{"agents":[]}})),
                3 => Ok(json!({"error":{"message":"Gone\naway"}})),
                _ => panic!("unexpected retry"),
            }
        })
        .unwrap();
        assert_eq!(code, 1);
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "No matching agents\nAgent list unavailable · Gone away\n"
        );
    }

    #[test]
    fn rejects_incompatible_snapshots() {
        assert!(validate(&json!({"result":{"surfaces":[]}})).is_err());
        assert!(validate(&json!({"result":{"agents":[{}]}})).is_err());
        assert!(validate(&json!({"result":{"agents":[]}})).is_ok());
        assert!(validate(&json!({"error":{"code":-32601}})).is_ok());
    }
}
