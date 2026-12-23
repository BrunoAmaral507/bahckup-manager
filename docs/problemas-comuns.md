# Problemas comuns

## O VSS falha ou arquivos em uso ficam de fora (Windows)

Abrir o terminal como administrador não resolve: quem cria a cópia-sombra é o daemon. Confira a tarefa agendada:

```powershell
(Get-ScheduledTask -TaskName "BahckupManagerDaemon").Principal.RunLevel
```

- `Highest`: está certo, o problema é outro. Veja `startup_errors.log` na [pasta de dados](arquitetura.md#pasta-de-dados).
- `Limited`: o daemon roda sem privilégio. Abra o programa como administrador uma vez e ligue **Iniciar com o sistema** em Configurações.

Para rodar sem VSS e sem o aviso no histórico, desligue **Usar VSS** na tarefa.

## A interface diz que o serviço não está em execução

Ligue **Iniciar com o sistema** em Configurações. No Linux, confira com `systemctl --user status bahckup-manager`.

## O Windows Defender removeu o programa

Até a 1.0.1, o Defender podia acusar `Behavior:Win32/Persistence.A!ml` e pôr o `bahman.exe` em quarentena, porque o serviço recriava a própria tarefa agendada. A configuração e o histórico não são apagados. Instale a versão mais nova por cima. O aviso pode aparecer uma última vez, sobre o arquivo antigo, durante a atualização.

Se acontecer com a versão mais nova, não libere o arquivo: abra uma issue com o nome da ameaça e a versão do programa.

## A tela aparece quebrada ou com caracteres estranhos

Use o Windows Terminal, o Alacritty ou outro terminal moderno. O Prompt de Comando antigo não desenha a interface direito.

## A verificação ou a restauração diz que a senha é outra

O backup foi feito antes de uma troca de senha. Digite a senha antiga na tela de restauração.

## Os backups pararam e o log diz que os segredos não puderam ser abertos

- **Os segredos vieram de outro computador:** abra a interface e digite a Senha de Recuperação de Segredos.
- **A senha certa não abre:** nas versões até a 1.0.1, trocar a senha de recuperação podia inutilizar os segredos guardados. Feche a pergunta com `Esc` e digite de novo a chave de criptografia, depois as credenciais da nuvem e o token de notificação. O daemon volta sozinho assim que o primeiro segredo é salvo, por isso comece pela chave. Use a mesma chave de antes, para os backups antigos continuarem abrindo.

## A tarefa diz "Nenhum arquivo para copiar"

A origem está vazia ou as exclusões tiram tudo. O caso mais comum é um disco externo ou de rede que não foi montado.

## Os backups Incrementais antigos não são apagados

Eles saem quando uma cópia completa **sem falhas** os substitui. Se o log diz "Cópia completa com falhas", algum arquivo não pôde ser lido, e a única cópia dele pode estar num backup antigo. Ligue o VSS, ou exclua da tarefa o arquivo que vive em uso.

## Dois computadores com a mesma nuvem

Dê nomes diferentes às tarefas ou use uma pasta remota para cada computador. Com o mesmo nome na mesma pasta, a retenção de um apaga os backups do outro.

Atualize todos os computadores que dividem a pasta: a 1.0.1 não avisa que está enviando, e outro pode apagar um bloco de que ela precisa.

**"GC Nuvem adiado" que não some:** um computador parou no meio de um envio e deixou na pasta um arquivo `_enviando-...`. Ele sai no próximo backup daquela tarefa e deixa de valer depois de 30 dias. Se o computador não existe mais, pode apagá-lo.

## O programa diz que não conseguiu ler o `config.json`

Ele não mexe no arquivo. Feche o que o estiver usando (sincronização, antivírus, editor) e abra de novo. Se o arquivo estiver danificado, renomeie-o para começar do zero.

## O seletor de pasta não abre no Linux

Ele depende do `xdg-desktop-portal`. Aperte `Esc` para desistir e digite o caminho com `Enter`.
