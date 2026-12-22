# Bahckup Manager

**Português** · [English](README.en.md) · [Novidades](CHANGELOG.md) · [Segurança](SECURITY.md)

Gerenciador de backup para Windows e Linux que roda no terminal. Você define o que copiar, para onde e quando. A partir daí, um daemon em segundo plano faz os backups sozinho, na hora marcada, mesmo com a interface fechada ou sem ninguém logado.

O destino pode ser um disco local ou de rede, um servidor SFTP ou FTP, um serviço compatível com S3 (como Cloudflare R2 ou MinIO) ou o Google Drive. No modo **Blocos**, cada arquivo é dividido em pedaços, e um pedaço já guardado não é enviado de novo. Arquivos repetidos e backups diários quase iguais ocupam pouco espaço a mais. Esses pedaços são comprimidos e, se houver senha, cifrados antes de sair da máquina, e aí o destino não vê o conteúdo.

A interface de texto, toda pelo teclado, serve para configurar as tarefas, acompanhar o progresso, ver o histórico e restaurar um backup inteiro ou só alguns arquivos. Como não depende de janela gráfica, funciona igual num PC e num servidor acessado por SSH. Quando um backup termina ou falha, o programa pode avisar por Telegram ou webhook.

É para quem cuida das próprias máquinas e quer backups automáticos, cifrados e fora do computador, sem pagar por um serviço nem depender de um programa com interface gráfica.

## A ideia

O objetivo era um gerenciador de backup **leve e robusto**: que faça o serviço sem ficar consumindo a máquina enquanto espera a hora do próximo backup.

- **Leve.** É um executável só, sem .NET, Java, Python ou navegador embutido. Parado, o daemon ocupa poucos megabytes de memória: medido no Windows, cerca de 19 MB de conjunto de trabalho e 3 MB de memória própria. No Windows, o backup roda por padrão no modo segundo plano do sistema, com CPU, disco e memória na prioridade mínima, e o programa que você está usando tem sempre a preferência. Dá para desligar em Configurações, na opção **Backup em prioridade baixa**.
- **Robusto.** Quem faz o backup é o daemon, separado da interface. Fechar o terminal, perder a conexão SSH ou a interface travar não interrompe nada. Os backups podem ser conferidos e testados numa restauração simulada, e cada versão passa por centenas de testes automáticos no Windows e no Linux antes de sair.

O nome junta *backup* com **bah**, a interjeição gaúcha que serve para quase tudo: espanto, alívio, concordância. A ideia é o "bah" de alívio de quem perde um arquivo e descobre que tinha backup.

## Como funciona

São **dois processos** do mesmo executável, `bahman`:

| | Quem é | O que faz |
|---|---|---|
| **Daemon** | `bahman --daemon`, sem janela | Executa **todos** os backups, agendados e manuais |
| **Interface** | `bahman` | Configura, dispara, mostra o progresso e restaura |

"Executar agora" na interface não faz o backup ali: ela marca o horário e o daemon pega o serviço. Por isso a interface não precisa de administrador, e fechar o terminal não interrompe um backup.

Cada tarefa tem uma origem, um destino, um agendamento e um modo:

| Modo | O que guarda | Cifrado |
|---|---|---|
| **Blocos** (deduplicado) | Blocos únicos; arquivos repetidos ou iguais entre backups ocupam espaço uma vez só | **Sim**, se houver senha |
| Completo | Tudo, em zip ou pasta, a cada execução | Não |
| Completo inteligente | Tudo, mas só quando algo mudou | Não |
| Incremental | Só os arquivos novos ou alterados, com uma cópia completa de tempos em tempos | Não |

**Sobre a senha de criptografia:**

- **Só o modo Blocos (deduplicado) cifra.** Nos outros, os arquivos são gravados e enviados abertos, mesmo com senha configurada; o programa avisa no formulário e no log.
- **Use uma frase longa.** A chave usa um salt igual em todas as instalações, para o mesmo bloco ser reaproveitado entre máquinas. Uma senha curta fica mais fácil de descobrir por tentativa ([detalhes](SECURITY.md#limites-conhecidos)).
- **Trocar a senha não regrava os backups que já existem.** O backup seguinte grava tudo de novo com a senha nova; os anteriores continuam precisando da antiga, digitada na tela de restauração. **Guarde-a:** sem a senha não há como recuperar.

## Recursos

- **Destinos:** disco local ou de rede, S3 e compatíveis (MinIO, Cloudflare R2), SFTP, FTP e Google Drive.
- **Envio direto para a nuvem** ou com cópia local antes.
- **Arquivos em uso** copiados por Shadow Copy (VSS), só no Windows.
- **Compressão** ZSTD no modo Blocos e **criptografia** AES-256-GCM com Argon2id.
- **Retenção** por quantidade ou GFS (diária, semanal e mensal), no disco e na nuvem. No Incremental, a cópia completa se repete a cada tantos backups quantos a retenção guarda, e os anteriores a ela só saem quando nenhum backup guardado precisa deles.
- **Agendamento** por intervalo ou expressão cron (`0 3 * * *`).
- **Restauração** completa ou de arquivos escolhidos, simulação e verificação de integridade.
- **Notificações** por Telegram e webhook JSON.
- **Atualização com confirmação:** o painel avisa quando sai versão nova, e a tecla `U` baixa e confere o instalador. Nada é baixado sem você aceitar, e o aviso pode ser desligado em Configurações.
- Interface em português e inglês. Atalhos em [docs/teclas.md](docs/teclas.md).

## Instalando

Os instaladores ficam na página de [Releases](https://github.com/BrunoAmaral507/Bahckup-Manager/releases), com o arquivo `SHA256SUMS` para conferir o download.

### Windows

Execute `BahckupManager-X.Y.Z-setup.exe`. A instalação pede administrador uma vez; o uso diário, não.

O executável não tem assinatura digital, então o Windows pode mostrar "O Windows protegeu o computador": clique em **Mais informações → Executar assim mesmo**. Para conferir o arquivo antes:

```powershell
Get-FileHash .\BahckupManager-X.Y.Z-setup.exe -Algorithm SHA256
```

### Linux

Requer x86_64 e glibc 2.34 ou mais nova (Ubuntu 22.04, Debian 12, RHEL 9, Fedora 35 ou posteriores).

```bash
sha256sum -c SHA256SUMS --ignore-missing

# Debian, Ubuntu, Mint
sudo apt install ./bahman_X.Y.Z_amd64.deb
# Fedora, RHEL 9+ (no openSUSE: sudo zypper install)
sudo dnf install ./bahman-X.Y.Z.x86_64.rpm
# Outras: executável avulso
tar xzf bahman-X.Y.Z-linux-x86_64.tar.gz
sudo install bahman-X.Y.Z-linux-x86_64/bahman /usr/local/bin/
```

Depois rode `bahman`. Os dados ficam em `~/.local/share/bahckup-manager`, e o destino padrão é `~/Backups`.

- **Iniciar com o sistema**, em Configurações, cria uma unidade `systemd --user` e liga o *linger*, para o daemon rodar sem você logado.
- **Não há VSS no Linux:** um arquivo aberto por outro programa é copiado como estiver. Para bancos de dados, faça backup de um dump.

### Servidor sem interface gráfica

O programa roda inteiro no terminal, inclusive por SSH:

1. Instale o pacote como acima e rode `bahman`.
2. O seletor de pasta não abre sem desktop: selecione o campo, aperte `Enter` e digite o caminho.
3. Em Configurações (`c`), ligue **Iniciar com o sistema** e confira:

   ```bash
   systemctl --user status bahckup-manager
   loginctl show-user $USER -p Linger    # deve dar Linger=yes
   ```

   Se der `Linger=no`, rode `sudo loginctl enable-linger $USER`.

O daemon só lê o que o seu usuário pode ler: o que não puder fica de fora, e o backup aparece como `PARTIAL`. Sem systemd, "Iniciar com o sistema" não funciona, e no Alpine o executável não roda (musl).

### Google Drive

Exige um *OAuth Client ID* do tipo "Aplicativo para computador", criado por você no Google Cloud Console. O programa não traz credencial própria do Google.

Algo não funcionou? Veja [docs/problemas-comuns.md](docs/problemas-comuns.md).

## Compilando

Precisa do Rust estável ([rustup](https://rustup.rs)) e de um compilador C: no Windows, o Visual Studio Build Tools; no Linux, `build-essential` (no Fedora, `gcc gcc-c++ make`).

```bash
git clone https://github.com/BrunoAmaral507/Bahckup-Manager.git
cd Bahckup-Manager
cargo build --release --locked     # target/release/bahman
```

**Instalador do Windows**, com o [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
./scripts/build-installer.ps1      # installer/BahckupManagerSetup.exe
```

**Pacotes do Linux**, depois de compilar:

```bash
cargo install cargo-deb cargo-generate-rpm --locked
cargo deb --no-build               # target/debian/
cargo generate-rpm                 # target/generate-rpm/
```

O executável só roda em sistemas com glibc igual ou mais nova que a da máquina que o compilou. Os da Release são compilados no Ubuntu 22.04.

**Testes:**

```bash
cargo test --bin bahman            # rápidos
bash scripts/testa-tudo.sh         # daemon, VSS, arquivo grande, FTP, SFTP e S3 locais
```

O CI roda os dois conjuntos a cada envio, no Windows e no Linux, e nenhuma Release sai sem eles.

## Estrutura do repositório

```
├── src/
│   ├── main.rs             # entrada: escolhe entre interface e daemon
│   ├── engine.rs           # agendador do daemon
│   ├── database.rs         # histórico (SQLite)
│   ├── system.rs           # pasta de dados e início com o sistema
│   ├── atualizacao.rs      # aviso de versão nova
│   ├── notifications.rs    # webhook e Telegram
│   ├── i18n.rs             # textos em português e inglês
│   ├── models/             # configuração, perfis de nuvem e status
│   ├── secrets/            # cofre de senhas e senha de recuperação
│   ├── backup/             # backup, restauração, deduplicação, criptografia, VSS
│   └── tui/                # interface de terminal
├── installer/              # instalador do Windows (Inno Setup) e ícone
├── scripts/                # compilar, gerar o instalador e rodar os testes
├── docs/                   # documentação interna
└── .github/workflows/      # CI e publicação das Releases
```

Em `docs/`: [arquitetura](docs/arquitetura.md), [decisões](docs/decisoes/), [roadmap](docs/roadmap.md), [produto](docs/PRODUCT.md), [visual](docs/DESIGN.md), [testes manuais](docs/TESTING.md) e [padrões do projeto](docs/PADROES_DO_PROJETO.md).

## Origem e licenças

O código deste repositório é original, sob a licença [MIT](LICENSE). Nenhum código de terceiros foi copiado para dentro dele.

O executável inclui bibliotecas de terceiros, baixadas pelo Cargo e usadas sem modificação, sob licenças permissivas (MIT, Apache-2.0, BSD e semelhantes). Entre as principais: [ratatui](https://github.com/ratatui/ratatui) (interface), [tokio](https://github.com/tokio-rs/tokio) (execução assíncrona), [Apache OpenDAL](https://github.com/apache/opendal) (S3, Google Drive e FTP), [russh](https://github.com/Eugeny/russh) (SFTP), [SQLite](https://www.sqlite.org) (histórico) e [Zstandard](https://github.com/facebook/zstd) (compressão). A lista das principais está no [NOTICE](NOTICE) e os textos das licenças de todas, em [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

---

## Feito com auxílio de IA

Este projeto foi desenvolvido com auxílio do Claude, da Anthropic (modelos Opus 5, Opus 5.5 e Sonnet 5), na escrita e revisão do código, nos testes automatizados e na documentação. O que o programa faz, as decisões e a revisão final são humanas.
