# B: compilar o app e gerar o instalador (ISCC.exe) nao precisam de privilegios de
# Administrador — rodar elevado sem necessidade pode deixar o cache do Cargo com
# permissoes de admin, causando erros de permissao em builds futuros nao-elevados do
# mesmo usuario (anti-padrao conhecido da comunidade Rust). A elevacao acontece só
# quando o instalador GERADO por este script é executado (installer/setup.iss já
# declara PrivilegesRequired=admin para isso).

# O script fica em scripts/; tudo abaixo e relativo a raiz do projeto.
$raiz = Split-Path $PSScriptRoot
Set-Location -Path $raiz

Write-Host "=== Compilando Bahckup Manager + Instalador ===" -ForegroundColor Cyan

# Validacao do ambiente
if (-not (Get-Command "cargo" -ErrorAction SilentlyContinue)) {
    Write-Host "[ERRO] Cargo/Rust nao encontrado no PATH." -ForegroundColor Red
    Read-Host "Pressione Enter para fechar"
    exit 1
}

# Compilacao
Write-Host "Executando compilacao..." -ForegroundColor Gray
cargo build --release

if ($LASTEXITCODE -ne 0) {
    Write-Host "[ERRO] Falha na compilacao do codigo." -ForegroundColor Red
    Read-Host "Pressione Enter para fechar"
    exit 1
}

# Copiar executavel
$sourceExe = Join-Path $raiz "target\release\bahman.exe"
$installerExe = Join-Path $raiz "installer\bahman.exe"

if (Test-Path $sourceExe) {
    Copy-Item -Path $sourceExe -Destination $installerExe -Force
    Write-Host "Executavel copiado com sucesso." -ForegroundColor Gray
} else {
    Write-Host "[ERRO] Executavel compilado nao encontrado." -ForegroundColor Red
    Read-Host "Pressione Enter para fechar"
    exit 1
}

# Inno Setup
$isccPath = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $isccPath)) {
    $isccCmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($isccCmd) {
        $isccPath = $isccCmd.Source
    } else {
        $isccPath = $null
    }
}

if ($isccPath) {
    Write-Host "Gerando instalador com Inno Setup..." -ForegroundColor Gray
    $issFile = Join-Path $raiz "installer\setup.iss"
    & $isccPath $issFile | Out-Null
    if ($LASTEXITCODE -eq 0) {
        Write-Host "[SUCESSO] Instalador gerado em installer\BahckupManagerSetup.exe." -ForegroundColor Green
    } else {
        Write-Host "[ERRO] Falha ao compilar o instalador." -ForegroundColor Red
    }
} else {
    Write-Host "[AVISO] Inno Setup (ISCC.exe) nao encontrado. Instalador nao gerado." -ForegroundColor Yellow
}

Read-Host "Pressione Enter para concluir"
