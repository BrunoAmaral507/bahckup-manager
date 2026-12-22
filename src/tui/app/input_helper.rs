use super::App;

/// Reads an interval such as `30m`. `None` when it is not one or is outside `INTERVAL_RANGE`.
pub fn parse_duration(s: &str) -> Option<u64> {
    let s = s.trim().to_lowercase();
    let digits = s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, unit) = s.split_at(digits);
    let unit = match unit.trim() {
        "" | "s" | "seg" | "segundo" | "segundos" => 1,
        "m" | "min" | "minuto" | "minutos" => 60,
        "h" | "hora" | "horas" => 3600,
        "d" | "dia" | "dias" => 86400,
        _ => return None,
    };
    number.parse::<u64>().ok()?.checked_mul(unit).filter(|v| crate::models::INTERVAL_RANGE.contains(v))
}

pub fn format_duration_friendly(secs: u64) -> String {
    if secs > 0 && secs.is_multiple_of(86400) {
        format!("{}d", secs / 86400)
    } else if secs > 0 && secs.is_multiple_of(3600) {
        format!("{}h", secs / 3600)
    } else if secs > 0 && secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        secs.to_string()
    }
}

impl App {
    /// Insert char at cursor position
    pub fn input_insert(input: &mut String, cursor_pos: &mut usize, c: char) {
        let byte_idx = input.char_indices()
            .nth(*cursor_pos)
            .map(|(i, _)| i)
            .unwrap_or(input.len());
        input.insert(byte_idx, c);
        *cursor_pos += 1;
    }

    /// Delete char before cursor (backspace)
    pub fn input_backspace(input: &mut String, cursor_pos: &mut usize) {
        if *cursor_pos > 0 {
            *cursor_pos -= 1;
            let byte_idx = input.char_indices()
                .nth(*cursor_pos)
                .map(|(i, _)| i)
                .unwrap_or(input.len());
            input.remove(byte_idx);
        }
    }

    /// Delete char at cursor (delete key)
    pub fn input_delete(input: &mut String, cursor_pos: &mut usize) {
        let len = input.chars().count();
        if *cursor_pos < len {
            let byte_idx = input.char_indices()
                .nth(*cursor_pos)
                .map(|(i, _)| i)
                .unwrap_or(input.len());
            input.remove(byte_idx);
        }
    }

    /// Move cursor left
    pub fn cursor_left(cursor_pos: &mut usize) {
        if *cursor_pos > 0 {
            *cursor_pos -= 1;
        }
    }

    /// Move cursor right
    pub fn cursor_right(input: &str, cursor_pos: &mut usize) {
        let len = input.chars().count();
        if *cursor_pos < len {
            *cursor_pos += 1;
        }
    }

    /// Move cursor to start (Home)
    pub fn cursor_home(cursor_pos: &mut usize) {
        *cursor_pos = 0;
    }

    /// Move cursor one word left
    pub fn cursor_word_left(input: &str, cursor_pos: &mut usize) {
        if *cursor_pos == 0 { return; }
        let chars: Vec<char> = input.chars().collect();
        let mut i = *cursor_pos - 1;
        while i > 0 && chars[i].is_whitespace() { i -= 1; }
        while i > 0 && !chars[i - 1].is_whitespace() { i -= 1; }
        if i == 0 && chars[0].is_whitespace() { *cursor_pos = 1; } else { *cursor_pos = i; }
        if *cursor_pos == 1 && chars[0].is_whitespace() { *cursor_pos = 0; }
        if *cursor_pos > chars.len() { *cursor_pos = chars.len(); }
    }

    /// Move cursor one word right
    pub fn cursor_word_right(input: &str, cursor_pos: &mut usize) {
        let chars: Vec<char> = input.chars().collect();
        let len = chars.len();
        if *cursor_pos >= len { return; }
        let mut i = *cursor_pos;
        while i < len && !chars[i].is_whitespace() { i += 1; }
        while i < len && chars[i].is_whitespace() { i += 1; }
        *cursor_pos = i;
    }

    /// Move cursor to end (End)
    pub fn cursor_end(input: &str, cursor_pos: &mut usize) {
        *cursor_pos = input.chars().count();
    }

    /// Get text before and after cursor for rendering
    pub fn split_at_cursor(input: &str, cursor_pos: usize) -> (&str, &str) {
        let byte_idx = input.char_indices()
            .nth(cursor_pos)
            .map(|(i, _)| i)
            .unwrap_or(input.len());
        (&input[..byte_idx], &input[byte_idx..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Os exemplos usados aqui ("10s", "30m", "2h") são literalmente o texto de ajuda
    // mostrado na UI (settings_interval / form_interval em i18n.rs) — precisam funcionar.
    #[test]
    fn parse_duration_accepts_the_ui_hint_examples() {
        assert_eq!(parse_duration("10s"), Some(10));
        assert_eq!(parse_duration("30m"), Some(30 * 60));
        assert_eq!(parse_duration("2h"), Some(2 * 3600));
    }

    #[test]
    fn parse_duration_bare_number_is_seconds() {
        assert_eq!(parse_duration("45"), Some(45));
    }

    #[test]
    fn parse_duration_accepts_full_word_units_case_insensitive() {
        assert_eq!(parse_duration("1Dia"), Some(86400));
        assert_eq!(parse_duration("3 minutos"), Some(180));
        assert_eq!(parse_duration("2 HORAS"), Some(7200));
    }

    #[test]
    fn parse_duration_rejects_what_would_run_all_the_time_or_overflow() {
        for text in ["0", "0h", "9", "18446744073709551615", "18446744073709551615d", "3651d"] {
            assert_eq!(parse_duration(text), None, "{}", text);
        }
        assert_eq!(parse_duration("10"), Some(10));
        assert_eq!(parse_duration("3650d"), Some(3650 * 86400));
    }

    #[test]
    fn parse_duration_rejects_unknown_unit() {
        assert_eq!(parse_duration("10x"), None);
    }

    #[test]
    fn parse_duration_rejects_empty_or_non_numeric() {
        assert_eq!(parse_duration(""), None);
        assert_eq!(parse_duration("abc"), None);
    }

    #[test]
    fn format_duration_friendly_picks_the_largest_exact_unit() {
        assert_eq!(format_duration_friendly(86400), "1d");
        assert_eq!(format_duration_friendly(3600), "1h");
        assert_eq!(format_duration_friendly(60), "1m");
        assert_eq!(format_duration_friendly(90), "90");
    }
}

/// O que uma tecla fez com um campo de texto.
pub enum TextEdit {
    /// O conteúdo mudou (quem chama talvez precise reagir: refiltrar uma lista, etc).
    Changed,
    /// Só o cursor andou.
    Moved,
    /// A tecla não pertence à edição de texto; quem chama decide o que fazer.
    Ignored,
}

/// Teclas de edição de um campo de texto: digitar, apagar e mover o cursor.
///
/// M: este bloco estava copiado em seis telas (dashboard, logs, configurações, formulário
/// de job, perfis de nuvem e restauração) além da versão em `popups.rs`. Qualquer correção
/// de edição precisava ser repetida sete vezes — e duas das cópias já estavam fora de
/// sincronia, inserindo a letra quando se usava um atalho com Ctrl.
pub fn handle_text_key(
    input: &mut String,
    cursor_pos: &mut usize,
    code: crossterm::event::KeyCode,
    modifiers: crossterm::event::KeyModifiers,
) -> TextEdit {
    use crossterm::event::{KeyCode, KeyModifiers};
    let ctrl = modifiers.contains(KeyModifiers::CONTROL);
    match code {
        // Com Ctrl pressionado a tecla é um atalho, não um caractere a inserir.
        KeyCode::Char(c) if !ctrl => {
            App::input_insert(input, cursor_pos, c);
            TextEdit::Changed
        }
        KeyCode::Backspace => {
            App::input_backspace(input, cursor_pos);
            TextEdit::Changed
        }
        KeyCode::Delete => {
            App::input_delete(input, cursor_pos);
            TextEdit::Changed
        }
        KeyCode::Left => {
            if ctrl {
                App::cursor_word_left(input, cursor_pos);
            } else {
                App::cursor_left(cursor_pos);
            }
            TextEdit::Moved
        }
        KeyCode::Right => {
            if ctrl {
                App::cursor_word_right(input, cursor_pos);
            } else {
                App::cursor_right(input, cursor_pos);
            }
            TextEdit::Moved
        }
        KeyCode::Home => {
            App::cursor_home(cursor_pos);
            TextEdit::Moved
        }
        KeyCode::End => {
            App::cursor_end(input, cursor_pos);
            TextEdit::Moved
        }
        _ => TextEdit::Ignored,
    }
}

#[cfg(test)]
mod text_key_tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    fn press(input: &mut String, cursor: &mut usize, code: KeyCode, modifiers: KeyModifiers) -> TextEdit {
        handle_text_key(input, cursor, code, modifiers)
    }

    #[test]
    fn typing_inserts_at_the_cursor_and_reports_a_change() {
        let (mut s, mut c) = ("ac".to_string(), 1usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Char('b'), KeyModifiers::NONE), TextEdit::Changed));
        assert_eq!(s, "abc");
        assert_eq!(c, 2);
    }

    #[test]
    fn ctrl_plus_letter_is_a_shortcut_and_never_types_it() {
        let (mut s, mut c) = ("abc".to_string(), 3usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Char('c'), KeyModifiers::CONTROL), TextEdit::Ignored));
        assert_eq!(s, "abc", "Ctrl+C nao pode inserir a letra no campo");
    }

    #[test]
    fn backspace_and_delete_report_a_change() {
        let (mut s, mut c) = ("abc".to_string(), 2usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Backspace, KeyModifiers::NONE), TextEdit::Changed));
        assert_eq!(s, "ac");
        assert!(matches!(press(&mut s, &mut c, KeyCode::Delete, KeyModifiers::NONE), TextEdit::Changed));
        assert_eq!(s, "a");
    }

    #[test]
    fn cursor_keys_move_without_changing_the_text() {
        let (mut s, mut c) = ("abc".to_string(), 3usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Home, KeyModifiers::NONE), TextEdit::Moved));
        assert_eq!(c, 0);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Right, KeyModifiers::NONE), TextEdit::Moved));
        assert_eq!(c, 1);
        assert!(matches!(press(&mut s, &mut c, KeyCode::End, KeyModifiers::NONE), TextEdit::Moved));
        assert_eq!(c, 3);
        assert_eq!(s, "abc");
    }

    #[test]
    fn unrelated_keys_are_left_for_the_caller() {
        let (mut s, mut c) = ("abc".to_string(), 3usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Enter, KeyModifiers::NONE), TextEdit::Ignored));
        assert!(matches!(press(&mut s, &mut c, KeyCode::Esc, KeyModifiers::NONE), TextEdit::Ignored));
        assert_eq!(s, "abc");
    }

    #[test]
    fn editing_is_safe_on_multibyte_text() {
        let (mut s, mut c) = ("ação".to_string(), 4usize);
        assert!(matches!(press(&mut s, &mut c, KeyCode::Backspace, KeyModifiers::NONE), TextEdit::Changed));
        assert_eq!(s, "açã");
    }
}
