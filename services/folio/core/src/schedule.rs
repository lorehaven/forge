//! The review schedule of a flashcard: how long until it is shown again, from how well it was remembered. The SM-2 scheme
//! with four grades: a card gets an ease (how fast its interval grows) that follows how the person does with it.

/// How a card was remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grade {
    /// Forgotten: back to the start.
    Again,
    /// Remembered with effort.
    Hard,
    /// Remembered.
    Good,
    /// Remembered at once.
    Easy,
}

impl Grade {
    /// 0 to 3, as it is stored and sent.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::Again => 0,
            Self::Hard => 1,
            Self::Good => 2,
            Self::Easy => 3,
        }
    }

    /// The grade of a stored or sent number, if it is one.
    #[must_use]
    pub const fn of(n: u8) -> Option<Self> {
        match n {
            0 => Some(Self::Again),
            1 => Some(Self::Hard),
            2 => Some(Self::Good),
            3 => Some(Self::Easy),
            _ => None,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Again => "Again",
            Self::Hard => "Hard",
            Self::Good => "Good",
            Self::Easy => "Easy",
        }
    }
}

/// What the schedule remembers about a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    /// How fast the interval grows; never under [`MIN_EASE`].
    pub ease: f32,
    /// Days until the next review; 0 means "again in this session".
    pub interval: u32,
    /// Reviews in a row that were remembered.
    pub reps: u32,
    /// Times the card was forgotten.
    pub lapses: u32,
}

pub const MIN_EASE: f32 = 1.3;
pub const START_EASE: f32 = 2.5;
/// No card waits longer than this for its next review.
pub const MAX_INTERVAL: u32 = 365;

impl State {
    /// A card nobody has reviewed yet.
    #[must_use]
    pub const fn new_card() -> Self {
        Self {
            ease: START_EASE,
            interval: 0,
            reps: 0,
            lapses: 0,
        }
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new_card()
    }
}

/// The state after `grade`.
#[must_use]
pub fn review(state: State, grade: Grade) -> State {
    let mut next = state;
    match grade {
        Grade::Again => {
            next.reps = 0;
            next.lapses += 1;
            next.interval = 0;
            next.ease = (state.ease - 0.2).max(MIN_EASE);
        }
        Grade::Hard => {
            next.reps = state.reps + 1;
            next.interval = grow(state, 1.2).max(1);
            next.ease = (state.ease - 0.15).max(MIN_EASE);
        }
        Grade::Good => {
            next.reps = state.reps + 1;
            next.interval = match state.reps {
                0 => 1,
                1 => 3,
                _ => grow(state, state.ease),
            };
        }
        Grade::Easy => {
            next.reps = state.reps + 1;
            next.interval = match state.reps {
                0 => 3,
                1 => 6,
                _ => grow(state, state.ease * 1.3),
            };
            next.ease = state.ease + 0.15;
        }
    }
    next.interval = next.interval.min(MAX_INTERVAL);
    next
}

fn grow(state: State, factor: f32) -> u32 {
    let base = state.interval.max(1) as f32;
    (base * factor).round() as u32
}

/// What a grade would give, for the label on its button: `10 min`, `1 d`, `3 d`, `1 mo`.
#[must_use]
pub fn preview(state: State, grade: Grade) -> String {
    let days = review(state, grade).interval;
    match days {
        0 => "10 min".to_string(),
        1..=29 => format!("{days} d"),
        30..=364 => format!("{} mo", (days + 15) / 30),
        _ => "1 y".to_string(),
    }
}

/// Whether the card is learned well enough to count as known: reviewed on a three-week interval or longer.
#[must_use]
pub const fn mature(state: State) -> bool {
    state.interval >= 21
}
