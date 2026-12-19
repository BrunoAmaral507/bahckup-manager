# Novidades

**Português** · [English](CHANGELOG.en.md)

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
