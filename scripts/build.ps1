# B: cargo build nao precisa de privilegios de Administrador — rodar elevado sem
# necessidade pode deixar o cache do Cargo com permissoes de admin, causando erros de
# permissao em builds futuros nao-elevados do mesmo usuario (anti-padrao conhecido da
# comunidade Rust). Elevacao fica reservada para o instalador de fato (installer/setup.iss),
# que precisa de admin para registrar VSS/Task Scheduler.

# O script fica em scripts/; tudo abaixo e relativo a raiz do projeto.
$raiz = Split-Path $PSScriptRoot
Set-Location -Path $raiz

Write-Host "=== Compilando Bahckup Manager (Release) ===" -ForegroundColor Cyan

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

$sourceExe = Join-Path $raiz "target\release\bahman.exe"

if (Test-Path $sourceExe) {
    Write-Host "[SUCESSO] Executavel gerado em $sourceExe" -ForegroundColor Green
} else {
    Write-Host "[ERRO] Executavel compilado nao encontrado." -ForegroundColor Red
    Read-Host "Pressione Enter para fechar"
    exit 1
}

Read-Host "Pressione Enter para concluir"
