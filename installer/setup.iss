; Inno Setup Script para Bahckup Manager (bahman)

; O workflow de release passa a versao da tag: ISCC /DAppVer=1.2.3 setup.iss
#ifndef AppVer
  #define AppVer "1.1.0"
#endif

[Setup]
AppId={{8B321D5C-341E-4B0D-967E-BCE9A69DE539}}
AppName=Bahckup Manager
AppVersion={#AppVer}
PrivilegesRequired=admin
AppPublisher=Bruno Amaral
; C:\BahckupManager herda a permissao padrao da raiz de C:\, que deixa qualquer usuario
; logado alterar os arquivos de dentro - inclusive o bahman.exe que o Agendador de Tarefas
; roda elevado a cada logon. Em Arquivos de Programas so administrador grava. Os dados
; (config.json, secrets.dat, history.db) passam a ficar em %ProgramData%\BahckupManager;
; ver get_data_dir() em src/system.rs, que mantem instalacoes antigas no lugar de sempre.
DefaultDirName={autopf}\Bahckup Manager
DefaultGroupName=Bahckup Manager
UninstallDisplayName=Desinstalar Bahckup Manager
OutputDir=.
OutputBaseFilename=BahckupManagerSetup
SetupIconFile=bahman.ico
WizardImageFile=WizardImageFile.bmp
WizardSmallImageFile=WizardSmallImageFile.bmp
DisableWelcomePage=no
Compression=lzma
SolidCompression=yes
ChangesEnvironment=yes
CloseApplications=yes
CloseApplicationsFilter=bahman.exe

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "envpath"; Description: "Adicionar 'bahman' ao PATH do sistema (permite rodar via terminal)"
Name: "startwithwindows"; Description: "Iniciar automaticamente com o Windows (daemon em background)"; GroupDescription: "Inicialização:"

[Files]
Source: "bahman.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\docs\teclas.md"; DestDir: "{app}"; DestName: "atalhos.txt"; Flags: isreadme ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}"; DestName: "NOTICE.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Bahckup Manager"; Filename: "{app}\bahman.exe"
Name: "{group}\Desinstalar Bahckup Manager"; Filename: "{uninstallexe}"

[Dirs]
; A pasta do programa herda a ACL de Arquivos de Programas, onde so administrador grava -
; e tem de continuar assim, porque a tarefa agendada executa o bahman.exe daqui. Havia um
; "Permissions: users-modify" no proprio {app} que anulava isso: qualquer usuario logado
; trocava o executavel que roda elevado.
;
; A permissao de escrita vai so para esta subpasta, onde ficam config.json, secrets.dat e
; history.db. Assim o usuario tem tudo num lugar so, a TUI (que roda sem elevacao) grava, e
; ninguem substitui o executavel. O programa nao carrega nada de dentro de data\.
; Who may write there is set by ProtegerPastas in [Code]: the daemon runs as SYSTEM and obeys
; config.json, so any account that edits it could make SYSTEM copy protected folders.
Name: "{app}\data"

[UninstallDelete]
Type: filesandordirs; Name: "{app}"
Type: files; Name: "{commondesktop}\Bahckup Manager.lnk"
; Em instalacao nova os dados ficam em {app}\data e saem junto com a linha acima. Esta
; linha e para quem veio de uma instalacao anterior, com os dados em %ProgramData% - sem
; ela o aviso da desinstalacao, que promete apagar configuracoes e historico, seria falso.
Type: filesandordirs; Name: "{commonappdata}\BahckupManager"

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -Command ""Unblock-File -Path '{app}\bahman.exe'"""; Flags: runhidden
Filename: "powershell.exe"; Parameters: "-NoProfile -Command ""New-Item -Path '{app}\data\.first_run' -ItemType File -Force"""; Flags: runhidden
; A tarefa nasce amarrada ao logon da conta que vai usar o programa, e o proprio daemon a
; troca depois pelo formato que roda sem ninguem logado (SYSTEM, no boot) - ver
; secrets::garantir_acesso_do_servico e system::set_startup_enabled.
; A troca e feita pelo app, nao aqui, porque ela so pode acontecer DEPOIS que a DEK ganha
; um embrulho que a conta de servico consiga abrir. Criar a tarefa como SYSTEM direto
; numa atualizacao faria o daemon subir sem alcancar as credenciais de nuvem nem as
; chaves de backup.
; A tarefa agendada e criada em [Code] (ConfigurarTarefaDoDaemon), nao aqui: e preciso
; descobrir quem e o usuario da sessao, conferir o codigo de retorno do schtasks e avisar
; quando nao der certo. Entradas de [Run] ignoram o codigo de retorno em silencio.
Filename: "powershell.exe"; Parameters: "-NoProfile -Command ""$WshShell = New-Object -ComObject WScript.Shell; $Shortcut = $WshShell.CreateShortcut('{commondesktop}\Bahckup Manager.lnk'); $Shortcut.TargetPath = '{app}\bahman.exe'; $Shortcut.Save()"""; Description: "Criar atalho na Área de Trabalho"; Flags: postinstall runhidden
Filename: "{app}\bahman.exe"; Description: "Iniciar Bahckup Manager"; Flags: postinstall nowait skipifsilent runascurrentuser

[Code]
function IsProcessRunning(ProcessName: String): Boolean;
var
  WbemLocator: Variant;
  WbemServices: Variant;
  WbemObjectSet: Variant;
begin
  Result := False;
  try
    WbemLocator := CreateOleObject('WbemScripting.SWbemLocator');
    WbemServices := WbemLocator.ConnectServer('.', 'root\CIMV2');
    WbemObjectSet := WbemServices.ExecQuery(
      Format('SELECT * FROM Win32_Process WHERE Name = ''%s''', [ProcessName]));
    Result := (WbemObjectSet.Count > 0);
  except
    // Caso ocorra falha de OLE
  end;
end;

function InitializeSetup(): Boolean;
var
  ResultCode: Integer;
begin
  Result := True;

  if IsProcessRunning('bahman.exe') then
  begin
    if MsgBox('O Bahckup Manager está em execução. Deseja encerrar o processo automaticamente para continuar com a instalação?', mbConfirmation, MB_YESNO) = idYes then
    begin
      Exec('taskkill.exe', '/f /im bahman.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end
    else
    begin
      Result := False;
    end;
  end;
end;

function InitializeUninstall(): Boolean;
var
  ResultCode: Integer;
begin
  Result := MsgBox('Aviso: Todas as configurações, histórico e bancos de dados serão excluídos permanentemente. Deseja continuar?', mbConfirmation, MB_YESNO) = idYes;
  if Result then
  begin
    // Termina processos ativos do app (TUI ou Daemon) antes de desinstalar
    Exec('taskkill.exe', '/f /im bahman.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    // Remove tarefa agendada
    Exec('schtasks.exe', '/Delete /TN "BahckupManagerDaemon" /F', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  end;
end;

const
  NOME_TAREFA = 'BahckupManagerDaemon';

{ Quem esta usando a maquina, no formato DOMINIO\usuario.

  Nao e o mesmo que o usuario deste instalador: com PrivilegesRequired=admin, aprovar o UAC
  com a conta de outro administrador faz o Setup inteiro rodar como ele. A tarefa agendada
  criada assim ficaria com a conta errada e o daemon nunca subiria para quem vai usar. }
function UsuarioDaSessao(): String;
var
  Arquivo, Comando: String;
  Linhas: TArrayOfString;
  ResultCode: Integer;
begin
  Result := '';
  Arquivo := ExpandConstant('{tmp}\dono-da-sessao.txt');

  { O dono do explorer.exe e quem esta usando a maquina. Win32_ComputerSystem.UserName
    seria mais direto, mas volta vazio em varias maquinas - testado e descartado.
    Sem aspas dentro do comando e com [char]92 no lugar da barra invertida, para nao
    depender de escape ao atravessar o Exec e o cmd. }
  Comando := '/C powershell.exe -NoProfile -Command "Get-WmiObject Win32_Process' +
             ' | Where-Object Name -eq explorer.exe' +
             ' | ForEach-Object { $o = $_.GetOwner(); $o.Domain + [char]92 + $o.User }' +
             ' | Select-Object -First 1" > "' + Arquivo + '"';

  if Exec(ExpandConstant('{cmd}'), Comando, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    if LoadStringsFromFile(Arquivo, Linhas) and (GetArrayLength(Linhas) > 0) then
      Result := Trim(Linhas[0]);
    DeleteFile(Arquivo);
  end;
end;

{ So a parte depois da barra invertida. }
function SoOLogin(Conta: String): String;
var
  Barra: Integer;
begin
  Result := Conta;
  Barra := Pos('\', Result);
  while Barra > 0 do
  begin
    Result := Copy(Result, Barra + 1, Length(Result));
    Barra := Pos('\', Result);
  end;
end;

{ A conta esta no grupo Administradores?

  Decide se vale pedir /RL HIGHEST. Ele nao concede privilegio nenhum: so faz a tarefa usar
  o token elevado que a conta ja tem. Para conta comum nao ha token elevado para usar, e o
  daemon roda sem privilegio - sem VSS, portanto.

  Ve so o grupo local. Um usuario de dominio que seja administrador por grupo de dominio
  aparece como comum aqui; o efeito e criar a tarefa sem /RL HIGHEST e avisar sobre o VSS,
  que erra para o lado seguro. }
function ContaEhAdministradora(Conta: String): Boolean;
var
  Arquivo, Comando: String;
  Linhas: TArrayOfString;
  ResultCode, i: Integer;
begin
  Result := False;
  if Conta = '' then
    Exit;

  Arquivo := ExpandConstant('{tmp}\grupo-administradores.txt');
  { S-1-5-32-544 em vez do nome: o grupo se chama Administrators, Administradores,
    Administratoren... conforme o idioma do Windows. }
  Comando := '/C powershell.exe -NoProfile -Command "Get-LocalGroupMember -SID S-1-5-32-544' +
             ' | ForEach-Object { $_.Name }" > "' + Arquivo + '"';

  if Exec(ExpandConstant('{cmd}'), Comando, '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
  begin
    if LoadStringsFromFile(Arquivo, Linhas) then
      for i := 0 to GetArrayLength(Linhas) - 1 do
        if CompareText(Trim(Linhas[i]), Conta) = 0 then
          Result := True;
    DeleteFile(Arquivo);
  end;
end;

{ Roda o schtasks com a entrada fechada.

  Sem /RP o schtasks pede a senha no console. Numa janela escondida isso travaria o
  instalador para sempre; com "< nul" a leitura falha na hora e o erro aparece como codigo
  de retorno, que e o que queremos. }
function RodarSchtasks(Params: String): Integer;
var
  ResultCode: Integer;
begin
  if not Exec(ExpandConstant('{cmd}'), '/C schtasks.exe ' + Params + ' < nul', '',
              SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Result := -1
  else
    Result := ResultCode;
end;

{ Atualizacao de uma versao anterior: os dados moram na propria pasta do programa, porque ali o grupo
  Users tinha permissao de escrita. Mover para a subpasta dados e condicao para fechar o
  furo - sem isso, tirar a escrita da pasta quebraria o programa, que nao conseguiria
  mais gravar a configuracao.

  Devolve True quando os dados ficaram na subpasta dados (migrados agora ou ja la), que
  e o unico caso em que e seguro revogar a escrita. }
{ Move tudo de uma pasta para outra e apaga a de origem, que fica vazia. }
procedure MoverConteudo(origem, destino: String);
var
  fr: TFindRec;
begin
  if not DirExists(origem) then
    Exit;
  ForceDirectories(destino);
  if FindFirst(origem + '\*', fr) then
  begin
    try
      repeat
        if (fr.Name <> '.') and (fr.Name <> '..') then
        begin
          { O que vem da pasta antiga vence: as entradas [Run] rodam ANTES do
            ssPostInstall, entao o .first_run do destino ja existe, e o RenameFile nao
            sobrescreve - a pasta antiga ficava para tras so com ele dentro. }
          if FileExists(destino + '\' + fr.Name) then
            DeleteFile(destino + '\' + fr.Name);
          RenameFile(origem + '\' + fr.Name, destino + '\' + fr.Name);
        end;
      until not FindNext(fr);
    finally
      FindClose(fr);
    end;
  end;
  RemoveDir(origem);
end;

function MigrarDadosParaSubpasta(): Boolean;
var
  app, dados, achado: String;
  fr: TFindRec;
begin
  app := ExpandConstant('{app}');
  dados := app + '\data';

  { A subpasta chamou-se 'dados' numa versao anterior.

    Move o conteudo em vez de renomear a pasta: a secao [Dirs] ja criou a subpasta data antes
    desta funcao rodar, entao renomear por cima falharia - e foi o que aconteceu na
    primeira tentativa, deixando as duas pastas lado a lado. }
  if FileExists(app + '\dados\config.json') and (not FileExists(dados + '\config.json')) then
    MoverConteudo(app + '\dados', dados);

  { Ja migrado: nao mexer. }
  if FileExists(dados + '\config.json') then
  begin
    Result := True;
    Exit;
  end;

  { Instalacao nova: nao ha nada no lugar antigo para mover. }
  if not FileExists(app + '\config.json') then
  begin
    Result := True;
    Exit;
  end;

  ForceDirectories(dados);

  { O config.json vai por ultimo, de proposito: e ele que o get_data_dir procura para
    decidir qual pasta vale. Se faltar energia no meio, o programa continua achando a
    pasta antiga, com tudo ainda la, em vez de abrir numa pasta pela metade. }
  RenameFile(app + '\secrets.dat', dados + '\secrets.dat');
  RenameFile(app + '\secrets.key', dados + '\secrets.key');
  RenameFile(app + '\secrets.dat.legacy.bak', dados + '\secrets.dat.legacy.bak');
  RenameFile(app + '\history.db', dados + '\history.db');
  { Os arquivos -wal e -shm do SQLite vao junto: separar o banco do seu write-ahead
    log perde o que estava confirmado nele e ainda nao tinha ido para o .db. }
  RenameFile(app + '\history.db-wal', dados + '\history.db-wal');
  RenameFile(app + '\history.db-shm', dados + '\history.db-shm');
  RenameFile(app + '\known_hosts.json', dados + '\known_hosts.json');
  RenameFile(app + '\startup_errors.log', dados + '\startup_errors.log');

  if FindFirst(app + '\catalog_*.json', fr) then
  begin
    try
      repeat
        achado := fr.Name;
        RenameFile(app + '\' + achado, dados + '\' + achado);
      until not FindNext(fr);
    finally
      FindClose(fr);
    end;
  end;

  Result := RenameFile(app + '\config.json', dados + '\config.json');
end;

{ Tira a escrita que a versao anterior deu ao grupo Users sobre a pasta do programa.

  Remover a diretiva [Dirs] do script nao faz isso: o Inno concede permissao, nunca
  revoga. Sem esta chamada, quem atualiza fica com o furo aberto - qualquer usuario logado
  continua podendo trocar o bahman.exe que a tarefa agendada executa.

  *S-1-5-32-545 e o SID do grupo Users: o nome muda com o idioma do Windows, o SID nao.
  /remove:g so apaga concessoes explicitas; as herdadas de Arquivos de Programas, que dao
  leitura e execucao, ficam intactas. }
procedure RevogarEscritaDoGrupoUsers();
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\icacls.exe'),
       '"' + ExpandConstant('{app}') + '" /remove:g *S-1-5-32-545',
       '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
end;

function Icacls(Params: String): Boolean;
var
  ResultCode: Integer;
begin
  Result := Exec(ExpandConstant('{sys}\icacls.exe'), Params, '', SW_HIDE, ewWaitUntilTerminated, ResultCode)
            and (ResultCode = 0);
end;

{ Leaves the program folder writable only by SYSTEM and administrators, and the data folder
  also by the account that uses the program. SIDs because group names change with the language
  of Windows: S-1-5-18 SYSTEM, S-1-5-32-544 Administrators, S-1-5-32-545 Users. }
procedure ProtegerPastas();
var
  App, Dados, Conta, Donos: String;
begin
  App := ExpandConstant('{app}');
  Dados := App + '\data';
  Donos := ' /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F';

  RevogarEscritaDoGrupoUsers();

  { Outside Program Files the folder inherits write access for everyone from the disk root. }
  if Pos(Lowercase(ExpandConstant('{autopf}\')), Lowercase(App + '\')) <> 1 then
  begin
    Icacls('"' + App + '" /setowner *S-1-5-32-544');
    Icacls('"' + App + '"' + Donos + ' *S-1-5-32-545:(OI)(CI)RX');
    Icacls('"' + App + '\bahman.exe" /setowner *S-1-5-32-544');
    Icacls('"' + App + '\bahman.exe" /reset');
  end;

  Conta := UsuarioDaSessao();
  if Conta = '' then
    Conta := GetUserNameString();

  { The owner of a file can always change its permissions, so files that another account
    created go to Administrators. /L: do not follow links that someone left there. }
  Icacls('"' + Dados + '" /setowner *S-1-5-32-544 /T /C /L');
  Icacls('"' + Dados + '" /reset /T /C /L');
  if not Icacls('"' + Dados + '"' + Donos + ' "' + Conta + ':(OI)(CI)M"') then
  begin
    { Without this the program could not save anything. }
    Icacls('"' + Dados + '" /grant *S-1-5-32-545:(OI)(CI)M');
    MsgBox('Não foi possível reservar a pasta de dados para ' + Conta + '.'
      + #13#10 + #13#10 + 'O programa funciona, mas qualquer usuário desta máquina pode mudar'
      + #13#10 + 'as tarefas de backup. Instale de novo com ' + Conta + ' conectado.', mbError, MB_OK);
  end;
end;

procedure ConfigurarTarefaDoDaemon();
var
  Alvo, Login, Comum, Params: String;
  Elevada: Boolean;
  Codigo: Integer;
  ResultCode: Integer;
begin
  Alvo := UsuarioDaSessao();
  Login := SoOLogin(Alvo);

  { As aspas internas do /TR vao escapadas com barra invertida, nao duplicadas: aqui e
    string do Pascal, onde "" nao vira ". Duplicar partia o caminho no espaco de
    "Program Files" e o schtasks recusava com: Argumento/opcao invalido - 'Files'. }
  Comum := '/Create /TN "' + NOME_TAREFA + '" /TR "\"' + ExpandConstant('{app}') +
           '\bahman.exe\" --daemon" /SC ONLOGON /F';

  if (Login <> '') and (CompareText(Login, GetUserNameString()) <> 0) then
  begin
    { Instalacao feita com a conta de outro administrador. /IT amarra a tarefa ao logon de
      quem vai usar e dispensa guardar a senha dele. }
    Elevada := ContaEhAdministradora(Alvo);
    Params := Comum + ' /RU "' + Alvo + '" /IT';
    if Elevada then
      Params := Params + ' /RL HIGHEST';

    Codigo := RodarSchtasks(Params);

    if (Codigo = 0) and (not Elevada) then
      MsgBox('O serviço de backup foi configurado para ' + Alvo + ', mas sem privilégio de administrador,'
        + #13#10 + 'porque essa conta não é administradora.'
        + #13#10 + #13#10 + 'Consequência: arquivos abertos em uso (bancos de dados, Outlook) não poderão'
        + #13#10 + 'ser copiados pela cópia-sombra do Windows (VSS) e ficarão de fora dos backups.'
        + #13#10 + 'O programa avisa no histórico de cada backup quando isso acontecer.', mbInformation, MB_OK);

    if Codigo <> 0 then
      MsgBox('Não foi possível configurar o início automático do serviço de backup para ' + Alvo + '.'
        + #13#10 + #13#10 + 'Você instalou com a conta ' + GetUserNameString() + ', diferente de quem vai usar'
        + #13#10 + 'o programa. Sem a tarefa agendada, os backups não serão executados.'
        + #13#10 + #13#10 + 'Abra o programa com ' + Alvo + ' e ligue "Iniciar com o Windows" nas Configurações.',
        mbError, MB_OK);
  end
  else
  begin
    Codigo := RodarSchtasks(Comum + ' /RL HIGHEST');
    if Codigo <> 0 then
      MsgBox('Não foi possível criar a tarefa agendada do serviço de backup.'
        + #13#10 + #13#10 + 'Sem ela os backups não serão executados automaticamente.'
        + #13#10 + 'Abra o programa e ligue "Iniciar com o Windows" nas Configurações.', mbError, MB_OK);
  end;

  if Codigo = 0 then
  begin
    Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
         '-NoProfile -Command "Set-ScheduledTask -TaskName ' + #39 + NOME_TAREFA + #39 +
         ' -Settings (New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -Compatibility Win8)"',
         '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    RodarSchtasks('/Run /TN "' + NOME_TAREFA + '"');
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Path: String;
  NewPath: String;
begin
  if CurStep = ssPostInstall then
  begin
    { Ordem importa: so da para revogar a escrita depois que os dados sairam de la. }
    if MigrarDadosParaSubpasta() then
      ProtegerPastas()
    else
      MsgBox('Não foi possível mover a configuração para a subpasta "data".'
        + #13#10 + #13#10 + 'A instalação funciona, mas a pasta do programa continua gravável'
        + #13#10 + 'por qualquer usuário desta máquina. Feche o Bahckup Manager e instale de novo.',
        mbError, MB_OK);
  end;

  if (CurStep = ssPostInstall) and WizardIsTaskSelected('startwithwindows') then
    ConfigurarTarefaDoDaemon();

  if (CurStep = ssPostInstall) and WizardIsTaskSelected('envpath') then
  begin
    if RegQueryStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', Path) then
    begin
      if Pos(ExpandConstant('{app}'), Path) = 0 then
      begin
        if (Path <> '') and (Path[Length(Path)] <> ';') then
          NewPath := Path + ';' + ExpandConstant('{app}')
        else
          NewPath := Path + ExpandConstant('{app}');
        RegWriteStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', NewPath);
      end;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Path: String;
  AppPath: String;
  Index: Integer;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if RegQueryStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', Path) then
    begin
      AppPath := ';' + ExpandConstant('{app}');
      Index := Pos(AppPath, Path);
      if Index > 0 then
      begin
        Delete(Path, Index, Length(AppPath));
        RegWriteStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', Path);
      end else
      begin
        AppPath := ExpandConstant('{app}') + ';';
        Index := Pos(AppPath, Path);
        if Index > 0 then
        begin
          Delete(Path, Index, Length(AppPath));
          RegWriteStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', Path);
        end else
        begin
          AppPath := ExpandConstant('{app}');
          Index := Pos(AppPath, Path);
          if Index > 0 then
          begin
            Delete(Path, Index, Length(AppPath));
            RegWriteStringValue(HKEY_LOCAL_MACHINE, 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment', 'Path', Path);
          end;
        end;
      end;
    end;
  end;
end;
