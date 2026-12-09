//! Exams and the report after them: how long an exam should take, how the answers add up per topic, and the small
//! generator that shuffles what an exam is written from.

use crate::content::Kind;
use crate::wire::TopicScore;

/// A small deterministic generator, so an exam is a function of its seed and the tests are exact.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    pub fn next_u64(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0.max(1);
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number in `0.0..1.0`.
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1_u64 << 24) as f32
    }
}

/// Shuffles `items` in place.
pub fn shuffle<T>(items: &mut [T], rng: &mut Rng) {
    for i in (1..items.len()).rev() {
        let j = (rng.next_u64() % (i as u64 + 1)) as usize;
        items.swap(i, j);
    }
}

/// Seconds a question is worth in a time limit.
#[must_use]
pub const fn seconds_for(kind: Kind) -> u32 {
    match kind {
        Kind::TrueFalse => 30,
        Kind::Choice => 60,
        Kind::Short => 150,
    }
}

/// Minutes a set of questions should take, rounded up to five.
#[must_use]
pub fn suggested_minutes(kinds: &[Kind]) -> u32 {
    let seconds: u32 = kinds.iter().map(|k| seconds_for(*k)).sum();
    (seconds.div_ceil(60)).div_ceil(5).max(1) * 5
}

/// How each topic went, worst first. A blank topic is called `General`; `answers` is `(topic, correct)` for each question
/// that has a mark.
#[must_use]
pub fn topic_scores(answers: &[(String, bool)]) -> Vec<TopicScore> {
    let mut out: Vec<TopicScore> = Vec::new();
    for (topic, right) in answers {
        let topic = if topic.trim().is_empty() {
            "General"
        } else {
            topic.trim()
        };
        let at = out.iter().position(|t| t.topic.eq_ignore_ascii_case(topic));
        let entry = if let Some(i) = at {
            &mut out[i]
        } else {
            out.push(TopicScore {
                topic: topic.to_string(),
                ..TopicScore::default()
            });
            out.last_mut().expect("just pushed")
        };
        entry.asked += 1;
        entry.correct += u32::from(*right);
    }
    out.sort_by(|a, b| {
        a.percent()
            .cmp(&b.percent())
            .then(b.asked.cmp(&a.asked))
            .then(a.topic.cmp(&b.topic))
    });
    out
}

/// The topics worth more of the next exam: under 70 percent right, from at least two answers.
#[must_use]
pub fn weak(scores: &[TopicScore]) -> Vec<String> {
    scores
        .iter()
        .filter(|t| t.asked >= 2 && t.percent() < 70)
        .map(|t| t.topic.to_lowercase())
        .collect()
}

/// Percent of `correct` in `total`, 0 for an empty one.
#[must_use]
pub const fn percent(correct: u32, total: u32) -> u32 {
    match (correct * 100).checked_div(total) {
        Some(p) => p,
        None => 0,
    }
}
