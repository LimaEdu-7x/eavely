//! Servidor real num pipe de teste. Os clientes usam o mesmo `conectar` do eavely-cli (mesmo exe = confiável).

use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use eavely_agents::{Prazos, Servidor};
use eavely_common::pipe::{conectar, ler_linha};
use eavely_common::protocolo::{Decisao as Dp, Resposta, ler_resposta};
use eavely_common::win::sid_atual;
use eavely_core::{Decisao, Efeito, Evento, TipoAviso};
use serde_json::{Value, json};
use tokio::sync::mpsc;

static N: AtomicU32 = AtomicU32::new(0);

fn caminho() -> String {
    format!(r"\\.\pipe\eavely-teste-agents-{}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), sid_atual().unwrap())
}

fn pedido(id: &str) -> String {
    format!("{}\n", json!({"v":1,"id":id,"kind":"pedido","agent":"claude-code","event":"PermissionRequest","cwd":"C:\\p","tool_name":"Bash","tool_input":{"command":"ls"},"origin":{}}))
}

/// Cliente bloqueante numa thread: manda a linha e lê a resposta (None = fechou sem nada).
fn cliente(c: &str, linha: String) -> tokio::task::JoinHandle<Option<Option<String>>> {
    let c = c.to_string();
    tokio::task::spawn_blocking(move || {
        let mut f = conectar(&c)?;
        f.write_all(linha.as_bytes()).ok()?;
        Some(ler_linha(&mut f))
    })
}

async fn proximo(rx: &mut mpsc::UnboundedReceiver<Evento>) -> Evento {
    tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.expect("evento").expect("canal")
}

#[tokio::test(flavor = "multi_thread")]
async fn pedido_vai_ao_nucleo_e_a_decisao_volta() {
    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let srv = Servidor::iniciar(&c, tx, Prazos::default()).unwrap();
    let cl = cliente(&c, pedido("a1"));
    let Evento::PedidoChegou(p) = proximo(&mut rx).await else { panic!() };
    assert_eq!(p.id, "a1");
    assert!(srv.responder(&Efeito::Responder { id: "a1".into(), decisao: Decisao::Negar }));
    let linha = cl.await.unwrap().expect("conectou").expect("resposta");
    assert_eq!(ler_resposta(&linha, "a1"), Some(Resposta::Decisao(Dp::Deny)));
    assert!(!srv.responder(&Efeito::Responder { id: "a1".into(), decisao: Decisao::Permitir }), "id já respondido");
}

#[tokio::test(flavor = "multi_thread")]
async fn segundo_dono_do_nome_falha() {
    let c = caminho();
    let (tx, _rx) = mpsc::unbounded_channel();
    let _a = Servidor::iniciar(&c, tx.clone(), Prazos::default()).unwrap();
    assert!(Servidor::iniciar(&c, tx, Prazos::default()).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn dez_agentes_ao_mesmo_tempo_e_nenhum_allow_sem_clique() {
    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let srv = Servidor::iniciar(&c, tx, Prazos::default()).unwrap();
    let t = Instant::now();
    let clientes: Vec<_> = (0..10).map(|i| cliente(&c, pedido(&format!("p{i}")))).collect();
    for _ in 0..10 {
        let Evento::PedidoChegou(p) = proximo(&mut rx).await else { panic!() };
        // O "núcleo" de teste só nega ou não decide: nunca permite.
        let decisao = if p.id.ends_with(['0', '2', '4', '6', '8']) { Decisao::Negar } else { Decisao::SemDecisao };
        assert!(srv.responder(&Efeito::Responder { id: p.id, decisao }));
    }
    let mut negados = 0;
    for (i, cl) in clientes.into_iter().enumerate() {
        let linha = cl.await.unwrap().unwrap_or_else(|| panic!("cliente {i} não conectou (ocupada?)")).expect("resposta");
        let r = ler_resposta(&linha, &format!("p{i}"));
        assert!(!matches!(r, Some(Resposta::Decisao(Dp::Allow | Dp::Always))), "allow sem clique: {linha}");
        negados += matches!(r, Some(Resposta::Decisao(Dp::Deny))) as u32;
    }
    assert_eq!(negados, 5);
    assert_eq!(srv.esperando(), 0);
    println!("10 agentes em {} ms", t.elapsed().as_millis());
}

#[tokio::test(flavor = "multi_thread")]
async fn agente_que_sai_some_da_ilha() {
    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let srv = Servidor::iniciar(&c, tx, Prazos::default()).unwrap();
    let c2 = c.clone();
    let cl = tokio::task::spawn_blocking(move || {
        let mut f = conectar(&c2).unwrap();
        f.write_all(pedido("x1").as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        // Fecha sem esperar (o usuário respondeu no terminal).
    });
    assert!(matches!(proximo(&mut rx).await, Evento::PedidoChegou(_)));
    cl.await.unwrap();
    assert_eq!(proximo(&mut rx).await, Evento::AgenteFoiEmbora { id: "x1".into() });
    assert_eq!(srv.esperando(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn pergunta_v11_respondida_e_pergunta_que_vence() {
    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let prazos = Prazos { pergunta: Duration::from_millis(300), ..Prazos::default() };
    let srv = Servidor::iniciar(&c, tx, prazos).unwrap();
    let pergunta = |id: &str| {
        format!(
            "{}\n",
            json!({"v":1,"id":id,"kind":"pergunta","agent":"claude-code","event":"PermissionRequest","tool_name":"AskUserQuestion",
                   "tool_input":{"questions":[{"question":"Qual?","options":[{"label":"A"},{"label":"B"}]}]},"origin":{}})
        )
    };
    // Respondida.
    let cl = cliente(&c, pergunta("q1"));
    let Evento::AvisoChegou(a) = proximo(&mut rx).await else { panic!() };
    assert!(matches!(a.tipo, TipoAviso::Pergunta { .. }));
    assert!(srv.responder(&Efeito::ResponderPergunta { id: "q1".into(), respostas: vec![vec!["B".into()]] }));
    let linha = cl.await.unwrap().unwrap().unwrap();
    let Some(Resposta::Respostas(m)) = ler_resposta(&linha, "q1") else { panic!("{linha}") };
    assert_eq!(Value::Object(m), json!({"Qual?": "B"}));
    // Ninguém responde: "none" no prazo, e a ilha tira a pergunta.
    let cl = cliente(&c, pergunta("q2"));
    assert!(matches!(proximo(&mut rx).await, Evento::AvisoChegou(_)));
    let linha = cl.await.unwrap().unwrap().unwrap();
    assert_eq!(ler_resposta(&linha, "q2"), None, "venceu: sem decisão");
    assert!(linha.contains(r#""decision":"none""#));
    assert_eq!(proximo(&mut rx).await, Evento::AgenteFoiEmbora { id: "q2".into() });
}

#[tokio::test(flavor = "multi_thread")]
async fn teammate_nao_aparece_e_maestro_aparece() {
    let pasta = std::env::temp_dir().join(format!("eavely-srv-maestri-{}", std::process::id()));
    std::fs::create_dir_all(pasta.join("workspaces/ws")).unwrap();
    let no = |id: &str, m: bool| json!({"content":{"terminal":{"_0":{"id":id,"isManager":m}}}});
    std::fs::write(pasta.join("workspaces/ws/workspace.json"), json!({"schemaVersion":2,"payload":{"nodes":[no("lider",true),no("membro",false)]}}).to_string()).unwrap();

    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let srv = Servidor::iniciar_com(&c, tx, Prazos::default(), Some(std::sync::Arc::new(eavely_agents::maestri::Maestri::novo(&pasta)))).unwrap();
    let de = |id: &str, t: &str| pedido(id).replace(r#""origin":{}"#, &format!(r#""origin":{{"workspace":"ws","terminal":"{t}"}}"#));
    // Teammate: "none" na hora, nada chega ao núcleo.
    let linha = cliente(&c, de("t1", "membro")).await.unwrap().unwrap().unwrap();
    assert!(linha.contains(r#""decision":"none""#), "{linha}");
    assert!(tokio::time::timeout(Duration::from_millis(200), rx.recv()).await.is_err(), "nenhum evento");
    // Maestro e terminal desconhecido: aparecem.
    for (id, t, maestro) in [("m1", "lider", Some(true)), ("n1", "novo", None)] {
        let cl = cliente(&c, de(id, t));
        let Evento::PedidoChegou(p) = proximo(&mut rx).await else { panic!() };
        assert_eq!((p.id.as_str(), p.origem.maestro), (id, maestro));
        assert_eq!(p.origem.maestro_desconhecido(), maestro.is_none(), "aviso discreto só no desconhecido");
        assert!(srv.responder(&Efeito::Responder { id: p.id, decisao: Decisao::Negar }));
        cl.await.unwrap().unwrap().unwrap();
    }
    let _ = std::fs::remove_dir_all(&pasta);
}

#[tokio::test(flavor = "multi_thread")]
async fn lixo_fecha_sem_resposta_e_sem_evento() {
    let c = caminho();
    let (tx, mut rx) = mpsc::unbounded_channel();
    let _srv = Servidor::iniciar(&c, tx, Prazos::default()).unwrap();
    let cl = cliente(&c, pedido("z").replace(r#""v":1"#, r#""v":2"#));
    assert_eq!(cl.await.unwrap(), Some(None), "fechou sem nada");
    assert!(tokio::time::timeout(Duration::from_millis(200), rx.recv()).await.is_err(), "nenhum evento");
    // Terminou: evento sem resposta.
    let t = format!("{}\n", json!({"v":1,"id":"t1","kind":"terminou","agent":"claude-code","event":"Stop","origin":{}}));
    let cl = cliente(&c, t);
    assert!(matches!(proximo(&mut rx).await, Evento::AvisoChegou(_)));
    assert_eq!(cl.await.unwrap(), Some(None));
    // task add: aviso de tarefa com o texto e se já existia.
    let cl = cliente(&c, eavely_common::protocolo::linha_tarefa("k1", json!({}), "Ler o PR", true));
    let Evento::AvisoChegou(a) = proximo(&mut rx).await else { panic!() };
    assert_eq!((a.tipo, a.texto.as_deref()), (TipoAviso::Tarefa { duplicada: true }, Some("Ler o PR")));
    assert_eq!(cl.await.unwrap(), Some(None));
}
