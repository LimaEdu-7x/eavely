//! Protocolo ↔ núcleo, sem pipe (puro). Uma linha v1/v1.1 vira um `Evento` do núcleo; um `Efeito`
//! do núcleo vira a linha de resposta. Nada aqui inventa decisão: "allow" só sai de `Decisao::Permitir`
//! ou `Sempre`, e essas só nascem de um clique no núcleo.

use eavely_common::protocolo::{self, Decisao as Dp, MAX_CAMPO, Tipo, cortar, linha_resposta, linha_respostas};
use eavely_core::{Aviso, Decisao, Efeito, Evento, Origem, Pedido, Questao, TipoAviso};
use serde_json::{Map, Value, json};

/// O que o servidor precisa guardar para responder depois.
#[derive(Debug, Clone, PartialEq)]
pub enum Espera {
    /// Pedido de permissão: responde allow/deny/always/none.
    Pedido,
    /// Pergunta v1.1: (texto, múltipla) de cada questão, na ordem, para montar `answers`.
    Pergunta(Vec<(String, bool)>),
}

#[derive(Debug, PartialEq)]
pub enum Traducao {
    /// Só avisar o núcleo; o cliente não espera resposta.
    Aviso(Evento),
    /// Avisar o núcleo e esperar o efeito para responder ao cliente.
    Esperar(Evento, Espera),
    /// Mensagem válida que a ilha não consegue mostrar: responde "none" já (o terminal assume).
    SemDecisao,
}

/// Linha recebida → tradução. `None` = fora do protocolo (versão, campos): fecha sem responder.
pub fn de_linha(linha: &str) -> Option<(String, Traducao)> {
    let v: Value = serde_json::from_str(linha).ok()?;
    if v.get("v")?.as_u64()? != protocolo::VERSAO {
        return None;
    }
    let id = v.get("id")?.as_str().filter(|s| !s.is_empty() && s.len() <= 64)?.to_string();
    let evento = v.get("event")?.as_str()?;
    let tipo = Tipo::de(v.get("kind")?.as_str()?, evento)?;
    let agente = texto(&v, "agent")?;
    let cwd = texto(&v, "cwd");
    let origem = Origem { workspace: texto(&v["origin"], "workspace"), terminal: texto(&v["origin"], "terminal"),
        janela: v["origin"]["janela"].as_str().and_then(|s| s.parse().ok()), ..Origem::default() };
    let ferramenta = texto(&v, "tool_name");
    let entrada = v.get("tool_input");
    let aviso = |tipo, texto| Evento::AvisoChegou(Aviso { id: id.clone(), tipo, agente: agente.clone(), texto, cwd: cwd.clone(), origem: origem.clone() });
    let t = match tipo {
        Tipo::Pedido => Traducao::Esperar(
            Evento::PedidoChegou(Pedido {
                id: id.clone(),
                agente: agente.clone(),
                ferramenta,
                entrada: entrada.map(resumo),
                cwd: cwd.clone(),
                origem: origem.clone(),
                chegou: 0,
                prazo: 0,
            }),
            Espera::Pedido,
        ),
        Tipo::Terminou => Traducao::Aviso(aviso(TipoAviso::Terminou, texto(&v, "message"))),
        Tipo::Aviso => Traducao::Aviso(aviso(TipoAviso::Aviso, texto(&v, "message"))),
        // v1: só mostra e aponta para o terminal (questões sem opções = texto livre no núcleo).
        Tipo::Pergunta { espera: false } => {
            let qs = entrada.and_then(questoes).unwrap_or_default().into_iter().map(|mut q| {
                q.opcoes.clear();
                q
            });
            Traducao::Aviso(aviso(TipoAviso::Pergunta { questoes: qs.collect() }, None))
        }
        // O runtime relê o banco ao ver este aviso.
        Tipo::Tarefa => Traducao::Aviso(aviso(TipoAviso::Tarefa { duplicada: v["duplicate"].as_bool().unwrap_or(false) }, texto(&v, "message"))),
        Tipo::Pergunta { espera: true } => match entrada.and_then(questoes) {
            Some(qs) => {
                let meta = qs.iter().map(|q| (q.texto.clone(), q.multipla)).collect();
                Traducao::Esperar(aviso(TipoAviso::Pergunta { questoes: qs }, None), Espera::Pergunta(meta))
            }
            None => Traducao::SemDecisao,
        },
    };
    Some((id, t))
}

fn texto(v: &Value, k: &str) -> Option<String> {
    v.get(k)?.as_str().filter(|s| !s.is_empty()).map(|s| cortar(s, MAX_CAMPO))
}

/// Resumo de uma linha para a ilha: o comando do Bash, o caminho de quem edita arquivo, ou o JSON compacto.
fn resumo(entrada: &Value) -> String {
    let s = ["command", "file_path", "url", "pattern"]
        .iter()
        .find_map(|k| entrada.get(*k).and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| entrada.to_string());
    cortar(&s, MAX_CAMPO)
}

/// `tool_input.questions` do AskUserQuestion → questões do núcleo. 1 a 4, cada uma com texto e opções;
/// senão `None` (a ilha não consegue responder). "Outro" não existe: o Claude Code só aceita rótulos.
fn questoes(entrada: &Value) -> Option<Vec<Questao>> {
    let itens = entrada.get("questions")?.as_array()?;
    if !(1..=eavely_core::MAX_QUESTOES).contains(&itens.len()) {
        return None;
    }
    itens
        .iter()
        .map(|q| {
            let texto = q.get("question")?.as_str()?.to_string();
            let opcoes: Vec<String> = q.get("options")?.as_array()?.iter().filter_map(|o| o.get("label")?.as_str().map(str::to_string)).collect();
            (!opcoes.is_empty()).then_some(Questao { texto, opcoes, multipla: q.get("multiSelect").and_then(Value::as_bool).unwrap_or(false), permite_outro: false })
        })
        .collect()
}

/// Efeito do núcleo → (id, linha de resposta), se for resposta a um cliente que espera do jeito certo.
pub fn resposta(efeito: &Efeito, espera: &Espera) -> Option<String> {
    match (efeito, espera) {
        (Efeito::Responder { id, decisao }, _) => {
            let d = match decisao {
                Decisao::Permitir => Some(Dp::Allow),
                Decisao::Negar => Some(Dp::Deny),
                Decisao::Sempre => Some(Dp::Always),
                Decisao::SemDecisao => None,
            };
            // Pergunta só aceita answers; qualquer decisão nela vira "none".
            Some(linha_resposta(id, if matches!(espera, Espera::Pedido) { d } else { None }))
        }
        (Efeito::ResponderPergunta { id, respostas }, Espera::Pergunta(meta)) => {
            if respostas.len() != meta.len() {
                return Some(linha_resposta(id, None));
            }
            let mut m = Map::new();
            for ((texto, multipla), r) in meta.iter().zip(respostas) {
                m.insert(texto.clone(), if *multipla { json!(r) } else { json!(r.first()?) });
            }
            Some(linha_respostas(id, m))
        }
        _ => None,
    }
}

/// Id do cliente que este efeito responde.
pub fn id_do_efeito(efeito: &Efeito) -> Option<&str> {
    match efeito {
        Efeito::Responder { id, .. } | Efeito::ResponderPergunta { id, .. } => Some(id),
        _ => None,
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use eavely_common::protocolo::{Resposta, ler_resposta};

    const PEDIDO: &str = r#"{"v":1,"id":"a1","kind":"pedido","agent":"claude-code","event":"PermissionRequest","cwd":"C:\\p","tool_name":"Bash","tool_input":{"command":"git push"},"origin":{"workspace":"w","terminal":""}}"#;
    const PERGUNTA: &str = r#"{"v":1,"id":"q1","kind":"pergunta","agent":"claude-code","event":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Qual?","options":[{"label":"A"},{"label":"B"}]},{"question":"Extras?","multiSelect":true,"options":[{"label":"X"},{"label":"Y"}]}]},"origin":{}}"#;

    #[test]
    fn janela_do_terminal_vem_no_origin() {
        let com = r#"{"v":1,"id":"j","kind":"terminou","agent":"claude-code","event":"Stop","origin":{"janela":"788064"}}"#;
        let Traducao::Aviso(Evento::AvisoChegou(a)) = de_linha(com).unwrap().1 else { panic!() };
        assert_eq!(a.origem.janela, Some(788064));
        for lixo in [r#"{"janela":"abc"}"#, r#"{"janela":5}"#, "{}"] {
            let l = com.replace(r#"{"janela":"788064"}"#, lixo);
            let Traducao::Aviso(Evento::AvisoChegou(a)) = de_linha(&l).unwrap().1 else { panic!() };
            assert_eq!(a.origem.janela, None, "{lixo}");
        }
    }

    #[test]
    fn pedido_vira_pedido_do_nucleo() {
        let (id, t) = de_linha(PEDIDO).unwrap();
        assert_eq!(id, "a1");
        let Traducao::Esperar(Evento::PedidoChegou(p), Espera::Pedido) = t else { panic!("{t:?}") };
        assert_eq!((p.ferramenta.as_deref(), p.entrada.as_deref(), p.cwd.as_deref()), (Some("Bash"), Some("git push"), Some(r"C:\p")));
        assert_eq!((p.origem.workspace.as_deref(), p.origem.terminal), (Some("w"), None));
    }

    #[test]
    fn so_clique_gera_allow() {
        let r = |d| ler_resposta(&resposta(&Efeito::Responder { id: "a1".into(), decisao: d }, &Espera::Pedido).unwrap(), "a1");
        assert_eq!(r(Decisao::Permitir), Some(Resposta::Decisao(Dp::Allow)));
        assert_eq!(r(Decisao::Sempre), Some(Resposta::Decisao(Dp::Always)));
        assert_eq!(r(Decisao::Negar), Some(Resposta::Decisao(Dp::Deny)));
        assert_eq!(r(Decisao::SemDecisao), None);
        // Efeitos que não são resposta não viram linha.
        assert_eq!(resposta(&Efeito::DestruirInterface, &Espera::Pedido), None);
        // Permitir numa pergunta não permite nada: vira "none".
        let l = resposta(&Efeito::Responder { id: "q1".into(), decisao: Decisao::Permitir }, &Espera::Pergunta(vec![])).unwrap();
        assert_eq!(ler_resposta(&l, "q1"), None);
    }

    #[test]
    fn pergunta_v11_ida_e_volta() {
        let (id, t) = de_linha(PERGUNTA).unwrap();
        let Traducao::Esperar(Evento::AvisoChegou(a), espera) = t else { panic!("{t:?}") };
        let TipoAviso::Pergunta { questoes } = &a.tipo else { panic!() };
        assert_eq!(questoes.len(), 2);
        assert!(questoes[1].multipla && !questoes[0].permite_outro);
        let ef = Efeito::ResponderPergunta { id: id.clone(), respostas: vec![vec!["B".into()], vec!["X".into(), "Y".into()]] };
        let l = resposta(&ef, &espera).unwrap();
        let Some(Resposta::Respostas(m)) = ler_resposta(&l, &id) else { panic!("{l}") };
        assert_eq!(Value::Object(m), json!({"Qual?": "B", "Extras?": ["X", "Y"]}));
        // Número errado de respostas: sem decisão.
        let ruim = Efeito::ResponderPergunta { id: id.clone(), respostas: vec![vec!["B".into()]] };
        assert_eq!(ler_resposta(&resposta(&ruim, &espera).unwrap(), &id), None);
    }

    #[test]
    fn pergunta_que_a_ilha_nao_mostra_e_sem_decisao() {
        let sem_opcoes = PERGUNTA.replace(r#"{"label":"A"},{"label":"B"}"#, "");
        assert_eq!(de_linha(&sem_opcoes).unwrap().1, Traducao::SemDecisao);
        let cinco = r#"{"v":1,"id":"q","kind":"pergunta","agent":"claude-code","event":"PermissionRequest","tool_input":{"questions":[{"question":"1","options":[{"label":"a"}]},{"question":"2","options":[{"label":"a"}]},{"question":"3","options":[{"label":"a"}]},{"question":"4","options":[{"label":"a"}]},{"question":"5","options":[{"label":"a"}]}]}}"#;
        assert_eq!(de_linha(cinco).unwrap().1, Traducao::SemDecisao);
        // v1 (PreToolUse): só aviso, questões sem opções.
        let v1 = PERGUNTA.replace("PermissionRequest", "PreToolUse");
        let Traducao::Aviso(Evento::AvisoChegou(a)) = de_linha(&v1).unwrap().1 else { panic!() };
        let TipoAviso::Pergunta { questoes } = a.tipo else { panic!() };
        assert!(questoes.iter().all(|q| q.opcoes.is_empty()));
    }

    #[test]
    fn fora_do_protocolo_fecha_sem_responder() {
        for ruim in [
            PEDIDO.replace(r#""v":1"#, r#""v":2"#),
            PEDIDO.replace(r#""id":"a1""#, r#""id":"""#),
            PEDIDO.replace(r#""kind":"pedido""#, r#""kind":"outro""#),
            PEDIDO.replace(r#""agent":"claude-code","#, ""),
            "lixo".into(),
        ] {
            assert!(de_linha(&ruim).is_none(), "{ruim}");
        }
    }

    #[test]
    fn terminou_e_aviso_nao_esperam() {
        let t = r#"{"v":1,"id":"t1","kind":"terminou","agent":"claude-code","event":"Stop","origin":{}}"#;
        assert!(matches!(de_linha(t).unwrap().1, Traducao::Aviso(Evento::AvisoChegou(Aviso { tipo: TipoAviso::Terminou, .. }))));
    }
}
