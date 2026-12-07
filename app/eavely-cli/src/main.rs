//! eavely-cli: hook (hoje), task add e mcp. Não puxa o Makepad.
//!
//! `eavely-cli hook [--canal stable|dev] [--timeout-ms N]`
//! Lê o evento do hook no stdin, manda à ilha pelo pipe e, só para pedido de permissão com decisão
//! explícita, escreve a resposta no stdout. No modo hook sai SEMPRE com 0: nunca quebra o agente.
//! Variáveis: EAVELY_CANAL (padrão stable), EAVELY_DECISAO_MS (padrão 110000).
//! Origem: MAESTRI_WORKSPACE_ID e MAESTRI_TERMINAL_ID do terminal do agente.
//! Créditos ao Coucou em crates/common/src/protocolo.rs.

use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eavely_common::Canal;
use eavely_common::pipe::{conectar, ler_linha, pai};
use eavely_common::protocolo::{ler_resposta, montar, origem, saida_claude};
use eavely_common::win::sid_atual;

/// Evento sem resposta (terminou, aviso, pergunta): tempo máximo para entregar.
const ORCAMENTO_AVISO: Duration = Duration::from_millis(500);
const DECISAO_PADRAO: Duration = Duration::from_secs(110);
const USO: &str = "uso: eavely-cli hook [--canal stable|dev] [--timeout-ms N]
     eavely-cli task add [--proposed] [--canal stable|dev] [--banco arquivo] <texto>
     eavely-cli mcp [--canal stable|dev] [--banco arquivo]";

mod mcp;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match (args.first().map(String::as_str), args.get(1).map(String::as_str)) {
        (Some("hook"), _) => hook(&args[1..]),
        (Some("task"), Some("add")) => std::process::exit(task_add(&args[2..])),
        (Some("mcp"), _) => std::process::exit(match Destino::de(&args[1..]) {
            Ok((d, _, resto)) if resto.is_empty() => mcp::rodar(&d),
            Ok(_) => {
                eprintln!("{USO}");
                2
            }
            Err(c) => c,
        }),
        _ => {
            eprintln!("{USO}");
            std::process::exit(2); // erro de uso; nunca no modo hook
        }
    }
}

fn hook(args: &[String]) -> ! {
    let opcao = |flag: &str, var: &str| {
        args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned().or_else(|| std::env::var(var).ok())
    };
    let Some(canal) = Canal::de(&opcao("--canal", "EAVELY_CANAL").unwrap_or_else(|| "stable".into())) else {
        eprintln!("eavely-cli: canal inválido (stable ou dev); sem decisão");
        std::process::exit(0);
    };
    let decisao_max =
        opcao("--timeout-ms", "EAVELY_DECISAO_MS").and_then(|v| v.parse().ok()).map(Duration::from_millis).unwrap_or(DECISAO_PADRAO);

    // A janela do terminal (até ~12 ms subindo a árvore) sai em paralelo com a leitura do stdin.
    let janela = std::thread::spawn(eavely_common::terminal::janela_do_terminal);
    let mut bruto = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut bruto);
    let id = format!("{:x}-{:x}", std::process::id(), SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let o = origem(env("MAESTRI_WORKSPACE_ID"), env("MAESTRI_TERMINAL_ID"), janela.join().ok().flatten());
    let Some((linha, tipo)) = montar(&bruto, &id, "claude-code", o) else { std::process::exit(0) };
    let Some(sid) = sid_atual() else { std::process::exit(0) };

    let espera = tipo.espera();
    let resposta = enviar(canal.nome_pipe(&sid), linha, espera, if espera { decisao_max } else { ORCAMENTO_AVISO });
    // A pergunta v1.1 confere as respostas contra as questões originais (do stdin, sem corte).
    let entrada = serde_json::from_slice::<serde_json::Value>(bruto.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bruto))
        .ok()
        .and_then(|v| v.get("tool_input").cloned());
    if let Some(saida) = saida_claude(tipo, resposta.and_then(|r| ler_resposta(&r, &id)), entrada.as_ref()) {
        println!("{saida}");
    }
    // exit encerra também uma thread presa num pipe que parou de ler.
    std::process::exit(0);
}

/// `task add`: grava direto no banco (a ilha pode estar fechada) e, se ela estiver aberta, avisa pelo pipe.
/// `--proposed` = proposta da IA (caixa separada, limite por dia, validade). Sai 0 se gravou ou já existia,
/// 1 se recusou (vazia, limite) ou deu erro, 2 em erro de uso. Responde uma linha no stdout para o agente.
fn task_add(args: &[String]) -> i32 {
    let (destino, proposta, texto) = match Destino::de(args) {
        Ok(x) => x,
        Err(c) => return c,
    };
    let (codigo, msg) = destino.gravar(&texto.join(" "), proposta);
    println!("{msg}");
    codigo
}

/// Canal e arquivo do banco: `--canal` (ou EAVELY_CANAL) e `--banco` (padrão: `<pasta do canal>\tarefas.db`).
pub struct Destino {
    canal: Canal,
    banco: std::path::PathBuf,
}

impl Destino {
    /// Também devolve `--proposed` e o resto dos argumentos (o texto). `Err` = código de saída.
    pub fn de(args: &[String]) -> Result<(Destino, bool, Vec<String>), i32> {
        let mut proposta = false;
        let (mut canal, mut banco, mut resto) = (std::env::var("EAVELY_CANAL").ok(), None, Vec::new());
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--proposed" => proposta = true,
                "--canal" => canal = it.next().cloned(),
                "--banco" => banco = it.next().map(std::path::PathBuf::from),
                _ => resto.push(a.clone()),
            }
        }
        let Some(canal) = Canal::de(canal.as_deref().unwrap_or("stable")) else {
            eprintln!("{USO}");
            return Err(2);
        };
        let Some(banco) = banco.or_else(|| canal.pasta_dados().map(|p| p.join("tarefas.db"))) else {
            eprintln!("eavely-cli: sem pasta de dados (APPDATA)");
            return Err(1);
        };
        Ok((Destino { canal, banco }, proposta, resto))
    }

    /// Grava e, se for novidade, avisa a ilha. Devolve (código de saída, linha para o agente).
    pub fn gravar(&self, texto: &str, proposta: bool) -> (i32, String) {
        let origem_txt = std::env::current_dir().ok().map(|d| d.display().to_string());
        let agora = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let r = eavely_tasks::Banco::abrir(&self.banco).and_then(|mut b| {
            if proposta { b.propor(texto, origem_txt.as_deref(), agora) } else { b.adicionar(texto, origem_txt.as_deref(), agora) }
        });
        self.avisar(r, texto, proposta, agora)
    }

    fn avisar(&self, r: eavely_tasks::Resultado<eavely_tasks::Criacao>, texto: &str, proposta: bool, agora: i64) -> (i32, String) {
        use eavely_tasks::Criacao;
        // (código de saída, aviso na ilha: Some(duplicada), linha para o agente)
        let (codigo, aviso, msg) = match r {
            Ok(Criacao::Nova(id)) => (0, Some(false), format!("ok: tarefa {id} gravada{}", if proposta { " como proposta" } else { "" })),
            Ok(Criacao::Duplicada(id)) => (0, Some(true), format!("ok: já existe (tarefa {id})")),
            Ok(Criacao::LimiteDoDia) => (1, None, "recusada: limite de propostas por dia".into()),
            Ok(Criacao::TextoVazio) => (1, None, "recusada: texto vazio".into()),
            Err(e) => (1, None, format!("erro: {e}")),
        };
        if let Some(duplicada) = aviso {
            // Ilha fechada = conectar falha na hora; aberta = ela relê o banco e mostra o aviso. Nunca espera resposta.
            let id = format!("{:x}-{agora:x}", std::process::id());
            let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
            let texto = texto.split_whitespace().collect::<Vec<_>>().join(" ");
            let linha = eavely_common::protocolo::linha_tarefa(&id, origem(env("MAESTRI_WORKSPACE_ID"), env("MAESTRI_TERMINAL_ID"), None), &texto, duplicada);
            if let Some(sid) = sid_atual() {
                enviar(self.canal.nome_pipe(&sid), linha, false, ORCAMENTO_AVISO);
            }
        }
        (codigo, msg)
    }
}

/// Conversa numa thread; a principal impõe o prazo mesmo se o pipe travar.
fn enviar(caminho: String, linha: String, espera: bool, orcamento: Duration) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = (|| {
            let mut pipe = conectar(&caminho)?;
            pipe.write_all(linha.as_bytes()).ok()?;
            if espera { ler_linha(&mut pipe) } else { None }
        })();
        let _ = tx.send(r);
    });
    // Se o agente que nos chamou sumir (respondido no terminal), para de esperar.
    let pai = if espera { pai() } else { None };
    let fim = Instant::now() + orcamento;
    loop {
        let falta = fim.saturating_duration_since(Instant::now());
        if falta.is_zero() {
            return None;
        }
        match rx.recv_timeout(falta.min(Duration::from_millis(100))) {
            Ok(r) => return r,
            Err(mpsc::RecvTimeoutError::Timeout) if pai.as_ref().is_some_and(|p| p.saiu()) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
}
