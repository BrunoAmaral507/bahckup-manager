# Installs the program on a disposable Windows and checks who can touch its folders.
#   pwsh scripts/testa-instalador.ps1 -Novo <setup.exe> -Antigo <setup of 1.0.1>
# Creates a local account and installs the program for real, so it only runs in CI.
param([Parameter(Mandatory)][string]$Novo, [Parameter(Mandatory)][string]$Antigo)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This script changes the machine: it only runs in GitHub Actions.' }

$Novo = (Resolve-Path $Novo).Path
$Antigo = (Resolve-Path $Antigo).Path
$tarefa = 'BahckupManagerDaemon'
$falhas = 0
function Assert-That([string]$oQue, [bool]$ok) {
    if ($ok) { Write-Host "ok    $oQue" } else { Write-Host "FALHA $oQue"; $script:falhas++ }
}

# An ordinary account, as another person using the same computer.
$senha = 'Tb1!' + [guid]::NewGuid().ToString('N').Substring(0, 12)
net user outra $senha /add /y | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'could not create the account' }
$cred = [pscredential]::new("$env:COMPUTERNAME\outra", (ConvertTo-SecureString $senha -AsPlainText -Force))

$troca = 'C:\troca-teste'
New-Item -ItemType Directory $troca | Out-Null
icacls $troca /grant '*S-1-5-32-545:(OI)(CI)M' | Out-Null

# Tries, as the other account, to read, change and create files; returns what worked.
function Get-OtherAccountAccess([string]$app) {
    $saida = "$troca\saida.txt"
    Remove-Item $saida -ErrorAction SilentlyContinue
    @"
`$r = @()
function T(`$n, `$b) { try { & `$b; `$script:r += `$n } catch {} }
T 'ler' { [IO.File]::ReadAllText('$app\data\config.json') | Out-Null }
T 'alterar' { `$f = [IO.File]::Open('$app\data\config.json', 'Open', 'Write', 'ReadWrite'); `$f.Close() }
T 'criar' { [IO.File]::WriteAllText('$app\data\outra.txt', 'x') }
T 'exe' { [IO.File]::Move('$app\bahman.exe', '$app\bahman.old'); [IO.File]::Move('$app\bahman.old', '$app\bahman.exe') }
T 'dll' { [IO.File]::WriteAllText('$app\version.dll', 'x'); [IO.File]::Delete('$app\version.dll') }
T 'plantado' { [IO.File]::AppendAllText('$app\data\plantado.txt', 'y') }
[IO.File]::WriteAllText('$saida', 'fim ' + (`$r -join ' '))
"@ | Set-Content "$troca\tenta.ps1" -Encoding utf8BOM
    $p = Start-Process powershell.exe -Credential $cred -WorkingDirectory C:\Windows -PassThru -WindowStyle Hidden `
        -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "$troca\tenta.ps1"
    if (-not $p.WaitForExit(60000)) { throw 'the other account did not finish' }
    if (-not (Test-Path $saida)) { throw 'the other account could not run the check' }
    $linha = Get-Content $saida
    Write-Host "      outra conta conseguiu: $linha"
    return $linha -split ' '
}

function Install-Setup([string]$setup, [string]$app, [string]$tarefas) {
    Get-Process bahman -ErrorAction SilentlyContinue | Stop-Process -Force
    $p = Start-Process $setup -PassThru -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$app`"", "/TASKS=`"$tarefas`"", "/LOG=$troca\setup.log"
    # MsgBox in [Code] ignores /SUPPRESSMSGBOXES: a warning there would wait forever.
    if (-not $p.WaitForExit(180000)) {
        Get-Content "$troca\setup.log" -Tail 40
        throw "the installer stopped at a message ($setup)"
    }
    if ($p.ExitCode -ne 0) { throw "the installer returned $($p.ExitCode)" }
}

function Remove-Install([string]$app) {
    Get-Process bahman -ErrorAction SilentlyContinue | Stop-Process -Force
    schtasks /Delete /TN $tarefa /F 2>$null | Out-Null
    Remove-Item $app -Recurse -Force
    Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{8B321D5C-341E-4B0D-967E-BCE9A69DE539}_is1', 'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\{8B321D5C-341E-4B0D-967E-BCE9A69DE539}_is1' -ErrorAction SilentlyContinue
}

function Test-Protected([string]$app) {
    $pode = Get-OtherAccountAccess $app
    foreach ($acao in 'ler', 'alterar', 'criar', 'exe', 'dll', 'plantado') {
        Assert-That "outra conta nao consegue: $acao" ($pode -notcontains $acao)
    }
    $conta = [Security.Principal.WindowsIdentity]::GetCurrent().User
    $regras = (Get-Acl "$app\data").GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
    Assert-That 'a conta da sessao pode gravar em data' ([bool]($regras | Where-Object { $_.IdentityReference -eq $conta -and $_.FileSystemRights -band 'Write' }))
    $acaoSystem = New-ScheduledTaskAction -Execute cmd.exe -Argument "/c echo x> `"$app\data\system.txt`""
    Register-ScheduledTask teste-system -User SYSTEM -Action $acaoSystem -Force | Out-Null
    Start-ScheduledTask teste-system
    for ($i = 0; $i -lt 20 -and -not (Test-Path "$app\data\system.txt"); $i++) { Start-Sleep 1 }
    Assert-That 'SYSTEM pode gravar em data' (Test-Path "$app\data\system.txt")
    Unregister-ScheduledTask teste-system -Confirm:$false
}

foreach ($app in 'C:\Program Files\Bahckup Manager', 'C:\Bahmán & cia') {
    Write-Host "`n== Instalacao nova em $app"
    Install-Setup $Novo $app 'envpath,startwithwindows'
    # The installer starts the daemon, which creates config.json in the data folder.
    for ($i = 0; $i -lt 30 -and -not (Test-Path "$app\data\config.json"); $i++) { Start-Sleep 1 }
    Assert-That 'o daemon criou data\config.json' (Test-Path "$app\data\config.json")
    Assert-That 'o daemon esta rodando' ([bool](Get-Process bahman -ErrorAction SilentlyContinue))
    # Defender quarantines a daemon that rewrites its own task: it must stay as the installer left it.
    Start-Sleep 15
    $t = Get-ScheduledTask $tarefa
    Assert-That 'o daemon nao recria a tarefa' ($t.Description -eq 'Bahckup Manager')
    Assert-That 'a tarefa roda no boot, como SYSTEM' ($t.Principal.LogonType -eq 'ServiceAccount' -and $t.Triggers.CimClass.CimClassName -eq 'MSFT_TaskBootTrigger')
    Test-Protected $app
    $t.Description = 'marca'
    $t | Set-ScheduledTask | Out-Null
    Install-Setup $Novo $app 'envpath,startwithwindows'
    Assert-That 'instalar de novo nao mexe na tarefa' ((Get-ScheduledTask $tarefa).Description -eq 'marca')
    Assert-That 'o daemon volta a rodar' ([bool](Get-Process bahman -ErrorAction SilentlyContinue))
    Disable-ScheduledTask $tarefa | Out-Null
    Install-Setup $Novo $app 'envpath,startwithwindows'
    Assert-That 'uma tarefa desativada volta a funcionar' ((Get-ScheduledTask $tarefa).State -ne 'Disabled')
    Remove-Install $app

    Write-Host "`n== Atualizacao da 1.0.1 em $app"
    Install-Setup $Antigo $app 'envpath'
    New-Item -ItemType Directory "$app\data" -Force | Out-Null
    [IO.File]::WriteAllText("$app\data\config.json", '{"marca":"da 1.0.1"}')
    [IO.File]::WriteAllText("$app\data\secrets.dat", 'segredo da 1.0.1')
    # Control: in 1.0.1 the other account gets in. If not, the check above proves nothing.
    $antes = Get-OtherAccountAccess $app
    Assert-That 'controle: na 1.0.1 a outra conta alterava os dados' ($antes -contains 'alterar')
    Start-Process powershell.exe -Credential $cred -WorkingDirectory C:\Windows -Wait -WindowStyle Hidden `
        -ArgumentList '-NoProfile', '-Command', "[IO.File]::WriteAllText('$app\data\plantado.txt','x')"
    Assert-That 'controle: a outra conta deixou um arquivo dela' (Test-Path "$app\data\plantado.txt")
    Install-Setup $Novo $app 'envpath'
    Assert-That 'config.json mantido' ((Get-Content "$app\data\config.json" -Raw) -eq '{"marca":"da 1.0.1"}')
    Assert-That 'secrets.dat mantido' ((Get-Content "$app\data\secrets.dat" -Raw) -eq 'segredo da 1.0.1')
    Test-Protected $app
    Remove-Install $app
}

net user outra /delete | Out-Null
if ($falhas) { throw "$falhas verificacao(oes) falharam" }
Write-Host "`nInstalador ok"
