//! Atualização do Eavely: manifesto assinado em ed25519, SHA-256 por arquivo, troca no lugar com
//! `.backup` para voltar. O transporte entra como função (`Baixar`): o app usa `baixar`, os testes um de mentira.
//!
//! Ordem que não pode mudar: assinatura sobre os bytes crus → só então ler o JSON → conferir tamanho e SHA-256
//! de TODOS os arquivos → só então trocar.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// Chave pública dos releases (fora deste PC e do repositório).
/// `None` desligaria a atualização. NUNCA coloque aqui uma chave de teste.
pub const CHAVE_PUBLICA: Option<[u8; 32]> = Some([
    128, 183, 168, 24, 115, 127, 241, 28, 109, 167, 172, 45, 181, 123, 244, 183, 61, 204, 138, 199, 202, 191, 147, 69, 143,
    140, 230, 173, 221, 221, 235, 239,
]);

/// Endereço do manifesto: o único lugar. Release fixo `canais`, com um manifesto para os dois canais
/// (`releases/latest` não serve: ignora pré-releases, e o Dev publica assim).
pub const URL_BASE: &str = "https://github.com/LimaEdu-7x/eavely/releases/download/canais";
/// A assinatura é o mesmo nome com `.sig`.
pub const MANIFESTO: &str = "manifesto.json";
/// Versão que está no `.backup`, ao lado dele.
const VERSAO_BACKUP: &str = "versao.backup";

/// `(url, máximo de bytes, progresso em bytes)`.
pub type Baixar = dyn Fn(&str, u64, &mut dyn FnMut(u64)) -> Result<Vec<u8>, String> + Send + Sync;

/// Só estes arquivos podem ser trocados (nome fixo: o manifesto não escolhe caminho).
pub const ARQUIVOS: [&str; 2] = ["eavely.exe", "eavely-cli.exe"];
/// Teto por arquivo e do manifesto (o servidor não enche o disco nem a memória).
pub const MAX_ARQUIVO: u64 = 200 * 1024 * 1024;
pub const MAX_MANIFESTO: usize = 64 * 1024;
const FORMATO: u32 = 1;

#[derive(Debug, PartialEq, Eq)]
pub enum Erro {
    /// Sem assinatura válida da chave esperada: nada do conteúdo é lido.
    Assinatura,
    /// Assinado, mas fora das regras (formato, versão, nome, URL, tamanho).
    Manifesto(&'static str),
    /// O arquivo baixado não bate com o manifesto.
    Arquivo(String),
}

impl std::fmt::Display for Erro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Erro::Assinatura => f.write_str("assinatura inválida"),
            Erro::Manifesto(m) => write!(f, "manifesto: {m}"),
            Erro::Arquivo(m) => write!(f, "arquivo: {m}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Arquivo {
    pub nome: String,
    pub url: String,
    pub sha256: String,
    pub tamanho: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub versao: String,
    #[serde(default)]
    pub notas: String,
    pub arquivos: Vec<Arquivo>,
}

#[derive(Deserialize)]
struct Manifesto {
    formato: u32,
    canais: std::collections::BTreeMap<String, Release>,
}

/// `x.y.z` ou `x.y.z-beta.n` (canal Dev) em números; a beta vem antes da final. Outro sufixo não vale:
/// versão que não dá para comparar não é oferecida.
fn versao(v: &str) -> Option<(u64, u64, u64, u64)> {
    let num = |n: &str| n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse::<u64>().ok()).flatten();
    let (base, beta) = match v.split_once("-beta.") {
        Some((base, n)) => (base, num(n)?),
        None => (v, u64::MAX),
    };
    let mut p = base.split('.').map(num);
    let r = (p.next()??, p.next()??, p.next()??, beta);
    p.next().is_none().then_some(r)
}

/// Confere o manifesto e devolve o release deste canal **se for mais novo** que `atual` (nunca volta versão:
/// um manifesto antigo, mesmo assinado, não rebaixa ninguém).
pub fn conferir(manifesto: &[u8], assinatura: &[u8], chave: &[u8; 32], canal: &str, atual: &str) -> Result<Option<Release>, Erro> {
    if manifesto.len() > MAX_MANIFESTO {
        return Err(Erro::Manifesto("grande demais"));
    }
    let chave = VerifyingKey::from_bytes(chave).map_err(|_| Erro::Assinatura)?;
    let assinatura = Signature::from_slice(assinatura).map_err(|_| Erro::Assinatura)?;
    chave.verify_strict(manifesto, &assinatura).map_err(|_| Erro::Assinatura)?;

    let mut m: Manifesto = serde_json::from_slice(manifesto).map_err(|_| Erro::Manifesto("JSON inválido"))?;
    if m.formato != FORMATO {
        return Err(Erro::Manifesto("formato desconhecido"));
    }
    let Some(r) = m.canais.remove(canal) else { return Ok(None) };
    let nova = versao(&r.versao).ok_or(Erro::Manifesto("versão inválida"))?;
    if nova <= versao(atual).ok_or(Erro::Manifesto("versão atual inválida"))? {
        return Ok(None);
    }
    if r.arquivos.is_empty() {
        return Err(Erro::Manifesto("sem arquivos"));
    }
    for (i, a) in r.arquivos.iter().enumerate() {
        if !ARQUIVOS.contains(&a.nome.as_str()) || r.arquivos[..i].iter().any(|b| b.nome == a.nome) {
            return Err(Erro::Manifesto("nome de arquivo não permitido"));
        }
        if !a.url.starts_with("https://") {
            return Err(Erro::Manifesto("URL sem https"));
        }
        if a.sha256.len() != 64 || !a.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Erro::Manifesto("sha256 inválido"));
        }
        if a.tamanho == 0 || a.tamanho > MAX_ARQUIVO {
            return Err(Erro::Manifesto("tamanho fora do limite"));
        }
    }
    Ok(Some(r))
}

/// Tamanho e SHA-256 do que foi baixado.
pub fn conferir_arquivo(a: &Arquivo, bytes: &[u8]) -> Result<(), Erro> {
    let hex: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    if bytes.len() as u64 != a.tamanho || !hex.eq_ignore_ascii_case(&a.sha256) {
        return Err(Erro::Arquivo(a.nome.clone()));
    }
    Ok(())
}

fn com(pasta: &Path, nome: &str, sufixo: &str) -> PathBuf {
    pasta.join(format!("{nome}{sufixo}"))
}

/// Tira o caminho da frente. Um exe em execução não pode ser apagado, mas pode ser renomeado.
fn liberar(p: &Path) -> io::Result<()> {
    if !p.exists() || std::fs::remove_file(p).is_ok() {
        return Ok(());
    }
    let mut n = 0;
    loop {
        let lado = p.with_extension(format!("velho{n}"));
        if !lado.exists() {
            return std::fs::rename(p, lado);
        }
        n += 1;
    }
}

/// Troca `nome` pelo que está em `nome<origem>`, guardando o atual em `nome<destino>`. Falhou no meio: desfaz.
fn trocar(pasta: &Path, nomes: &[&str], origem: &str, destino: &str) -> io::Result<()> {
    // Os destinos antigos saem todos antes da 1ª troca: se o processo morrer no meio, "voltar" não mistura versões.
    for nome in nomes {
        liberar(&com(pasta, nome, destino))?;
    }
    let mut feitos: Vec<&str> = Vec::new();
    for nome in nomes {
        let (atual, novo, guardado) = (pasta.join(nome), com(pasta, nome, origem), com(pasta, nome, destino));
        let r = std::fs::rename(&atual, &guardado).and_then(|()| {
            std::fs::rename(&novo, &atual).inspect_err(|_| {
                let _ = std::fs::rename(&guardado, &atual);
            })
        });
        if let Err(e) = r {
            for f in feitos.iter().rev() {
                let (atual, novo, guardado) = (pasta.join(f), com(pasta, f, origem), com(pasta, f, destino));
                let _ = std::fs::rename(&atual, novo).and_then(|()| std::fs::rename(guardado, &atual));
            }
            return Err(e);
        }
        feitos.push(nome);
    }
    Ok(())
}

/// Instala: confere TODOS antes de tocar em qualquer um, grava `.novo`, troca e deixa `.backup`.
/// `pasta` é a do exe; o app precisa reiniciar para usar a versão nova.
pub fn instalar(pasta: &Path, atual: &str, release: &Release, baixados: &[(&Arquivo, Vec<u8>)]) -> Result<(), Erro> {
    let falha = |e: io::Error| Erro::Arquivo(e.to_string());
    if baixados.len() != release.arquivos.len() || !release.arquivos.iter().all(|a| baixados.iter().any(|(b, _)| *b == a)) {
        return Err(Erro::Arquivo("faltou arquivo".into()));
    }
    for (a, bytes) in baixados {
        conferir_arquivo(a, bytes)?;
    }
    for (a, bytes) in baixados {
        std::fs::write(com(pasta, &a.nome, ".novo"), bytes).map_err(falha)?;
    }
    let nomes: Vec<&str> = release.arquivos.iter().map(|a| a.nome.as_str()).collect();
    // A versão é anotada antes de trocar (queda no meio ainda mostra o "Voltar"); se não der, nada muda.
    let marca = pasta.join(VERSAO_BACKUP);
    let marca_antes = std::fs::read(&marca).ok();
    std::fs::write(&marca, atual).map_err(falha)?;
    if let Err(e) = trocar(pasta, &nomes, ".novo", ".backup") {
        let _ = match marca_antes {
            Some(v) => std::fs::write(&marca, v),
            None => std::fs::remove_file(&marca),
        };
        return Err(falha(e));
    }
    // Só depois de dar certo: backup antigo de arquivo que não mudou agora ("voltar" não pode misturar versões).
    for n in ARQUIVOS.iter().filter(|n| !nomes.contains(n)) {
        let _ = liberar(&com(pasta, n, ".backup"));
    }
    Ok(())
}

/// Há versão anterior guardada?
pub fn tem_backup(pasta: &Path) -> bool {
    ARQUIVOS.iter().any(|n| com(pasta, n, ".backup").exists())
}

/// Versão guardada no `.backup`, se houver. Sem a anotação o "Voltar" continua ("voltar para a versão anterior").
pub fn anterior(pasta: &Path) -> Option<String> {
    tem_backup(pasta).then(|| std::fs::read_to_string(pasta.join(VERSAO_BACKUP)).unwrap_or_else(|_| "versão anterior".into()))
}

/// Volta à versão do `.backup` (a atual vai para `.desfeito`). Precisa reiniciar depois.
pub fn voltar(pasta: &Path) -> Result<(), Erro> {
    let nomes: Vec<&str> = ARQUIVOS.iter().copied().filter(|n| com(pasta, n, ".backup").exists()).collect();
    if nomes.is_empty() {
        return Err(Erro::Arquivo("não há versão anterior".into()));
    }
    trocar(pasta, &nomes, ".backup", ".desfeito").map_err(|e| Erro::Arquivo(e.to_string()))?;
    let _ = std::fs::remove_file(pasta.join(VERSAO_BACKUP));
    Ok(())
}

/// GET por HTTPS (redirecionamento para http é recusado), sem token, parando em `max` bytes.
pub fn baixar(url: &str, max: u64, progresso: &mut dyn FnMut(u64)) -> Result<Vec<u8>, String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agente: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .tls_config(tls)
        .user_agent("eavely")
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build()
        .into();
    let mut resposta = agente.get(url).call().map_err(|e| e.to_string())?;
    let mut corpo = resposta.body_mut().as_reader();
    let (mut tudo, mut parte) = (Vec::new(), vec![0; 64 * 1024]);
    loop {
        let n = corpo.read(&mut parte).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(tudo);
        }
        tudo.extend_from_slice(&parte[..n]);
        if tudo.len() as u64 > max {
            return Err("resposta grande demais".into());
        }
        progresso(tudo.len() as u64);
    }
}

/// Baixa o manifesto e a assinatura e devolve a versão nova deste canal, se houver.
pub fn consultar(baixar: &Baixar, chave: &[u8; 32], canal: &str, atual: &str) -> Result<Option<Release>, String> {
    let manifesto = baixar(&format!("{URL_BASE}/{MANIFESTO}"), MAX_MANIFESTO as u64, &mut |_| {})?;
    let assinatura = baixar(&format!("{URL_BASE}/{MANIFESTO}.sig"), 64, &mut |_| {})?;
    conferir(&manifesto, &assinatura, chave, canal, atual).map_err(|e| e.to_string())
}

/// Baixa os arquivos do release (progresso 0 a 100), confere e troca.
pub fn atualizar(baixar: &Baixar, pasta: &Path, atual: &str, release: &Release, progresso: &mut dyn FnMut(u8)) -> Result<(), String> {
    let total = release.arquivos.iter().map(|a| a.tamanho).sum::<u64>().max(1);
    let (mut feito, mut ultimo, mut baixados) = (0, 0, Vec::new());
    for a in &release.arquivos {
        let bytes = baixar(&a.url, a.tamanho, &mut |n| {
            let pct = ((feito + n) * 100 / total).min(100) as u8;
            if pct != ultimo {
                ultimo = pct;
                progresso(pct);
            }
        })?;
        feito += a.tamanho;
        baixados.push((a, bytes));
    }
    instalar(pasta, atual, release, &baixados).map_err(|e| e.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    /// Chave SÓ DE TESTE (semente fixa, pública neste arquivo). Não serve para release.
    fn chave_de_teste() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn sha(b: &[u8]) -> String {
        Sha256::digest(b).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn manifesto(versao: &str, nome: &str, url: &str, conteudo: &[u8]) -> Vec<u8> {
        serde_json::json!({"formato": 1, "canais": {"dev": {"versao": versao, "notas": "n", "arquivos": [
            {"nome": nome, "url": url, "sha256": sha(conteudo), "tamanho": conteudo.len()}]}}})
        .to_string()
        .into_bytes()
    }

    fn ver(m: &[u8], canal: &str, atual: &str) -> Result<Option<Release>, Erro> {
        let k = chave_de_teste();
        conferir(m, &k.sign(m).to_bytes(), &k.verifying_key().to_bytes(), canal, atual)
    }

    #[test]
    fn so_aceita_assinatura_certa() {
        let k = chave_de_teste();
        let m = manifesto("0.2.0", "eavely.exe", "https://x/e", b"novo");
        let (s, p) = (k.sign(&m).to_bytes(), k.verifying_key().to_bytes());
        assert_eq!(conferir(&m, &s, &p, "dev", "0.1.0").unwrap().unwrap().versao, "0.2.0");
        let mut adulterado = m.clone();
        *adulterado.last_mut().unwrap() = b' ';
        assert_eq!(conferir(&adulterado, &s, &p, "dev", "0.1.0"), Err(Erro::Assinatura));
        let outra = SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes();
        assert_eq!(conferir(&m, &s, &outra, "dev", "0.1.0"), Err(Erro::Assinatura));
        assert_eq!(conferir(&m, &[0; 64], &p, "dev", "0.1.0"), Err(Erro::Assinatura));
        assert_eq!(conferir(&m, b"curta", &p, "dev", "0.1.0"), Err(Erro::Assinatura));
        // Lixo sem assinatura nem chega a ser lido como JSON.
        assert_eq!(conferir(b"nao e json", &s, &p, "dev", "0.1.0"), Err(Erro::Assinatura));
        // A chave embutida é uma chave válida e não é a de teste.
        let real = CHAVE_PUBLICA.expect("sem chave a atualização fica desligada");
        assert!(VerifyingKey::from_bytes(&real).is_ok());
        assert_ne!(real, p);
        assert_eq!(conferir(&m, &s, &real, "dev", "0.1.0"), Err(Erro::Assinatura));
    }

    #[test]
    fn so_versao_mais_nova_e_do_canal() {
        let m = manifesto("0.10.0", "eavely.exe", "https://x/e", b"n");
        assert!(ver(&m, "dev", "0.9.0").unwrap().is_some(), "10 > 9, não é texto");
        assert_eq!(ver(&m, "dev", "0.10.0"), Ok(None), "igual");
        assert_eq!(ver(&m, "dev", "1.0.0"), Ok(None), "manifesto antigo não rebaixa");
        assert_eq!(ver(&m, "stable", "0.1.0"), Ok(None), "outro canal");
        let beta = manifesto("0.3.0-beta.10", "eavely.exe", "https://x/e", b"n");
        assert!(ver(&beta, "dev", "0.3.0-beta.9").unwrap().is_some());
        assert_eq!(ver(&beta, "dev", "0.3.0"), Ok(None), "a final é mais nova que a beta");
        for ruim in ["0.2", "0.2.0-beta", "0.2.0-beta.", "0.2.0-rc.1", "+1.0.0", "1.0.0.1", ""] {
            assert!(ver(&manifesto(ruim, "eavely.exe", "https://x/e", b"n"), "dev", "0.1.0").is_err(), "{ruim}");
        }
    }

    #[test]
    fn recusa_nome_url_e_tamanho() {
        for (nome, url, conteudo) in [
            (r"..\eavely.exe", "https://x/e", &b"n"[..]),
            ("outro.dll", "https://x/e", b"n"),
            ("eavely.exe", "http://x/e", b"n"),
            ("eavely.exe", "file:///c:/e", b"n"),
            ("eavely.exe", "https://x/e", b""),
        ] {
            assert!(matches!(ver(&manifesto("0.2.0", nome, url, conteudo), "dev", "0.1.0"), Err(Erro::Manifesto(_))), "{nome} {url}");
        }
    }

    #[test]
    fn recusa_sha_mal_escrito() {
        let m = String::from_utf8(manifesto("0.2.0", "eavely.exe", "https://x/e", b"n")).unwrap().replace(&sha(b"n"), "00");
        assert_eq!(ver(m.as_bytes(), "dev", "0.1.0"), Err(Erro::Manifesto("sha256 inválido")));
    }

    #[test]
    fn instala_guarda_backup_e_volta() {
        let d = std::env::temp_dir().join(format!("eavely-update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let ler = |n: &str| std::fs::read(d.join(n)).unwrap();
        std::fs::write(d.join("eavely.exe"), b"velho").unwrap();
        assert!(!tem_backup(&d) && voltar(&d).is_err());

        let r = ver(&manifesto("0.2.0", "eavely.exe", "https://x/e", b"novo"), "dev", "0.1.0").unwrap().unwrap();
        let a = &r.arquivos[0];
        assert!(instalar(&d, "0.1.0", &r, &[(a, b"trocado".to_vec())]).is_err(), "hash não bate");
        assert!(instalar(&d, "0.1.0", &r, &[]).is_err(), "faltou arquivo");
        assert_eq!(ler("eavely.exe"), b"velho", "nada mudou");

        std::fs::write(d.join("eavely-cli.exe.backup"), b"de outra vez").unwrap();
        instalar(&d, "0.1.0", &r, &[(a, b"novo".to_vec())]).unwrap();
        assert_eq!(anterior(&d).as_deref(), Some("0.1.0"));
        assert!(!d.join("eavely-cli.exe.backup").exists());
        assert_eq!((ler("eavely.exe"), ler("eavely.exe.backup")), (b"novo".to_vec(), b"velho".to_vec()));
        voltar(&d).unwrap();
        assert_eq!(ler("eavely.exe"), b"velho");
        assert_eq!(anterior(&d), None);
        assert!(!tem_backup(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Rede de verdade (rodar à mão, `-- --ignored`): TLS do Windows funciona, o teto vale e http é recusado.
    #[test]
    #[ignore = "usa a rede"]
    fn baixa_por_https_com_teto() {
        let url = "https://github.com/robots.txt";
        assert!(!baixar(url, 1 << 20, &mut |_| {}).unwrap().is_empty());
        assert!(baixar(url, 10, &mut |_| {}).unwrap_err().contains("grande"));
        assert!(baixar("http://github.com/robots.txt", 1 << 20, &mut |_| {}).is_err());
    }

    /// Falha ao instalar não apaga o backup que havia, e backup sem anotação ainda permite voltar.
    #[test]
    fn falha_nao_perde_o_voltar() {
        let d = std::env::temp_dir().join(format!("eavely-update-falha-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let r = ver(&manifesto("0.3.0", "eavely.exe", "https://x/e", b"novo"), "dev", "0.2.0").unwrap().unwrap();
        let baixados = [(&r.arquivos[0], b"novo".to_vec())];
        std::fs::write(d.join("eavely-cli.exe.backup"), b"cli velho").unwrap();
        std::fs::write(d.join(VERSAO_BACKUP), "0.1.0").unwrap();
        // eavely.exe não está na pasta: a troca falha.
        assert!(instalar(&d, "0.2.0", &r, &baixados).is_err());
        assert!(d.join("eavely-cli.exe.backup").exists());
        assert_eq!(anterior(&d).as_deref(), Some("0.1.0"));

        // A anotação não pode ser gravada (há uma pasta no lugar): nada é trocado e o "Voltar" continua.
        std::fs::remove_file(d.join(VERSAO_BACKUP)).unwrap();
        std::fs::create_dir(d.join(VERSAO_BACKUP)).unwrap();
        std::fs::write(d.join("eavely.exe"), b"velho").unwrap();
        assert!(instalar(&d, "0.2.0", &r, &baixados).is_err());
        assert_eq!(std::fs::read(d.join("eavely.exe")).unwrap(), b"velho");
        assert_eq!(anterior(&d).as_deref(), Some("versão anterior"));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Dois arquivos, o segundo não existe na pasta: o primeiro volta ao que era.
    #[test]
    fn troca_pela_metade_e_desfeita() {
        let d = std::env::temp_dir().join(format!("eavely-update-meio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("eavely.exe"), b"velho").unwrap();
        std::fs::write(d.join("eavely.exe.novo"), b"novo").unwrap();
        assert!(trocar(&d, &["eavely.exe", "eavely-cli.exe"], ".novo", ".backup").is_err());
        assert_eq!(std::fs::read(d.join("eavely.exe")).unwrap(), b"velho");
        assert!(!d.join("eavely.exe.backup").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
