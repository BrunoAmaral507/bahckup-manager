# Product

<!-- impeccable:product-schema 1 -->

## Platform

terminal

<!-- Não é web/ios/android: é uma TUI (ratatui + crossterm) rodando no terminal do Windows e do Linux, com o mesmo visual e o mesmo fluxo. -->

## Users

Usuários avançados (pessoas técnicas) que fazem backup das próprias máquinas Windows e Linux. Eles configuram as tarefas uma vez pela TUI e deixam o daemon rodar em silêncio. Voltam à interface para conferir o status, ver logs, rodar ou simular uma tarefa, verificar a integridade e, principalmente, restaurar quando algo dá errado. Nesse momento o usuário pode estar sob pressão.

## Product Purpose

O Bahckup Manager (Bahman) é uma solução de backup para Windows e Linux: um daemon silencioso controlado por uma TUI navegável por teclado. Ele agenda, deduplica, criptografa e envia backups para destinos locais, de rede ou na nuvem. O sucesso é que os backups rodem sem intervenção e que a restauração funcione com confiança quando for necessária.

## Positioning

- **Nativo do Windows**: integra com o VSS (Shadow Copy) para copiar arquivos bloqueados, roda como daemon com AutoRun e tem instalador próprio (Inno Setup) que registra o PATH.
- **Deduplicação por blocos + zero-knowledge**: blocos compactados com ZSTD e criptografados com AES-256-GCM (chave derivada com Argon2id). No modo direto para a nuvem, os blocos vão por streaming sem passar pelo SSD local.
- **Muitos destinos**: S3/MinIO, SFTP, FTP (inclusive servidores limitados), Google Drive e diretórios locais ou de rede.
- **TUI rápida, operada só pelo teclado**: sem GUI pesada, funciona bem em sessões remotas.
- **Open source**.

## Operating Context

- Executável único `bahman.exe`: a TUI fala com o daemon por IPC TCP local (porta padrão 51423, configurável). O modo `--daemon` roda o engine junto.
- Terminais recomendados: Windows Terminal ou Alacritty. O CMD antigo renderiza a TUI quebrada.
- VSS exige que o **daemon** esteja elevado (tarefa agendada com `/RL HIGHEST`), não que a TUI esteja. Em conta comum não há token elevado para usar, e o backup roda sem cópia-sombra — avisando no histórico.
- Configuração em `config.json`, na subpasta gravável `data\` dentro da pasta do programa (instalações anteriores seguem em `C:\ProgramData\BahckupManager\`). Logs e métricas ficam em SQLite (`history.db`).
- Notificações por Telegram e webhooks JSON.

## Capabilities and Constraints

- Telas: Dashboard, Formulário de tarefa, Configurações globais, Perfis cloud, Logs, Restauração (navegador do manifesto), Ajuda e popups.
- Agendamento por cron, retenção simples e GFS, dry run, verificação de integridade (scrub), modos de saída zip, pasta e blocos, e modos de envio local+upload ou direto para a nuvem.
- Interface bilíngue: Português (BR) e English (`src/i18n.rs`). Todo texto da UI passa pelo i18n.
- Atalhos de teclado documentados em `docs/teclas.md`. Alternativas existem para teclados sem teclas F e para conflitos com o tmux.
- Restrição de recursos: pipeline limitado a cerca de 256 MB de RAM por tarefa. O estado de progresso fica só em RAM para evitar escrita no SSD.
- **Linux**: `systemd --user` no lugar da tarefa agendada e chave local no lugar da DPAPI. Não há equivalente ao VSS, e a opção não aparece.

## Brand Commitments

- Nome: **Bahckup Manager**, abreviado **Bahman** (também o nome do executável).
- A versão Linux mantém a mesma identidade visual e os mesmos fluxos da TUI do Windows.

## Evidence on Hand

- `README.md`, `docs/arquitetura.md` e `docs/teclas.md` (tabela de atalhos).
- Não há usuários, depoimentos, benchmarks ou métricas de adoção registrados. Não inventar nenhum desses.

## Product Principles

1. **A restauração é o momento da verdade.** Os fluxos de restauração e verificação precisam ser claros e confiáveis mesmo sob estresse.
2. **Silencioso quando está tudo certo, explícito quando algo falha.** O daemon não incomoda, mas erros, avisos e falhas de VSS ou de rede aparecem com causa e ação.
3. **Teclado primeiro, sem surpresas.** Atalhos consistentes entre as telas, com alternativas para ambientes limitados.
4. **Respeito ao hardware do usuário.** Pouca RAM, pouco I/O no SSD e nada de trabalho desnecessário.
5. **Portável no núcleo.** Fluxos e visual da TUI pensados para servir também ao Linux. O que é específico do SO fica isolado.

## Accessibility & Inclusion

- Toda informação deve ser acessível por teclado.
- O estado não deve ser comunicado só por cor, porque os terminais variam na reprodução de RGB. Use também rótulos ou símbolos.
- Textos em PT-BR e EN devem caber nos layouts. O inglês e o português têm comprimentos diferentes.
