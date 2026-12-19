"""Print the GitHub Release body for a version, taken from both changelogs.

Usage: python scripts/release_notes.py 1.0.0
Fails if either changelog has no section for the version, so a Release never goes out
without notes.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = "https://github.com/BrunoAmaral507/Bahckup-Manager"


def section(name, version):
    text = (ROOT / name).read_text(encoding="utf-8")
    match = re.search(rf"^## {re.escape(version)} .*?\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not match or not match.group(1).strip():
        sys.exit(f"{name}: no section for version {version}")
    intro, _, items = match.group(1).strip().partition("\n\n")
    return intro, items


def main(version):
    intro, items = section("CHANGELOG.md", version)
    intro_en, items_en = section("CHANGELOG.en.md", version)
    link = f"{REPO}/blob/v{version}"
    return f"""{intro} Veja as [Novidades]({link}/CHANGELOG.md).

| Arquivo | Para |
|---|---|
| `BahckupManager-{version}-setup.exe` | Windows 10 e 11 (instalador) |
| `bahman-{version}-windows-x86_64.exe` | Windows, executável avulso |
| `bahman_{version}_amd64.deb` | Debian 12, Ubuntu 22.04, Mint e mais novos |
| `bahman-{version}.x86_64.rpm` | Fedora, RHEL 9 e mais novos |
| `bahman-{version}-linux-x86_64.tar.gz` | Outras distribuições, com glibc 2.34 ou mais nova |
| `SHA256SUMS` | Conferir os downloads |

{items}

O Windows pode avisar que o programa não tem assinatura digital: **Mais informações → Executar assim mesmo**.

---

*English:* {intro_en} See the [Changelog]({link}/CHANGELOG.en.md). Windows may warn that the program is not digitally signed: **More info → Run anyway**.

{items_en}
"""


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    print(main(sys.argv[1]), end="")
