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

## A tela aparece quebrada ou com caracteres estranhos

Use o Windows Terminal, o Alacritty ou outro terminal moderno. O Prompt de Comando antigo não desenha a interface direito.

## A verificação ou a restauração diz que a senha é outra

O backup foi feito antes de uma troca de senha. Digite a senha antiga na tela de restauração.

## O seletor de pasta não abre no Linux

Ele depende do `xdg-desktop-portal`. Aperte `Esc` para desistir e digite o caminho com `Enter`.
