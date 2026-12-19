# Arquitetura

O mapa geral do código. O porquê das escolhas está em [decisoes/](decisoes/).

## Dois processos, um executável

| | Comando | Conta | Papel |
|---|---|---|---|
| Daemon | `bahman --daemon` | SYSTEM no Windows, o próprio usuário no Linux | Executa todos os backups |
| Interface | `bahman` | O usuário, sem elevação | Configura, dispara e restaura |

Eles conversam por dois caminhos:

- **`config.json`**: a interface grava a tarefa ou o horário de "executar agora"; o daemon observa o arquivo (`src/engine.rs`).
- **IPC em TCP `127.0.0.1`**, porta 51423 por padrão: o daemon informa o progresso (`src/models/status.rs`). O progresso vive só na memória, para não gravar no disco a cada avanço.

## Pasta de dados

| Situação | Pasta |
|---|---|
| Windows, instalado | `C:\Program Files\Bahckup Manager\data\` |
| Windows, instalação anterior à subpasta `data\` | `C:\ProgramData\BahckupManager\` |
| Linux | `~/.local/share/bahckup-manager` |
| Portátil e `cargo run` | ao lado do executável |

A ordem exata está em `escolher_pasta_de_dados` e `escolher_pasta_de_dados_unix` (`src/system.rs`). No Windows só a subpasta `data\` é gravável: o executável, que a tarefa agendada roda elevado, fica protegido.

| Arquivo | O que guarda |
|---|---|
| `config.json` | Tarefas e configurações, sem segredos |
| `secrets.dat`, `secrets.key` | Segredos cifrados e a chave deles, embrulhada |
| `history.db` | SQLite: `Logs` (execuções) e `StorageHistory` (espaço ocupado) |

## Caminho de um backup

1. O daemon encontra uma tarefa vencida e chama `src/backup/mod.rs`.
2. A origem é varrida e comparada com o catálogo da última execução (`FileCatalog`, em `utils.rs`).
3. No Windows, com VSS ligado, a leitura vem da cópia-sombra (`vss.rs`).
4. O modo decide a gravação:
   - **Blocos (deduplicado)**: `deduplication.rs` corta os arquivos em blocos de 4 MB e grava só os novos em `blocks/`, mais um `.manifest.json` por backup.
   - **Completo, Completo Inteligente e Incremental**: zip ou pasta.
5. O envio fica em `src/backup/cloud/`: OpenDAL para S3 e Google Drive, `suppaftp` para FTP e `russh` para SFTP.
6. A retenção apaga os backups antigos (`src/backup/retention/`), e o coletor apaga os blocos que nenhum manifesto usa.
7. O resultado vai para o histórico e para as notificações. Arquivos que não puderam ser lidos fazem o backup terminar como `PARTIAL`.

No **envio direto**, pastas e blocos sobem sem cópia local; a fila de blocos guarda no máximo uns 32 MB na memória.

## Instalação no Windows

O instalador registra a tarefa agendada `BahckupManagerDaemon` e acrescenta a pasta ao PATH. A tarefa nasce ligada ao logon do usuário; quando o daemon sobe, ele a converte para iniciar com a máquina, como SYSTEM. A conversão espera a chave dos segredos ficar acessível ao serviço ([decisão](decisoes/segredos-em-repouso.md)).
