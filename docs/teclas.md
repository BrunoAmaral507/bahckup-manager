# 📋 Tabela de Atalhos - Versão Final

---

## Dashboard (Tela Principal)

| Função | Atalho Primário | Alternativo | Notas |
|--------|:--------------:|:-----------:|-------|
| Desmarcar todos / Cancelar busca / Fechar popups | `Esc` | — | |
| Fechar aplicativo | `Ctrl+Q` | `q` | `q` apenas no Dashboard |
| Configurações Globais | `c` | — | |
| Logs | `l` | — | |
| Buscar Job | `/` | `Ctrl+F` | Padrão TUI (Less, Vim, Htop) |
| Perfis Cloud | `Ctrl+P` | — | |
| Adicionar Job | `a` | — | |
| Editar Job selecionado | `e` | — | |
| Executar Job (Run) | `r` | — | Uma tarefa pausada não roda: retome antes com `Enter` |
| Simular Job (Dry Run) | `Shift+R` | — | |
| Abrir pasta de Origem | `o` | — | **O** = Origem |
| Abrir pasta de Destino | `Shift+O` | — | Complemento de Origem |
| Marcar/Desmarcar Job | `Espaço` | — | |
| Marcar/Desmarcar Todos | `Ctrl+A` | `*` | Só os que a busca mostra. `*` evita conflito com tmux |
| Pausar/Retomar agendamento | `Enter` | — | |
| Navegar na lista | `↑` `↓` | — | |
| Apagar Job | `Delete` | `Backspace` | Compatível com MacBooks |
| Tela de Restauração | `F5` | `t` | `t` para teclados sem F-keys |
| Verificar Integridade | `v` | — | |
| Atualizar o programa | `u` | — | Só quando há versão nova |
| Ajuda | `F1` | `h` / `?` | |

---

## Configurações Globais

| Função | Atalho | Notas |
|--------|:------:|-------|
| Voltar ao Dashboard | `Esc` | |
| Navegar opções | `↑` `↓` | |
| Editar campo / Alternar opção | `Enter` | |
| Alternar opção | `←` `→` | |
| Abrir seletor de pasta | `Ctrl+O` ou `Ctrl+Enter` | ou `Espaço` |
| Ir para Perfis Cloud | `Ctrl+P` | |

Aqui não há "Salvar": cada alteração é gravada na hora.

---

## Adicionar / Editar Job

| Função | Atalho |
|--------|:------:|
| Voltar / Cancelar | `Esc` |
| Navegar opções | `↑` `↓` |
| Editar campo / Alternar opção | `Enter` |
| Abrir seletor de pasta | `Ctrl+O` ou `Ctrl+Enter` |
| Salvar e Voltar | `Ctrl+S` ou `F2` |
| Puxar valor Global | `Ctrl+G` |

---

## Perfis Cloud

| Função | Atalho |
|--------|:------:|
| Voltar | `Esc` |
| Adicionar Perfil | `a` |
| Editar Perfil | `e` |
| Apagar Perfil | `Delete` ou `Backspace` |
| Salvar | `Ctrl+S` ou `F2` |

---

## Restauração (Browser de Arquivos)

| Função | Atalho Primário | Alternativo |
|--------|:--------------:|:-----------:|
| Voltar | `Esc` | — |
| Navegar | `↑` `↓` | — |
| Entrar na pasta | `Enter` | — |
| Subir diretório | `Backspace` | — |
| Marcar/Desmarcar arquivo | `Espaço` | — |
| Selecionar/Deselecionar Tudo | `Ctrl+A` | `*` |
| Restaurar selecionados | `r` | `F2` |

---

## Logs

| Função | Atalho |
|--------|:------:|
| Voltar | `Esc` |
| Rolar tela | `↑` `↓` |
| Buscar texto | `/` ou `Ctrl+F` |
| Exportar logs (CSV/JSON) | `e` |

---

## Popups de Relatório
(Após Dry Run / Verificação de Integridade)

| Função | Atalho |
|--------|:------:|
| Fechar popup | `Enter` ou `Esc` |
| Iniciar backup real | `r` | *(apenas após Dry Run)* |

---

## 🏷️ Legenda

| Símbolo | Significado |
|:-------:|-------------|
| `Ctrl+` | Segurar Control + tecla |
| `Shift+` | Segurar Shift + tecla (maiúscula) |
| `F1`-`F12` | Teclas de função |
| `/` | Barra (pesquisa estilo Vim/Less) |
| `*` | Asterisco |

---

> **Nota:** Atalhos com `Ctrl+A` podem exigir pressionar duas vezes em sessões tmux.
> Use `*` como alternativa nesse caso.