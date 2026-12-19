# Servidores FTP e SFTP locais para os testes E2E

Os testes `e2e_cloud_ftp` e `e2e_cloud_sftp` (`src/backup/e2e_tests/special.rs`) rodam
contra servidores de verdade. Estes dois scripts sobem esses servidores na própria
máquina, sem conta em nuvem nem credencial nova.

Eles já encontraram bugs que o compilador não alcança: pasta remota aninhada que não era
criada, arquivo remoto que nunca era fechado (backup "SUCCESS" que não restaurava) e
retenção que dizia ter apagado sem apagar.

## Jeito rápido

`bash scripts/testa-tudo.sh` (no Windows, pelo Git Bash) faz tudo o que está abaixo e
ainda roda o S3 simulado, o daemon, as telas e o arquivo grande. É o que o CI executa a
cada envio. O passo a passo manual serve para depurar um teste só.

## Preparar (uma vez)

```powershell
python -m venv .venv-testes
.\.venv-testes\Scripts\python.exe -m pip install pyftpdlib paramiko
```

## Subir os servidores

Cada um numa janela, e deixe rodando:

```powershell
.\.venv-testes\Scripts\python.exe scripts\test-servers\ftp_server.py  D:\backup-manager-tests\ftp-root  2121
.\.venv-testes\Scripts\python.exe scripts\test-servers\sftp_server.py D:\backup-manager-tests\sftp-root 2222
```

Usuário `bahman`, senha `senha-teste` nos dois. As pastas raiz são criadas se não
existirem.

## Rodar os testes

Os testes leem os perfis `FTP Local` e `SFTP Local` do `config.json` que estiver **ao lado
do executável de teste** (`get_data_dir()` usa a pasta do executável). Os dois perfis
apontam para `127.0.0.1` nas portas acima, com usuário e senha em texto puro — o que é
aceitável porque são servidores descartáveis, locais, sem dado nenhum.

```powershell
cargo test --bin bahman --no-run
copy target\debug\deps\bahman-*.exe <pasta-de-teste>\bahman-tests.exe
$env:BAHMAN_E2E_ISOLATED = "1"
$env:BAHMAN_E2E_ROOT     = "D:\backup-manager-tests\work"
& <pasta-de-teste>\bahman-tests.exe --ignored e2e_cloud_ftp  --nocapture --test-threads=1
& <pasta-de-teste>\bahman-tests.exe --ignored e2e_cloud_sftp --nocapture --test-threads=1
```

## Armadilha: portas passivas do FTP

O `ftp_server.py` usa a faixa **30000-30999** para as conexões de dados, e isso não é
arbitrário. A faixa efêmera do Windows é 49152-65535: se as portas passivas ficarem
dentro dela, o servidor tenta abrir uma porta que o cliente já usou e tudo falha com
`os error 10048` ("apenas uma utilização de cada endereço de soquete"). O erro parece bug
do aplicativo e não é — custou uma execução inteira até eu perceber.

Pelo mesmo motivo estes scripts usam Python em vez de Docker: sem NAT no meio, o FTP
passivo simplesmente funciona.
