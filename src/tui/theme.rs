use ratatui::style::Color;

pub const COLOR_PRIMARY: Color = Color::Rgb(139, 233, 253);
pub const COLOR_SECONDARY: Color = Color::Rgb(189, 147, 249);
pub const COLOR_SUCCESS: Color = Color::Rgb(80, 250, 123);
pub const COLOR_DANGER: Color = Color::Rgb(255, 85, 85);
pub const COLOR_TEXT: Color = Color::Rgb(248, 248, 242);
pub const COLOR_MUTED: Color = Color::Rgb(98, 114, 164);
// Pure black: while the window is being resized, the classic console of Windows shows black
// where a whole line does not fit yet, and any other color leaves a visible strip.
pub const COLOR_BG: Color = Color::Rgb(0, 0, 0);
pub const COLOR_BG_HIGHLIGHT: Color = Color::Rgb(68, 71, 90);
pub const COLOR_WARNING: Color = Color::Rgb(241, 250, 140);
