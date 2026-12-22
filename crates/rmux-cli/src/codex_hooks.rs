//! Read-only previews for user-managed Codex hooks.json files.
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::{collections::HashSet, ffi::OsString, fmt, io::Read};

const LIMIT: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Check,
    Merge,
    Remove,
}

pub(super) fn run(args: &[OsString]) -> Result<i32, String> {
    let usage = args.first().is_some_and(|a| a == "--usage");
    let args = if usage { &args[1..] } else { args };
    let expected = super::agent_hooks::codex_hooks(usage)?;
    if args.is_empty() {
        println!("{expected:#}");
        return Ok(0);
    }
    let usage =
        "usage: rmuxctl codex-hooks [--usage] [--check FILE | --merge FILE | --remove FILE]";
    let [flag, path] = args else {
        return Err(usage.into());
    };
    let mode = match flag.to_str() {
        Some("--check") => Mode::Check,
        Some("--merge") => Mode::Merge,
        Some("--remove") => Mode::Remove,
        _ => return Err(usage.into()),
    };
    let input = if path == "-" {
        read_config(std::io::stdin().lock())?
    } else {
        if !std::path::Path::new(path).is_file() {
            return Err("expected an existing hooks.json file or - for stdin".into());
        }
        read_config(std::fs::File::open(path).map_err(|e| e.to_string())?)?
    };
    let (code, output) = preview(input, &expected, mode)?;
    println!("{output:#}");
    Ok(code)
}

fn read_config(input: impl Read) -> Result<Value, String> {
    let mut bytes = Vec::new();
    input
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("hooks file exceeds 1 MiB".into());
    }
    // Value alone silently drops earlier duplicate keys. Refuse ambiguous
    // configurations before projecting or comparing any hook definition.
    serde_json::from_slice::<Unique>(&bytes).map_err(|e| {
        format!(
            "Invalid hooks JSON at line {}, column {}. Use unique keys and integer numbers.",
            e.line(),
            e.column()
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid hooks JSON".into())
}

struct Unique;
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Self)
    }
}
impl<'de> Visitor<'de> for Unique {
    type Value = Self;
    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unique JSON fields")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self, M::Error> {
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            if !keys.insert(key) {
                return Err(serde::de::Error::custom("duplicate key"));
            }
            map.next_value::<Unique>()?;
        }
        Ok(self)
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self, S::Error> {
        while seq.next_element::<Unique>()?.is_some() {}
        Ok(self)
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_str<E>(self, _: &str) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_unit<E>(self) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self, E> {
        Ok(self)
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self, E> {
        Ok(self)
    }
}

fn preview(mut input: Value, expected: &Value, mode: Mode) -> Result<(i32, Value), String> {
    let root = input
        .as_object_mut()
        .ok_or("expected an object at the root of hooks.json")?;
    if mode == Mode::Remove && !root.contains_key("hooks") {
        return Ok((0, input));
    }
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("expected hooks to be an object")?;
    let mut missing = Vec::new();
    let mut conflicts = Vec::new();
    let mut present = Vec::new();
    for (event, template) in expected["hooks"].as_object().unwrap() {
        if mode == Mode::Remove && !hooks.contains_key(event) {
            continue;
        }
        let entries = hooks
            .entry(event)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("expected an array for {event}"))?;
        let group = &template[0];
        if mode == Mode::Remove {
            let before = entries.len();
            entries.retain(|candidate| candidate != group);
            if before > 0 && entries.is_empty() {
                hooks.remove(event);
            }
            continue;
        }
        let mut count = 0;
        let mut customized = false;
        for candidate in entries.iter() {
            if candidate == group {
                count += 1;
                continue;
            }
            let commands = candidate["hooks"]
                .as_array()
                .ok_or_else(|| format!("expected a hooks array for {event}"))?;
            customized |= commands.iter().any(|hook| {
                hook["command"].as_str().is_some_and(|text| {
                    text.split_whitespace()
                        .any(|part| matches!(part, "codex-hook" | "codex-usage"))
                })
            });
        }
        if customized || count > 1 {
            conflicts.push(event);
        } else if count == 1 {
            present.push(event);
        } else {
            missing.push(event);
            if mode == Mode::Merge {
                entries.push(group.clone());
            }
        }
    }
    if mode == Mode::Check {
        let code = i32::from(!missing.is_empty() || !conflicts.is_empty());
        return Ok((
            code,
            json!({"present":present,"missing":missing,"conflicts":conflicts}),
        ));
    }
    if !conflicts.is_empty() {
        return Err("Duplicate or customized codex-hook entries. Run --check and review conflicting events before merging.".into());
    }
    Ok((0, input))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn template() -> Value {
        json!({"hooks":{"Stop":[{"hooks":[{"command":"'/tmp/rmuxctl' codex-hook","type":"command","timeout":2}]}]}})
    }

    #[test]
    fn merge_and_removal_only_change_generated_groups() {
        let original = json!({"description":"mine","hooks":{"Stop":[{"hooks":[{"command":"other","type":"command"}]}],"Future":[true]}});
        let (_, merged) = preview(original.clone(), &template(), Mode::Merge).unwrap();
        assert_eq!(merged["hooks"]["Stop"][0], original["hooks"]["Stop"][0]);
        assert_eq!(
            preview(merged.clone(), &template(), Mode::Merge).unwrap().1,
            merged
        );
        assert_eq!(
            preview(merged.clone(), &template(), Mode::Check).unwrap().0,
            0
        );
        assert_eq!(
            preview(merged, &template(), Mode::Remove).unwrap().1,
            original
        );
    }

    #[test]
    fn customized_or_duplicate_hooks_require_review_without_leaking_commands() {
        for customized in [true, false] {
            let mut input = template();
            if customized {
                input["hooks"]["Stop"][0]["hooks"][0]["command"] =
                    json!("'/private/location' codex-hook");
            } else {
                input["hooks"]["Stop"]
                    .as_array_mut()
                    .unwrap()
                    .push(template()["hooks"]["Stop"][0].clone());
            }
            let (code, check) = preview(input.clone(), &template(), Mode::Check).unwrap();
            assert_eq!(code, 1);
            assert_eq!(check["conflicts"], json!(["Stop"]));
            assert!(!check.to_string().contains("private"));
            assert!(preview(input.clone(), &template(), Mode::Merge).is_err());
            if customized {
                assert_eq!(
                    preview(input.clone(), &template(), Mode::Remove).unwrap().1,
                    input
                );
            }
        }
    }

    #[test]
    fn reject_lossy_or_ambiguous_input() {
        for text in [
            r#"{"hooks":{"Stop":[],"St\u006fp":[]}}"#,
            r#"{"nested":[{"command":"one","command":"two"}]}"#,
            r#"{"id":12345678901234567890123456}"#,
            "invalid",
        ] {
            assert!(read_config(text.as_bytes()).is_err());
        }
        assert!(read_config(std::io::repeat(b' ')).is_err());
        assert!(preview(json!({"hooks":{"Stop":{}}}), &template(), Mode::Merge).is_err());
    }
}
