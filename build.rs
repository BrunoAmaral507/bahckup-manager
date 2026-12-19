fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() != "windows" {
        return;
    }

    let icone = "installer/bahman.ico";
    println!("cargo:rerun-if-changed={icone}");

    // O ícone é enfeite: sem ele o programa compila e roda igual. Falhar aqui derruba a
    // compilação inteira de quem clonou o repositório sem o arquivo — foi exatamente o que
    // a CI pegou na primeira execução, quando `installer/` ainda estava inteiro no
    // .gitignore e o ícone nunca tinha sido versionado.
    if !std::path::Path::new(icone).exists() {
        println!("cargo:warning=ícone não encontrado em {icone}; compilando sem ele");
        return;
    }

    let mut res = winres::WindowsResource::new();
    res.set_icon(icone);
    if let Err(e) = res.compile() {
        println!("cargo:warning=não foi possível embutir o ícone: {e}");
    }
}
