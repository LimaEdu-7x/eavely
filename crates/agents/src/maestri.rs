//! Quem é o Maestro.
//! - Lê `<MAESTRI_DATA_DIR>\workspaces\<workspace>\workspace.json` (formato interno do Maestri, `schemaVersion` 2)
//!   e guarda `terminal → isManager` por workspace.
//! - Relê só quando o arquivo muda (data de gravação + tamanho, conferidos a cada consulta, ~µs). Faz o papel
//!   da vigia com ReadDirectoryChangesW sem thread a mais: a consulta só acontece quando chega evento.
//! - `None` = não sei (fora do Maestri, terminal ainda não salvo, arquivo com erro, `schemaVersion` ≠ 2): APARECE.
//!   Só `Some(false)` (teammate) é escondido. Nunca permite nada: o pior caso é um aviso a mais.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use eavely_core::{Evento, Origem};
use serde_json::Value;

const SCHEMA_MAESTRI: u64 = 2;

type Carimbo = (SystemTime, u64);

struct Lido {
    carimbo: Carimbo,
    /// `None` = arquivo com erro ou de outro formato.
    terminais: Option<HashMap<String, Terminal>>,
}

/// Um terminal do canvas.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Terminal {
    /// `isManager`; ausente ou não booleano = não sei.
    pub maestro: Option<bool>,
    /// Nome que o usuário vê no canvas.
    pub nome: Option<String>,
}

pub struct Maestri {
    pasta: PathBuf,
    cache: Mutex<HashMap<String, Lido>>,
}

impl Maestri {
    /// `pasta` = `MAESTRI_DATA_DIR` (ex.: `%USERPROFILE%\.maestri`).
    pub fn novo(pasta: impl Into<PathBuf>) -> Maestri {
        Maestri { pasta: pasta.into(), cache: Mutex::default() }
    }

    /// `MAESTRI_DATA_DIR`, ou `%USERPROFILE%\.maestri` (a ilha não roda dentro de um terminal do Maestri).
    pub fn do_ambiente() -> Option<Maestri> {
        let pasta = std::env::var_os("MAESTRI_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("USERPROFILE").map(|u| Path::new(&u).join(".maestri")))?;
        Some(Maestri::novo(pasta))
    }

    /// `isManager` do terminal de origem. Ver o topo do módulo para `None`.
    pub fn maestro(&self, origem: &Origem) -> Option<bool> {
        self.terminal(origem)?.maestro
    }

    /// O terminal de origem no `workspace.json` (cache relido só quando o arquivo muda).
    pub fn terminal(&self, origem: &Origem) -> Option<Terminal> {
        let (Some(ws), Some(term)) = (origem.workspace.as_deref(), origem.terminal.as_deref()) else { return None };
        // O id vem do pipe: só um nome simples, nunca um caminho.
        if ws.is_empty() || !ws.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return None;
        }
        let arq = self.pasta.join("workspaces").join(ws).join("workspace.json");
        let meta = std::fs::metadata(&arq).ok()?;
        let carimbo = (meta.modified().ok()?, meta.len());
        let mut cache = self.cache.lock().unwrap();
        if cache.get(ws).is_none_or(|l| l.carimbo != carimbo) {
            let terminais = std::fs::read(&arq).ok().and_then(|b| ler(&b));
            if terminais.is_none() {
                tracing::warn!("maestri: workspace.json ilegível ou de outro formato ({ws})");
            }
            cache.insert(ws.to_string(), Lido { carimbo, terminais });
        }
        cache[ws].terminais.as_ref()?.get(term).cloned()
    }

    /// Preenche `origem.maestro` e `origem.nome` e diz se o evento deve ser escondido: só o de um teammate
    /// (só o Maestro avisa). Fora do Maestri ou na dúvida, aparece.
    pub fn marcar(&self, evento: &mut Evento) -> bool {
        let origem = match evento {
            Evento::PedidoChegou(p) => &mut p.origem,
            Evento::AvisoChegou(a) => &mut a.origem,
            _ => return false,
        };
        let t = self.terminal(origem).unwrap_or_default();
        origem.maestro = t.maestro;
        origem.nome = t.nome;
        origem.maestro == Some(false)
    }
}

/// `terminal id → Terminal` de um `workspace.json`. `None` se não é JSON ou `schemaVersion` ≠ 2.
pub fn ler(bytes: &[u8]) -> Option<HashMap<String, Terminal>> {
    let j: Value = serde_json::from_slice(bytes).ok()?;
    if j["schemaVersion"].as_u64() != Some(SCHEMA_MAESTRI) {
        return None;
    }
    let nos = j["payload"]["nodes"].as_array()?;
    Some(
        nos.iter()
            .filter_map(|n| {
                let t = &n["content"]["terminal"]["_0"];
                // isManager ausente ou não booleano: None (= não sei, aparece). Nome é texto do usuário: cortado.
                let nome = t["name"].as_str().map(str::trim).filter(|s| !s.is_empty()).map(|s| eavely_common::protocolo::cortar(s, 64));
                Some((t["id"].as_str()?.to_string(), Terminal { maestro: t["isManager"].as_bool(), nome }))
            })
            .collect(),
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::fs;

    struct Pasta(PathBuf);
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Fixture no formato do Maestri 0.31.12.
    fn workspace(schema: u64, terminais: &[(&str, Option<bool>)]) -> String {
        let nos: Vec<Value> = terminais
            .iter()
            .map(|(id, m)| {
                let mut t = serde_json::json!({"id": id, "name": id, "agentType": "claude_code", "status": "stopped"});
                if let Some(m) = m {
                    t["isManager"] = (*m).into();
                }
                serde_json::json!({"id": format!("no-{id}"), "content": {"terminal": {"_0": t}}})
            })
            .chain([serde_json::json!({"id": "nota", "content": {"note": {"_0": {"text": "x"}}}})])
            .collect();
        serde_json::json!({"schemaVersion": schema, "payload": {"nodes": nos}}).to_string()
    }

    fn pasta(nome: &str, ws: &str, texto: &str) -> Pasta {
        let p = std::env::temp_dir().join(format!("eavely-maestri-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(p.join("workspaces").join(ws)).unwrap();
        fs::write(p.join("workspaces").join(ws).join("workspace.json"), texto).unwrap();
        Pasta(p)
    }

    fn origem(ws: &str, t: &str) -> Origem {
        Origem { workspace: Some(ws.into()), terminal: Some(t.into()), ..Origem::default() }
    }

    #[test]
    fn maestro_teammate_e_desconhecido() {
        let p = pasta("basico", "ws1", &workspace(2, &[("lider", Some(true)), ("membro", Some(false)), ("velho", None)]));
        let m = Maestri::novo(&p.0);
        assert_eq!(m.maestro(&origem("ws1", "lider")), Some(true));
        assert_eq!(m.maestro(&origem("ws1", "membro")), Some(false));
        assert_eq!(m.maestro(&origem("ws1", "velho")), None, "sem isManager");
        assert_eq!(m.maestro(&origem("ws1", "novo")), None, "terminal ainda não salvo");
        assert_eq!(m.maestro(&origem("ws2", "lider")), None, "workspace sem arquivo");
        assert_eq!(m.maestro(&Origem::default()), None, "fora do Maestri");
        assert_eq!(m.maestro(&Origem { workspace: Some("ws1".into()), ..Origem::default() }), None);
    }

    #[test]
    fn schema_diferente_ou_lixo_e_nulo() {
        for (i, texto) in [workspace(3, &[("membro", Some(false))]), "{nao é json".into(), "[]".into(), r#"{"schemaVersion":2}"#.into()]
            .iter()
            .enumerate()
        {
            let p = pasta(&format!("lixo{i}"), "ws", texto);
            assert_eq!(Maestri::novo(&p.0).maestro(&origem("ws", "membro")), None, "{texto}");
        }
    }

    #[test]
    fn workspace_com_caminho_e_recusado() {
        let p = pasta("caminho", "ws", &workspace(2, &[("membro", Some(false))]));
        // Sem a checagem, "..\.." chegaria ao arquivo de verdade: <x>\workspaces\..\..\workspace.json.
        let m = Maestri::novo(p.0.join("workspaces").join("ws").join("x"));
        for ws in ["..\\..", "../..", "..", "", "C:"] {
            assert_eq!(m.maestro(&origem(ws, "membro")), None, "{ws}");
        }
    }

    #[test]
    fn rele_quando_o_maestri_salva() {
        let p = pasta("rele", "ws", &workspace(2, &[("membro", Some(false))]));
        let m = Maestri::novo(&p.0);
        assert_eq!(m.maestro(&origem("ws", "novo")), None);
        // Maestri salva de novo com um terminal a mais (tamanho muda, e a data também).
        fs::write(p.0.join("workspaces/ws/workspace.json"), workspace(2, &[("membro", Some(false)), ("novo", Some(true))])).unwrap();
        assert_eq!(m.maestro(&origem("ws", "novo")), Some(true));
        // Arquivo apagado: não sei.
        fs::remove_file(p.0.join("workspaces/ws/workspace.json")).unwrap();
        assert_eq!(m.maestro(&origem("ws", "novo")), None);
    }

    #[test]
    fn so_teammate_e_escondido() {
        use eavely_core::{Aviso, Pedido, TipoAviso};
        let p = pasta("esconder", "ws", &workspace(2, &[("lider", Some(true)), ("membro", Some(false))]));
        let m = Maestri::novo(&p.0);
        let pedido = |o: Origem| {
            Evento::PedidoChegou(Pedido { id: "a".into(), agente: "claude-code".into(), ferramenta: None, entrada: None, cwd: None, origem: o, chegou: 0, prazo: 0 })
        };
        let origem_de = |e: &Evento| match e {
            Evento::PedidoChegou(p) => p.origem.clone(),
            _ => panic!(),
        };
        let mut e = pedido(origem("ws", "lider"));
        assert!(!m.marcar(&mut e));
        assert_eq!(origem_de(&e).maestro, Some(true));
        assert_eq!(origem_de(&e).nome.as_deref(), Some("lider"), "nome do canvas, não o UUID");
        assert!(!origem_de(&e).maestro_desconhecido());
        assert!(m.marcar(&mut pedido(origem("ws", "membro"))));
        // Terminal ainda não salvo: aparece, com o aviso discreto.
        let mut e = pedido(origem("ws", "novo"));
        assert!(!m.marcar(&mut e));
        assert!(origem_de(&e).maestro_desconhecido());
        // Fora do Maestri: aparece, sem aviso.
        let mut e = pedido(Origem::default());
        assert!(!m.marcar(&mut e));
        assert!(!origem_de(&e).maestro_desconhecido());
        let mut aviso = Evento::AvisoChegou(Aviso { id: "b".into(), tipo: TipoAviso::Terminou, agente: "claude-code".into(), texto: None, cwd: None, origem: origem("ws", "membro") });
        assert!(m.marcar(&mut aviso));
        assert!(!m.marcar(&mut Evento::Tick));
    }

    /// Canvas real, só leitura. Rodar num terminal do Maestri: `cargo test -p eavely-agents canvas_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn canvas_real() {
        let v = |k| std::env::var(k).ok();
        let o = Origem { workspace: v("MAESTRI_WORKSPACE_ID"), terminal: v("MAESTRI_TERMINAL_ID"), ..Origem::default() };
        let m = Maestri::do_ambiente().expect("pasta do Maestri");
        let t = std::time::Instant::now();
        let r = m.maestro(&o);
        let primeira = t.elapsed();
        let t = std::time::Instant::now();
        let r2 = m.maestro(&o);
        println!("maestro = {r:?}; 1ª consulta {:.3} ms, com cache {:.3} ms", primeira.as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3);
        assert_eq!(r, r2);
        assert!(r.is_some(), "terminal não achado no workspace.json");
        println!("nome = {:?}", m.terminal(&o).and_then(|t| t.nome));
    }
}
