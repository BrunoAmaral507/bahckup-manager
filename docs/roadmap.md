# Roadmap

## 1.0.0: primeira versão pública

Pronto quando:

- [x] os testes automáticos passam no Windows e no Linux;
- [x] o instalador, o `.deb`, o `.rpm` e o `.tar.gz` são gerados pelo workflow;
- [ ] a Release está publicada, com a soma dos arquivos conferida;
- [ ] o instalador foi testado num Windows limpo;
- [ ] um backup foi enviado e restaurado numa conta real do Google Drive;
- [ ] um aviso real chegou pelo Telegram e por webhook.

## Depois da 1.0

Ideias, sem data nem compromisso:

- **Limpar backups incrementais antigos.** Hoje a retenção pula esse modo, porque cada backup depende dos anteriores. Pronto quando a tarefa fizer uma cópia completa de tempos em tempos e a retenção apagar só o que veio antes dela.
- **Cifrar os modos Completo e Incremental.** Pronto quando um backup desses modos só abrir com a senha e os antigos continuarem restaurando.
