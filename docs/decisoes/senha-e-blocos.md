# O nome do bloco diz com que senha ele foi gravado

**Contexto**: os blocos se chamavam só pelo SHA-256 do conteúdo. Depois de trocar a senha ou a compressão, o backup novo reaproveitava blocos gravados com a configuração antiga. O backup terminava como `SUCCESS`, mas nenhuma senha sozinha abria tudo.

**Decisão** (2026-12-13): o bloco se chama `<sha256>-<variante>`. A variante, calculada por `variante` (`src/backup/encryption.rs`), resume a chave e a compressão. Mudou a senha, muda o nome, e o bloco é gravado de novo. `abrir_bloco` continua abrindo os blocos antigos, sem variante, e só aceita o resultado se o SHA-256 bater com o nome.

**Por quê**: cada backup fica inteiro com uma senha só, e os já feitos não precisam ser tocados.

**Descartado**:

- Cifrar de novo os blocos existentes: exigiria baixar e reenviar tudo, e uma queda no meio deixaria o backup misturado.
- Proibir a troca de senha: deixaria sem saída quem teve a senha exposta.

**Medido**: o problema foi reproduzido num teste antes da correção. Hoje `e2e_dedup_trocar_senha_ou_compressao_mantem_tudo_restauravel` o cobre. O espaço extra depois da troca não foi medido; no pior caso é o de um backup completo, até a retenção apagar os antigos.
