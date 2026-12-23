# Novidades

**Português** · [English](CHANGELOG.en.md)

## 1.1.0 — 2026-12

Correções de perda de dados. Atualize o quanto antes.

**Confira depois de atualizar**

- **Se você já definiu ou trocou a Senha de Recuperação de Segredos,** abra as Configurações e os perfis de nuvem e veja se a chave de criptografia e as senhas continuam lá. Um erro podia deixá-las ilegíveis, e os backups do modo **Blocos** seguiam sem criptografia. Agora os backups param até você digitar tudo de novo: comece pela chave de criptografia.
- **O primeiro backup de cada tarefa Incremental, Completo Inteligente ou Blocos** copia ou confere tudo de novo, uma única vez. No Incremental, isso refaz a base que a retenção pode ter apagado.
- **No Windows, só a conta que usa o programa e os administradores acessam a pasta de dados.** Outras contas do mesmo computador deixam de abrir a interface.

**O que mudou**

- **O Windows Defender não põe mais o programa em quarentena.** Ele tratava como malware o serviço que recriava a própria tarefa agendada, e os backups paravam. Agora a tarefa é criada uma vez, pelo instalador. Ao atualizar a 1.0.1, o aviso pode aparecer uma última vez, sobre o arquivo antigo.
- **A retenção do modo Incremental** não apaga mais arquivos de que outro backup precisa. Ela apagava o primeiro backup, a única cópia dos arquivos que nunca mudaram. Agora a tarefa faz uma cópia completa a cada tantos backups quantos a retenção guarda, e só então os anteriores saem. Com limite 5, são até 9 backups guardados e, por um tempo, duas cópias completas. **Um limite baixo numa tarefa frequente copia tudo muitas vezes:** com limite 3, de hora em hora, é uma cópia completa a cada 3 horas.
- **Restaurar um backup Incremental** traz de uma vez todos os arquivos daquela data. Antes, vinham só os copiados naquela execução. Arquivos que já tinham sido apagados da origem podem voltar.
- Uma restauração que falha (senha errada, arquivo danificado, rede) deixa os arquivos atuais como estavam.
- Abrir e confirmar um campo das Configurações sem mudar nada não troca mais a chave de criptografia nem o token do Telegram.
- Origem sem nenhum arquivo, como um disco que não foi montado, agora é erro, e um backup interrompido no meio não conta mais como backup. Os dois podiam empurrar os bons para fora da retenção.
- Trocar o destino, o nome ou a nuvem de uma tarefa faz um backup completo no lugar novo. Antes, a tarefa podia responder "nenhuma alteração" e deixar o destino vazio.
- A limpeza de blocos não apaga nada se não conseguir ler todos os backups, e respeita os blocos que outro computador ou outro destino usa na mesma pasta da nuvem.
- Blocos que sumiram da nuvem, ou que ficaram em outra conta, são enviados de novo.
- Trocar a conta do Google Drive, ou o usuário do FTP ou SFTP, envia tudo para o lugar novo. Antes, a tarefa podia responder "nenhuma alteração".
- **Dois computadores na mesma pasta da nuvem:** a limpeza de blocos espera o envio do outro terminar. Atualize todos eles, porque a 1.0.1 não avisa que está enviando.
- Tarefa com ponto no nome (`site.com`) em zip não grava mais sempre no mesmo arquivo. O formulário recusa nome repetido, retenção 0 e expressão cron inválida, e aceita o cron comum de 5 campos (`0 3 * * *`).
- **O programa não diz mais "salvo" quando a gravação falhou.** O aviso mostra o motivo, e o formulário continua aberto. Número ou intervalo inválido também não é mais trocado em silêncio.
- Quando uma restauração falha, o motivo e os arquivos que faltaram ficam na tela até você fechar.
- **Marcar todos e excluir** só atingem as tarefas que a busca mostra, e a confirmação lista os nomes. Antes, buscar "teste", marcar tudo e excluir apagava todas as tarefas.
- Editar uma tarefa pausada não a reativa mais, nem dispara um backup na hora. `r` numa tarefa pausada explica por que ela não roda.
- **Intervalo:** de 10 segundos a 10 anos. O valor 0 rodava sem parar, e um número gigante derrubava o programa.
- O serviço percebe toda mudança feita na interface, e um backup grande não atrasa mais as outras tarefas. No Linux, fechar o terminal não encerra o serviço iniciado pela interface.
- **Configurações** abre na hora no Windows. Antes, levava um ou dois segundos.
- **Janela baixa:** as Configurações e os formulários rolam junto com a seleção, e as teclas ficam sempre visíveis embaixo.
- **O fundo da interface agora é preto,** e não cinza. No Windows, isso acaba com a faixa preta que aparecia embaixo ao aumentar a janela com o mouse.
- `Ctrl+S` salva a tarefa e o perfil de nuvem, como o rodapé já dizia. Antes, só `F2` funcionava.
- Se o `config.json` não puder ser lido, o programa avisa em vez de apagar todas as tarefas.
- **FTP:** contas que não começam em `/` restauram o que enviaram, e pastas aninhadas funcionam no modo Blocos.
- **Google Drive:** envios de mais de uma hora não falham mais. **S3:** arquivos acima de 78 GB são aceitos.
- Depois de desbloquear os segredos em outro computador, o daemon volta com a chave certa.
- **Windows:** outras contas do computador não conseguem mais mudar as tarefas que o serviço executa como SYSTEM.

## 1.0.1 — 2026-12

A atualização pelo programa ficou mais simples no Linux.

- No Debian, Ubuntu e Fedora, **[Enter] Instalar** fecha a interface e instala a versão nova ali mesmo no terminal; o `sudo` pede sua senha. Antes, o programa só mostrava o comando para você copiar.
- Se você fechar o programa depois de baixar a atualização, a tecla `U` aproveita o arquivo já baixado em vez de baixar de novo. Vale também no Windows.

## 1.0.0 — 2026-12

Primeira versão pública, para Windows e Linux.

- Um daemon faz os backups na hora marcada, mesmo sem ninguém logado, e a interface no terminal configura, dispara e restaura.
- Dá para escolher entre os modos **Completo** (zip ou pasta), **Completo Inteligente**, **Incremental** e **Blocos**, que guarda uma vez só o que se repete.
- No modo **Blocos**, a **Chave de Criptografia** protege os backups com AES-256-GCM. A senha pode ser trocada: cada backup abre com a senha da época em que foi feito.
- Os backups vão para disco local ou de rede, S3 e compatíveis (MinIO, Cloudflare R2), SFTP, FTP e Google Drive.
- **Usar VSS** copia arquivos abertos por outros programas (só no Windows).
- A retenção apaga os backups antigos por quantidade ou por GFS, no disco e na nuvem.
- Você pode restaurar tudo ou só os arquivos escolhidos, simular um backup e verificar a integridade.
- Avisos de sucesso e de erro chegam por Telegram ou webhook.
- As senhas da nuvem ficam protegidas no computador, e a **Senha de Recuperação de Segredos** permite levá-las para outra máquina.
- `Ctrl+O` abre o seletor de pasta do sistema.
- O painel avisa quando sai versão nova, e a tecla `U` pergunta se você quer atualizar, baixa e confere o arquivo. Para desligar o aviso, use **Avisar de Versão Nova** em Configurações.
- A interface está em português e inglês.
