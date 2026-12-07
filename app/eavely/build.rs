//! Põe o ícone no `eavely.exe` (grupo 1). Escreve o `.res` aqui mesmo, que o linker do MSVC aceita direto:
//! sem `rc.exe` e sem crate de recurso.

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=../../assets/eavely.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let ico = std::fs::read("../../assets/eavely.ico").expect("assets/eavely.ico");
    let u16le = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32le = |i: usize| u32::from_le_bytes(ico[i..i + 4].try_into().unwrap()) as usize;
    let n = u16le(4);

    // Todo .res começa com um recurso vazio.
    let mut res = Vec::new();
    recurso(&mut res, 0, 0, &[]);
    // No grupo, cada entrada troca a posição no arquivo (4 bytes) pelo número do recurso (2 bytes).
    let mut grupo = ico[..6].to_vec();
    for i in 0..n {
        let e = 6 + 16 * i as usize;
        let (tam, pos) = (u32le(e + 8), u32le(e + 12));
        recurso(&mut res, RT_ICON, i + 1, &ico[pos..pos + tam]);
        grupo.extend_from_slice(&ico[e..e + 12]);
        grupo.extend((i + 1).to_le_bytes());
    }
    recurso(&mut res, RT_GROUP_ICON, 1, &grupo);

    let saida = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icone.res");
    std::fs::write(&saida, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", saida.display());
}

/// Um recurso do formato `.res`: cabeçalho de 32 bytes (tipo e nome numéricos) e os dados em múltiplo de 4.
fn recurso(res: &mut Vec<u8>, tipo: u16, id: u16, dados: &[u8]) {
    res.extend((dados.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    for v in [0xFFFF, tipo, 0xFFFF, id] {
        res.extend(v.to_le_bytes());
    }
    let (opcoes, idioma): (u16, u16) = if tipo == 0 { (0, 0) } else { (0x1030, 0x0409) };
    res.extend(0u32.to_le_bytes());
    res.extend(opcoes.to_le_bytes());
    res.extend(idioma.to_le_bytes());
    res.extend([0u8; 8]);
    res.extend_from_slice(dados);
    res.resize(res.len().next_multiple_of(4), 0);
}
