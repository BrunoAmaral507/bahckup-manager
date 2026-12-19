# Segurança

**Português** · [English](SECURITY.en.md)

## Como relatar uma falha

Não abra uma issue pública. Use **Security → Report a vulnerability** neste repositório (relato privado do GitHub). Inclua a versão, o passo a passo e o que um atacante conseguiria fazer.

Respondo assim que puder. Uma falha confirmada recebe correção, versão nova e um aviso publicado depois que a correção estiver disponível.

## Versões que recebem correção

Só a versão mais recente.

## O que entra

- Criptografia dos backups e proteção dos segredos (`src/backup/encryption.rs`, `src/secrets/`).
- Restauração de arquivos vindos da nuvem: caminho que escapa da pasta de destino, zip malicioso.
- Credenciais de nuvem e de notificação gravadas em disco ou em log.
- O daemon elevado e a porta local de comunicação com a interface.

## Limites conhecidos

São decisões do projeto, não falhas a relatar:

- **Só o modo Blocos (deduplicado) é cifrado.** Os modos completo, completo inteligente e incremental gravam e enviam os arquivos abertos.
- **Salt fixo na chave dos backups.** É o que deixa o mesmo bloco ser reaproveitado entre máquinas. O custo: quem tiver blocos cifrados pode testar um dicionário de senhas contra todas as instalações de uma vez. Use uma frase longa.
- **Segredos presos à conta do Windows.** O `secrets.dat` é protegido com a DPAPI. Quem já roda programas com essa conta, ou como administrador, consegue lê-lo. Entre a criação dos segredos (ou a troca da senha de recuperação) e a primeira vez que o daemon sobe como serviço, outra conta do mesmo computador também consegue.
- **Segredos presos à conta no Linux.** O `secrets.dat` é cifrado com a chave de `~/.config/bahckup-manager/local.key` (permissão 600). Quem lê os arquivos dessa conta, ou o root, lê a chave.
