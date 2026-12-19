# Padrões do projeto

## Idiomas

- Português no arquivo sem sufixo, inglês no `.en.md`: README, CHANGELOG e SECURITY. As duas versões mudam no mesmo commit.
- `docs/` só em português. `.gitignore`, `.gitattributes`, `NOTICE` e código novo, com seus comentários, em inglês. O código anterior à 1.0 tem comentários em português; traduza o trecho quando mexer nele.
- Todo texto da interface passa por `src/i18n.rs`, nos dois idiomas.

## Testes

- Todo bug corrigido ganha um teste que falha sem a correção.
- Antes de publicar: `cargo test --bin bahman`, `cargo clippy --bin bahman --locked -- -D warnings` e `bash scripts/testa-tudo.sh`.
- Mudou o `Cargo.lock`: rodar `python scripts/third_party_licenses.py`, que refaz o `THIRD-PARTY-LICENSES.txt`. O CI falha se ele estiver desatualizado.

## Commits e branches

- Mensagem em português com prefixo e, quando ajuda, a parte afetada: `feat(nuvem): …`, `fix(dedup): …`, `docs: …`. O assunto diz o que mudou para quem usa.
- Só a branch `main`, com histórico linear. Autoria só da conta do autor, sem `Co-Authored-By`.

## Versão nova

Um número só para tudo, em SemVer. Nesta ordem:

1. Rodar todos os testes.
2. Subir `version` no `Cargo.toml` e rodar `cargo check`, que atualiza o `Cargo.lock`. Atualizar também o `AppVer` padrão em `installer/setup.iss`.
3. Escrever a seção nos dois CHANGELOGs: `## X.Y.Z — AAAA-MM`, uma linha com o que mudou e depois os tópicos, do ponto de vista de quem usa, com os **nomes da tela em negrito**. Conferir com `python scripts/release_notes.py X.Y.Z`.
4. Fazer o commit da versão, separado do código: `X.Y.Z: <resumo>`.
5. Criar a tag anotada e enviar:

   ```bash
   git tag -a vX.Y.Z -m "X.Y.Z"
   git push origin main vX.Y.Z
   ```

O workflow `release.yml` testa, confere se a tag bate com o `Cargo.toml`, gera os instaladores e o `SHA256SUMS` e publica a Release com o texto dos CHANGELOGs.

## Arquivos

- Fim de linha LF, garantido pelo `.gitattributes`.
- `.ps1` e `.iss` em UTF-8 com BOM: sem ele, o PowerShell 5.1 e o Inno Setup leem os acentos errado.
- Nunca vão ao GitHub: `.env`, `CLAUDE.md`, `.claude/`, `.taskmaster/`, segredos e dados reais.
