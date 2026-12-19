# Salt fixo na chave dos backups

**Contexto**: para o mesmo bloco ser reaproveitado entre máquinas que usam o mesmo destino, a mesma senha precisa gerar a mesma chave em todas.

**Decisão** (2026-12-05, parâmetros; o salt vem da primeira versão do código, 2026-05-25): `derive_key` (`src/backup/encryption.rs`) usa Argon2id com um salt igual em todas as instalações. `argon2_fixo` escreve os parâmetros por extenso (19 MiB, 2 passagens, 1 via), e o teste `kdf_nao_mudou` os trava.

**Por quê**: sem isso não há deduplicação entre máquinas. Os parâmetros são fixos porque uma atualização da biblioteca poderia mudar os padrões e, com eles, a chave de todos os backups.

**Descartado**: um salt por instalação. Impediria testar um dicionário de senhas contra todos os usuários de uma vez, mas acabaria com a deduplicação entre máquinas. O que protege aqui é uma senha longa.

**Medido**: nada. O tempo de um ataque de dicionário não foi medido.
