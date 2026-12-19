//! Cálculo de largura de colunas das tabelas da TUI.

use ratatui::layout::Constraint;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use crate::tui::app::App;
use crate::tui::theme::*;

/// Distribui `available` colunas entre as larguras desejadas, encolhendo quem tem mais
/// folga até ninguém passar do mínimo.
///
/// `last_resort` são os índices que ainda podem ser cortados abaixo do mínimo (até 5
/// caracteres), na ordem dada, quando nem os mínimos cabem na tela — é o caso das colunas
/// de texto livre do painel. Vazio para as tabelas que não têm esse recurso.
///
/// M: este laço estava copiado nas três tabelas do programa (painel, logs e perfis de
/// nuvem), diferindo só na constante de número de colunas. Era o tipo de código que
/// ninguém testa e que precisa ser corrigido três vezes.
pub fn fit_column_widths(
    ideal: &[u16],
    min: &[u16],
    available: u16,
    last_resort: &[usize],
) -> Vec<Constraint> {
    let total_ideal: u16 = ideal.iter().sum();
    if total_ideal <= available {
        return ideal.iter().map(|&w| Constraint::Length(w)).collect();
    }

    let mut widths = ideal.to_vec();
    let mut overflow = total_ideal.saturating_sub(available);

    // Tira uma coluna por vez de quem está mais longe do próprio mínimo.
    while overflow > 0 {
        let mut max_diff = 0;
        let mut max_idx = 0;
        for (i, &w) in widths.iter().enumerate() {
            let diff = w.saturating_sub(min.get(i).copied().unwrap_or(0));
            if diff > max_diff {
                max_diff = diff;
                max_idx = i;
            }
        }
        if max_diff == 0 {
            break; // todas no mínimo
        }
        widths[max_idx] -= 1;
        overflow -= 1;
    }

    // Nem os mínimos couberam: corta as colunas indicadas até o limite absoluto.
    while overflow > 0 {
        let Some(&idx) = last_resort.iter().find(|&&i| widths.get(i).is_some_and(|&w| w > 5)) else {
            break; // terminal minúsculo, não há mais o que fazer
        };
        widths[idx] -= 1;
        overflow -= 1;
    }

    widths.iter().map(|&w| Constraint::Length(w)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(c: &[Constraint]) -> Vec<u16> {
        c.iter()
            .map(|c| match c {
                Constraint::Length(w) => *w,
                other => panic!("esperava Length, veio {:?}", other),
            })
            .collect()
    }

    #[test]
    fn keeps_ideal_widths_when_everything_fits() {
        let c = fit_column_widths(&[10, 20, 30], &[5, 5, 5], 60, &[]);
        assert_eq!(lengths(&c), vec![10, 20, 30]);
    }

    #[test]
    fn shrinks_the_column_with_the_most_slack_first() {
        // Sobra 10 de largura: a coluna de 30 (folga 25) encolhe antes da de 10 (folga 5).
        let c = fit_column_widths(&[10, 30], &[5, 5], 30, &[]);
        assert_eq!(lengths(&c).iter().sum::<u16>(), 30);
        assert_eq!(lengths(&c), vec![10, 20]);
    }

    #[test]
    fn never_goes_below_the_minimum_without_a_last_resort_list() {
        let c = fit_column_widths(&[20, 20], &[15, 15], 10, &[]);
        assert_eq!(lengths(&c), vec![15, 15], "sem lista de corte, para nos mínimos");
    }

    #[test]
    fn last_resort_cuts_the_listed_columns_in_order_down_to_five() {
        // Mínimos somam 30 e só cabem 25: faltam 5, todos tirados da primeira da lista.
        let c = fit_column_widths(&[20, 20], &[15, 15], 25, &[1, 0]);
        assert_eq!(lengths(&c), vec![15, 10], "corta a primeira da lista antes de tocar na outra");

        // Agora faltam 20: a primeira vai até o limite (5) e o resto sai da segunda.
        let c = fit_column_widths(&[20, 20], &[15, 15], 10, &[1, 0]);
        assert_eq!(lengths(&c), vec![5, 5]);
    }

    #[test]
    fn stops_instead_of_looping_forever_on_a_tiny_terminal() {
        let c = fit_column_widths(&[20, 20], &[5, 5], 1, &[0, 1]);
        assert_eq!(lengths(&c), vec![5, 5], "chegou ao limite e parou");
    }

    #[test]
    fn zero_available_width_does_not_panic() {
        let c = fit_column_widths(&[10], &[5], 0, &[]);
        assert_eq!(lengths(&c), vec![5]);
    }
}

/// Um campo de uma tela de formulário: categoria, rótulo, valor exibido e se é alternável
/// com Enter (em vez de digitado).
pub type FieldRow = (&'static str, String, String, bool);

/// Desenha uma lista de campos agrupada por categoria, com o campo selecionado em
/// destaque e o cursor no lugar certo quando está sendo editado.
///
/// M: este corpo estava duplicado entre a tela de Configurações e o formulário de Job —
/// as mesmas 55 linhas, variável por variável, diferindo só em qual estado era lido.
/// `extra_hint` cobre a única diferença real: a dica da senha de recuperação, que só
/// existe nas Configurações.
pub fn field_list_lines(
    fields: Vec<FieldRow>,
    selected: usize,
    editing: bool,
    input: &str,
    cursor_pos: usize,
    locale: &crate::i18n::Locale,
    extra_hint: impl Fn(usize) -> Option<String>,
) -> Vec<Line<'static>> {
    let label_width = fields.iter().map(|(_, l, _, _)| l.chars().count()).max().unwrap_or(20) + 2;

    let mut lines: Vec<Line> = vec![Line::from("")];
    let mut current_category = "";

    for (i, (category, label, value, is_toggle)) in fields.into_iter().enumerate() {
        if category != current_category {
            if !current_category.is_empty() {
                lines.push(Line::from(""));
            }
            let fill_len = 60_usize.saturating_sub(4 + category.chars().count());
            lines.push(Line::from(vec![
                Span::styled("── ", Style::default().fg(COLOR_PRIMARY)),
                Span::styled(category.to_string(), Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)),
                Span::styled(format!(" {}", "─".repeat(fill_len)), Style::default().fg(COLOR_MUTED)),
            ]));
            current_category = category;
        }

        let is_selected = i == selected;
        let arrow = if is_selected { "▸ " } else { "  " };
        let style = if is_selected {
            Style::default().fg(COLOR_PRIMARY).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(COLOR_TEXT)
        };

        // Alinhamento dinâmico baseado no maior rótulo
        let padded_label = format!("{:<width$}", label, width = label_width);

        if is_selected && editing && !is_toggle {
            let (before, after) = App::split_at_cursor(input, cursor_pos);
            lines.push(Line::from(vec![
                Span::styled(format!("{}{}: ", arrow, padded_label), style),
                Span::styled(before.to_string(), Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED)),
                Span::styled("█", Style::default().fg(COLOR_SECONDARY)),
                Span::styled(after.to_string(), Style::default().fg(COLOR_SECONDARY).add_modifier(Modifier::UNDERLINED)),
            ]));
        } else {
            let mut spans = vec![
                Span::styled(format!("{}{}: ", arrow, padded_label), style),
                Span::styled(value, Style::default().fg(COLOR_SECONDARY)),
            ];
            if is_selected && is_toggle {
                spans.push(Span::styled(format!(" ({} {})", locale.key_enter, locale.form_toggle_hint.trim()), Style::default().fg(COLOR_MUTED)));
            }
            if is_selected {
                if let Some(hint) = extra_hint(i) {
                    spans.push(Span::styled(format!(" ({})", hint), Style::default().fg(COLOR_MUTED)));
                }
            }
            lines.push(Line::from(spans));
        }
    }

    lines
}
