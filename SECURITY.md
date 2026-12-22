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
- **Segredos presos à conta do Windows.** O `secrets.dat` é protegido com a DPAPI. Quem já roda programas com essa conta, ou como administrador, consegue lê-lo. Entre a criação dos segredos (ou a troca da senha de recuperação) e a primeira vez que o daemon sobe como serviço, a chave abre em qualquer conta do computador; o que impede a leitura é a permissão da pasta de dados, que o instalador dá só a quem usa o programa. Dados em `C:\ProgramData` (instalações antigas) ou numa pasta escolhida por você não têm essa proteção.
- **Quem usa o programa manda no serviço (Windows).** O daemon roda como SYSTEM e obedece ao `config.json`, que a conta do usuário edita. Essa conta consegue, portanto, copiar pastas a que não teria acesso. Não instale para uma conta em que você não confia.
- **Dois computadores na mesma pasta da nuvem.** A limpeza de blocos respeita os backups já terminados do outro computador, mas não um que esteja sendo enviado naquele instante. Prefira uma pasta remota para cada computador.
- **Segredos presos à conta no Linux.** O `secrets.dat` é cifrado com a chave de `~/.config/bahckup-manager/local.key` (permissão 600). Quem lê os arquivos dessa conta, ou o root, lê a chave.
