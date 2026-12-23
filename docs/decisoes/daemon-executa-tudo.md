# Só o daemon executa backups

**Contexto**: o VSS exige elevação, e a interface roda como usuário comum. No Windows, o daemon iniciava no logon do usuário: com a sessão encerrada, nenhum backup rodava.

**Decisão** (2026-11): a interface só agenda; todo backup, inclusive o manual, roda no daemon. No Windows, `set_startup_enabled` (`src/system.rs`) cria a tarefa agendada com início junto com a máquina, na conta SYSTEM. No Linux, é uma unidade `systemd --user` com *linger*.

**Por quê**: a interface não precisa de administrador, fechar o terminal não interrompe nada, e os backups rodam sem ninguém logado.

**Descartado**: executar na própria interface quando o daemon está fora do ar. O backup sairia sem VSS e morreria com o terminal; em vez disso, a interface avisa.

**Medido**: com a tarefa ligada ao logon e a sessão encerrada, nenhum backup rodou. O consumo do daemon parado não foi medido.

**Revisto** (2026-12): o instalador cria a tarefa uma vez, já no formato final, e o daemon não a altera mais. Antes, ela nascia ligada ao logon e o daemon a recriava como SYSTEM segundos depois. O Windows Defender acusava `Behavior:Win32/Persistence.A!ml` e punha o programa em quarentena. Medido em máquinas do GitHub com o Defender ligado: 4 de 8 instalações novas bloqueadas antes, 0 de 8 depois. O job `defender` da CI repete o teste.
