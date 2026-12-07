// O Makepad lê fontes de arquivo (crate_resource). Copia as do Windows para
// resources/ na hora do build: são da Microsoft, não vão para o git.
fn main() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["SegUIVar.ttf", "consola.ttf", "consolab.ttf"] {
        let dst = dir.join(f);
        if !dst.exists() {
            std::fs::copy(format!("C:/Windows/Fonts/{f}"), &dst).unwrap_or_else(|e| panic!("fonte {f} não encontrada em C:/Windows/Fonts: {e}"));
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
