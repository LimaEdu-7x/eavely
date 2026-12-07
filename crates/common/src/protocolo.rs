//! Protocolo v1 do relay hook → ilha (lógica pura, sem Win32).
//!
//! Adaptado de coucou-hook (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou,
//! windows/hook/src/main.rs do commit 202082ee).
//! Regras: nunca travar o agente; só o pedido de permissão espera resposta;
//! nada é permitido sem uma decisão que um humano clicou.

use serde_json::{Map, Value, json};

pub const VERSAO: u64 = 1;
/// Texto vindo de IA não é confiável: só é mostrado, e cortado.
pub const MAX_CAMPO: usize = 2_000;
/// Uma mensagem por conexão, uma linha, no máximo 64 KiB.
pub const MAX_LINHA: usize = 64 * 1024;

/// Tipo de mensagem. Esperam resposta: `Pedido` e a `Pergunta` que vem pelo PermissionRequest (v1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Pedido,
    Terminou,
    Aviso,
    /// `espera`: v1.1 (PermissionRequest de AskUserQuestion, respondida na ilha). `false`: v1 (PreToolUse, só aviso).
    Pergunta { espera: bool },
    /// `eavely-cli task add` gravou no banco: a ilha relê as tarefas. Não espera resposta.
    Tarefa,
}

impl Tipo {
    pub fn nome(self) -> &'static str {
        match self {
            Tipo::Pedido => "pedido",
            Tipo::Terminou => "terminou",
            Tipo::Aviso => "aviso",
            Tipo::Pergunta { .. } => "pergunta",
            Tipo::Tarefa => "tarefa",
        }
    }
    /// Pelo `kind` e pelo `event` da mensagem (a pergunta só espera se veio do PermissionRequest).
    pub fn de(kind: &str, evento: &str) -> Option<Tipo> {
        match kind {
            "pedido" => Some(Tipo::Pedido),
            "terminou" => Some(Tipo::Terminou),
            "aviso" => Some(Tipo::Aviso),
            "pergunta" => Some(Tipo::Pergunta { espera: evento == "PermissionRequest" }),
            "tarefa" => Some(Tipo::Tarefa),
            _ => None,
        }
    }
    pub fn espera(self) -> bool {
        matches!(self, Tipo::Pedido | Tipo::Pergunta { espera: true })
    }
}

/// Evento do Claude Code → tipo. Outros eventos não vão para a ilha.
pub fn tipo_do_evento(evento: &str, ferramenta: Option<&str>) -> Option<Tipo> {
    match (evento, ferramenta) {
        // v1.1: a pergunta pede permissão para a ferramenta AskUserQuestion; a ilha responde com `answers`.
        ("PermissionRequest", Some("AskUserQuestion")) => Some(Tipo::Pergunta { espera: true }),
        ("PermissionRequest", _) => Some(Tipo::Pedido),
        ("Stop" | "SubagentStop", _) => Some(Tipo::Terminou),
        ("Notification", _) => Some(Tipo::Aviso),
        // v1: aviso de pergunta, sem resposta (hooks antigos que ainda mandam PreToolUse).
        ("PreToolUse", Some("AskUserQuestion")) => Some(Tipo::Pergunta { espera: false }),
        _ => None,
    }
}

/// Corta por caractere (nunca no meio de um UTF-8), com "…" no fim.
pub fn cortar(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn cortar_tudo(v: &mut Value) {
    match v {
        Value::String(s) => *s = cortar(s, MAX_CAMPO),
        Value::Array(a) => a.iter_mut().for_each(cortar_tudo),
        Value::Object(o) => o.values_mut().for_each(cortar_tudo),
        _ => {}
    }
}

/// De onde veio o hook: variáveis do Maestri no terminal do agente, vazias fora dele, e a janela do
/// terminal (HWND em texto, [`crate::terminal::janela_do_terminal`]) para a ilha trazer para frente.
pub fn origem(workspace: Option<String>, terminal: Option<String>, janela: Option<isize>) -> Value {
    let mut o = json!({"workspace": workspace.unwrap_or_default(), "terminal": terminal.unwrap_or_default()});
    if let Some(j) = janela {
        o["janela"] = json!(j.to_string());
    }
    o
}

/// Entrada do hook (stdin) → linha JSON v1 para o pipe. None se não é JSON ou o evento não interessa.
pub fn montar(bruto: &[u8], id: &str, agente: &str, origem: Value) -> Option<(String, Tipo)> {
    let bruto = bruto.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bruto);
    let entrada: Value = serde_json::from_slice(bruto).ok()?;
    let entrada = entrada.as_object()?;
    let evento = entrada.get("hook_event_name")?.as_str()?;
    let tipo = tipo_do_evento(evento, entrada.get("tool_name").and_then(Value::as_str))?;
    let mut m = Map::new();
    m.insert("v".into(), json!(VERSAO));
    m.insert("id".into(), json!(id));
    m.insert("kind".into(), json!(tipo.nome()));
    m.insert("agent".into(), json!(agente));
    m.insert("event".into(), json!(evento));
    // Só campos conhecidos: transcript_path, tool_response etc. nunca saem do agente.
    for k in ["session_id", "cwd", "tool_name", "tool_input", "message", "notification_type"] {
        if let Some(v) = entrada.get(k) {
            m.insert(k.into(), v.clone());
        }
    }
    m.insert("origin".into(), origem);
    let mut v = Value::Object(m);
    cortar_tudo(&mut v);
    Some((format!("{v}\n"), tipo))
}

/// Decisão que viaja no pipe. `None` não existe aqui: "sem decisão" é a ausência de resposta válida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decisao {
    Allow,
    Deny,
    Always,
}

/// O que a ilha respondeu, já validado no formato. "Sem decisão" é a ausência de `Resposta`.
#[derive(Debug, Clone, PartialEq)]
pub enum Resposta {
    Decisao(Decisao),
    /// v1.1: respostas de uma pergunta, `{texto da questão: rótulo}` ou `{texto: [rótulos]}` (múltipla).
    Respostas(Map<String, Value>),
}

/// Linha que a ilha manda de volta. `None` = `"none"` (sem decisão, o terminal assume).
pub fn linha_resposta(id: &str, decisao: Option<Decisao>) -> String {
    let d = match decisao {
        Some(Decisao::Allow) => "allow",
        Some(Decisao::Deny) => "deny",
        Some(Decisao::Always) => "always",
        None => "none",
    };
    format!("{}\n", json!({"v": VERSAO, "id": id, "decision": d}))
}

/// Aviso de `task add`/MCP para a ilha (a tarefa já está no banco): o texto e se ela já existia.
pub fn linha_tarefa(id: &str, origem: Value, texto: &str, duplicada: bool) -> String {
    let m = json!({"v": VERSAO, "id": id, "kind": "tarefa", "agent": "eavely-cli", "event": "task_add", "origin": origem,
                   "message": cortar(texto, MAX_CAMPO), "duplicate": duplicada});
    format!("{m}\n")
}

/// v1.1: linha com as respostas de uma pergunta.
pub fn linha_respostas(id: &str, answers: Map<String, Value>) -> String {
    format!("{}\n", json!({"v": VERSAO, "id": id, "decision": "answer", "answers": answers}))
}

/// Resposta da ilha. Qualquer coisa fora do formato exato = sem decisão.
pub fn ler_resposta(linha: &str, id: &str) -> Option<Resposta> {
    let v: Value = serde_json::from_str(linha.trim()).ok()?;
    if v.get("v")?.as_u64()? != VERSAO || v.get("id")?.as_str()? != id {
        return None;
    }
    match v.get("decision")?.as_str()? {
        "allow" => Some(Resposta::Decisao(Decisao::Allow)),
        "deny" => Some(Resposta::Decisao(Decisao::Deny)),
        "always" => Some(Resposta::Decisao(Decisao::Always)),
        "answer" => Some(Resposta::Respostas(v.get("answers")?.as_object()?.clone())),
        _ => None,
    }
}

/// As respostas casam exatamente com as questões que o Claude Code fez: uma por questão, pela chave do
/// texto; escolha única = um rótulo das opções (string); múltipla = lista não vazia de rótulos distintos.
/// Texto livre ("Outro") não passa: a pergunta volta para o terminal.
/// Mesma regra do Coucou (MIT, Copyright (c) 2026 Louis Raillé): windows/hook/src/reply.rs, `answers_fit`.
pub fn respostas_casam(entrada: &Value, answers: &Map<String, Value>) -> bool {
    let Some(itens) = entrada.get("questions").and_then(Value::as_array) else { return false };
    if itens.is_empty() || itens.len() != answers.len() {
        return false;
    }
    itens.iter().all(|item| {
        let Some(texto) = item.get("question").and_then(Value::as_str) else { return false };
        let rotulos: Vec<&str> = item
            .get("options")
            .and_then(Value::as_array)
            .map(|o| o.iter().filter_map(|o| o.get("label").and_then(Value::as_str)).collect())
            .unwrap_or_default();
        let multipla = item.get("multiSelect").and_then(Value::as_bool).unwrap_or(false);
        match answers.get(texto) {
            Some(Value::String(r)) if !multipla => rotulos.contains(&r.as_str()),
            Some(Value::Array(rs)) if multipla => {
                let rs: Vec<&str> = rs.iter().filter_map(Value::as_str).collect();
                let mut unicos = rs.clone();
                unicos.sort_unstable();
                unicos.dedup();
                !rs.is_empty() && unicos.len() == rs.len() && rs.iter().all(|r| rotulos.contains(r))
            }
            _ => false,
        }
    })
}

/// O que o Claude Code lê no stdout. Só sai algo com decisão explícita no tipo certo; o resto é silêncio
/// (o terminal do agente pergunta como se o Eavely não existisse).
/// `entrada`: o `tool_input` original (do stdin), para a pergunta v1.1.
pub fn saida_claude(tipo: Tipo, resposta: Option<Resposta>, entrada: Option<&Value>) -> Option<String> {
    let decisao = match (tipo, resposta?) {
        (Tipo::Pedido, Resposta::Decisao(d)) => match d {
            // "always": a ilha grava a regra (ferramenta + projeto); para o agente é um allow.
            Decisao::Allow | Decisao::Always => json!({"behavior": "allow"}),
            Decisao::Deny => json!({"behavior": "deny", "message": "Negado pelo Eavely"}),
        },
        // A pergunta só aceita respostas que casam; a entrada volta igual, mais `answers`.
        (Tipo::Pergunta { espera: true }, Resposta::Respostas(a)) => {
            let entrada = entrada?;
            if !respostas_casam(entrada, &a) {
                return None;
            }
            let mut e = entrada.as_object()?.clone();
            e.insert("answers".into(), Value::Object(a));
            json!({"behavior": "allow", "updatedInput": e})
        }
        _ => return None,
    };
    Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decisao}}).to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    const PEDIDO: &[u8] = br#"{"hook_event_name":"PermissionRequest","session_id":"s","tool_name":"Bash","tool_input":{"command":"ls"},"transcript_path":"x","tool_response":"y"}"#;

    fn d(x: Decisao) -> Option<Resposta> {
        Some(Resposta::Decisao(x))
    }

    #[test]
    fn nada_e_permitido_sem_decisao() {
        assert!(saida_claude(Tipo::Pedido, None, None).is_none());
        for t in [Tipo::Terminou, Tipo::Aviso, Tipo::Pergunta { espera: false }, Tipo::Pergunta { espera: true }] {
            assert!(saida_claude(t, d(Decisao::Allow), None).is_none(), "{t:?}");
        }
        assert!(saida_claude(Tipo::Pedido, d(Decisao::Deny), None).unwrap().contains(r#""behavior":"deny""#));
        assert!(saida_claude(Tipo::Pedido, d(Decisao::Always), None).unwrap().contains(r#""behavior":"allow""#));
        // Respostas num pedido comum não permitem nada.
        assert!(saida_claude(Tipo::Pedido, Some(Resposta::Respostas(Map::new())), None).is_none());
    }

    fn pergunta() -> Value {
        json!({"questions": [
            {"question": "Qual?", "options": [{"label": "A"}, {"label": "B"}]},
            {"question": "Extras?", "multiSelect": true, "options": [{"label": "Testes"}, {"label": "Docs"}]}
        ]})
    }
    fn respostas(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn pergunta_v11_espera_e_volta_com_answers() {
        let entrada = format!(r#"{{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{}}}"#, pergunta());
        let (_, tipo) = montar(entrada.as_bytes(), "q1", "claude-code", json!({})).unwrap();
        assert_eq!(tipo, Tipo::Pergunta { espera: true });
        assert!(tipo.espera());
        let a = respostas(json!({"Qual?": "B", "Extras?": ["Testes", "Docs"]}));
        let linha = linha_respostas("q1", a.clone());
        let r = ler_resposta(&linha, "q1");
        assert_eq!(r, Some(Resposta::Respostas(a)));
        let saida: Value = serde_json::from_str(&saida_claude(tipo, r, Some(&pergunta())).unwrap()).unwrap();
        let dec = &saida["hookSpecificOutput"]["decision"];
        assert_eq!(dec["behavior"], "allow");
        assert_eq!(dec["updatedInput"]["questions"], pergunta()["questions"]);
        assert_eq!(dec["updatedInput"]["answers"]["Qual?"], "B");
        // v1: pergunta pelo PreToolUse continua aviso, sem esperar.
        let v1 = br#"{"hook_event_name":"PreToolUse","tool_name":"AskUserQuestion","tool_input":{}}"#;
        assert_eq!(montar(v1, "q2", "x", json!({})).unwrap().1, Tipo::Pergunta { espera: false });
        assert_eq!(Tipo::de("pergunta", "PreToolUse"), Some(Tipo::Pergunta { espera: false }));
        assert_eq!(Tipo::de("pergunta", "PermissionRequest"), Some(Tipo::Pergunta { espera: true }));
    }

    #[test]
    fn respostas_tem_que_casar_com_as_questoes() {
        let p = pergunta();
        let ok = |v: Value| respostas_casam(&p, &respostas(v));
        assert!(ok(json!({"Qual?": "A", "Extras?": ["Docs"]})));
        assert!(!ok(json!({"Qual?": "C", "Extras?": ["Docs"]})), "rótulo que não existe");
        assert!(!ok(json!({"Qual?": "texto livre", "Extras?": ["Docs"]})), "Outro não passa");
        assert!(!ok(json!({"Qual?": "A"})), "faltou questão");
        assert!(!ok(json!({"Qual?": "A", "Extras?": ["Docs"], "Mais?": "x"})), "sobrou");
        assert!(!ok(json!({"Qual?": ["A"], "Extras?": ["Docs"]})), "lista em escolha única");
        assert!(!ok(json!({"Qual?": "A", "Extras?": "Docs"})), "string em múltipla");
        assert!(!ok(json!({"Qual?": "A", "Extras?": []})), "múltipla vazia");
        assert!(!ok(json!({"Qual?": "A", "Extras?": ["Docs", "Docs"]})), "repetida");
        // Sem as questões originais, nada passa.
        let r = Some(Resposta::Respostas(respostas(json!({"Qual?": "A", "Extras?": ["Docs"]}))));
        assert!(saida_claude(Tipo::Pergunta { espera: true }, r, None).is_none());
    }

    #[test]
    fn resposta_fora_do_formato_e_sem_decisao() {
        let ok = r#"{"v":1,"id":"a1","decision":"deny"}"#;
        assert_eq!(ler_resposta(ok, "a1"), d(Decisao::Deny));
        for ruim in [
            r#"{"v":1,"id":"OUTRO","decision":"allow"}"#, // id de outro pedido
            r#"{"v":2,"id":"a1","decision":"allow"}"#,     // versão desconhecida
            r#"{"v":1,"id":"a1","decision":"none"}"#,
            r#"{"v":1,"id":"a1","decision":"ALLOW"}"#,
            r#"{"v":1,"id":"a1"}"#,
            r#"{"v":1,"id":"a1","decision":"answer"}"#,              // answer sem answers
            r#"{"v":1,"id":"a1","decision":"answer","answers":[1]}"#, // answers que não é objeto
            "allow",
            "",
        ] {
            assert_eq!(ler_resposta(ruim, "a1"), None, "{ruim}");
        }
    }

    #[test]
    fn resposta_da_ilha_ida_e_volta() {
        for x in [Some(Decisao::Allow), Some(Decisao::Deny), Some(Decisao::Always), None] {
            let l = linha_resposta("a1", x);
            assert!(l.ends_with('\n') && l.matches('\n').count() == 1);
            assert_eq!(ler_resposta(&l, "a1"), x.map(Resposta::Decisao));
        }
    }

    #[test]
    fn montar_filtra_campos_e_aguenta_lixo() {
        let o = origem(Some("ws".into()), None, Some(788064));
        let (linha, tipo) = montar(PEDIDO, "a1", "claude-code", o).unwrap();
        assert_eq!(tipo, Tipo::Pedido);
        assert!(linha.ends_with('\n') && linha.matches('\n').count() == 1);
        let v: Value = serde_json::from_str(&linha).unwrap();
        assert_eq!((v["v"].as_u64(), v["id"].as_str(), v["kind"].as_str()), (Some(1), Some("a1"), Some("pedido")));
        assert_eq!((v["origin"]["workspace"].as_str(), v["origin"]["terminal"].as_str()), (Some("ws"), Some("")));
        assert_eq!(v["origin"]["janela"].as_str(), Some("788064"));
        assert!(v.get("transcript_path").is_none() && v.get("tool_response").is_none());
        assert!(montar(b"nao e json", "a1", "x", json!({})).is_none());
        assert!(montar(br#"{"hook_event_name":"SessionStart"}"#, "a1", "x", json!({})).is_none());
        let bom = [&[0xEF, 0xBB, 0xBF][..], PEDIDO].concat();
        assert!(montar(&bom, "a1", "x", json!({})).is_some());
    }

    #[test]
    fn texto_longo_e_cortado_em_todo_campo() {
        let longo = "x".repeat(MAX_CAMPO + 50);
        let entrada = format!(r#"{{"hook_event_name":"Notification","message":"{longo}","tool_input":{{"a":["{longo}"]}}}}"#);
        let (linha, _) = montar(entrada.as_bytes(), "a1", "x", json!({})).unwrap();
        let v: Value = serde_json::from_str(&linha).unwrap();
        assert_eq!(v["message"].as_str().unwrap().chars().count(), MAX_CAMPO);
        assert_eq!(v["tool_input"]["a"][0].as_str().unwrap().chars().count(), MAX_CAMPO);
    }

    #[test]
    fn corte_por_caractere() {
        assert_eq!(cortar("ação", 10), "ação");
        assert_eq!(cortar(&"é".repeat(100), 32).chars().count(), 32);
    }

    #[test]
    fn tipo_pelo_nome() {
        assert_eq!(Tipo::de("pedido", "PermissionRequest"), Some(Tipo::Pedido));
        assert_eq!(Tipo::de("PEDIDO", "PermissionRequest"), None);
    }
}
