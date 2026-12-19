---
name: Bahckup Manager (Bahman)
description: TUI de backup operada por teclado, com paleta Dracula, para Windows e Linux.
colors:
  primary: "#8BE9FD"
  secondary: "#BD93F9"
  success: "#50FA7B"
  danger: "#FF5555"
  warning: "#F1FA8C"
  text: "#F8F8F2"
  muted: "#6272A4"
  bg-highlight: "#44475A"
---

<!-- Adaptado para TUI (ratatui + crossterm). Tipografia, cantos arredondados e sombras de CSS não se aplicam; as unidades de layout são células de terminal. Fonte da verdade das cores: src/tui/theme.rs. Não existe sidecar .impeccable/design.json: os exemplos de HTML/CSS do formato não têm equivalente numa TUI. -->

# Design System: Bahckup Manager

## Overview

**Estrela-guia: "painel de controle silencioso".** O Bahman é uma ferramenta de operação (modo *Operate*). O usuário entra, lê o estado em segundos, age por teclado e sai. A identidade vem de três coisas:

1. **Paleta Dracula** sobre o fundo do próprio terminal. A TUI nunca pinta o fundo da tela inteira; só os popups e a linha selecionada recebem `bg-highlight`.
2. **Glifos de caixa Unicode** (`│ ─ ┃ ▸ █ ·`) como gramática visual: separadores, cursores, marcadores e o histórico em barras.
3. **Rodapé de atalhos sempre visível.** Toda tela ensina o próprio teclado.

**Regra de portabilidade (Windows e Linux):** tudo neste documento vale igual nas duas plataformas. Só a camada do sistema operacional pode variar (VSS, seletor de pasta, caminhos); o visual e os fluxos da TUI não.

## Colors

As cores são `Color::Rgb` constantes em `src/tui/theme.rs`, importadas com `use crate::tui::theme::*`. Cada cor tem **um papel semântico**. Escolha pelo papel, nunca pela aparência.

| Token | Constante | Papel |
|---|---|---|
| `primary` (ciano) | `COLOR_PRIMARY` | Foco e interação: item selecionado, cabeçalhos de tabela, títulos de categoria, teclas no rodapé, progresso em execução |
| `secondary` (roxo) | `COLOR_SECONDARY` | Edição ativa (texto e cursor do campo sendo editado), contagem de seleção, sucesso de tarefas **com nuvem** no histórico |
| `success` (verde) | `COLOR_SUCCESS` | Estado saudável: tarefa ativa, execução OK (local), verificação íntegra, toast de confirmação |
| `danger` (vermelho) | `COLOR_DANGER` | Falha, tarefa pausada, contagem de erros > 0, confirmações destrutivas |
| `warning` (amarelo) | `COLOR_WARNING` | Resultado parcial ou ignorado (`PARTIAL`, `SKIPPED`), avisos não fatais |
| `text` | `COLOR_TEXT` | Texto padrão e conteúdo de blocos |
| `muted` | `COLOR_MUTED` | Metadados, preenchimento de linhas divisórias, posições vazias do histórico (`·`), dicas de rodapé |
| `bg-highlight` | `COLOR_BG_HIGHLIGHT` | Fundo da linha selecionada e fundo dos popups informativos |

**Regras:**
- **Nunca use cores nomeadas do ANSI** (`Color::Red`, `Color::Yellow`, `Color::DarkGray`, `Color::White`, `Color::Cyan`…) em telas novas. Elas mudam conforme o tema do terminal e quebram a paleta. Mapeamento: Red→`danger`, Yellow→`warning`, DarkGray→`muted`, White→`text`, Cyan→`primary`, Green→`success`.
- **Cor nunca é o único sinal.** Todo estado colorido também tem texto ou glifo (`[✓]`, `✗`, "Ativo"/"Pausado", `%`).
- Texto sobre fundo `danger` ou `success` sólido: use preto (`#000000`) sobre `success` e `text` sobre `danger`.
- **Fallback para Linux e terminais limitados:** quando o terminal não suportar truecolor (`COLORTERM` diferente de `truecolor`/`24bit`), use o ANSI de 256 cores mais próximo de cada token. Isso ainda não está implementado.

## Layout

A unidade de medida é a **célula do terminal**. O tamanho mínimo suportado é **80×24**.

**Esqueleto de tela (Dashboard como referência):**
```
╭ Título ─────────────────────────────────────────╮
│ (busca opcional: bloco com borda, 3 linhas)     │
│ Conteúdo principal: tabela ou lista (Min)       │
╰─────────────────────────────────────────────────╯
╭ Atalhos ────────────────────────────────────────╮
│ Q Sair ↑↓ Navegar Enter … │ Jobs: 3 │ Erros: 0  │
╰─────────────────────────────────────────────────╯
```
- O conteúdo ocupa toda a largura. O rodapé tem altura fixa de 3 linhas: atalhos à esquerda e estatísticas separadas por ` │ `.
- **Tabelas:** a largura das colunas é calculada pelo conteúdo, com mínimo igual ao rótulo do cabeçalho + 2. O cabeçalho tem `bottom_margin(1)`. A primeira coluna reserva 6 células para o símbolo de seleção e o checkbox.
- **Formulários e configurações:** uma linha por campo, `▸ Rótulo: valor`. Os rótulos ficam alinhados pelo mais longo + 2. Os campos são agrupados por categoria (veja Componentes).
- **Popups:** centralizados com `saturating_sub` (`x = (largura - w) / 2`) e tamanho limitado à área disponível (`w.min(area.width)`). Sempre renderize `Clear` antes do popup.
- **Toast:** canto inferior direito, 3 linhas de altura, largura igual à mensagem + 4.

## Elevation & Depth

Não há sombra. A profundidade é feita só com **sobreposição e fundo**:
- Nível 0: tela, com o fundo do terminal.
- Nível 1: linha selecionada, com fundo `bg-highlight` e texto em **negrito**.
- Nível 2: popup, com `Clear` + fundo próprio (`bg-highlight` para informação, `danger` para ações destrutivas e `success` para toasts).

## Shapes

- **Bordas:** `Borders::ALL`. Os blocos principais da tela (tabela do Dashboard, rodapé) usam `BorderType::Rounded` (`╭╮╰╯`). Os blocos internos, formulários e popups usam a borda reta padrão.
- **Títulos de bloco** vão na borda superior, com um espaço de cada lado: `" Título "`.

**Vocabulário de glifos** (sempre com o mesmo significado):

| Glifo | Significado |
|---|---|
| `>> ` | Símbolo de destaque da linha selecionada em tabelas |
| `▸ ` | Item focado em listas e formulários (sem foco: dois espaços) |
| `[x]` / `[ ]` / `[✓]` | Item marcado ou desmarcado para ação em lote |
| `█` | Cursor de texto em edição |
| `┃` | Uma execução no histórico em barras (cor = resultado) |
| `·` | Posição vazia no histórico |
| `── Categoria ───` | Divisor de seção em formulários |
| ` │ ` | Separador inline em rodapés e linhas de status |
| `✓` / `✗` | Resultado de sucesso ou erro em mensagens |
| `📁` / `📄` | Pasta ou arquivo no navegador de restauração |
| `[=====     ] 50%` | Barra de progresso inline, com 10 células |

Emojis (`📁 📄 🔍 📂`) dependem da fonte do terminal e podem ocupar 2 células. Use-os só em decoração não essencial, sempre ao lado de um texto que carregue o significado.

## Components

**Tabela de tarefas (Dashboard).** Cabeçalho em `primary` + negrito; seleção com fundo `bg-highlight` + negrito + `>> `. A coluna de status mostra o rótulo (`success` para ativo, `danger` para pausado) ou, durante a execução, a barra de progresso em `primary`. A coluna de histórico tem 10 barras `┃`: `success` (local) ou `secondary` (nuvem) para OK, `warning` para parcial ou ignorado, `danger` para falha, e `·` em `muted` para vazio.

**Linha de formulário.**
- Normal: `  Rótulo: valor` em `text`.
- Focada: `▸ Rótulo: valor` em `primary` + negrito.
- Editando: o valor fica em `secondary` + sublinhado, com o cursor `█` em `secondary` na posição do cursor.
- Opções alternáveis (Sim/Não, enums) mudam com `Enter`, sem modo de edição.
- Valores vazios mostram o texto i18n "não definido". Segredos aparecem truncados (`abc123…`).

**Divisor de categoria.** `── ` em `primary`, nome em `primary` + negrito, e preenchimento `─` em `muted` até a coluna 60. Há uma linha em branco antes de cada categoria, exceto a primeira.

**Rodapé de atalhos.** A tecla vai em `primary` + negrito, seguida do rótulo i18n em texto normal. As estatísticas vão em `muted`, ou em `danger` + negrito quando há erros. A contagem de seleção vai em `secondary` + negrito.

**Popup informativo (ajuda, verificação, dry run).** Fundo `bg-highlight`. Os títulos de seção são `Seção:` em `primary` + negrito, e as linhas de atalho seguem o formato `  Tecla  : ação`. A dica de fechar fica na última linha, em `muted`: `[Enter/Esc fechar]`. A borda do popup de verificação reflete o resultado (`success`/`danger`).

**Popup destrutivo (excluir, sobrescrever).** Fundo `danger`, texto `text` e conteúdo centralizado. Exclusões em lote pedem **duas confirmações** (passo 1: quantidade; passo 2: confirmação final). Sempre informe as teclas de resposta no texto.

**Toast.** Fundo `success` com texto preto e borda completa. Mostra uma confirmação curta e some sozinho.

**Barra de busca.** É um bloco com borda acima da tabela, com o texto `Rótulo: consulta` e o cursor real do terminal (`set_cursor`). `Esc` limpa e fecha a busca; `Enter` mantém o filtro.

## Do's and Don'ts

**Faça:**
- Use apenas as constantes de `theme.rs`. Se precisar de uma cor nova, adicione-a lá com um papel definido aqui.
- Passe **todo** texto visível pelo `i18n` (PT-BR e EN) e teste o layout nas duas línguas: o inglês costuma ser mais curto, o português mais longo.
- Mostre os atalhos da tela no rodapé ou na ajuda e mantenha-os iguais a `docs/teclas.md`.
- Ofereça alternativas de tecla para ambientes limitados (`t` para F5, `*` para Ctrl+A, `Backspace` para Delete).
- Calcule áreas com `saturating_sub` e `.min(area)` para não dar panic em terminais pequenos.
- Garanta que todo estado tenha um texto ou glifo além da cor.

**Não faça:**
- Não use cores ANSI nomeadas nem pinte o fundo da tela inteira.
- Não use emoji como único portador de significado.
- Não crie glifos novos para significados que já existem na tabela acima.
- Não use texto fixo em português dentro de `screens/`.
- Não abra I/O síncrono (TCP, SQLite) dentro da renderização; leia dos caches do `App`.

### Divergências atuais (a corrigir)

Atualizado em 2026-10-15. As telas em `src/tui/screens/` já usam só os tokens de cor e o i18n. O que ainda falta:
- Ainda há toasts com texto fixo em português fora de `screens/`: em `src/tui/app/jobs.rs`, `src/tui/app/settings.rs` e `src/tui/mod.rs` (OAuth, dry run, pasta de dados).
- A barra de progresso do Dashboard usa `=` enquanto o resto da TUI usa glifos de bloco. Avalie trocar por `█`/`░` de forma consistente.
