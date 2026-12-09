//! A model that writes study materials from the excerpts it is shown, without a network: it reads the numbered excerpts out
//! of the prompt and writes items that are backed by them, the way a good model would. What it was asked is kept, so tests
//! can look.

use std::sync::Mutex;

use folio_core::text::words;
use forge_docs::llm::Model;
use quench_core::async_trait;
use quench_serde::{Value, json};

#[derive(Default)]
pub struct Fake {
    /// `(schema_name, user prompt)` of every structured call.
    pub asked: Mutex<Vec<(String, String)>>,
    /// Answer with this text when asked to chat.
    pub reply: Mutex<String>,
    /// Do not have an embedding model.
    pub no_embeddings: bool,
    /// Write the first answer to a call of this schema as garbage, to see the repair.
    pub garble_once: Mutex<Option<String>>,
    /// Write every answer to a call of this schema as garbage, so it cannot be repaired.
    pub garble_always: Mutex<Option<String>>,
    /// Write every second flashcard with an answer the excerpt only half backs, which the check then rejects.
    pub weak_cards: Mutex<bool>,
}

/// The numbered excerpts of a prompt: `[n] (locator) text`, up to the blank lines before the instructions.
fn excerpts(prompt: &str) -> Vec<String> {
    let body = prompt.split("\n\n\n").next().unwrap_or(prompt);
    let mut out: Vec<String> = Vec::new();
    for line in body.lines() {
        let numbered = line
            .strip_prefix('[')
            .and_then(|r| r.split_once(']'))
            .filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if let Some((_, rest)) = numbered {
            let rest = rest.trim();
            let rest = rest
                .strip_prefix('(')
                .and_then(|t| t.split_once(')'))
                .map_or(rest, |(_, t)| t.trim());
            out.push(rest.to_string());
        } else if let Some(last) = out.last_mut() {
            last.push('\n');
            last.push_str(line);
        }
    }
    out
}

fn sentences(text: &str) -> Vec<String> {
    text.split_terminator(['.', '\n'])
        .map(str::trim)
        .filter(|s| s.split_whitespace().count() >= 4)
        .map(str::to_string)
        .collect()
}

fn head(sentence: &str) -> String {
    sentence
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The count a prompt asks for: the number before the noun (`Write 5 flashcards`, `up to 4 key terms`).
fn count_in(prompt: &str, noun: &str) -> usize {
    let at = prompt.find(noun).unwrap_or(0);
    prompt[..at]
        .split_whitespace()
        .last()
        .and_then(|w| w.parse().ok())
        .unwrap_or(3)
}

#[async_trait]
impl Model for Fake {
    async fn json(
        &self,
        _system: &str,
        user: &str,
        schema_name: &str,
        _schema: Value,
        _max: u32,
    ) -> Result<String, String> {
        self.asked
            .lock()
            .unwrap()
            .push((schema_name.to_string(), user.to_string()));
        if self.garble_always.lock().unwrap().as_deref() == Some(schema_name) {
            return Ok("Sorry, I will not do that".to_string());
        }
        if self
            .garble_once
            .lock()
            .unwrap()
            .take_if(|s| s == schema_name)
            .is_some()
        {
            return Ok("Sorry, I will not do that".to_string());
        }
        let ex = excerpts(user);
        // A long document's summary is written from points, not excerpts: they stand in for the excerpts.
        let ex = if ex.is_empty() {
            let points: Vec<String> = user
                .lines()
                .filter_map(|l| l.strip_prefix("- "))
                .map(str::to_string)
                .collect();
            if points.is_empty() {
                ex
            } else {
                vec![points.join(" ")]
            }
        } else {
            ex
        };
        let all: Vec<(usize, String)> = ex
            .iter()
            .enumerate()
            .flat_map(|(i, t)| sentences(t).into_iter().map(move |s| (i + 1, s)))
            .collect();
        let pick = |n: usize| all.iter().take(n.max(1)).cloned().collect::<Vec<_>>();
        let text = match schema_name {
            "flashcards" => {
                let weak = *self.weak_cards.lock().unwrap();
                let cards: Vec<Value> = pick(count_in(user, "flashcards"))
                    .iter()
                    .enumerate()
                    .map(|(i, (r, s))| {
                        let back = if weak && i % 2 == 0 {
                            let half: Vec<&str> = s.split_whitespace().take(5).collect();
                            format!("{} zzzx yyyx wwwx vvvx uuux", half.join(" "))
                        } else {
                            s.clone()
                        };
                        json!({ "front": format!("Explain: {}", head(s)), "back": back, "ref": r })
                    })
                    .collect();
                json!({ "cards": cards })
            }
            "terms" => {
                let terms: Vec<Value> = pick(count_in(user, "key terms"))
                    .iter()
                    .map(|(r, s)| json!({ "term": head(s), "definition": s, "ref": r }))
                    .collect();
                json!({ "terms": terms })
            }
            "questions" => {
                let n = count_in(user, "quiz questions");
                let questions: Vec<Value> = pick(n)
                    .iter()
                    .enumerate()
                    .map(|(i, (r, s))| match i % 3 {
                        0 => json!({ "kind": "choice", "question": format!("Which statement is in the text about {}?", head(s)),
                            "choices": [s, "Something the text never says", "Another unrelated claim", "A fourth invention"],
                            "answer": 0, "explanation": s, "topic": if i % 2 == 0 { "Cells" } else { "Energy" }, "ref": r }),
                        1 => json!({ "kind": "true_false", "question": format!("The text says: {s}."), "choices": [],
                            "answer": true, "explanation": s, "topic": "Cells", "ref": r }),
                        _ => json!({ "kind": "short", "question": format!("What does the text say about {}?", head(s)), "choices": [],
                            "answer": s, "explanation": "", "topic": "Energy", "ref": r }),
                    })
                    .collect();
                json!({ "questions": questions })
            }
            "condense" => {
                json!({ "points": all.iter().take(4).map(|(_, s)| s.clone()).collect::<Vec<_>>() })
            }
            "summary" => {
                json!({ "overview": "A summary of the document. It has a few sentences.", "points": all.iter().take(3).map(|(_, s)| s.clone()).collect::<Vec<_>>() })
            }
            "notes" => {
                json!({ "sections": [{ "heading": "Main ideas", "points": all.iter().take(3).map(|(_, s)| s.clone()).collect::<Vec<_>>() }] })
            }
            "mindmap" => json!({ "title": "Cells", "children": [
                { "label": "Organelles", "children": [{ "label": "Mitochondria" }, { "label": "Ribosomes" }] },
                { "label": "Energy", "children": [{ "label": "ATP" }] } ] }),
            "kit" => {
                let part = |kind: &str, n: usize| -> Vec<Value> {
                    pick(n)
                        .iter()
                        .enumerate()
                        .map(|(i, (r, s))| match kind {
                            "cards" => json!({ "front": format!("Explain: {}", head(s)), "back": s, "ref": r }),
                            "terms" => json!({ "term": head(s), "definition": s, "ref": r }),
                            _ if i % 2 == 0 => json!({ "kind": "choice", "question": format!("Which statement is in the text about {}?", head(s)),
                                "choices": [s, "Something the text never says", "Another unrelated claim", "A fourth invention"],
                                "answer": 0, "explanation": s, "topic": "Topic", "ref": r }),
                            _ => json!({ "kind": "true_false", "question": format!("The text says: {s}."), "choices": [],
                                "answer": true, "explanation": s, "topic": "Topic", "ref": r }),
                        })
                        .collect()
                };
                json!({
                    "points": all.iter().take(4).map(|(_, s)| s.clone()).collect::<Vec<_>>(),
                    "cards": part("cards", 3), "terms": part("terms", 2), "questions": part("questions", 2),
                })
            }
            "verify" => {
                // A claim with an invented word is not supported.
                let verdicts: Vec<bool> = user
                    .lines()
                    .filter(|l| l.contains("(from excerpt ["))
                    .map(|l| !l.contains("zzzx"))
                    .collect();
                json!({ "supported": verdicts })
            }
            "mark" => {
                // Right when the student's words mostly are the reference's.
                let line = |label: &str| {
                    user.lines()
                        .find_map(|l| l.strip_prefix(label))
                        .unwrap_or_default()
                        .to_string()
                };
                let (reference, given) = (line("Reference answer: "), line("Student's answer: "));
                let wanted = words(&reference);
                let hits = words(&given).iter().filter(|w| wanted.contains(w)).count();
                if hits * 2 >= wanted.len().max(1) {
                    json!({ "verdict": "correct", "feedback": "That is what the text says." })
                } else {
                    json!({ "verdict": "wrong", "feedback": "The text says something else." })
                }
            }
            "standalone" => json!({ "question": "What do mitochondria produce?" }),
            other => return Err(format!("the fake does not know {other}")),
        };
        Ok(text.to_string())
    }

    async fn chat(
        &self,
        _system: &str,
        turns: &[(String, String)],
        _max: u32,
    ) -> Result<String, String> {
        self.asked.lock().unwrap().push((
            "chat".to_string(),
            turns.last().map(|t| t.1.clone()).unwrap_or_default(),
        ));
        let reply = self.reply.lock().unwrap().clone();
        Ok(if reply.is_empty() {
            "Mitochondria produce ATP [1].".to_string()
        } else {
            reply
        })
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, String> {
        if self.no_embeddings {
            return Err("no embedding model".to_string());
        }
        // A bag of hashed words: texts that share words are near each other.
        Ok(texts
            .iter()
            .map(|t| {
                let mut v = vec![0.0_f32; 1024];
                for w in words(t) {
                    let h = w.bytes().fold(5381_usize, |h, b| {
                        h.wrapping_mul(33).wrapping_add(usize::from(b))
                    });
                    v[h % 1024] += 1.0;
                }
                v
            })
            .collect())
    }

    async fn look(&self, _prompt: &str, image: &str, _max: u32) -> Result<String, String> {
        Ok(format!(
            "Text seen in a picture of {} bytes. Mitochondria produce energy for the cell.",
            image.len()
        ))
    }

    async fn name(&self) -> String {
        "fake-model".to_string()
    }
}
