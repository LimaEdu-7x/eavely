//! eavely-cli hook de ponta a ponta contra o servidor-teste (mesma pasta = servidor confiável).
//! Canal dev; tudo num teste só, em série (os casos dividem o nome do pipe).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const PEDIDO: &str = r#"{"hook_event_name":"PermissionRequest","session_id":"t","cwd":"C:\\x","tool_name":"Bash","tool_input":{"command":"git status"}}"#;
const PERGUNTA: &str = r#"{"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion","tool_input":{"questions":[{"question":"Qual?","options":[{"label":"A"},{"label":"B"}]}]}}"#;
const STOP: &str = r#"{"hook_event_name":"Stop","session_id":"t","cwd":"C:\\x"}"#;

/// Pipes só deste teste (`eavely-teste-hook-<pid>-<canal>-<SID>`): não brigam com uma ilha dev/stable aberta.
fn marca() -> String {
    format!("hook-{}", std::process::id())
}

struct Saida {
    codigo: i32,
    stdout: String,
    ms: u128,
}

fn cli(entrada: &str, args: &[&str]) -> Saida {
    let t = Instant::now();
    let mut p = Command::new(env!("CARGO_BIN_EXE_eavely-cli"))
        .args(args)
        .env("EAVELY_PIPE_TESTE", marca())
        .env_remove("EAVELY_CANAL")
        .env("MAESTRI_WORKSPACE_ID", "ws-teste")
        .env_remove("MAESTRI_TERMINAL_ID") // o terminal do agente que roda o teste tem um de verdade
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(entrada.as_bytes()).unwrap();
    let o = p.wait_with_output().unwrap();
    Saida { codigo: o.status.code().unwrap_or(-1), stdout: String::from_utf8_lossy(&o.stdout).trim().to_string(), ms: t.elapsed().as_millis() }
}

/// Sobe o servidor-teste e espera o "pronto". Morre ao cair.
struct Srv(Child);
impl Srv {
    fn subir(args: &[&str]) -> Srv {
        let mut c = Command::new(env!("CARGO_BIN_EXE_servidor-teste"))
            .args(args)
            .env("EAVELY_PIPE_TESTE", marca())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut l = String::new();
        BufReader::new(c.stdout.as_mut().unwrap()).read_line(&mut l).unwrap();
        assert!(l.starts_with("pronto"), "servidor não subiu: {l:?}");
        Srv(c)
    }
}
impl Drop for Srv {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// `task add`. Roda dentro do teste do hook porque divide o pipe dev.
fn task_add_com_ilha_fechada_e_aberta() {
    let pasta = std::env::temp_dir().join(format!("eavely-task-teste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    let banco = pasta.join("tarefas.db");
    let b = banco.to_str().unwrap();
    let add = |args: &[&str]| cli("", &[&["task", "add", "--canal", "dev", "--banco", b], args].concat());

    // Ilha fechada: grava direto, sai rápido.
    let s = add(&["Revisar", "o", "PR"]);
    assert_eq!((s.codigo, s.stdout.as_str()), (0, "ok: tarefa 1 gravada"));
    assert!(s.ms < 3000, "levou {} ms", s.ms);
    assert_eq!(add(&["revisar o pr"]).stdout, "ok: já existe (tarefa 1)");
    assert_eq!(add(&[]).codigo, 1, "texto vazio");
    assert_eq!(add(&["--proposed", "Escrever testes"]).stdout, "ok: tarefa 2 gravada como proposta");
    assert_eq!(cli("", &["task", "add", "--canal", "beta", "x"]).codigo, 2);

    // Ilha aberta: recebe o aviso "tarefa".
    {
        let log = pasta.join("recebido.log");
        let _srv = Srv::subir(&["--canal", "dev", "--modo", "deny", "--max", "10", "--log", log.to_str().unwrap()]);
        assert_eq!(add(&["Com a ilha aberta"]).codigo, 0);
        std::thread::sleep(Duration::from_millis(200));
        let recebido = std::fs::read_to_string(&log).unwrap();
        assert!(recebido.contains(r#""kind":"tarefa""#), "{recebido}");
        // Duplicata também avisa (a ilha mostra "Já existe: X"), marcada como duplicada.
        add(&["com a ilha aberta"]);
        std::thread::sleep(Duration::from_millis(200));
        let recebido = std::fs::read_to_string(&log).unwrap();
        assert_eq!(recebido.matches(r#""kind":"tarefa""#).count(), 2, "{recebido}");
        assert!(recebido.contains(r#""duplicate":true"#) && recebido.contains(r#""message":"com a ilha aberta""#), "{recebido}");
    }

    // Vários processos gravando juntos (ilha e CLI usam o mesmo arquivo em WAL).
    let filhos: Vec<_> = (0..8)
        .map(|i| {
            Command::new(env!("CARGO_BIN_EXE_eavely-cli"))
                .args(["task", "add", "--canal", "dev", "--banco", b, &format!("paralela {i}")])
                .env("EAVELY_PIPE_TESTE", marca())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for f in filhos {
        let o = f.wait_with_output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    }
    let b = eavely_tasks::Banco::abrir(&banco).unwrap();
    assert_eq!(b.abertas().unwrap().len(), 10, "Revisar + ilha aberta + 8 paralelas");
    assert_eq!(b.propostas(i64::MIN).unwrap().len(), 1);
    drop(b);

    // Conversa MCP no formato do Claude Code (initialize, initialized, tools/list, tools/call x2).
    let conversa = [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{"roots":{}},"clientInfo":{"name":"claude-code","version":"2.0.0"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"task_add","arguments":{"text":"Atualizar o README"}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"task_add","arguments":{"text":"atualizar o readme"}}}"#,
    ]
    .join("\n");
    let s = cli(&(conversa + "\n"), &["mcp", "--canal", "dev", "--banco", banco.to_str().unwrap()]);
    assert_eq!(s.codigo, 0);
    let r: Vec<serde_json::Value> = s.stdout.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(r.len(), 4, "notificação não tem resposta: {}", s.stdout);
    assert_eq!(r[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r[1]["result"]["tools"][0]["name"], "task_add");
    assert_eq!(r[2]["result"]["content"][0]["text"], "ok: tarefa 12 gravada como proposta");
    assert_eq!(r[3]["result"]["content"][0]["text"], "ok: já existe (tarefa 12)");
    // Pelo MCP a IA só propõe: nenhuma tarefa aberta nova.
    let b = eavely_tasks::Banco::abrir(&banco).unwrap();
    assert_eq!((b.abertas().unwrap().len(), b.propostas(i64::MIN).unwrap().len()), (10, 2));
    drop(b);
    let _ = std::fs::remove_dir_all(&pasta);
}

#[test]
fn hook_de_ponta_a_ponta() {
    // Erro de uso: código 2. No modo hook: sempre 0.
    assert_eq!(cli("", &[]).codigo, 2);

    // Canal inválido: sem decisão.
    let s = cli(PEDIDO, &["hook", "--canal", "beta"]);
    assert_eq!((s.codigo, s.stdout.as_str()), (0, ""));

    // Sem ilha: sai rápido, em silêncio.
    let s = cli(PEDIDO, &["hook", "--canal", "dev"]);
    assert_eq!((s.codigo, s.stdout.as_str()), (0, ""));
    assert!(s.ms < 1000, "sem ilha levou {} ms", s.ms); // folga de debug; a meta de 200 ms é medida no bench (release)

    // Lixo no stdin: silêncio.
    assert_eq!(cli("nao e json", &["hook", "--canal", "dev"]).stdout, "");

    {
        let log = std::env::temp_dir().join(format!("eavely-hook-teste-{}.log", std::process::id()));
        let _srv = Srv::subir(&["--canal", "dev", "--modo", "deny", "--max", "10", "--log", log.to_str().unwrap()]);
        // Ilha nega: deny no stdout.
        let s = cli(PEDIDO, &["hook", "--canal", "dev"]);
        assert_eq!(s.codigo, 0);
        assert!(s.stdout.contains(r#""behavior":"deny""#), "{}", s.stdout);
        // v1.1: pergunta respondida na ilha volta como allow + updatedInput.answers.
        let s = cli(PERGUNTA, &["hook", "--canal", "dev"]);
        assert!(s.stdout.contains(r#""answers":{"Qual?":"A"}"#) && s.stdout.contains(r#""behavior":"allow""#), "{}", s.stdout);
        // Outro canal não ouve.
        assert_eq!(cli(PEDIDO, &["hook", "--canal", "stable"]).stdout, "");
        // Terminou chega e não espera resposta.
        let s = cli(STOP, &["hook", "--canal", "dev"]);
        assert_eq!(s.stdout, "");
        std::thread::sleep(Duration::from_millis(200));
        let recebido = std::fs::read_to_string(&log).unwrap();
        assert!(recebido.contains(r#""kind":"terminou""#), "{recebido}");
        // Origem do Maestri vai junto, e só os campos conhecidos.
        assert!(recebido.contains(r#""workspace":"ws-teste""#) && recebido.contains(r#""terminal":"""#), "{recebido}");
        let _ = std::fs::remove_file(&log);
    }
    {
        // Ilha responde "none": silêncio.
        let _srv = Srv::subir(&["--canal", "dev", "--modo", "none", "--max", "5"]);
        assert_eq!(cli(PEDIDO, &["hook", "--canal", "dev"]).stdout, "");
        assert_eq!(cli(PERGUNTA, &["hook", "--canal", "dev"]).stdout, "", "pergunta sem resposta: terminal assume");
    }
    task_add_com_ilha_fechada_e_aberta();
    {
        // Ilha travada: sai no timeout, em silêncio.
        let _srv = Srv::subir(&["--canal", "dev", "--modo", "mudo", "--mudo-ms", "10000", "--max", "5"]);
        let s = cli(PEDIDO, &["hook", "--canal", "dev", "--timeout-ms", "500"]);
        assert_eq!((s.codigo, s.stdout.as_str()), (0, ""));
        assert!((450..3000).contains(&s.ms), "timeout de 500 ms levou {} ms", s.ms);
    }
}
