use std::collections::BTreeSet;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use goodwin_plugin::{HttpRequest, HttpResponse, Plugin, ToolCall, error::Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const FILE: &str = "facts.json";
const PER_SUBJECT: usize = 64;
const PAGE: usize = 4;

mod panel;

#[derive(Clone, Copy)]
enum Subject {
    User,
    Assistant,
}

impl Subject {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "user" => Some(Self::User),
            "assistant" => Some(Self::Assistant),
            _ => None,
        }
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 64
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fact {
    key: String,
    fact: String,
    topics: String,
}

fn argument<'a>(args: &'a Value, name: &str, max_bytes: usize) -> Option<&'a str> {
    args[name]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= max_bytes && !s.chars().any(char::is_control))
}

impl Fact {
    fn from_arguments(key: &str, args: &Value) -> Option<Self> {
        // These byte limits keep two full profiles below the host's 128 KiB
        // file limit even when every quotation mark needs JSON escaping.
        let fact = argument(args, "fact", 320)?;
        let topics = args["topics"].as_str()?.trim();
        if !topics.is_empty()
            && (topics.len() > 128
                || topics.chars().any(char::is_control)
                || !topics.chars().any(char::is_alphanumeric))
        {
            return None;
        }
        Some(Self {
            key: key.into(),
            fact: fact.into(),
            topics: topics.into(),
        })
    }
}

#[derive(Deserialize)]
struct Lookup {
    query: String,
    #[serde(default)]
    offset: usize,
}

#[derive(Clone, Default, Deserialize, Serialize)]
struct Facts {
    user: Vec<Fact>,
    assistant: Vec<Fact>,
}

impl Facts {
    fn profile(&self, subject: Subject) -> &[Fact] {
        match subject {
            Subject::User => &self.user,
            Subject::Assistant => &self.assistant,
        }
    }

    fn profile_mut(&mut self, subject: Subject) -> &mut Vec<Fact> {
        match subject {
            Subject::User => &mut self.user,
            Subject::Assistant => &mut self.assistant,
        }
    }
}

struct Memory {
    facts: Facts,
    #[cfg(not(target_arch = "wasm32"))]
    path: PathBuf,
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

fn recall(profile: &[Fact], query: &str, offset: usize) -> Value {
    let terms = words(query);
    let review = query.trim() == "*";
    let mut matches: Vec<_> = profile
        .iter()
        .rev()
        .filter_map(|fact| {
            let score = if review {
                1
            } else {
                let mut indexed = words(&fact.topics);
                indexed.extend(words(&fact.key));
                indexed.extend(words(&fact.fact));
                indexed.intersection(&terms).count()
            };
            (score > 0).then_some((score, fact))
        })
        .collect();
    matches.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    let mut result = json!({"facts": matches.iter().skip(offset).take(PAGE)
        .map(|(_, f)| json!({"key": f.key, "fact": f.fact})).collect::<Vec<_>>()});
    if offset.saturating_add(PAGE) < matches.len() {
        result["nextOffset"] = json!(offset + PAGE);
    }
    result
}

impl Memory {
    #[cfg(not(target_arch = "wasm32"))]
    fn open(path: PathBuf) -> Result<Self> {
        Ok(Self {
            facts: goodwin_plugin::read_json(&path)?,
            path,
        })
    }

    fn save(&self, facts: &Facts) -> Result<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return goodwin_plugin::save_json(&self.path, facts);
        #[cfg(target_arch = "wasm32")]
        {
            use goodwin_plugin::services::{Request, guest};
            guest::call(
                Request::Write {
                    path: FILE.into(),
                    replace: true,
                },
                &serde_json::to_vec(facts)?,
                &mut [],
            )?;
            Ok(())
        }
    }

    fn handle(&mut self, name: &str, args: Value) -> Result<Value> {
        let Some(subject) = args["subject"].as_str().and_then(Subject::parse) else {
            return Ok(json!({"error":"invalid_subject"}));
        };
        if name == "recall" {
            let Ok(lookup) = serde_json::from_value::<Lookup>(args) else {
                return Ok(json!({"error":"invalid_query"}));
            };
            if lookup.query.trim().is_empty() || lookup.query.len() > 192 {
                return Ok(json!({"error":"invalid_query"}));
            }
            return Ok(recall(
                self.facts.profile(subject),
                &lookup.query,
                lookup.offset,
            ));
        }
        let Some(key) = argument(&args, "key", 64).filter(|k| valid_key(k)) else {
            return Ok(json!({"error":"invalid_key"}));
        };
        let entry = match name {
            "remember" => {
                let Some(entry) = Fact::from_arguments(key, &args).filter(|f| !f.topics.is_empty())
                else {
                    return Ok(json!({"error":"invalid_fact"}));
                };
                Some(entry)
            }
            "forget" => None,
            _ => return Ok(json!({"error":"unknown_tool"})),
        };
        self.change(subject, key, entry)
    }

    fn change(&mut self, subject: Subject, key: &str, entry: Option<Fact>) -> Result<Value> {
        let mut draft = self.facts.clone();
        let profile = draft.profile_mut(subject);
        let existing = profile.iter().position(|entry| entry.key == key);
        let status = match entry {
            Some(entry) => {
                if let Some(i) = existing {
                    if profile[i] == entry {
                        return Ok(json!({"status":"saved"}));
                    }
                    profile.remove(i);
                } else if profile.len() >= PER_SUBJECT {
                    return Ok(json!({"error":"profile_full"}));
                }
                profile.push(entry);
                "saved"
            }
            None => {
                let Some(i) = existing else {
                    return Ok(json!({"status":"absent"}));
                };
                profile.remove(i);
                "forgotten"
            }
        };
        self.save(&draft)?;
        self.facts = draft;
        Ok(json!({"status":status}))
    }
}

impl Plugin for Memory {
    fn registration(&self) -> Value {
        serde_json::from_str(include_str!("tools.json")).expect("bundled memory tools")
    }

    fn supports_chat_tools(&self) -> bool {
        true
    }

    fn tool(&mut self, call: ToolCall) -> Result<Value> {
        self.handle(&call.name, call.arguments)
    }

    fn http(&mut self, request: HttpRequest) -> Result<HttpResponse> {
        self.panel(request)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> Result<()> {
    goodwin_plugin::run(Memory::open(goodwin_plugin::data_dir()?.join(FILE))?)
}

#[cfg(target_arch = "wasm32")]
fn open() -> Result<Memory> {
    use goodwin_plugin::services::{Request, guest};
    const LIMIT: usize = 128 * 1024;
    let data = guest::call_vec(
        Request::Read {
            path: FILE.into(),
            offset: 0,
            length: LIMIT,
            optional: true,
        },
        &[],
        LIMIT,
    )?;
    Ok(Memory {
        facts: if data.is_empty() {
            Facts::default()
        } else {
            serde_json::from_slice(&data)?
        },
    })
}

#[cfg(target_arch = "wasm32")]
goodwin_plugin::wasm_plugin!(Memory, open);
#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(test)]
mod tests;
