//! The look of the chat and the dashboard: forge's "Untitled UI" for the terminal, taken from `forge-tui` (its design
//! tokens, styled lines and widgets). This module only names the styles the screens use.
//!
//! * Dark is the default; `ARTIFICER_THEME` or `FORGE_THEME` (`dark`/`light`) and `COLORFGBG` choose; the brand palette is
//!   `ARTIFICER_PALETTE` or `FORGE_PALETTE` (green, purple, blue, teal, orange, rose).
//! * Colour depth: 24-bit where `COLORTERM` says so, else the 256-colour palette; `NO_COLOR` or `TERM=dumb` draws without
//!   colour.

use forge_tui::widgets::{self, ButtonKind};
use forge_tui::{ColorLevel, Line, Rgb, Style, Theme, Tone};

/// The theme and the colour depth, and the pieces every part of the screen is made of.
#[derive(Clone, Copy, Debug)]
pub struct Skin {
    pub theme: Theme,
    pub level: ColorLevel,
}

impl Skin {
    #[must_use]
    pub fn detect() -> Self {
        let get = |names: &[&str]| {
            names
                .iter()
                .find_map(|n| std::env::var(n).ok().filter(|v| !v.is_empty()))
                .unwrap_or_default()
        };
        Self {
            theme: Theme::from_vars(
                &get(&["ARTIFICER_THEME", "FORGE_THEME"]),
                &get(&["COLORFGBG"]),
                &get(&["ARTIFICER_PALETTE", "FORGE_PALETTE"]),
            ),
            level: ColorLevel::from_vars(
                &get(&["NO_COLOR"]),
                &get(&["TERM"]),
                &get(&["COLORTERM"]),
            ),
        }
    }

    #[must_use]
    pub const fn new(theme: Theme, level: ColorLevel) -> Self {
        Self { theme, level }
    }

    /// A foreground colour on the page background.
    #[must_use]
    pub const fn fg(&self, c: Rgb) -> Style {
        Style::new().fg(c).bg(self.theme.bg)
    }

    /// A foreground and a background.
    #[must_use]
    pub const fn on(&self, fg: Rgb, bg: Rgb) -> Style {
        Style::new().fg(fg).bg(bg)
    }

    /// The page: everything is drawn on it.
    #[must_use]
    pub const fn page(&self) -> Style {
        self.fg(self.theme.text)
    }

    #[must_use]
    pub const fn text(&self) -> Style {
        self.fg(self.theme.text)
    }

    #[must_use]
    pub const fn secondary(&self) -> Style {
        self.fg(self.theme.text_secondary)
    }

    #[must_use]
    pub const fn muted(&self) -> Style {
        self.fg(self.theme.text_tertiary)
    }

    #[must_use]
    pub const fn faint(&self) -> Style {
        self.fg(self.theme.text_disabled)
    }

    /// Hairlines.
    #[must_use]
    pub const fn line(&self) -> Style {
        self.fg(self.theme.border)
    }

    #[must_use]
    pub const fn accent(&self) -> Style {
        self.fg(self.theme.brand().c500)
    }

    #[must_use]
    pub const fn accent_text(&self) -> Style {
        self.fg(self.theme.brand().c300)
    }

    /// A tone's readable text colour on the page (a ✓, a ✕, a warning mark).
    #[must_use]
    pub fn tone(&self, tone: Tone) -> Style {
        self.fg(self.theme.soft(tone).text)
    }

    /// Code in a sentence: a chip on the raised surface.
    #[must_use]
    pub const fn code(&self) -> Style {
        self.on(self.theme.brand().c300, self.theme.surface_2)
    }

    /// The raised surface of a card.
    #[must_use]
    pub const fn raised(&self) -> Style {
        self.on(self.theme.text, self.theme.surface)
    }

    /// The selected row of a list.
    #[must_use]
    pub const fn selected(&self) -> Style {
        self.on(self.theme.text, self.theme.surface_hover)
    }

    /// The soft badge ` ● text ` on a tinted background.
    #[must_use]
    pub fn badge(&self, tone: Tone, text: &str) -> Line {
        widgets::badge(&self.theme, tone, text)
    }

    /// A small label without the dot.
    #[must_use]
    pub fn tag(&self, tone: Tone, text: &str) -> Line {
        widgets::tag(&self.theme, tone, text)
    }

    /// The solid brand fill, for the one main label of a screen (` artificer `).
    #[must_use]
    pub fn solid(&self, text: &str) -> Line {
        widgets::button(&self.theme, ButtonKind::Primary, text)
    }

    /// A key as a chip (` Esc `).
    #[must_use]
    pub fn kbd(&self, key: &str) -> Line {
        widgets::kbd(&self.theme, key)
    }

    /// A key chip and what it does, for the footer.
    #[must_use]
    pub fn hint(&self, key: &str, label: &str) -> Line {
        widgets::hint(&self.theme, key, label)
    }

    /// A rounded card `width` columns wide: the border in `edge` on the page, the body rows on the raised surface.
    #[must_use]
    pub fn card(&self, body: Vec<Line>, width: usize, edge: Rgb) -> Vec<Line> {
        let inner = width.saturating_sub(2);
        let page = self.on(edge, self.theme.bg);
        let side = self.on(edge, self.theme.surface);
        let raised = self.raised();
        let rule = "─".repeat(inner);
        let mut rows = vec![Line::styled(format!("╭{rule}╮"), page)];
        for row in body {
            rows.push(
                Line::styled("│", side)
                    .append(row.on(self.theme.surface).pad_to(inner, raised))
                    .push("│", side),
            );
        }
        rows.push(Line::styled(format!("╰{rule}╯"), page));
        rows
    }
}
