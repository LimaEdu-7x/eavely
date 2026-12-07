//! Servidor de TESTE do pipe (não é a ilha). NUNCA responde "allow" (não existe essa variante aqui).
//! servidor-teste [--canal stable|dev] [--modo deny|none|mudo] [--max N] [--mudo-ms N] [--log arquivo] [--instancias N]
//!   deny: responde "deny" na hora a cada pedido, e a 1ª opção de cada questão a cada pergunta v1.1;
//!   none: responde "none" (sem decisão) a tudo;
//!   mudo: aceita, lê e não responde por --mudo-ms (ilha travada).
//! Encerra sozinho depois de --max conexões (padrão 1100).

use std::io::Write;
use std::time::Duration;

use eavely_common::Canal;
use eavely_common::pipe::{Servidor, ler_linha};
use eavely_common::protocolo::{Decisao, linha_resposta, linha_respostas};
use eavely_common::win::sid_atual;
use serde_json::{Map, Value, json};

/// `{texto: 1º rótulo}` (ou `[1º rótulo]` em múltipla) para cada questão.
fn primeiras_opcoes(entrada: &Value) -> Map<String, Value> {
    let mut m = Map::new();
    for q in entrada["questions"].as_array().into_iter().flatten() {
        let (Some(t), Some(r)) = (q["question"].as_str(), q["options"][0]["label"].as_str()) else { continue };
        m.insert(t.into(), if q["multiSelect"] == true { json!([r]) } else { json!(r) });
    }
    m
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opcao = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let canal = Canal::de(&opcao("--canal").unwrap_or_else(|| "stable".into())).expect("canal: stable ou dev");
    let modo = opcao("--modo").unwrap_or_else(|| "deny".into());
    // Só deny ou none.
    let decisao = match modo.as_str() {
        "deny" | "mudo" => Some(Decisao::Deny),
        "none" => None,
        _ => panic!("modo: deny, none ou mudo"),
    };
    let max: u32 = opcao("--max").and_then(|v| v.parse().ok()).unwrap_or(1100);
    let mudo_ms: u64 = opcao("--mudo-ms").and_then(|v| v.parse().ok()).unwrap_or(5000);
    let mut log = opcao("--log").map(|p| std::fs::File::create(p).expect("log"));

    let caminho = canal.nome_pipe(&sid_atual().expect("SID"));
    // --instancias > 1 só para provar que é o FIRST_PIPE_INSTANCE (e não o limite) que barra o 2º dono.
    let instancias: u32 = opcao("--instancias").and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut srv = match Servidor::criar(&caminho, instancias) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("servidor-teste: não criou {caminho}: {e}");
            std::process::exit(3);
        }
    };
    println!("pronto {caminho} modo={modo}");
    let _ = std::io::stdout().flush();

    for _ in 0..max {
        let Ok(pipe) = srv.aceitar() else { break };
        if let Some(linha) = ler_linha(pipe) {
            if let Some(l) = log.as_mut() {
                let _ = writeln!(l, "{linha}");
            }
            let v: Value = serde_json::from_str(&linha).unwrap_or_default();
            let id = v["id"].as_str().unwrap_or("");
            let pergunta_que_espera = v["kind"] == "pergunta" && v["event"] == "PermissionRequest";
            if v["kind"] == "pedido" || pergunta_que_espera {
                if modo == "mudo" {
                    std::thread::sleep(Duration::from_millis(mudo_ms));
                } else if pergunta_que_espera && decisao.is_some() {
                    // v1.1: responde a 1ª opção de cada questão (o teste confere o caminho, não a escolha).
                    let _ = pipe.write_all(linha_respostas(id, primeiras_opcoes(&v["tool_input"])).as_bytes());
                } else {
                    let _ = pipe.write_all(linha_resposta(id, decisao).as_bytes());
                }
            }
        }
        srv.desligar();
    }
}
