# O programa atualiza só com confirmação

**Contexto**: o painel avisava que havia versão nova, mas o usuário tinha de ir ao GitHub, escolher o arquivo e conferir a soma à mão.

**Decisão** (2026-12-14): a tecla `U` abre uma janela que pergunta. Com o aceite, `download` (`src/atualizacao.rs`) baixa o pacote da Release e confere o SHA-256. No Windows o programa abre o instalador, que pede administrador; no `.deb` e no `.rpm` ele fecha a interface e roda o `sudo apt` (ou `dnf`) no próprio terminal, onde o `sudo` pede a senha (desde a 1.0.1; antes só mostrava o comando). Um arquivo já baixado, com a soma certa, é aproveitado. Cópia portátil ou `.tar.gz` recebe só o link. Com backup ou restauração em andamento, não atualiza, porque o instalador encerra o daemon.

**Por quê**: o daemon roda como SYSTEM no Windows. Se instalasse sozinho, quem controlasse a conta do GitHub controlaria todos os computadores.

**Descartado**:

- Atualizar sem perguntar: pelo motivo acima, e porque uma versão com defeito chegaria a todos de uma vez.
- Pedir a senha de root dentro da interface: o programa passaria a lidar com ela. Por isso o `sudo` roda depois que a interface fecha, direto no terminal.

**Limite**: a soma vem da mesma Release que o arquivo. Ela pega download corrompido, não uma conta do GitHub invadida; para isso seria preciso assinar as versões.

**Medido**: download, soma e cancelamento são testados com um servidor local. De ponta a ponta, uma compilação 0.9.9 atualizou para a 1.0.0 da Release no Windows e no Debian, testado à mão em 2026-12-19.
