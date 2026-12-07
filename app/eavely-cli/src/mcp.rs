//! `eavely-cli mcp [--canal stable|dev] [--banco arquivo]`: servidor MCP mínimo por stdin/stdout.
//! JSON-RPC 2.0, uma mensagem por linha (transporte stdio do MCP). Só a ferramenta `task_add`, que PROPÕE
//! uma tarefa (caixa de propostas: sem duplicata, limite por dia, validade). Nada aqui permite ação nenhuma.
//! Feito à mão: uma ferramenta não justifica a crate `rmcp`.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use crate::Destino;

/// Versão do MCP usada se o cliente não mandar uma.
const VERSAO_MCP: &str = "2025-06-18";

pub fn rodar(destino: &Destino) -> i32 {
    let mut saida = std::io::stdout().lock();
    for linha in std::io::stdin().lock().lines() {
        let Ok(linha) = linha else { break };
        if linha.trim().is_empty() {
            continue;
        }
        if let Some(r) = responder(&linha, |texto| destino.gravar(texto, true)) {
            // Cliente foi embora: acaba.
            if writeln!(saida, "{r}").and_then(|_| saida.flush()).is_err() {
                break;
            }
        }
    }
    0
}

/// Uma mensagem → resposta (ou `None` para notificação). `gravar` recebe o texto e devolve (código, linha).
pub fn responder(linha: &str, gravar: impl FnOnce(&str) -> (i32, String)) -> Option<Value> {
    let Ok(m) = serde_json::from_str::<Value>(linha) else {
        return Some(erro(Value::Null, -32700, "JSON inválido"));
    };
    // Sem id = notificação (ex.: notifications/initialized): nunca responde.
    let id = m.get("id").filter(|i| i.is_string() || i.is_number())?.clone();
    let Some(metodo) = m.get("method").and_then(Value::as_str) else {
        return Some(erro(id, -32600, "pedido sem method"));
    };
    let p = &m["params"];
    let resultado = match metodo {
        "initialize" => json!({
            "protocolVersion": p["protocolVersion"].as_str().unwrap_or(VERSAO_MCP),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "eavely", "version": env!("CARGO_PKG_VERSION")},
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": [{
            "name": "task_add",
            "description": "Propõe uma tarefa ao usuário. Ela cai na caixa de propostas do Eavely e só vira tarefa se ele aceitar. Use para algo que o usuário precisa fazer depois, não para o seu próprio trabalho.",
            "inputSchema": {
                "type": "object",
                "properties": {"text": {"type": "string", "description": "A tarefa, curta, no idioma do usuário (até 500 caracteres)."}},
                "required": ["text"],
            },
        }]}),
        "tools/call" if p["name"] == "task_add" => {
            let Some(texto) = p["arguments"]["text"].as_str() else {
                return Some(erro(id, -32602, "task_add precisa de arguments.text (texto)"));
            };
            let (codigo, msg) = gravar(texto);
            json!({"content": [{"type": "text", "text": msg}], "isError": codigo != 0})
        }
        "tools/call" => return Some(erro(id, -32602, "ferramenta desconhecida")),
        _ => return Some(erro(id, -32601, "método desconhecido")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": resultado}))
}

fn erro(id: Value, codigo: i32, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": codigo, "message": msg}})
}

#[cfg(test)]
mod testes {
    use super::*;

    fn r(linha: &str) -> Option<Value> {
        responder(linha, |t| (0, format!("ok: {t}")))
    }

    #[test]
    fn conversa_basica() {
        let i = r(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"x","version":"1"}}}"#).unwrap();
        assert_eq!(i["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(i["result"]["capabilities"], json!({"tools": {}}));
        assert_eq!(r(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#), None);
        let l = r(r#"{"jsonrpc":"2.0","id":"a","method":"tools/list"}"#).unwrap();
        assert_eq!(l["id"], "a");
        assert_eq!(l["result"]["tools"][0]["name"], "task_add");
        let c = r(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"task_add","arguments":{"text":"Ler o PR"}}}"#).unwrap();
        assert_eq!(c["result"], json!({"content": [{"type": "text", "text": "ok: Ler o PR"}], "isError": false}));
    }

    #[test]
    fn erros_do_json_rpc() {
        assert_eq!(r("nao json").unwrap()["error"]["code"], -32700);
        assert_eq!(r(r#"{"jsonrpc":"2.0","id":3,"method":"x/y"}"#).unwrap()["error"]["code"], -32601);
        assert_eq!(r(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"rm"}}"#).unwrap()["error"]["code"], -32602);
        assert_eq!(r(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"task_add","arguments":{"text":5}}}"#).unwrap()["error"]["code"], -32602);
        // Recusa do banco vira isError (o agente lê a linha), não erro de protocolo.
        let c = responder(r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"task_add","arguments":{"text":"x"}}}"#, |_| (1, "recusada: limite".into())).unwrap();
        assert_eq!(c["result"]["isError"], true);
    }
}
