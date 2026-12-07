//! Regras "Sempre" no disco: `<pasta do canal>\regras.json`.
//! Formato: `{"schema_version":1,"regras":[{"ferramenta":"Bash","projeto":"c:\\proj"}]}`.
//! - Listar = `Estado::regras` (carregado no início por `Evento::RegrasCarregadas`).
//! - O núcleo decide; aqui só se aplica `Efeito::GravarRegra`/`ApagarRegra` e se grava a lista inteira.
//! - Arquivo quebrado vira `regras.json.quebrado` e a lista começa vazia: o pior caso é perguntar de novo.
//! - Gravação atômica (tmp + rename), como a config.

use std::fs;
use std::path::{Path, PathBuf};

use eavely_core::{Efeito, RegraSempre, normalizar_projeto};
use serde_json::{Value, json};

const SCHEMA: u64 = 1;

pub fn caminho(pasta: &Path) -> PathBuf {
    pasta.join("regras.json")
}

/// Lê as regras. Entrada inválida é descartada; projeto volta normalizado; sem repetidas.
pub fn carregar(pasta: &Path) -> Vec<RegraSempre> {
    let arq = caminho(pasta);
    let Ok(texto) = fs::read_to_string(&arq) else { return Vec::new() };
    let v: Option<Value> = serde_json::from_str(&texto).ok();
    let Some(lista) = v.as_ref().filter(|v| v["schema_version"] == SCHEMA).and_then(|v| v["regras"].as_array()) else {
        // Versão mais nova também cai aqui: não apaga, só renomeia (o arquivo não se perde).
        tracing::warn!("regras: arquivo inválido, começa vazio");
        let _ = fs::rename(&arq, arq.with_extension("json.quebrado"));
        return Vec::new();
    };
    let mut regras = Vec::new();
    for r in lista {
        let (Some(f), Some(p)) = (r["ferramenta"].as_str(), r["projeto"].as_str().and_then(normalizar_projeto)) else { continue };
        let regra = RegraSempre { ferramenta: f.to_string(), projeto: p };
        if !f.is_empty() && !regras.contains(&regra) {
            regras.push(regra);
        }
    }
    regras
}

pub fn salvar(pasta: &Path, regras: &[RegraSempre]) -> std::io::Result<()> {
    fs::create_dir_all(pasta)?;
    let lista: Vec<Value> = regras.iter().map(|r| json!({"ferramenta": r.ferramenta, "projeto": r.projeto})).collect();
    let tmp = pasta.join("regras.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&json!({"schema_version": SCHEMA, "regras": lista}))?)?;
    fs::rename(tmp, caminho(pasta))
}

/// Aplica um efeito de regra no arquivo. `Ok(false)` se o efeito não é de regra (ou nada mudou).
pub fn aplicar(pasta: &Path, efeito: &Efeito) -> std::io::Result<bool> {
    let mut regras = carregar(pasta);
    let mudou = match efeito {
        Efeito::GravarRegra(r) if !regras.contains(r) => {
            regras.push(r.clone());
            true
        }
        Efeito::ApagarRegra(r) => {
            let antes = regras.len();
            regras.retain(|x| x != r);
            regras.len() != antes
        }
        _ => false,
    };
    if mudou {
        salvar(pasta, &regras)?;
    }
    Ok(mudou)
}

#[cfg(test)]
mod testes {
    use super::*;
    use eavely_core::{Acao, Decisao, Entrada, Escolha, Estado, Evento, Origem, Pedido};

    struct Pasta(PathBuf);
    impl Pasta {
        fn nova(nome: &str) -> Pasta {
            let p = std::env::temp_dir().join(format!("eavely-regras-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pedido(id: &str) -> Pedido {
        Pedido {
            id: id.into(),
            agente: "claude-code".into(),
            ferramenta: Some("Bash".into()),
            entrada: None,
            cwd: Some("C:\\Proj\\".into()),
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        }
    }

    /// Núcleo novo com as regras do disco, como no início do app.
    fn nucleo(pasta: &Path) -> Estado {
        let mut s = Estado::default();
        s.passo(Entrada::Evento(Evento::RegrasCarregadas(carregar(pasta))), 0);
        s
    }

    /// Passa os efeitos do núcleo pelo disco, como o runtime fará.
    fn rodar(s: &mut Estado, pasta: &Path, e: Entrada) -> Vec<Efeito> {
        let ef = s.passo(e, 1);
        for x in &ef {
            aplicar(pasta, x).unwrap();
        }
        ef
    }

    #[test]
    fn sempre_salva_sobrevive_ao_reinicio_e_depois_de_revogar_volta_a_perguntar() {
        let p = Pasta::nova("ciclo");
        let mut s = nucleo(&p.0);
        rodar(&mut s, &p.0, Entrada::Evento(Evento::PedidoChegou(pedido("a"))));
        let ef = rodar(&mut s, &p.0, Entrada::Acao(Acao::Decidir { id: "a".into(), escolha: Escolha::Sempre }));
        assert!(ef.contains(&Efeito::Responder { id: "a".into(), decisao: Decisao::Sempre }));

        // Reinício: a regra veio do disco e o próximo pedido nem aparece.
        let mut s = nucleo(&p.0);
        assert_eq!(s.regras, vec![RegraSempre { ferramenta: "Bash".into(), projeto: "c:\\proj".into() }]);
        let ef = rodar(&mut s, &p.0, Entrada::Evento(Evento::PedidoChegou(pedido("b"))));
        assert_eq!(ef, vec![Efeito::Responder { id: "b".into(), decisao: Decisao::Sempre }]);
        assert!(s.pendentes.is_empty());

        // Revogar (a interface lista `s.regras` e manda a escolhida).
        let regra = s.regras[0].clone();
        rodar(&mut s, &p.0, Entrada::Acao(Acao::RevogarRegra(regra)));
        let ef = rodar(&mut s, &p.0, Entrada::Evento(Evento::PedidoChegou(pedido("c"))));
        assert!(ef.is_empty(), "volta a perguntar");
        assert_eq!(s.pendentes.len(), 1);

        // E continua revogada depois de reiniciar.
        let mut s = nucleo(&p.0);
        assert!(s.regras.is_empty());
        rodar(&mut s, &p.0, Entrada::Evento(Evento::PedidoChegou(pedido("d"))));
        assert_eq!(s.pendentes.len(), 1);
    }

    #[test]
    fn arquivo_quebrado_comeca_vazio_e_guarda_o_quebrado() {
        for (i, lixo) in ["{nao é json", "[1]", r#"{"schema_version":2,"regras":[]}"#, r#"{"schema_version":1}"#].iter().enumerate() {
            let p = Pasta::nova(&format!("quebrado{i}"));
            fs::write(caminho(&p.0), lixo).unwrap();
            assert!(carregar(&p.0).is_empty(), "{lixo}");
            assert_eq!(fs::read_to_string(p.0.join("regras.json.quebrado")).unwrap(), *lixo);
        }
    }

    #[test]
    fn entradas_ruins_sao_descartadas_e_projeto_normalizado() {
        let p = Pasta::nova("entradas");
        let texto = r#"{"schema_version":1,"regras":[
            {"ferramenta":"Bash","projeto":"C:/Proj/"},
            {"ferramenta":"Bash","projeto":"c:\\proj"},
            {"ferramenta":"","projeto":"c:\\x"},
            {"ferramenta":"Edit"},
            {"ferramenta":"Edit","projeto":"   "},
            5]}"#;
        fs::write(caminho(&p.0), texto).unwrap();
        assert_eq!(carregar(&p.0), vec![RegraSempre { ferramenta: "Bash".into(), projeto: "c:\\proj".into() }]);
    }

    #[test]
    fn sem_arquivo_lista_vazia_e_apagar_o_que_nao_existe_nao_grava() {
        let p = Pasta::nova("vazio");
        assert!(carregar(&p.0).is_empty());
        let r = RegraSempre { ferramenta: "Bash".into(), projeto: "c:\\p".into() };
        assert!(!aplicar(&p.0, &Efeito::ApagarRegra(r.clone())).unwrap());
        assert!(!caminho(&p.0).exists());
        assert!(aplicar(&p.0, &Efeito::GravarRegra(r.clone())).unwrap());
        assert!(!aplicar(&p.0, &Efeito::GravarRegra(r)).unwrap(), "repetida");
    }
}
