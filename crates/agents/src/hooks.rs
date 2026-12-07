//! Canal dono dos hooks: instala e desinstala o `eavely-cli hook` no `settings.json` do
//! Claude Code (`~/.claude/settings.json`). Só um canal é dono: instalar troca as linhas do outro.
//! - Nossas linhas = comando com `eavely-cli` e ` hook`. As do usuário ficam intactas, na mesma ordem.
//! - Antes de gravar: cópia `settings.json.eavely.bak` (a cada gravação) e `settings.json.eavely-original.bak`
//!   (só a primeira vez, o arquivo antes do Eavely). Gravação atômica (tmp + rename).
//! - Arquivo que não é JSON (ou não é objeto): erro, e NADA é escrito.
//! - Antigravity e outros agentes: fora da v1 (o `eavely-cli` só fala o formato do Claude Code).

use std::fs;
use std::path::{Path, PathBuf};

use eavely_common::Canal;
use serde_json::{Map, Value, json};

/// Eventos que o `eavely-cli hook` trata. A pergunta v1 (PreToolUse) não entra mais.
pub const EVENTOS: &[&str] = &["PermissionRequest", "Stop", "SubagentStop", "Notification"];
/// Maior que a espera de decisão (110 s), senão o Claude Code mata o cli antes.
pub const TIMEOUT_S: u64 = 120;

#[derive(Debug, PartialEq, Eq)]
pub enum Erro {
    /// O arquivo existe mas não é um objeto JSON: não mexemos.
    Quebrado,
    Io(String),
}

impl std::fmt::Display for Erro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Erro::Quebrado => f.write_str("settings.json do Claude Code não é um JSON válido; não foi alterado"),
            Erro::Io(e) => write!(f, "settings.json do Claude Code: {e}"),
        }
    }
}

/// `~/.claude/settings.json` (ou `CLAUDE_CONFIG_DIR`).
pub fn arquivo_claude() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR") {
        return Some(PathBuf::from(d).join("settings.json"));
    }
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude").join("settings.json"))
}

pub fn comando(cli: &Path, canal: Canal) -> String {
    format!("\"{}\" hook --canal {}", cli.display(), canal.nome())
}

fn eh_nosso(cmd: &str) -> bool {
    let c = cmd.to_ascii_lowercase();
    c.contains("eavely-cli") && c.contains(" hook")
}

/// Canal dono hoje (pelas nossas linhas). `None` = nenhum.
pub fn dono(arq: &Path) -> Result<Option<Canal>, Erro> {
    let v = ler(arq)?;
    Ok(comandos(&v).filter(|c| eh_nosso(c)).find_map(|c| {
        let depois = c.split("--canal").nth(1)?;
        Canal::de(depois.split_whitespace().next()?)
    }))
}

/// Há linha nossa apontando para ESTE cli e canal? (o desinstalador só tira o que é dele)
pub fn aponta_para(arq: &Path, cli: &Path, canal: Canal) -> bool {
    let meu = comando(cli, canal);
    ler(arq).is_ok_and(|v| comandos(&v).any(|c| c.eq_ignore_ascii_case(&meu)))
}

/// Põe as linhas deste canal (e tira as de qualquer outro). `Ok(false)` = já estava assim.
pub fn instalar(arq: &Path, cli: &Path, canal: Canal) -> Result<bool, Erro> {
    mudar(arq, Some(&comando(cli, canal)))
}

/// Tira todas as nossas linhas.
pub fn desinstalar(arq: &Path) -> Result<bool, Erro> {
    mudar(arq, None)
}

fn mudar(arq: &Path, novo: Option<&str>) -> Result<bool, Erro> {
    let antes = ler(arq)?;
    let mut v = antes.clone();
    trocar(&mut v, novo);
    if v == antes {
        return Ok(false);
    }
    // Desinstalar e o conteúdo voltou a ser o de antes do Eavely: devolve os BYTES originais (formatação,
    // espaços e fim de linha do usuário), não a nossa reformatação.
    let original = com_sufixo(arq, ".eavely-original.bak");
    let igual_ao_original = novo.is_none()
        && fs::read_to_string(&original).ok().and_then(|t| serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok()) == Some(v.clone());
    if igual_ao_original {
        let io = |e: std::io::Error| Erro::Io(e.to_string());
        fs::copy(arq, com_sufixo(arq, ".eavely.bak")).map_err(io)?;
        let tmp = com_sufixo(arq, ".eavely.tmp");
        fs::copy(&original, &tmp).map_err(io)?;
        fs::rename(&tmp, arq).map_err(io)?;
        return Ok(true);
    }
    gravar(arq, &v)?;
    Ok(true)
}

fn com_sufixo(arq: &Path, sufixo: &str) -> PathBuf {
    let mut n = arq.as_os_str().to_owned();
    n.push(sufixo);
    PathBuf::from(n)
}

fn ler(arq: &Path) -> Result<Value, Erro> {
    match fs::read_to_string(arq) {
        Ok(t) if t.trim().is_empty() => Ok(json!({})),
        Ok(t) => serde_json::from_str::<Value>(t.trim_start_matches('\u{feff}')).ok().filter(Value::is_object).ok_or(Erro::Quebrado),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(Erro::Io(e.to_string())),
    }
}

fn gravar(arq: &Path, v: &Value) -> Result<(), Erro> {
    let io = |e: std::io::Error| Erro::Io(e.to_string());
    if let Some(p) = arq.parent() {
        fs::create_dir_all(p).map_err(io)?;
    }
    let com = |sufixo: &str| com_sufixo(arq, sufixo);
    if arq.exists() {
        let original = com(".eavely-original.bak");
        if !original.exists() {
            fs::copy(arq, &original).map_err(io)?;
        }
        fs::copy(arq, com(".eavely.bak")).map_err(io)?;
    }
    let tmp = com(".eavely.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(v).map_err(|e| Erro::Io(e.to_string()))?).map_err(io)?;
    fs::rename(&tmp, arq).map_err(io)
}

/// Todos os comandos de hook do arquivo.
fn comandos(v: &Value) -> impl Iterator<Item = &str> {
    v["hooks"].as_object().into_iter().flat_map(|m| m.values()).filter_map(Value::as_array).flatten().flat_map(|grupo| {
        grupo["hooks"].as_array().into_iter().flatten().filter_map(|h| h["command"].as_str())
    })
}

/// Tira as nossas linhas (grupos e eventos que ficarem vazios somem) e, com `novo`, põe as deste canal.
fn trocar(v: &mut Value, novo: Option<&str>) {
    let raiz = v.as_object_mut().expect("ler garante objeto");
    if let Some(hooks) = raiz.get_mut("hooks").and_then(Value::as_object_mut) {
        for grupos in hooks.values_mut().filter_map(Value::as_array_mut) {
            for g in grupos.iter_mut() {
                if let Some(hs) = g.get_mut("hooks").and_then(Value::as_array_mut) {
                    hs.retain(|h| !h["command"].as_str().is_some_and(eh_nosso));
                }
            }
            grupos.retain(|g| !g["hooks"].as_array().is_some_and(Vec::is_empty));
        }
        hooks.retain(|_, grupos| !grupos.as_array().is_some_and(Vec::is_empty));
        if hooks.is_empty() && novo.is_none() {
            raiz.remove("hooks");
        }
    }
    let Some(cmd) = novo else { return };
    let hooks = raiz.entry("hooks").or_insert_with(|| Value::Object(Map::new()));
    if !hooks.is_object() {
        *hooks = Value::Object(Map::new());
    }
    let hooks = hooks.as_object_mut().unwrap();
    for ev in EVENTOS {
        let linha = json!({"type": "command", "command": cmd, "timeout": TIMEOUT_S});
        // Pedido: todas as ferramentas.
        let grupo = if *ev == "PermissionRequest" { json!({"matcher": "*", "hooks": [linha]}) } else { json!({"hooks": [linha]}) };
        match hooks.entry(*ev).or_insert_with(|| json!([])).as_array_mut() {
            Some(a) => a.push(grupo),
            None => {
                hooks.insert((*ev).to_string(), json!([grupo]));
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Pasta descartável. NUNCA o settings.json de verdade.
    struct Pasta(PathBuf);
    impl Pasta {
        fn nova(nome: &str) -> Pasta {
            let p = std::env::temp_dir().join(format!("eavely-hooks-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
        fn arq(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const CLI_STABLE: &str = r"C:\Program Files\Eavely\eavely-cli.exe";
    const CLI_DEV: &str = r"C:\Program Files\Eavely Dev\eavely-cli.exe";

    /// Config de usuário com hooks próprios, outras chaves e ordem que não pode mudar.
    const DO_USUARIO: &str = r#"{
  "model": "opus",
  "permissions": {"allow": ["Bash(git:*)"]},
  "hooks": {
    "Stop": [{"hooks": [{"type": "command", "command": "notify-send pronto"}]}],
    "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "meu-guarda.exe"}]}]
  },
  "statusLine": {"type": "command", "command": "rtk"}
}"#;

    #[test]
    fn aponta_so_para_a_propria_instalacao() {
        let p = Pasta::nova("aponta");
        instalar(&p.arq(), Path::new(CLI_DEV), Canal::Dev).unwrap();
        assert!(aponta_para(&p.arq(), Path::new(CLI_DEV), Canal::Dev));
        assert!(!aponta_para(&p.arq(), Path::new(CLI_STABLE), Canal::Dev), "outra pasta");
        assert!(!aponta_para(&p.arq(), Path::new(CLI_DEV), Canal::Stable), "outro canal");
    }

    #[test]
    fn instala_troca_de_canal_e_desinstala_sem_tocar_no_resto() {
        let p = Pasta::nova("ciclo");
        fs::write(p.arq(), DO_USUARIO).unwrap();
        let original: Value = serde_json::from_str(DO_USUARIO).unwrap();

        assert_eq!(dono(&p.arq()).unwrap(), None);
        assert!(instalar(&p.arq(), Path::new(CLI_STABLE), Canal::Stable).unwrap());
        assert_eq!(dono(&p.arq()).unwrap(), Some(Canal::Stable));
        let v: Value = serde_json::from_str(&fs::read_to_string(p.arq()).unwrap()).unwrap();
        // Hooks do usuário seguem lá, antes dos nossos.
        assert_eq!(v["hooks"]["Stop"][0], original["hooks"]["Stop"][0]);
        assert_eq!(v["hooks"]["PreToolUse"], original["hooks"]["PreToolUse"]);
        assert_eq!(v["hooks"]["PermissionRequest"][0]["matcher"], "*");
        assert_eq!(v["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], TIMEOUT_S);
        assert_eq!(v["model"], "opus");
        // Ordem das chaves preservada.
        let chaves: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
        assert_eq!(chaves, ["model", "permissions", "hooks", "statusLine"]);
        // Cópias: a original é o arquivo antes do Eavely.
        assert_eq!(fs::read_to_string(p.0.join("settings.json.eavely-original.bak")).unwrap(), DO_USUARIO);

        // De novo: nada muda, nada é gravado.
        assert!(!instalar(&p.arq(), Path::new(CLI_STABLE), Canal::Stable).unwrap());

        // Troca para dev: um dono só.
        assert!(instalar(&p.arq(), Path::new(CLI_DEV), Canal::Dev).unwrap());
        assert_eq!(dono(&p.arq()).unwrap(), Some(Canal::Dev));
        let texto = fs::read_to_string(p.arq()).unwrap();
        assert!(!texto.contains("--canal stable"), "{texto}");
        assert_eq!(texto.matches("--canal dev").count(), EVENTOS.len());
        // A original não foi sobrescrita.
        assert_eq!(fs::read_to_string(p.0.join("settings.json.eavely-original.bak")).unwrap(), DO_USUARIO);

        // Desinstalar volta ao que o usuário tinha, byte a byte.
        assert!(desinstalar(&p.arq()).unwrap());
        assert_eq!(fs::read(p.arq()).unwrap(), DO_USUARIO.as_bytes());
        assert_eq!(dono(&p.arq()).unwrap(), None);
    }

    #[test]
    fn desinstalar_com_mudanca_do_usuario_no_meio_nao_perde_a_mudanca() {
        let p = Pasta::nova("meio");
        // Formatação própria do usuário (tab, CRLF, BOM): os bytes têm que voltar iguais.
        let estranho = "\u{feff}{\r\n\t\"model\": \"opus\"\r\n}\r\n";
        fs::write(p.arq(), estranho).unwrap();
        instalar(&p.arq(), Path::new(CLI_STABLE), Canal::Stable).unwrap();
        desinstalar(&p.arq()).unwrap();
        assert_eq!(fs::read(p.arq()).unwrap(), estranho.as_bytes());
        // Agora o usuário muda algo com os hooks instalados: desinstalar tira só os nossos e mantém a mudança.
        instalar(&p.arq(), Path::new(CLI_STABLE), Canal::Stable).unwrap();
        let mut v: Value = serde_json::from_str(fs::read_to_string(p.arq()).unwrap().trim_start_matches('\u{feff}')).unwrap();
        v["model"] = json!("sonnet");
        fs::write(p.arq(), serde_json::to_string(&v).unwrap()).unwrap();
        desinstalar(&p.arq()).unwrap();
        let v: Value = serde_json::from_str(&fs::read_to_string(p.arq()).unwrap()).unwrap();
        assert_eq!(v, json!({"model": "sonnet"}));
    }

    #[test]
    fn sem_arquivo_cria_e_desinstalar_limpa() {
        let p = Pasta::nova("novo");
        let arq = p.0.join(".claude").join("settings.json");
        assert!(instalar(&arq, Path::new(CLI_STABLE), Canal::Stable).unwrap());
        assert!(!p.0.join(".claude").join("settings.json.eavely.bak").exists(), "não havia o que copiar");
        assert!(desinstalar(&arq).unwrap());
        assert_eq!(fs::read_to_string(&arq).unwrap().trim(), "{}");
    }

    #[test]
    fn arquivo_quebrado_nao_e_tocado() {
        for lixo in ["{\"hooks\": ", "[1, 2]", "// comentário\n{}"] {
            let p = Pasta::nova("quebrado");
            fs::write(p.arq(), lixo).unwrap();
            assert_eq!(instalar(&p.arq(), Path::new(CLI_STABLE), Canal::Stable), Err(Erro::Quebrado));
            assert_eq!(desinstalar(&p.arq()), Err(Erro::Quebrado));
            assert_eq!(fs::read_to_string(p.arq()).unwrap(), lixo, "intacto");
            assert_eq!(fs::read_dir(&p.0).unwrap().count(), 1, "nenhuma cópia nem tmp");
        }
    }

    #[test]
    fn comando_aponta_para_o_cli_do_canal() {
        assert_eq!(comando(Path::new(CLI_DEV), Canal::Dev), r#""C:\Program Files\Eavely Dev\eavely-cli.exe" hook --canal dev"#);
        assert!(eh_nosso(r#""C:\X\EAVELY-CLI.EXE" hook --canal stable"#));
        assert!(!eh_nosso("eavely-cli task add x"));
        assert!(!eh_nosso("meu-hook.exe"));
    }
}
