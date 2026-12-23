# Installs the program with Windows Defender fully on and fails if it is quarantined.
#   pwsh scripts/testa-defender.ps1 -Novo <setup.exe> [-Antigo <setup of 1.0.1>]
# The alert comes in about half of the cases that deserve it, so CI runs this more than once.
param([Parameter(Mandatory)][string]$Novo, [string]$Antigo)
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'This script changes the machine: it only runs in GitHub Actions.' }

# The runner image turns Defender down; put back what an ordinary Windows has.
$p = Get-MpPreference
if ($p.ExclusionPath) { Remove-MpPreference -ExclusionPath $p.ExclusionPath }
if ($p.ExclusionProcess) { Remove-MpPreference -ExclusionProcess $p.ExclusionProcess }
Set-MpPreference -DisableRealtimeMonitoring $false -DisableBehaviorMonitoring $false -DisableIOAVProtection $false `
    -DisableBlockAtFirstSeen $false -DisableScriptScanning $false -MAPSReporting Advanced -SubmitSamplesConsent SendSafeSamples
Update-MpSignature -ErrorAction SilentlyContinue
Start-Sleep 15

# Control: the standard harmless test file must be caught, or silence below means nothing.
$teste = 'X5O!P%@AP[4\PZX54(P^)7CC)7}$EI' + 'CAR-STANDARD-ANTIVIRUS-' + 'TEST-FILE!$H+H*'
try { [IO.File]::WriteAllText('C:\controle.com', $teste) } catch { }
Start-Sleep 15
if (-not (Get-MpThreatDetection | Where-Object { $_.Resources -match 'controle.com' })) { throw 'Defender is not working here' }

$app = 'C:\Program Files\Bahckup Manager'
function Install-Setup([string]$setup) {
    Get-Process bahman -ErrorAction SilentlyContinue | Stop-Process -Force
    $i = Start-Process (Resolve-Path $setup).Path -PassThru -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/DIR=`"$app`"", '/TASKS="envpath,startwithwindows"'
    if (-not $i.WaitForExit(180000)) { throw "the installer stopped at a message ($setup)" }
    if ($i.ExitCode -ne 0) { throw "the installer returned $($i.ExitCode)" }
}
if ($Antigo) { Install-Setup $Antigo; Start-Sleep 60 }
Install-Setup $Novo
Start-Sleep 270

$alertas = @(Get-MpThreatDetection | Where-Object { $_.Resources -notmatch 'controle.com' })
$alertas | Format-List InitialDetectionTime, ThreatID, ProcessName, Resources
if (-not (Get-Process bahman -ErrorAction SilentlyContinue)) { throw 'the daemon is not running' }
$igual = (Get-FileHash "$app\bahman.exe").Hash -eq (Get-FileHash target-bahman.exe).Hash
if (-not $igual) { throw 'the installed executable is not the new one' }
# 1.0.1 may already be marked when it is replaced: there only the result counts.
if ($alertas -and -not $Antigo) { throw 'Defender objects to the program' }
Write-Host 'Defender ok'
