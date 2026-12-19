# Segredos em repouso

**Contexto**: senhas de nuvem, a senha dos backups e os tokens ficavam em texto puro no `config.json`. No Windows, a interface roda como o usuário e o daemon como SYSTEM, e os dois precisam ler os mesmos segredos sem pedir nada.

**Decisão** (consolidada em 2026-12-05, com o Linux): uma chave aleatória por instalação cifra o `secrets.dat`. Ela fica em `secrets.key`, embrulhada de formas independentes (`src/secrets/envelope.rs`):

- pela conta do usuário e pela conta do serviço, com a DPAPI, no Windows;
- por `~/.config/bahckup-manager/local.key` (permissão 600), no Linux;
- pela senha de recuperação, se configurada.

No Windows, `garantir_acesso_do_servico` (`src/secrets/mod.rs`) cria uma ponte temporária amarrada à máquina. Na primeira vez que sobe como SYSTEM, o daemon a troca pelo próprio embrulho. Enquanto a ponte existe, outra conta do mesmo computador que leia o `secrets.key` consegue abrir os segredos.

**Por quê**: o daemon precisa subir sozinho, sem ninguém para digitar uma senha. Sem acesso aos segredos ele não executa backup nenhum, para não gravar sem a criptografia pedida.

**Descartado**: manter só o embrulho de máquina. Seria mais simples, mas deixaria os segredos abertos a qualquer conta do computador para sempre.

**Medido**: nada.
