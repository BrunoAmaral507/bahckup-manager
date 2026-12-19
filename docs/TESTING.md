# Testes Manuais Pendentes

> **Atualizado em 2026-12-13:** VSS com arquivo em uso, FTP, SFTP, S3 (simulado) e o daemon agora são automáticos: `bash scripts/testa-tudo.sh`, que o CI roda a cada envio. O que abaixo diz que eles não são automatizáveis ficou desatualizado. Continuam manuais o Cloudflare R2, o Google Drive, o instalador do Windows, o `.rpm` e o seletor de pastas.

Este documento lista o que **não** foi possível cobrir com testes automatizados (`cargo test`) e como validar manualmente. Motivo comum: dependem de rede real, credenciais de nuvem, privilégios de administrador do Windows, hardware/OS real (VSS), ou tocam o banco de dados/config **reais** da máquina (o que um teste automatizado não pode fazer sem risco de corromper seus dados de produção).

Para o que já está coberto por teste automatizado, veja `cargo test` — **138 testes** cobrindo retenção (Simples/GFS, incluindo o algoritmo compartilhado `compute_gfs_keep_set`), garbage collector, deduplicação, criptografia, compressão zip, restore (blocos/zip/pasta, incluindo rejeição de path traversal/Zip Slip e colisão de prefixo de nome via `backup_belongs_to_job`), scan de diretório, parsing de nomes/paths de nuvem, resolução de chave/compressão por-job (`resolve_encryption_key`/`resolve_dedup_compression`), parsing numérico do formulário de job com aviso (`parse_u32_or_warn`), notificações (curto-circuito e formatação), `parse_duration`/`format_duration_friendly`, e banco de dados (`database.rs`, logs e histórico de armazenamento).

> **Atualizado em 2026-08-15** após a rodada de correções do `historico/code-review-2026-08.md` — as seções abaixo foram revisadas para refletir o comportamento novo. Itens marcados **[NOVO]** testam comportamento que mudou nesta rodada e merecem atenção extra na próxima passada manual.

---

## 1. Volume Shadow Copy (VSS)

Não testável automaticamente: exige privilégio de Administrador e a API VSS do Windows, que não existe em ambiente de CI/sandbox.

**Como testar:**
1. Abra um arquivo grande (ex: um `.pst` do Outlook, ou qualquer arquivo que fique com lock exclusivo) e mantenha-o aberto/em uso.
2. Crie um job de backup com `VSS: Ativado` (ou `Global` com VSS global ligado) apontando para a pasta que contém esse arquivo.
3. Rode o backup **enquanto o arquivo está aberto**.
4. Verifique nos logs (`Logs` na TUI) a mensagem `VSS criado com sucesso: ...`.
5. Confirme que o arquivo foi copiado íntegro no destino, mesmo estando em uso na origem.
6. Teste também o caminho de falha: rode o mesmo backup em uma conta **sem** privilégio de administrador e confirme a mensagem de aviso `Falha ao usar VSS, recorrendo a cópia padrão` — e que o backup **continua** (fallback), não trava.
7. **[NOVO]** O `Drop` do snapshot VSS (limpeza da shadow copy via PowerShell) agora despacha em `spawn_blocking` quando há um runtime Tokio ativo, em vez de bloquear a thread síncrona. Rode vários backups com VSS em sequência rápida (um atrás do outro) e confirme que a TUI **não trava/congela** entre um backup e outro enquanto a shadow copy é limpa, e que `vssadmin list shadows` não acumula cópias órfãs depois.

## 2. Provedores de Nuvem (S3/MinIO, FTP, SFTP, Google Drive)

Não testável automaticamente: exige endpoint e credenciais reais.

> **[NOVO] Prioridade alta nesta rodada:** `russh` foi atualizado de 0.46 → 0.60 (major, API quebrada) e `opendal` de 0.55 → 0.58. A lógica de autenticação SFTP (`authenticate_password`) e a construção dos operators S3/FTP/GDrive (`Operator::new`) foram reescritas para a nova API. `cargo check`/`cargo test` cobrem que compila e que a lógica pura (parsing de path, resolução de chave) funciona, mas **nenhum teste automatizado fala com um servidor de verdade** — essa é a única forma de validar que o handshake real ainda funciona.

**Como testar (repita para cada provedor configurado):**
1. Crie um perfil de nuvem em `Ctrl+P` → cada provedor (S3, FTP, SFTP, GDrive).
2. Crie um job com `Modo de Upload: Staging Local`, rode um backup pequeno (~5 arquivos).
3. Confirme no console/dashboard do provedor que os arquivos apareceram na subpasta configurada (`cloud_folder_name`, padrão `BahckupManager`).
4. Rode o mesmo job novamente para gerar um segundo backup, depois reduza o `Retention` para 1 e rode de novo — confirme que a retenção **remota** apagou o backup mais antigo no provedor (não só localmente).
5. Repita o passo 3-4 com `Modo de Upload: Direto para Nuvem` (streaming), tanto para `Backup Completo/Zip` quanto para `Deduplicado em Blocos`.
6. Teste a **restauração**: apague a pasta local do backup e restaure a partir da nuvem (tela de Restore) — confirme que os arquivos voltam íntegros.
   - Restauração de um backup `.zip` vindo da nuvem.
   - Restauração de um backup em blocos (deduplicado) vindo da nuvem.
7. Teste o Garbage Collector remoto: com deduplicação + nuvem, apague/edite arquivos para gerar blocos órfãos, rode um novo backup, e confirme no provedor que os blocos não referenciados por nenhum manifesto foram removidos.
8. **[NOVO] Especificamente para SFTP** — a autenticação por senha e o fingerprint de host key mudaram de API:
   - Conecte pela **primeira vez** a um host SFTP novo e confirme que `known_hosts.json` (na pasta de dados) recebe uma entrada nova com o fingerprint (agora SHA-256/OpenSSH, formato `SHA256:...`).
   - Conecte de novo ao **mesmo** host e confirme que a conexão funciona normalmente (fingerprint bate).
   - Simule um host key trocado (edite manualmente o fingerprint salvo em `known_hosts.json` para um valor inválido) e confirme que a conexão é **recusada** com um erro claro (proteção contra MITM/TOFU), em vez de conectar silenciosamente.
   - Teste login com senha incorreta e confirme que o erro de autenticação é reportado (não trava nem é tratado como sucesso) — isso valida a troca de `authenticate_password()` para `.success()` na nova API.
9. **[NOVO] Especificamente para S3/FTP/GDrive** — confirme que a criação do client (`setup_opendal`) ainda funciona com credenciais válidas E que credenciais **inválidas** retornam um erro tratado (mensagem de erro na TUI), não um panic.

## 3. Notificações (Webhook e Telegram)

Os testes automatizados cobrem apenas o "curto-circuito" (não tenta rede se a URL/token estiver vazio). O envio real não é coberto.

**Como testar:**
1. Configure um Webhook do Discord/Slack (ou `https://webhook.site` para inspecionar o payload) em `Configurações → Webhook URL`.
2. Rode um backup com sucesso e um backup forçado a falhar (ex: aponte `source_path` para um caminho inexistente) — confirme que as duas notificações chegam com o conteúdo esperado.
3. Repita com um bot do Telegram (`bot_token` + `chat_id`) e confirme a formatação Markdown (especialmente nomes de job com caracteres especiais como `_` ou `*`, que devem chegar escapados e legíveis, não quebrando a mensagem).
4. Rode uma Verificação de Integridade (`verify_interval_hours` ou manual) em um backup com blocos corrompidos propositalmente (edite um arquivo dentro de `blocks/`) e confirme que a notificação de verificação reporta os blocos corrompidos/ausentes.
5. **[NOVO]** `notify_success` estava implementado mas nunca era chamado — agora é disparado em `engine.rs` ao final de todo job com `Ativar Notificações` ligado. Rode um backup 100% bem-sucedido e confirme que a notificação de **sucesso** chega (com tamanho e duração formatados, ex: "2.3 GB em 1m 45s"), não só a de erro.
6. **[NOVO]** Falhas parciais (alguns arquivos falharam mas o job terminou) agora geram um novo status `PARTIAL`, distinto de sucesso total e de falha total. Force uma falha parcial (ex: um dos arquivos de origem fica sem permissão de leitura no meio do backup, ou um arquivo é apagado durante a cópia) e confirme:
   - A notificação chega com uma mensagem de "conclusão parcial" (não como sucesso silencioso, nem como erro total).
   - O Dashboard mostra o job como `PARTIAL` em amarelo/aviso (mesma cor de `SKIPPED`), não verde nem vermelho.
   - A tela de Logs também mostra `PARTIAL` na cor de aviso.

## 4. Instalador (Inno Setup) e ciclo de vida do daemon

Não testável em CI: precisa rodar o instalador de verdade em uma máquina Windows limpa (ou VM).

**Como testar:**
1. Compile com `scripts/build.ps1`, gere o instalador com `scripts/build-installer.ps1` / Inno Setup, e instale em uma VM limpa.
2. Confirme: atalho criado, entrada no PATH, tarefa no Agendador de Tarefas do Windows registrada e habilitada, daemon sobe sozinho após o boot.
3. Abra a TUI e o daemon simultaneamente (dois processos): confirme que apenas **uma** instância do daemon fica de pé — é o comportamento que acabou de ser alterado (lock por arquivo → Mutex nomeado do Windows). Rode `bahman.exe --daemon` duas vezes seguidas no mesmo terminal e confirme que a segunda instância sai imediatamente (`process::exit(1)`) sem travar o primeiro processo.
4. Cenário de recuperação: finalize o processo do daemon de forma abrupta (Gerenciador de Tarefas → Finalizar Tarefa, não um encerramento limpo) e confirme que uma nova instância consegue assumir o lock e subir normalmente em seguida (valida que o Mutex nomeado não fica "preso" após um crash).
5. Desinstale e confirme que a tarefa agendada e os atalhos são removidos.
6. **[NOVO]** `is_startup_enabled()` foi reescrito para usar `Get-ScheduledTask` (checando o campo `State`) em vez de `schtasks /Query`, porque a versão antiga não detectava corretamente uma tarefa **desabilitada** (mas ainda existente). Teste especificamente:
   - Com a tarefa agendada criada e habilitada, confirme que `Configurações → Iniciar com Windows` mostra **habilitado**.
   - No Agendador de Tarefas do Windows, clique com o botão direito na tarefa do Bahckup Manager → **Desabilitar** (sem excluir). Reabra a TUI e confirme que agora mostra **desabilitado** (esse era o caso que a versão antiga errava, mostrando "habilitado" mesmo com a tarefa desligada).
   - Alterne o toggle pela TUI (`Configurações → Iniciar com Windows → Enter`) e confirme que o estado muda de forma assíncrona (com feedback visual de "processando"), sem travar a interface, e que o Agendador de Tarefas reflete a mudança.
7. **[NOVO]** Teste o caminho de elevação com um caminho de instalação que contenha aspas simples ou caracteres incomuns (ex: instale em `C:\Backup's Test\`) — o escapamento de `exe_path` na chamada PowerShell (`.replace('\'', "''")`) foi adicionado para esse cenário. Confirme que o daemon eleva e inicia normalmente mesmo com esse caminho.
8. **[NOVO]** Log persistente de falha de inicialização do daemon (`startup_errors.log`, na pasta de dados): antes, se o daemon falhasse ao iniciar (elevação recusada 3x, ou `init_db()` falhando), a única pista era `stderr`, invisível já que o daemon roda com janela oculta. Teste:
   - Force a falha de elevação: clique em **Não** no prompt do UAC quando o daemon tentar elevar (ou negue a permissão de outra forma) e confirme que `startup_errors.log` recebe uma linha `daemon_elevation_spawn: ...` — isso só ocorre após as 3 tentativas falharem, não na primeira negativa.
   - Force a falha de `init_db()`: renomeie/corrompa temporariamente o `history.db` para um arquivo inválido (não-SQLite) antes de rodar `bahman.exe --daemon` diretamente, e confirme que `startup_errors.log` recebe uma linha `database_init_db: ...` antes do processo encerrar.
   - Confirme que esse log é gravado **independente** de `debug_log` estar ativado (diferente do `daemon.log`, que só existe com debug ligado).
9. **[NOVO]** Debounce de elevação duplicada (`daemon_elevation.marker`, na pasta de dados): antes, se duas instâncias da TUI fossem abertas quase ao mesmo tempo (ex: dois atalhos clicados rapidamente) enquanto o daemon ainda não estava rodando, cada uma podia disparar seu próprio prompt de UAC. Teste — é uma condição de corrida, então precisa forçar a simultaneidade:
   - Com o daemon **parado** (finalize o processo `bahman.exe --daemon` no Gerenciador de Tarefas), abra duas instâncias da TUI o mais próximo possível uma da outra (dois terminais, comando disparado quase junto). Confirme que aparece **apenas um** prompt de UAC, não dois.
   - Confirme que ambas as instâncias da TUI abrem normalmente mesmo assim (o skip da elevação não impede a segunda instância de funcionar — ela só não tenta subir o daemon de novo).
   - Abra a TUI de novo mais de 10s depois (fora da janela de debounce) com o daemon ainda parado e confirme que o prompt de UAC aparece normalmente — o debounce não deve bloquear tentativas legítimas espaçadas no tempo.

## 5. `max_concurrent_backups` (limite de backups simultâneos)

O parsing/serialização já tem teste automatizado; o comportamento de **concorrência em tempo real** não.

**Como testar:**
1. Na tela de Configurações, ajuste `Backups Simultâneos (Máx)` para `1` (campo novo, categoria "Agendamento & Retenção").
2. Crie 3+ jobs apontando para pastas de tamanho razoável (alguns GB, para o backup demorar o suficiente para observar).
3. Force todos a rodarem ao mesmo tempo (dispare manualmente ou deixe o agendamento coincidir).
4. Observe no Dashboard/Logs que apenas 1 job roda por vez, os demais ficam enfileirados aguardando o `Semaphore`.
5. Repita com o valor em `3` (padrão) e confirme que até 3 rodam em paralelo, e um 4º job fica aguardando.

## 6. Migração de pasta de dados (`SystemDataDir`)

Lógica com vários efeitos colaterais (copia config, reabre DB, atualiza `boot.json`) — não coberta por teste automatizado porque mexe no `history.db`/`config.json` reais do processo.

> **[NOVO] Bug real corrigido nesta rodada:** antes, trocar a pasta de dados **não redirecionava de fato o banco** — a conexão `OnceLock` já estava inicializada e continuava apontando para o `history.db` antigo, então a TUI parecia migrar mas na verdade continuava lendo/escrevendo no lugar velho. Agora existe `database::reopen_at()`, que troca a conexão dentro do `Mutex` existente. Além disso, uma falha na cópia dos arquivos (`fs_extra::dir::copy`) antes era ignorada silenciosamente; agora aborta a migração com um toast de erro.

**Como testar:**
1. Com jobs e histórico de logs já existentes, vá em Configurações → "Pasta de Dados do Sistema" e aponte para uma pasta nova.
2. Confirme que `config.json` e `history.db` foram copiados para o novo local, que a TUI recarrega os jobs/logs sem precisar reiniciar, e que `boot.json` (na pasta antiga) agora aponta pra pasta nova.
3. **[NOVO]** Crie um log novo (rode um job) **depois** da migração e confirme que ele aparece no `history.db` da pasta **nova**, não da antiga (esse é o cenário que estava quebrado — antes o app continuava escrevendo no banco antigo até reiniciar).
4. Reinicie o app do zero e confirme que ele carrega da nova pasta.
5. **[NOVO]** Teste o caminho de falha: aponte a migração para um destino sem permissão de escrita (ex: uma pasta protegida do sistema) e confirme que aparece um toast de erro claro e que a pasta de dados **não** é trocada (o app continua usando a pasta antiga, sem ficar em estado inconsistente).

## 7. Testes de carga / dados reais

Os testes automatizados de deduplicação e compressão usam arquivos pequenos (bytes/KB) para rodar em milissegundos. Isso valida a **lógica**, mas não:
- Comportamento com arquivos grandes (múltiplos GB) cruzando várias iterações do buffer de 4MB.
- Throughput e uso de memória real em uma pasta com dezenas de milhares de arquivos.
- Comportamento do `FSYNC_BATCH_SIZE = 64` sob interrupção de energia real (matar o processo no meio de um backup grande e verificar que os blocos já sincronizados sobrevivem e o próximo backup não fica corrompido).

**Como testar:** rode um job de deduplicação apontando para uma pasta real de alguns GB, e depois um segundo backup incremental sobre a mesma pasta (poucas alterações) — confirme que o segundo backup é rápido (só processa deltas) e que o `garbage_collector` não apaga nada em uso.

## 8. **[NOVO]** Exclusão de Perfil de Nuvem (nova tela de confirmação)

Fluxo de UI/navegação da TUI — a lógica de "perfil em uso" é coberta por leitura de jobs em tempo real, não por teste automatizado.

**Como testar:**
1. Crie um perfil de nuvem (`Ctrl+P`) e associe-o a pelo menos um job.
2. Na lista de perfis, pressione `Delete` sobre esse perfil e confirme que aparece a nova tela `ConfirmDeleteCloudProfile` (antes o `Delete` apagava direto, sem confirmação).
3. Confirme que a mensagem de aviso aparece: *"Este perfil está em uso por pelo menos um job — ele deixará de enviar para a nuvem."*
4. Cancele (`Esc`/`N`) e confirme que o perfil **não** foi removido.
5. Confirme (`Enter`/`S`) e confirme que o perfil foi removido e que o job que o usava agora reflete a ausência do perfil (sem crash, sem referência pendurada).
6. Repita com um perfil **sem** nenhum job associado e confirme que a tela de confirmação aparece igual, mas **sem** o aviso de "em uso".
7. **[NOVO]** Toda a tela de Perfis de Nuvem (tabela, formulário, toasts de OAuth/erro, popup de confirmação de exclusão) era 100% hardcoded em português, ignorando o idioma selecionado. Troque `Configurações → Idioma` para `English`, abra `Ctrl+P` e confirme que **todos** os textos (cabeçalhos da tabela, labels do formulário, rodapé, mensagens de toast, popup de exclusão) aparecem em inglês — não deve sobrar nenhum texto em português nessa tela.

## 9. **[NOVO]** Autenticação OAuth (Google Drive) indo para o formulário certo

Bug corrigido: o resultado de um fluxo OAuth concluído em background podia ser aplicado ao formulário de perfil de nuvem **errado** se o usuário navegasse para editar outro perfil enquanto o OAuth ainda estava em andamento.

**Como testar:**
1. Em `Ctrl+P`, comece a criar/editar um perfil Google Drive e dispare o fluxo OAuth (abre o navegador).
2. **Antes** de completar o login no navegador, volte para a TUI e navegue para editar um perfil **diferente** (ou saia da tela de edição).
3. Complete o login OAuth no navegador.
4. Confirme que o token resultante **não** é aplicado ao perfil que está sendo editado agora (ele só deve ser aplicado se você ainda estiver na mesma tela/perfil que iniciou o fluxo). Volte ao perfil original e confirme que o token foi aplicado lá corretamente.

## 10. **[NOVO]** Cache de status de job no Dashboard (throttle de 500ms)

`JobStatus::read` fazia leitura de arquivo por job a cada frame de renderização (potencialmente 60x/segundo por job) — agora só atualiza a cada 500ms, e só na tela de Dashboard.

**Como testar:**
1. Configure vários jobs (5+) e deixe o Dashboard aberto enquanto um ou mais rodam.
2. Confirme que a barra de progresso/status ainda atualiza de forma fluida e correta (não "trava" nem fica desatualizada por mais de ~1s).
3. Com muitos jobs configurados, compare informalmente a responsividade da navegação da TUI (setas, troca de tela) antes/depois — não deve haver mais lentidão perceptível vinda da leitura de status em loop.

## 11. Path Traversal / Zip Slip (validação leve — lógica já coberta por teste automatizado)

A função `safe_join()` e sua aplicação nos 6 pontos de restore/download têm cobertura de teste automatizado (incluindo entradas maliciosas simuladas). Não é necessário testar manualmente a lógica de rejeição, mas vale uma validação de sanidade end-to-end pelo menos uma vez:

**Como testar:**
1. Restaure um backup `.zip` ou deduplicado **legítimo** normalmente e confirme que nada mudou no comportamento esperado (a correção não deve ter quebrado restaurações normais).
2. Se quiser validar o caminho de rejeição manualmente: crie um `.zip` de teste com uma entrada `../../teste.txt` (ferramentas como `7-Zip` com edição manual do nome da entrada, ou um script Python com `zipfile`) e tente restaurá-lo — confirme que a restauração falha com um erro claro em vez de escrever fora da pasta de destino.

## 12. **[NOVO]** Colisão de prefixo de nome entre jobs (validação leve — lógica já coberta por teste automatizado)

`backup_belongs_to_job()` tem 4 testes automatizados cobrindo o caso de colisão (`Backup` vs `Backup_2`). Vale uma validação de sanidade end-to-end, já que esse é o tipo de bug que só aparece com nomes de job específicos:

**Como testar:**
1. Crie dois jobs: um chamado `Backup` e outro chamado `Backup_2`, ambos com o mesmo destino local.
2. Rode um backup de cada um algumas vezes (para gerar múltiplos snapshots de cada).
3. Na tela de Restore do job `Backup`, confirme que **só** aparecem snapshots do job `Backup` na lista — nenhum de `Backup_2` deve aparecer misturado.
4. Confirme o mesmo na tela de Restore do job `Backup_2` (só os snapshots dele).
5. Vá em Configurações/Dashboard e confirme que o total de armazenamento (`calculate_total_storage`) de cada job soma apenas os arquivos que realmente pertencem a ele (compare com o tamanho real das pastas no disco).

## 13. **[NOVO]** Aviso de valor inválido no formulário de job

`parse_u32_or_warn()` tem 4 testes automatizados cobrindo a lógica de parsing/aviso. Falta só confirmar que o toast aparece de fato na TUI:

**Como testar:**
1. Em `Adicionar Job` (ou editar um existente), vá no campo `Retenção (Limite)` e digite um valor não-numérico (ex: "abc").
2. Salve o job (`F2`) e confirme que aparece um toast de aviso mencionando o campo com problema, e que o job foi salvo mesmo assim com o valor padrão (3).
3. Repita para os campos GFS (`GFS: Dias/Semanas/Meses`, se `Modo de Retenção` estiver em GFS) com valores inválidos — confirme que o toast lista **todos** os campos problemáticos de uma vez se mais de um estiver errado.
4. Confirme que deixar um campo **vazio** (não digitar nada) não gera nenhum aviso — só cai no padrão silenciosamente, como esperado.

## 14. **[NOVO]** Chave de criptografia e compressão por-job em Restore/Verify (bug de correção real)

A lógica de derivar a chave/compressão certa tem cobertura automatizada (`resolve_encryption_key`/`resolve_dedup_compression`), mas o comportamento **fim a fim** — Restore e Verificação de Integridade usando a chave/compressão específica de cada job, em vez de sempre cair na global — não tem como ser validado sem um job de verdade rodando. Esse era um bug de correção real (não só cosmético): antes, um job com senha **própria** (diferente da senha global) fazia a Verificação de Integridade reportar "corrupção" em blocos que na verdade estavam ótimos, só porque tentava abri-los com a chave errada.

**Como testar:**
1. Configure uma senha de criptografia **global** em `Configurações` (ex: "senha-global").
2. Crie um job com `Modo Deduplicado (Blocos)`, criptografia **ativada**, mas com uma senha **própria** diferente da global (ex: "senha-do-job") — desmarque "usar chave global" nesse job.
3. Rode um backup desse job.
4. Rode uma **Verificação de Integridade** nesse job e confirme que reporta sucesso (sem falsos positivos de corrupção) — isso valida que a verificação usou a senha do job, não a global.
5. Restaure esse backup (tela de Restore) e confirme que o campo de senha já vem **pré-preenchido** com a senha do job (não em branco, não com a senha global) — e que a restauração funciona sem precisar digitar nada.
6. **[Fail-closed]** Agora teste o caminho de segurança: configure um job com criptografia ativada mas deixe a senha (tanto do job quanto a global) **vazias**. Rode o backup e confirme que ele **falha/aborta com um erro claro**, em vez de silenciosamente salvar os dados **sem criptografia** (esse era o bug — antes, uma falha ao derivar a chave fazia o backup continuar "aberto" sem avisar).

## 15. **[NOVO]** Scripts de build não elevam mais para Administrador

`scripts/build.ps1` e `scripts/build-installer.ps1` pediam elevação (UAC) para simplesmente compilar o projeto — desnecessário e potencialmente problemático (cache do Cargo com permissões de admin pode causar erro de permissão em builds futuros não-elevados).

**Como testar:**
1. Rode `.\scripts\build.ps1` num terminal PowerShell **sem** "Executar como Administrador".
2. Confirme que **nenhum prompt de UAC aparece** e a compilação roda e termina normalmente.
3. Repita com `.\scripts\build-installer.ps1` (a geração do instalador em si via Inno Setup pode ainda precisar de permissões específicas dependendo de onde o Inno Setup está instalado, mas o `cargo build --release` embutido no script não deve mais pedir elevação).

## 16. **[NOVO]** Criptografia em repouso (senha de recuperação, DPAPI, rotação)

A lógica de criptografia/wrap/rotação tem 32 testes automatizados (incluindo roundtrips DPAPI **reais**, já que `cargo test` roda em Windows de verdade neste projeto). O que não dá pra automatizar é o cenário de máquina genuinamente diferente e o fluxo completo pela TUI.

**Como testar (fluxo básico, mesma máquina):**
1. Configure uma chave de criptografia global e/ou credenciais de um perfil de nuvem.
2. Abra o arquivo `config.json` (na pasta de dados) num editor de texto e confirme que os campos de segredo estão **vazios** — os valores reais agora ficam em `secrets.dat`/`secrets.key`, não mais em texto puro.
3. Feche e reabra a TUI — confirme que os campos continuam populados normalmente (decriptação silenciosa via DPAPI, sem nenhum prompt).
4. Em `Configurações → Senha de Recuperação de Segredos`, confirme que mostra "Não configurada". Pressione `Enter`, digite uma senha, confirme a mesma senha de novo — confirme o toast de sucesso e que o status muda pra "Configurada ✓".
5. Pressione `DEL` nessa linha, confirme a remoção — status volta pra "Não configurada". Confirme que os campos de segredo continuam acessíveis normalmente depois (a remoção não afeta o DPAPI, só tira a opção de recuperação portátil).

**Como testar (portabilidade — precisa de uma segunda máquina/VM Windows):**
6. Configure a senha de recuperação (passo 4 acima). Copie a pasta de dados inteira (`config.json` + `secrets.dat` + `secrets.key` + `history.db`) para uma segunda máquina/VM Windows.
7. Abra a TUI na máquina nova — confirme que aparece o popup "Desbloquear Segredos" automaticamente, antes de qualquer outra tela.
8. Digite a senha de recuperação certa — confirme que os campos de segredo aparecem preenchidos corretamente.
9. Feche e reabra a TUI **de novo** na máquina nova — confirme que dessa vez **não** aparece o popup (o DPAPI foi re-envolvido pra essa máquina no passo 8, então agora é silencioso).
10. Repita o passo 7-8 mas digite uma senha **errada** — confirme que dá erro claro e não corrompe nada (a senha certa continua funcionando numa nova tentativa).
11. Repita o passo 7 mas pressione `ESC` em vez de digitar a senha — confirme que o app abre normalmente com os campos de segredo em branco (mesmo comportamento de um campo nunca preenchido), sem travar nem apagar jobs/perfis de nuvem.

**Como testar (rotação com o daemon rodando):**
12. Com o daemon já rodando em background, rotacione a senha de recuperação pela TUI (`Configurações → Senha de Recuperação → Enter`, mesmo que já exista uma).
13. **Sem reiniciar o daemon**, dispare um backup que dependa de uma credencial de nuvem (upload direto). Confirme que o daemon consegue ler a credencial rotacionada normalmente (valida a auto-recuperação do cache descrita em `secrets/mod.rs`).

**Cenário irrecuperável (documentado, não é bug):**
14. Sem nunca ter configurado uma senha de recuperação, apague só o arquivo `secrets.key` (mantendo `secrets.dat`) na máquina original. Reabra a TUI — confirme que os campos de segredo ficam em branco (sem popup de desbloqueio, já que não há senha configurada pra oferecer) e o resto da configuração (jobs, perfis) continua intacto.
