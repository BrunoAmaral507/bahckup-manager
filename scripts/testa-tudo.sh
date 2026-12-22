#!/usr/bin/env bash
# Roda os testes marcados com #[ignore]: telas que gravam config, daemon, VSS, arquivo
# grande e nuvem contra servidores FTP/SFTP/S3 locais. Linux, ou Git Bash no Windows:
#   bash scripts/testa-tudo.sh
# Ficam de fora so os que exigem conta real (R2 e Google Drive) e a conversao de um
# secrets.dat antigo, que precisa do arquivo.
set -euo pipefail
cd "$(dirname "$0")/.."
# Sem otimizacao, o teste do arquivo grande passa de dez minutos.
export CARGO_PROFILE_DEV_OPT_LEVEL="${CARGO_PROFILE_DEV_OPT_LEVEL:-2}"

dir="$(mktemp -d)"
pids=()
limpar() {
    for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
    wait 2>/dev/null || true
    rm -rf "$dir" || true
}
trap limpar EXIT

if [ "${OS:-}" = "Windows_NT" ]; then bin=Scripts; py=python; else bin=bin; py=python3; fi
[ -d .venv-testes ] || "$py" -m venv .venv-testes
python=".venv-testes/$bin/python"
"$python" -m pip install -q pyftpdlib paramiko 'moto[server]'

"$python" scripts/test-servers/ftp_server.py "$dir/ftp" 2121 >"$dir/ftp.log" 2>&1 & pids+=($!)
"$python" scripts/test-servers/sftp_server.py "$dir/sftp" 2222 >"$dir/sftp.log" 2>&1 & pids+=($!)
"$python" -m moto.server -H 127.0.0.1 -p 5555 >"$dir/s3.log" 2>&1 & pids+=($!)
for porta in 2121 2222 5555; do
    for _ in $(seq 60); do
        (exec 3<>"/dev/tcp/127.0.0.1/$porta") 2>/dev/null && continue 2
        sleep 0.5
    done
    echo "servidor da porta $porta nao subiu"; cat "$dir"/*.log; exit 1
done
# Porta ocupada por outro programa: o nosso processo ja morreu, e o teste falaria com o errado.
for p in "${pids[@]}"; do
    kill -0 "$p" 2>/dev/null || { echo "um servidor de teste morreu"; cat "$dir"/*.log; exit 1; }
done
curl -fsS -X PUT http://127.0.0.1:5555/bahman-teste >/dev/null

# O binario roda de uma copia em pasta propria, com config.json ao lado: assim os dados
# vao para ela, e nunca para os do programa instalado.
exe="$(cargo test --bin bahman --locked --no-run --message-format=json |
    "$python" -c 'import sys,json
for l in sys.stdin:
    m=json.loads(l)
    if m.get("executable") and m["profile"]["test"]: print(m["executable"])')"
mkdir -p "$dir/app" "$dir/work"
cp "$exe" "$dir/app/bahman-testes.exe"
echo '{}' >"$dir/app/config.json"

pular=(--skip e2e_cloud_gdrive --skip e2e_cloud_s3_r2 --skip e2e_prepare_isolated_secrets_from_legacy)
# No GitHub o runner e administrador; se deixar de ser, o teste de VSS tem de falhar, nao sumir.
if [ "${OS:-}" = "Windows_NT" ] && [ -z "${CI:-}" ] && ! net session >/dev/null 2>&1; then
    echo "AVISO: terminal sem administrador, testes de VSS pulados"
    pular+=(--skip vss)
fi

# No Linux, sem config.json ao lado do binario, os dados iriam para a pasta real do usuario.
export XDG_DATA_HOME="$dir/xdg"
export BAHMAN_E2E_ISOLATED=1 BAHMAN_E2E_SERVIDORES_LOCAIS=1
export BAHMAN_E2E_ROOT="$dir/work" BAHMAN_E2E_LARGE_GB="${BAHMAN_E2E_LARGE_GB:-0.5}"
"$dir/app/bahman-testes.exe" --ignored --test-threads=1 --nocapture "${pular[@]}"
