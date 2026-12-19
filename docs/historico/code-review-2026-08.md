# Code Review Exaustivo — Bahckup Manager

**Data:** 2026-08-15
**Escopo:** 100% dos arquivos de código do projeto — 55 arquivos `.rs` (13.607 linhas) + 5 arquivos de build/instalador (334 linhas) = **60 arquivos, ~13.941 linhas**.
**Metodologia:** cada arquivo foi lido por inteiro (não por amostra) e avaliado contra: bugs lógicos, segurança, tratamento de erro, concorrência/async, performance, qualidade/manutenibilidade, dependências, testes e consistência. Complementado com `cargo check`, `cargo test`, `cargo clippy` e `cargo audit`.
**Nenhuma correção foi aplicada nesta rodada** — apenas relato, para revisão conjunta antes de qualquer mudança.

---

## Status das correções (atualizado em 2026-08-15, após aplicação)

Após revisão conjunta, **32 dos 33 itens** foram corrigidos e validados (`cargo check` + `cargo clippy` limpos, 138/138 testes passando). O item #30 (avisos de manutenção em dependências transitivas) foi investigado a fundo e ficou documentado como não-corrigível no momento sem uma mudança desproporcional ao risco — ver nota na seção correspondente. Detalhe de cada correção nas seções correspondentes mais abaixo.

| # | Item | Status |
|---|---|---|
| 1 | Path traversal (Zip Slip) na restauração | ✅ Corrigido — `safe_join()` compartilhado, aplicado nos 6 pontos afetados |
| 2 | Restore/Verify ignoram chave/compressão por-job | ✅ Corrigido — `resolve_encryption_key`/`resolve_dedup_compression` compartilhados |
| 3 | Trocar Pasta de Dados não redireciona o banco | ✅ Corrigido — `database::reopen_at()`, erro de cópia agora é checado |
| 4 | `parse_duration` rejeita "10s" | ✅ Corrigido — sufixo de segundos adicionado |
| 5 | Chave de criptografia falha silenciosamente para sem-criptografia | ✅ Corrigido — agora aborta o backup (fail-closed) |
| 6 | Falhas parciais registradas como "SUCCESS" | ✅ Corrigido — novo status "PARTIAL", propagado do dedup e da cópia local |
| 7 | Credenciais de nuvem sem zeroize | ✅ Corrigido — `Drop` com zeroize em `CloudSettings` |
| 8 | `notify_success` nunca chamado | ✅ Corrigido — ligado em `engine.rs`, com notificação de "PARTIAL" também |
| 9 | `russh`/`russh-cryptovec` CVE alta | ✅ Corrigido — upgrade para russh 0.60.3 (API ajustada: `AuthResult`, `Handler` nativo) |
| 10 | `quick-xml` duplicado com DoS alta | ✅ Corrigido — via upgrade do `opendal` para 0.58 |
| 11 | `quinn-proto` memory exhaustion | ✅ Corrigido — resolvido via `cargo update` |
| 12 | Algoritmo GFS duplicado 3x | ✅ Corrigido — `compute_gfs_keep_set()` compartilhado |
| 13 | Derivação de chave duplicada na TUI | ✅ Corrigido — junto com o item 2 |
| 14 | `is_startup_enabled` não detecta tarefa desabilitada | ✅ Corrigido — `Get-ScheduledTask` em vez de `schtasks /Query` |
| 15 | Corrida (TOCTOU) no lock do daemon | ✅ Mitigado — marcador em arquivo com debounce de 10s (`should_skip_daemon_elevation`) fecha a janela prática; a corrida em nível de SO permanece (inerente ao design de mutex nomeado), mas já era inofensiva |
| 16 | Exclusão de Perfil de Nuvem sem confirmação | ✅ Corrigido — nova tela `ConfirmDeleteCloudProfile` |
| 17 | Resultado do OAuth pode ir para formulário errado | ✅ Corrigido — `oauth_target` valida o formulário antes de aplicar |
| 18 | `JobStatus::read` bloqueia por job a cada frame | ✅ Corrigido — cache atualizado a cada 500ms, não por frame |
| 19 | Enums via `{:?}` em vez de `.display()` | ✅ Corrigido — `RetentionMode`/`CloudProvider` ganharam `.display()` |
| 20 | Textos hardcoded em português | ✅ Corrigido — `cloud_profiles.rs` (tabela, formulário, toasts) e o popup de confirmação de exclusão de perfil agora usam `Locale`, junto com Logs/Warning/Dry Run/Settings já corrigidos antes |
| 21 | `fix_sftp.rs` script morto | ✅ Corrigido — arquivo removido |
| 22 | `BahmanError` nunca usado | ✅ Corrigido — `error.rs` e dependência `thiserror` removidos |
| 23 | Path com aspas quebra elevação do daemon | ✅ Corrigido — aspas simples escapadas |
| 24 | `std::thread::sleep` em `#[tokio::main]` | ✅ Corrigido — `tokio::time::sleep` |
| 25 | `VssSnapshot::drop` bloqueante | ✅ Corrigido — `spawn_blocking` no Drop |
| 26 | Colisão de prefixo de nome entre jobs | ✅ Corrigido — `backup_belongs_to_job()` compartilhado, exige timestamp `AAAAMMDD_HHMMSS` válido após o prefixo, não só `starts_with` |
| 27 | Parsing silencioso no formulário de job | ✅ Corrigido — `parse_u32_or_warn()` mostra toast listando os campos com valor inválido (campo vazio continua silencioso, não é erro) |
| 28 | `let should_upload = should_upload;` redundante | ✅ Corrigido |
| 29 | Scripts de build elevam sem necessidade | ✅ Corrigido — elevação removida de `build.ps1`/`build-installer.ps1` |
| 30 | Avisos de manutenção/unsoundness em deps transitivas | ⚠️ Não corrigível no momento — investigado a fundo, ver nota atualizada na seção original: `async-std` é forçado pelo próprio `opendal-service-ftp` (não pela nossa escolha de feature), e o único caminho para tirar `lru`/`paste` seria um upgrade major do `ratatui` (0.26→0.30, breaking em toda a TUI) |
| 31 | Chamadas de banco inconsistentes (spawn_blocking) | ✅ Corrigido — o log final de sucesso/parcial em `backup/mod.rs` agora usa `spawn_blocking`, igual ao caminho de "SKIPPED" e ao padrão de `engine.rs` |
| 32 | `smart_install_check()` stub morto | ✅ Corrigido — removido |
| 33 | Sem log persistente de falha de inicialização do daemon | ✅ Corrigido — `log_startup_failure()` grava em `startup_errors.log` na pasta de dados quando a elevação do daemon falha 3x ou o `init_db()` falha em modo daemon (cenários antes só reportados via stderr, invisível com console oculto) |

**Bônus não listado no relatório original:** `cargo audit` caiu de **9 vulnerabilidades para 1** (a única restante, `rsa` RUSTSEC-2023-0071, não tem fix disponível upstream ainda).

---

## Sumário executivo

| Severidade | Qtde |
|---|---|
| 🔴 Crítico | 1 |
| 🟠 Alto | 7 |
| 🟡 Médio | 11 |
| 🟢 Baixo | 14 |

**O achado mais importante do projeto**, de longe, é o **#1 (Zip Slip / path traversal na restauração)** — uma vulnerabilidade real de escrita de arquivo fora da pasta de destino, acionável a partir de um `.zip`, `manifest.json` ou listagem de nuvem malicioso/comprometido.

O segundo padrão mais significativo, que se repete **três vezes** de forma independente, é que **restore, verify e a restauração granular ignoram a chave de criptografia e a configuração de compressão por-job**, olhando só para as configurações globais — o backup funciona corretamente com chave por-job, mas a leitura de volta (verificação e restauração) não.

---

## 🔴 CRÍTICO

### 1. Path traversal (Zip Slip) na restauração de backups

**Arquivos:** `src/backup/restore.rs:239` (`restore_zip`), `src/backup/restore.rs:1113` (`restore_selected_from_zip`), `src/backup/restore.rs:136` (`restore_deduplicated`), `src/backup/restore.rs:718` (`restore_selected_from_blocks`), `src/backup/cloud/download.rs:130` (`download_folder_opendal`), `src/backup/cloud/download.rs:166` (`download_folder_sftp`)

**Descrição:** Em todos esses pontos, um nome de entrada vindo de uma fonte **não confiável** (nome de entry dentro de um `.zip`, chave `rel_path` de um `manifest.json`, ou nome de arquivo/pasta retornado por uma listagem remota de S3/FTP/SFTP) é usado diretamente em `restore_dest.join(nome)` / `local_dest.join(...)`, sem checar se contém `..` ou é um caminho absoluto. `Path::join` do Rust, ao receber um caminho absoluto, **substitui inteiramente** o destino base; sequências `../` também escapam normalmente do diretório de destino.

**Cenário de exploração concreto:** um `.zip` de backup baixado da nuvem (ou um `manifest.json`, ou uma listagem de pasta remota) com uma entrada nomeada `../../../../Windows/System32/algumacoisa.dll` faz a restauração escrever fora da pasta escolhida pelo usuário. Isso é explorável se: (a) as credenciais de nuvem do usuário forem comprometidas e um invasor plantar um backup malicioso no bucket/FTP/SFTP configurado, (b) um servidor SFTP malicioso/comprometido responder a uma listagem de diretório com nomes maliciosos, ou (c) alguém com acesso de escrita à pasta local de destino plantar um `.zip`/`manifest.json` malicioso.

**Evidência de que o app já está ciente do risco:** `tui/app/settings.rs:176` sanitiza o campo `cloud_folder_name` removendo `..` explicitamente — mas essa mesma cautela não foi aplicada aos caminhos vindos de dentro dos arquivos restaurados.

**Sugestão de correção:** para cada função, antes de escrever, validar que o `dest_path` final (após `.join()` e canonicalização, ou comparando componentes) permanece dentro de `restore_dest`/`local_dest` — rejeitar/pular entradas com componentes `..` ou paths absolutos. Para os casos de zip, considerar usar `ZipArchive::extract()` (que já sanitiza internamente) em vez de iteração manual por entrada, se a granularidade de progresso não for essencial.

---

## 🟠 ALTO

### 2. Restore, Verify e restauração granular ignoram chave/compressão por-job

**Arquivos:** `src/backup/verify.rs:67-69` e `84-89`, `src/tui/screens/restore.rs:114-145`, `src/tui/screens/restore_browser.rs:144-175`

**Descrição:** `backup/mod.rs` e `backup/deduplication.rs` resolvem corretamente a chave de criptografia e a compressão priorizando `job.encryption_key`/`job.enable_compression` quando definidos (`use_global_encryption`/`use_global_compression == false`). As **três** rotinas que fazem o caminho inverso (ler os dados de volta) — `verify_job_integrity`, e as telas de Restore/Restore Browser da TUI — só olham `global_settings.encryption_key` e `global_settings.enable_compression`, nunca o job.

**Impacto:**
- **Verify:** para um job com senha/compressão específica diferente da global, a verificação periódica de integridade tenta descriptografar/descomprimir com a chave errada e **reporta falsamente TODOS os blocos como corrompidos** — um alarme falso de perda de dados. O caminho de compressão é diretamente alcançável via UI (toggle "Compactação" no formulário de job, mesmo em modo Deduplicado); o de chave é alcançável ao configurar uma chave por-job antes de trocar o modo do job para Deduplicado, ou editando `config.json` manualmente.
- **Restore/Restore Browser:** o usuário precisa saber e digitar manualmente a senha exata usada naquele job específico — a UI não indica isso nem auto-preenche a partir de `job.encryption_key`.

**Sugestão de correção:** extrair a lógica de resolução de chave/compressão de `backup/mod.rs` (linhas ~201-206 e ~87-95) para uma função compartilhada (ex: `resolve_encryption_key(job, global)` / `resolve_compression(job, global)`) e reutilizá-la nos três locais de leitura.

### 3. Trocar "Pasta de Dados" não redireciona o banco de dados

**Arquivo:** `src/tui/app/settings.rs:211-252`, `src/database.rs:8-27`

**Descrição:** `database.rs` guarda a conexão SQLite em `static DB_CONN: OnceLock<Mutex<Connection>>`, inicializada **uma única vez** por processo. Quando o usuário troca "Pasta de Dados" em Configurações, o código chama `crate::database::init_db()` esperando reabrir o banco na nova pasta — mas `OnceLock::get_or_init` só executa o inicializador na primeira chamada de qualquer função de `database::*` durante toda a vida do processo; chamadas seguintes retornam a conexão já aberta na pasta **antiga**. Resultado: a TUI mostra "Pasta de dados alterada com sucesso!" mas logs/histórico continuam sendo lidos e escritos no local antigo até o app ser **reiniciado**.

**Bônus relacionado:** o `history.db` é copiado via `fs_extra::dir::copy` (linha 223) **enquanto ainda está aberto pelo próprio processo** (a conexão do `DB_CONN` nunca é fechada antes da cópia), e o `Result` é descartado (`let _ =`) — uma cópia parcial/inconsistente do banco falha silenciosamente, sem qualquer indicação ao usuário.

**Sugestão de correção:** fechar/descartar a conexão atual antes de copiar (ou usar o backup API do próprio SQLite), e substituir o `OnceLock` por uma estrutura que permita reabrir a conexão em um novo caminho (ex: `Mutex<Option<Connection>>` reconstruído sob demanda), ou documentar claramente que a mudança só reflete após reiniciar o app e checar o `Result` da cópia antes de mostrar sucesso.

### 4. `parse_duration` rejeita o formato que a própria UI sugere

**Arquivo:** `src/tui/app/input_helper.rs:3-20`, `src/i18n.rs` (`settings_interval`, `form_interval`)

**Descrição:** Os placeholders da UI dizem literalmente `"Intervalo (ex: 10s, 30m, 2h)"`, mas `parse_duration` só reconhece sufixos `m/min/minuto(s)`, `h/hora(s)`, `d/dia(s)` — **não existe nenhum branch para `"s"`/segundos**. Um número puro sem sufixo (`"10"`) é tratado como segundos, mas `"10s"` (o exemplo do próprio texto de ajuda) cai no `_ => None`. O caller (`apply_settings_input`) simplesmente ignora o valor quando o parse falha, sem nenhum erro visível — o campo parece "não fazer nada".

**Sugestão de correção:** adicionar `"s" | "seg" | "segundo" | "segundos" => Some(num)` ao match, e considerar mostrar um toast de erro quando o parse falhar (hoje falha silenciosamente).

### 5. Chave de criptografia cai silenciosamente para "sem criptografia" se a derivação falhar

**Arquivo:** `src/backup/mod.rs:201-206`

**Descrição:** `raw_key.and_then(|k| crate::backup::encryption::derive_key(k).ok())` descarta qualquer erro de `derive_key` (Argon2) e retorna `None` — fazendo o backup prosseguir **sem criptografia** mesmo que o usuário tenha configurado uma senha, sem nenhum aviso. A probabilidade de `derive_key` falhar é baixa (só em condições internas do Argon2), mas o padrão é "falhar aberto" numa operação de segurança — o ideal é falhar fechado.

**Sugestão de correção:** se `job.encryption_key`/`global_settings.encryption_key` não estiver vazio e `derive_key` falhar, abortar o backup inteiro com erro explícito, em vez de prosseguir sem criptografia.

### 6. Falhas parciais de cópia/leitura são registradas como "SUCCESS"

**Arquivos:** `src/backup/mod.rs:287-313` (cópia local), `src/backup/deduplication.rs:98-113` (dedup)

**Descrição:** No modo de cópia local sem compressão, se alguns arquivos falharem ao copiar (`fs::copy` retorna erro), o código incrementa `copy_errors`, manda um aviso pelo canal de log efêmero (`tx`), mas **continua normalmente** até o fim — e a linha final grava `log_execution_full(..., "SUCCESS", ...)` no histórico persistente, independente de `copy_errors`. O mesmo padrão existe em `backup_deduplicated_blocks`: se `File::open`/`f.read` falhar no meio de um arquivo, o loop interno faz `break`, e o `manifest.files.insert(rel_path, file_blocks)` roda **mesmo assim** — o manifesto passa a descrever um arquivo truncado como se estivesse completo, e uma restauração posterior desse "backup" produz um arquivo cortado sem nenhum erro.

**Impacto:** o usuário vê "SUCCESS" e "0 Erros" no dashboard mesmo quando parte dos dados não foi de fato copiada/backupeada — quebra a garantia básica de uma ferramenta de backup.

**Sugestão de correção:** propagar a contagem de erros para o log persistente (status `"PARTIAL"` ou `"SUCCESS_WITH_ERRORS"` em vez de `"SUCCESS"` quando `copy_errors > 0`), e em `deduplication.rs`, não inserir `file_blocks` no manifesto se o arquivo não foi lido por completo (ou marcar o arquivo como incompleto).

### 7. Credenciais de nuvem armazenadas em texto puro, sem zeroize

**Arquivo:** `src/models/cloud.rs:39-51`

**Descrição:** `CloudSettings` (access_key, secret_key, refresh_token do Google) é serializado sem criptografia dentro de `config.json`, ao contrário da `encryption_key` de backup, que pelo menos tem `Drop + zeroize` em `GlobalSettings`/`JobConfig` (`models/config.rs:635-644`). `CloudSettings` não tem `Drop`/zeroize algum. Qualquer processo/usuário com acesso de leitura ao `config.json` (ou a um backup dele) obtém as credenciais de S3/FTP/SFTP/Google em claro.

**Sugestão de correção:** adicionar `Drop` com `zeroize()` para os campos sensíveis de `CloudSettings`, e considerar (como melhoria futura maior) criptografar esses campos em repouso usando a própria `encryption_key` do usuário como decisão de produto — vale confirmar com o usuário se esse nível de proteção é desejado antes de implementar.

### 8. "Notificar em Sucesso" nunca dispara para backups normais

**Arquivo:** `src/notifications.rs:3-43` (função `notify_success` comentada), `src/engine.rs:161-183`

**Descrição:** `notify_success` existe apenas como código **comentado** ("TODO: Para uso futuro"). Só `notify_error` e `notify_verify` são de fato chamados (confirmado via busca no projeto inteiro). O toggle "Notificar em Sucesso" na tela de Configurações é real e funcional — mas só afeta a notificação de Verify (recurso periódico, raro), nunca um backup normal bem-sucedido. Um usuário que ativa essa opção esperando ping a cada backup fica sem notificação alguma na prática.

**Sugestão de correção:** implementar a chamada a `notify_success` no fluxo de sucesso de `engine.rs` (ou `backup/mod.rs`), reaproveitando o código já escrito (só descomentar e ajustar).

---

## 🟡 MÉDIO

### 9. `russh`/`russh-cryptovec` com vulnerabilidade de alta severidade sem patch minor disponível

**Arquivo:** `Cargo.toml:21-24` (`russh = "0.46"`, `russh-keys = "0.46"`)

`cargo audit` aponta **RUSTSEC-2026-0154** (russh, alocação de 32 bits sem limite) e **RUSTSEC-2026-0153** (russh-cryptovec) como severidade **alta (7.5)**, exploráveis por um servidor SFTP malicioso/comprometido — e esse projeto se conecta ativamente a servidores SFTP configurados pelo usuário. O fix requer `>=0.60.3`, um salto de versão maior (0.46→0.60) que provavelmente exige mudanças de código, já que a API do `russh` mudou entre essas versões. Vale planejar a migração.

### 10. `quick-xml` duplicado na árvore de dependências com DoS de alta severidade

Duas versões diferentes (`0.37.5` e `0.38.4`) coexistem via dependências transitivas (provavelmente `opendal`), ambas afetadas por **RUSTSEC-2026-0194** (tempo quadrático) e **RUSTSEC-2026-0195** (alocação sem limite) — severidade alta, relevante porque XML de resposta S3 vem de um endpoint remoto configurável pelo usuário. Corrigido a partir de `0.41.0`; requer atualizar `opendal` ou outras dependências que o puxam.

### 11. `quinn-proto` — memory exhaustion remoto

`RUSTSEC-2026-0185`, severidade alta — dependência transitiva provável de `reqwest`/OAuth do Google. Fix disponível em `>=0.11.15`, provavelmente resolvido apenas atualizando dependências de nível superior (não deveria exigir mudança de código).

### 12. Duplicação de código: algoritmo de retenção GFS copiado 3 vezes

**Arquivos:** `src/backup/retention/local.rs:52-143`, `src/backup/retention/mod.rs:169-217` (dentro de `apply_cloud_retention`), `src/backup/retention/ftp.rs:149-200` (dentro de `apply_ftp_retention`)

O algoritmo "ordenar por data, computar slots diário/semanal/mensal, marcar o que manter" está implementado de forma quase idêntica três vezes, com nomes de variáveis levemente diferentes. Qualquer correção futura no algoritmo GFS precisa ser replicada manualmente nos três lugares — risco real de divergência (já são cópias, não uma função compartilhada).

**Sugestão:** extrair para uma função pura `fn compute_gfs_keep_set(backups: &[(K, DateTime<Utc>)], gfs: &GFSConfig, tz: &str) -> HashSet<K>` genérica sobre o tipo da chave (path local ou string remota), chamada pelos três locais.

### 13. Duplicação de código: derivação de chave de criptografia na TUI

**Arquivos:** `src/tui/screens/restore.rs:117-147`, `src/tui/screens/restore_browser.rs:148-177`

O mesmo bloco de ~25 linhas ("se a senha digitada não estiver vazia, deriva; senão usa a chave global; senão sem chave") está copiado verbatim entre as duas telas. Reforça o achado #2 (ambos os lugares também compartilham o mesmo bug de ignorar a chave por-job).

### 14. `is_startup_enabled()` não detecta tarefa desabilitada

**Arquivo:** `src/system.rs:66-73`

`schtasks /Query /TN X` retorna sucesso (exit 0) mesmo se a tarefa existir mas estiver **desabilitada** — só falha se a tarefa não existir. Se o usuário desabilitar a tarefa manualmente pelo Agendador de Tarefas do Windows (sem excluí-la), a TUI continua mostrando "Iniciar com Windows: Sim", um estado que não reflete a realidade.

**Sugestão:** usar `schtasks /Query /TN X /V /FO LIST` e checar o campo `Status` na saída (`Ready`/`Disabled`), ou `Get-ScheduledTask` via PowerShell.

### 15. Toggle "Iniciar com Windows" pode sobrepor o `child` sem fechar handle corretamente em cenário de corrida entre TUI e daemon

**Arquivo:** `src/main.rs:52-72` (`try_acquire_daemon_lock`)

*(Nota: o vazamento de handle direto já foi corrigido nesta sessão anterior; o item remanescente é a janela de corrida TOCTOU: `main.rs:108-141` verifica se o daemon não está rodando, libera o lock, e só depois dispara a elevação/spawn do daemon — entre a liberação e o daemon real conseguir travar o lock, uma segunda instância do TUI lançada nesse intervalo pode também decidir "daemon não está rodando" e disparar um segundo prompt de UAC. O segundo processo `--daemon` acaba saindo graciosamente (`std::process::exit(1)`) ao falhar em adquirir o lock, então não há dano a dados — só um prompt de UAC duplicado ocasional em uma janela de corrida estreita.)*

**Atualização:** um mutex nomeado do Windows não pode ser "repassado" de um processo para outro sem inheritance de handle (via `SECURITY_ATTRIBUTES`/linha de comando), o que seria um redesenho grande para um risco já classificado como inofensivo. Em vez disso, adicionado `should_skip_daemon_elevation()` em `main.rs`: um marcador em arquivo (`daemon_elevation.marker`) com debounce de 10s — se outra instância já disparou uma tentativa de elevação nos últimos 10s, a nova instância não tenta de novo. Também removido o `sleep(100ms)` antes da *primeira* tentativa de spawn (só entre retries agora), encurtando ainda mais a janela entre soltar o lock e o daemon conseguir adquiri-lo. Isso fecha a janela prática (múltiplas instâncias lançadas quase juntas por um usuário/script) sem eliminar a corrida em nível de SO — que continua inofensiva mesmo se ocorrer.

### 16. Exclusão de Perfil de Nuvem sem confirmação

**Arquivo:** `src/tui/screens/cloud_profiles.rs:67-75`

`KeyCode::Delete` remove o perfil imediatamente, sem nenhum popup de confirmação — ao contrário de Jobs (confirmação dupla) e Logs (corrigido nesta sessão). Além disso, nenhum job que referencia esse perfil (`JobCloudOption::Profile(id)` ou `global_cloud_profile`) é atualizado/avisado — a referência fica órfã (degrada para "Perfil (Não encontrado)" na exibição, mas o job para de enviar para a nuvem silenciosamente).

### 17. Resultado do OAuth do Google pode ser aplicado ao formulário errado

**Arquivo:** `src/tui/screens/cloud_profiles.rs:316-330`, `src/tui/mod.rs:191-205`

O fluxo OAuth roda em background (até 3 minutos de espera) e, ao concluir, escreve `app.profile_form.refresh_token = token` incondicionalmente — não verifica se o usuário ainda está editando o mesmo perfil ou sequer na mesma tela. Se o usuário navegar para editar/criar outro perfil dentro dessa janela de até 3 minutos, o token OAuth pode ser gravado no formulário errado.

### 18. `JobStatus::read` bloqueia a thread de render por job, a cada frame

**Arquivo:** `src/models/status.rs:44-81`, usado em `src/tui/screens/dashboard.rs:400`

Chamado uma vez por job, em toda renderização do Dashboard (via `TcpStream::connect_timeout`/leitura síncrona, sem cache quando o daemon está online). Para poucos jobs o custo é baixo (conexão loopback), mas escala linearmente com o número de jobs configurados e pode chegar a ~100ms por job se o daemon estiver lento para responder (timeout de leitura de 50ms + conexão de até 50ms), bloqueando o frame inteiro.

**Sugestão:** aplicar o mesmo padrão já usado para logs (`last_log_refresh`, 1x/segundo) — cachear o status por job e só reconsultar em um intervalo fixo, não a cada frame.

### 19. Enums exibidos via `{:?}` (Debug do Rust) em vez de método `.display()` — nunca traduzem

**Arquivos:** `src/tui/screens/settings.rs:231`, `src/tui/screens/job_form.rs:219`, `src/tui/screens/cloud_profiles.rs:108,396`

`RetentionMode` e `CloudProvider` são os únicos enums do projeto sem um método `.display(&Language)` como todos os outros (`BackupMode`, `UploadMode`, `BackupFormat`, etc. têm). O código usa `format!("{:?}", ...)`, mostrando os identificadores brutos do Rust ("Simple"/"GFS"/"S3"/"Ftp"/"Sftp"/"GoogleDrive") — funciona por coincidência em inglês, mas nunca localiza para PT-BR e é inconsistente com o padrão do resto do código.

---

## 🟢 BAIXO

### 20. Interface incompleta: vários textos hardcoded em português, ignorando o idioma selecionado

**Arquivos:**
- `src/tui/screens/logs.rs:260-264` — rodapé da tela de Logs ("Excluir", "Limpar Todos", "Exportar (CSV/JSON)") ignora `locale.logs_footer` (que existe, mas nunca é usado).
- `src/tui/screens/popups.rs:315-349` (`ui_warning`) — popup inteiro de aviso de primeira execução é 100% hardcoded em português; o parâmetro `_locale` é explicitamente marcado como não-usado.
- `src/tui/screens/popups.rs:277-313` (`ui_dry_run_popup`) — popup do Dry Run inteiro hardcoded, função nem recebe `locale` como parâmetro.
- `src/tui/screens/settings.rs:180,192,231-235` — labels "Porta IPC (Status/TCP)", "Backups Simultâneos (Máx)", "Modo de Retenção", "GFS: Dias/Semanas/Meses", "Log de Debug (Arquivo)" hardcoded.
- `src/i18n.rs:28` — `#[allow(dead_code)]` no topo da struct `Locale` mascara os warnings de campo não-usado que teriam apontado exatamente para o caso do `logs_footer` acima.

Um usuário que troca para English continua vendo texto em português nesses pontos.

**Atualização:** durante a aplicação das correções, `src/tui/screens/cloud_profiles.rs` (tabela de perfis, formulário de perfil, toasts de OAuth) e o popup `ui_confirm_delete_cloud_profile` em `popups.rs` também foram encontrados 100% hardcoded — corrigidos junto com os itens acima, com ~28 novos campos em `Locale` (`cloud_profiles_*`/`cloud_profile_*`).

### 21. `src/bin/fix_sftp.rs` é um script de migração morto

Referencia `src/backup/cloud.rs`, um arquivo que não existe mais desde que o módulo virou `src/backup/cloud/{mod,ftp,sftp,opendal,download}.rs`. Compila como binário todo `cargo build`, sem nenhuma utilidade — se executado hoje, entra em pânico no primeiro `.unwrap()`. Remover.

### 22. `BahmanError` (`src/error.rs`) nunca é usado

Definido com `thiserror`, mas nenhuma função do projeto o constrói ou retorna — todo o código usa `Result<T, String>` ou `anyhow::Result`. Ou remover o arquivo, ou migrar os módulos de backup para usar esse tipo (mudança maior, fora do escopo desta review).

### 23. `main.rs:124` — path com aspas simples quebra a elevação do daemon

`Start-Process -FilePath '{}' ... -Verb RunAs` interpola `exe_path.display()` dentro de um literal PowerShell de aspas simples sem escapar `'`. Se o caminho de instalação contiver um apóstrofo (ex: pasta pessoal com nome como "O'Brien"), a elevação do daemon falha com erro de sintaxe. Baixo risco prático (path padrão de instalação não tem aspas), mas frágil.

### 24. `std::thread::sleep` dentro de `#[tokio::main]` sem `.await`

**Arquivo:** `src/main.rs:113-115`

O retry loop de spawn do daemon usa `std::thread::sleep` em vez de `tokio::time::sleep(...).await`, bloqueando um worker thread do runtime Tokio. Impacto prático baixo (acontece só na inicialização, antes de qualquer outra tarefa relevante rodar), mas é o idioma errado dentro de uma função async.

### 25. `VssSnapshot::drop` roda PowerShell síncrono dentro de contexto async

**Arquivo:** `src/backup/vss.rs:11-15`

`Drop::drop` chama `delete_shadow_copy`, que roda `Command::new("powershell").output()` (bloqueante, pode levar segundos via WMI) — e esse drop acontece dentro de uma task async (`execute_backup`). Bloqueia um worker thread do Tokio por job que usa VSS.

### 26. Backup crítico e não-crítico compartilham a mesma verificação de prefixo de nome frágil

**Arquivos:** vários (`backup/utils.rs:104`, `retention/local.rs:19,65`, `restore.rs:53`, etc.)

O padrão `name.starts_with(&format!("{}_", job.name))` é repetido por todo o código para identificar arquivos pertencentes a um job. Dois jobs cujos nomes fazem um ser prefixo do outro com underscore (ex: "Backup" e "Backup_2") podem ter arquivos contados/processados incorretamente entre si em `calculate_total_storage`. Risco baixo (exige nomes de job especificamente colidentes) mas real.

**Atualização:** investigação mostrou que os call sites de `retention/local.rs`, `retention/cloud.rs` e `retention/ftp.rs` já eram protegidos na prática — todos chamam `parse_date_from_name()` logo em seguida, que exige o restante do nome bater exatamente com o formato `%Y%m%d_%H%M%S` do `chrono`, então "Backup_2_20260101_120000" já falhava a parsear como data de "Backup" e era descartado. Os que **não** tinham essa segunda checagem e eram genuinamente vulneráveis: `backup/utils.rs:163` (`calculate_total_storage`), `backup/verify.rs:155` (`find_latest_manifest`) e as 4 checagens em `backup/restore.rs:64-98` (`discover_snapshots`, a lista de snapshots disponíveis pra restaurar — o mais sensível dos seis, já que uma colisão ali podia oferecer para restauração um backup do job errado). Corrigido com uma função compartilhada `backup_belongs_to_job()` em `backup/utils.rs`, que exige que o restante do nome comece com um timestamp `AAAAMMDD_HHMMSS` válido (15 caracteres, dígitos ASCII), aplicada nos 6 pontos vulneráveis. 4 testes novos cobrindo o caso de colisão específico.

### 27. Parsing silencioso com fallback em vários campos do formulário de job

**Arquivo:** `src/tui/app/jobs.rs:204,226-228`

`retention_limit.parse::<u32>().unwrap_or(3)` e os três campos GFS (`unwrap_or(7/4/12)`) — se o usuário digitar algo não-numérico, o valor é silenciosamente substituído pelo default, sem nenhum aviso de que a entrada foi rejeitada.

**Atualização:** adicionado `parse_u32_or_warn()` em `tui/app/jobs.rs`, usado nos 4 campos. Campo vazio continua caindo no default sem aviso (é o caso normal de "não preenchido"); um valor não-vazio que falha ao parsear (ex: "abc", "-5") agora dispara um toast listando os campos problemáticos, mas ainda salva com o default — não bloqueia o fluxo, só avisa. 4 testes novos.

### 28. `redundant redefinition of a binding` (clippy)

**Arquivo:** `src/backup/mod.rs:189`

`let should_upload = should_upload;` — sobra de refatoração, não faz nada.

### 29. `build.ps1`/`build-installer.ps1` elevam para Administrador sem necessidade

Rodar `cargo build --release` como Administrador é desaconselhado pela própria comunidade Rust — pode deixar arquivos de cache do Cargo com permissões de admin, causando erros de permissão em builds futuros não-elevados pelo mesmo usuário. A elevação parece ter sido copiada do padrão usado em outros scripts do projeto que genuinamente precisam de admin (instalação), mas compilar localmente não precisa.

### 30. `cargo-audit`: avisos de manutenção/unsoundness em dependências transitivas

`async-std` (não mantido), `paste` (não mantido), `anyhow 1.0.102` (unsoundness em `downcast_mut()` — API não usada diretamente neste projeto, risco baixo), `event-listener`, `lru` (duas advisories de unsoundness), `spin` (yanked) — todas transitivas, nenhuma com exploração direta conhecida a partir do código deste projeto. Vale revisar na próxima atualização de dependências (`cargo update`), mas nenhuma ação urgente.

**Atualização:** investigado se dava para eliminar os dois avisos restantes (`async-std`, `paste`/`lru`) e concluí que não, no momento, sem mudanças desproporcionais para o risco:
- **`async-std`** vem de `suppaftp` (nosso cliente FTP direto, `AsyncFtpStream`). Cogitei trocar a feature `"async"` (async-std) por `"tokio"` — mas `opendal-service-ftp` (usado para upload direto-pra-nuvem via `opendal`) já força `suppaftp` com a feature `async-std-rustls-ring` independente do que a gente escolher para a nossa própria dependência direta (Cargo unifica features por versão de crate). `async-std` continuaria no grafo de qualquer jeito — só sai se o `opendal` migrar a implementação de FTP dele, o que não está sob nosso controle.
- **`paste`/`lru`** vêm de `ratatui 0.26.3` (nossa versão pinada). A versão mais recente do `ratatui` é 0.30 — um upgrade de 4 minor versions com breaking changes conhecidos (`Frame::size()` → `Frame::area()`, mudanças na API do `Terminal`, etc.) que tocaria praticamente todo arquivo em `tui/screens/`. Isso é um projeto à parte, não algo pra encaixar como correção pontual — recomendo tratar como uma tarefa dedicada, com tempo pra testar cada tela manualmente depois.

Nenhuma das duas tem exploração conhecida a partir deste projeto; ficam documentadas para a próxima janela de manutenção de dependências.

### 31. Inconsistência: algumas chamadas de banco bloqueantes rodam direto em contexto async, outras via `spawn_blocking`

**Arquivos:** `src/backup/mod.rs:353` (`log_execution_full` direto), vs. `src/engine.rs:169-173` (via `spawn_blocking`)

Impacto prático baixo (SQLite local, escrita rápida), mas o padrão é inconsistente dentro do mesmo módulo.

**Atualização:** o log final de sucesso/falha-parcial em `execute_backup` (`backup/mod.rs`) agora também roda em `tokio::task::spawn_blocking`, igual ao caminho de "SKIPPED" logo acima (que já usava) e ao padrão de `engine.rs`.

### 32. `system.rs::smart_install_check()` é um stub vazio mantido como chamada morta

**Arquivo:** `src/main.rs:105`, `src/system.rs:148-151`

Comentário no próprio código diz "Instalação agora gerenciada pelo Inno Setup" — a função só retorna `Ok(())`. A chamada em `main.rs` poderia ser removida junto com a função, mas isso é puramente cosmético.

### 33. Nenhum log persistente de falhas de inicialização do daemon

**Arquivos:** `src/main.rs:176` (`database::init_db()?`), modo daemon roda com janela oculta (`ShowWindow(hwnd, 0)`)

Se `init_db()` ou o carregamento inicial de config falhar no modo daemon, o processo simplesmente encerra (retorno de `Err` de `main()`) sem deixar rastro em nenhum arquivo de log — o console está oculto e o `daemon.log` só é criado se `debug_log` já estiver ativado nas configurações (que não vão ser lidas se a falha for justamente ao carregar config). Um usuário com o daemon não iniciando não tem como diagnosticar a causa.

**Atualização:** adicionado `log_startup_failure(context, detail)` em `main.rs`, que grava uma linha timestampada em `startup_errors.log` (na pasta de dados, independente de `debug_log`) nos dois pontos que hoje falham silenciosamente: (1) `database::init_db()` retornando erro em modo daemon, e (2) as 3 tentativas de elevar/spawnar o daemon via PowerShell falhando. O carregamento de config não foi incluído porque já tem fallback para config padrão (não é um caminho de falha silenciosa).

---

## Arquivos analisados (60/60)

**src/backup/**
- ✅ `mod.rs`, `context.rs`, `utils.rs`, `validation.rs`, `encryption.rs`, `compression.rs`
- ✅ `deduplication.rs`, `dryrun.rs`, `export.rs`, `garbage_collector.rs`, `oauth.rs`, `verify.rs`, `vss.rs`, `cloud_index.rs`
- ✅ `restore.rs`
- ✅ `cloud/mod.rs`, `cloud/download.rs`, `cloud/ftp.rs`, `cloud/opendal.rs`, `cloud/sftp.rs`
- ✅ `retention/mod.rs`, `retention/cloud.rs`, `retention/ftp.rs`, `retention/local.rs`, `retention/opendal.rs`, `retention/sftp.rs`

**src/models/**
- ✅ `mod.rs`, `config.rs`, `cloud.rs`, `status.rs`

**src/tui/app/**
- ✅ `mod.rs`, `state.rs`, `settings.rs`, `jobs.rs`, `restore.rs`, `input_helper.rs`

**src/tui/screens/**
- ✅ `mod.rs`, `dashboard.rs`, `logs.rs`, `settings.rs`, `job_form.rs`, `popups.rs`, `restore.rs`, `restore_browser.rs`, `cloud_profiles.rs`

**src/tui/**
- ✅ `mod.rs`, `theme.rs`

**src/ (raiz)**
- ✅ `main.rs`, `engine.rs`, `error.rs`, `database.rs`, `system.rs`, `i18n.rs`, `notifications.rs`

**src/bin/**
- ✅ `fix_sftp.rs`

**Build/instalador**
- ✅ `Cargo.toml`, `build.rs`, `build.ps1`, `build-installer.ps1`, `installer/setup.iss`

**Dependências**
- ✅ `cargo audit` (Cargo.lock, 515 crates escaneados)

Todos os 60 arquivos do inventário foram lidos por inteiro. Nenhum arquivo foi pulado ou tratado como "óbvio demais".

## Onde a confiança de cobertura é menor

- **Testes de integração real com provedores de nuvem** (S3/FTP/SFTP/GDrive reais) não foram executados — a análise dos módulos `cloud/*` e `retention/{ftp,opendal,sftp}.rs` é por leitura de código, não por execução contra um servidor real. Isso é o que permitiu encontrar o achado #1 por inspeção, mas também significa que comportamentos que só aparecem em runtime contra um servidor real (timing, respostas malformadas específicas de cada provedor) não foram verificados.
- **`cargo clippy`** rodou uma vez; os únicos achados não cobertos aqui já estavam listados nas seções acima (os demais eram só sobre a posição dos meus próprios módulos de teste no arquivo, sem relevância).
- **Rastreamento de CVEs em dependências transitivas profundas** (ex: exatamente qual caminho de código do `opendal` usa `quick-xml`) não foi seguido linha a linha — a avaliação de risco é baseada na superfície de uso conhecida (S3/XML) descrita nas próprias advisories, não em um trace completo da árvore de chamadas.

---

## Adicional: Criptografia em repouso para segredos (item #7 revisitado)

O item #7 original ("credenciais de nuvem sem zeroize") foi corrigido só parcialmente na rodada de correções — zerar da memória (`zeroize`), mas os segredos continuavam em **texto puro** no `config.json` em disco. Depois de comparar com uma tentativa alternativa (branch `codex/correcoes-integridade-seguranca`, que usava só DPAPI) e o usuário levantar dois problemas reais que aquela tentativa não resolvia — portabilidade pra uma instalação nova e o que acontece com dados já criptografados quando a chave muda — foi implementada uma solução completa de **criptografia de envelope**. Plano detalhado em `C:\Users\user\.claude\plans\preciso-de-um-code-piped-anchor.md` (arquivado); resumo:

- **`src/secrets/` (novo módulo)**: `dpapi.rs` (FFI `CryptProtectData`/`CryptUnprotectData`), `envelope.rs` (formato binário de `secrets.key`/`secrets.dat`, geração de DEK, derivação Argon2 com salt aleatório dedicado), `cache.rs` (cache da DEK em processo com auto-recuperação), `mod.rs` (orquestração: `inject`/`persist`/`protect_for_disk`/`migrate_if_needed`/`unlock_with_passphrase`/`set_recovery_passphrase`/`remove_recovery_passphrase`).
- **`src/models/config.rs`**: `AppConfig::load()`/`save()`/`save_merged()`/`save_and_trigger_jobs()` chamam o módulo internamente — transparente para o resto do código, que continua tratando os campos como strings normais. Novo campo `secrets_needs_unlock` (não persistido).
- **`src/main.rs`**: `secrets::migrate_if_needed()` chamado uma vez na inicialização, migra `config.json` de versões anteriores (texto puro) para `secrets.dat`/`secrets.key`.
- **TUI**: nova linha em Configurações ("Senha de Recuperação de Segredos"), popup de desbloqueio na inicialização (`Screen::UnlockSecrets`, só aparece se necessário), fluxo de 2 passos pra definir/trocar a senha (`Screen::SetRecoveryPassphrase`), confirmação pra remover (`Screen::ConfirmRemoveRecoveryPassphrase`).
- **Invariante crítica garantida por construção**: `secrets::inject()` retorna `()`, nunca `Result` — estruturalmente impossível de fazer `AppConfig::load()` retornar `Err` por causa de DPAPI indisponível/senha errada (o que faria `main.rs` sobrescrever a config inteira com uma em branco).
- **Rotação regenera a DEK** (não só reenvolve) — uma cópia antiga de `secrets.key`/`secrets.dat` + a senha antiga realmente param de funcionar depois de trocar a senha, não é só cosmético.
- 32 novos testes automatizados (`cargo test`, todos em Windows real — os testes de DPAPI são roundtrips genuínos, não simulados): wrap/unwrap DPAPI e por senha, ida-e-volta completa persist→inject, migração idempotente, rotação (DEK muda, senha antiga para de funcionar), auto-recuperação do cache após rotação por outro processo, `secrets.key` corrompido nunca panica e preserva o resto da config. **170/170 testes no total**, `cargo check`/`cargo clippy` limpos.
