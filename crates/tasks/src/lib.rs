//! Tarefas em SQLite. Ilha e `eavely-cli` abrem o mesmo arquivo ao mesmo tempo.
//! - WAL + `busy_timeout`: um escreve enquanto o outro lê; dois escritores esperam a vez (até [`ESPERA`]).
//! - Migrações só para frente por `PRAGMA user_version`, cada uma numa transação (ou entra inteira ou nada).
//!   Banco de versão mais nova que o app: erro, e o arquivo fica como está.
//! - Propostas da IA (`task_add`) caem numa caixa separada: sem duplicata, no máximo [`LIMITE_POR_DIA`] em
//!   24 h e vencem em [`VALIDADE_MS`]. Só um clique do usuário (aceitar) vira tarefa aberta.
//! - Relógio injetado (`agora`, ms Unix) como no núcleo.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

pub use rusqlite::Error;
pub type Resultado<T> = rusqlite::Result<T>;

/// Propostas aceitas em 24 h (contando as recusadas e vencidas: o limite é contra spam de agente).
pub const LIMITE_POR_DIA: i64 = 10;
/// Proposta não aceita some depois disso. Recusada não volta a ser proposta nesse prazo.
pub const VALIDADE_MS: i64 = 7 * DIA_MS;
pub const DIA_MS: i64 = 24 * 60 * 60 * 1000;
/// Texto cortado aqui (caracteres). Vazio é recusado.
pub const MAX_TEXTO: usize = 500;
/// Espera por outro escritor antes de desistir.
pub const ESPERA: Duration = Duration::from_secs(2);

/// `MIGRACOES[i]` leva o banco da versão `i` para `i + 1`.
const MIGRACOES: &[&str] = &["CREATE TABLE tarefa (
        id INTEGER PRIMARY KEY,
        texto TEXT NOT NULL,
        chave TEXT NOT NULL,
        estado TEXT NOT NULL CHECK (estado IN ('proposta', 'aberta', 'feita', 'recusada')),
        origem TEXT,
        criada INTEGER NOT NULL,
        expira INTEGER,
        mudou INTEGER NOT NULL,
        -- 1 = nasceu como proposta da IA (conta no limite por dia mesmo depois de aceita).
        proposta INTEGER NOT NULL DEFAULT 0
    );
    CREATE UNIQUE INDEX tarefa_viva ON tarefa (chave) WHERE estado IN ('proposta', 'aberta');
    CREATE INDEX tarefa_estado ON tarefa (estado, criada);"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Proposta,
    Aberta,
    Feita,
    Recusada,
}

impl Estado {
    fn nome(self) -> &'static str {
        match self {
            Estado::Proposta => "proposta",
            Estado::Aberta => "aberta",
            Estado::Feita => "feita",
            Estado::Recusada => "recusada",
        }
    }
    fn de(s: &str) -> Estado {
        match s {
            "proposta" => Estado::Proposta,
            "aberta" => Estado::Aberta,
            "feita" => Estado::Feita,
            _ => Estado::Recusada,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tarefa {
    pub id: i64,
    pub texto: String,
    pub estado: Estado,
    /// Quem propôs ou criou (ex.: `claude-code C:\proj`). Texto puro.
    pub origem: Option<String>,
    pub criada: i64,
    pub expira: Option<i64>,
}

/// O que a interface mostra (o runtime publica numa `Caixa` a cada mudança).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lista {
    pub abertas: Vec<Tarefa>,
    pub propostas: Vec<Tarefa>,
}

/// Resultado de criar ou propor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criacao {
    Nova(i64),
    /// Já existe viva (ou foi recusada há pouco). Traz o id da existente.
    Duplicada(i64),
    LimiteDoDia,
    TextoVazio,
}

pub struct Banco {
    con: Connection,
}

impl Banco {
    /// Abre (e cria ou migra) o banco. Cria a pasta se faltar.
    pub fn abrir(caminho: &Path) -> Resultado<Banco> {
        if let Some(p) = caminho.parent() {
            let _ = std::fs::create_dir_all(p);
        }
        let mut con = Connection::open(caminho)?;
        con.busy_timeout(ESPERA)?;
        ligar_wal(&con)?;
        con.execute_batch("PRAGMA foreign_keys = ON; PRAGMA synchronous = NORMAL;")?;
        migrar(&mut con, MIGRACOES)?;
        Ok(Banco { con })
    }

    /// Tarefa criada pelo usuário (ou `task add` sem `--proposed`): já nasce aberta, sem limite nem validade.
    pub fn adicionar(&mut self, texto: &str, origem: Option<&str>, agora: i64) -> Resultado<Criacao> {
        self.criar(texto, origem, agora, Estado::Aberta)
    }

    /// Proposta da IA: caixa separada, sem duplicata, limite por dia, vence em [`VALIDADE_MS`].
    pub fn propor(&mut self, texto: &str, origem: Option<&str>, agora: i64) -> Resultado<Criacao> {
        self.criar(texto, origem, agora, Estado::Proposta)
    }

    fn criar(&mut self, texto: &str, origem: Option<&str>, agora: i64, estado: Estado) -> Resultado<Criacao> {
        let texto: String = texto.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_TEXTO).collect();
        if texto.is_empty() {
            return Ok(Criacao::TextoVazio);
        }
        let origem = origem.map(|o| o.chars().take(MAX_TEXTO).collect::<String>());
        let chave = texto.to_lowercase();
        // IMMEDIATE: conferir e inserir sem outro escritor no meio (ilha e CLI juntas).
        let tx = self.con.transaction_with_behavior(TransactionBehavior::Immediate)?;
        apagar_vencidas(&tx, agora)?;
        let proposta = estado == Estado::Proposta;
        let existente: Option<i64> = tx
            .query_row(
                "SELECT id FROM tarefa WHERE chave = ?1 AND (estado IN ('proposta', 'aberta')
                   OR (?2 AND estado = 'recusada' AND mudou > ?3)) LIMIT 1",
                params![chave, proposta, agora - VALIDADE_MS],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = existente {
            return Ok(Criacao::Duplicada(id));
        }
        if proposta {
            let n: i64 = tx.query_row(
                "SELECT count(*) FROM tarefa WHERE proposta = 1 AND criada > ?1",
                [agora - DIA_MS],
                |r| r.get(0),
            )?;
            if n >= LIMITE_POR_DIA {
                return Ok(Criacao::LimiteDoDia);
            }
        }
        let expira = proposta.then_some(agora + VALIDADE_MS);
        tx.execute(
            "INSERT INTO tarefa (texto, chave, estado, origem, criada, expira, mudou, proposta) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?5, ?7)",
            params![texto, chave, estado.nome(), origem, agora, expira, proposta],
        )?;
        let id = tx.last_insert_rowid();
        tx.commit()?;
        Ok(Criacao::Nova(id))
    }

    /// Proposta → aberta. `false` se não é proposta viva.
    pub fn aceitar(&mut self, id: i64, agora: i64) -> Resultado<bool> {
        self.mudar(id, "estado = 'proposta' AND expira > ?2", "estado = 'aberta', expira = NULL", agora)
    }

    /// Proposta → recusada (não volta a ser proposta por [`VALIDADE_MS`]).
    pub fn recusar(&mut self, id: i64, agora: i64) -> Resultado<bool> {
        self.mudar(id, "estado = 'proposta' AND expira > ?2", "estado = 'recusada'", agora)
    }

    /// Aberta → feita.
    pub fn concluir(&mut self, id: i64, agora: i64) -> Resultado<bool> {
        self.mudar(id, "estado = 'aberta' AND ?2 = ?2", "estado = 'feita'", agora)
    }

    fn mudar(&mut self, id: i64, condicao: &str, novo: &str, agora: i64) -> Resultado<bool> {
        let sql = format!("UPDATE tarefa SET {novo}, mudou = ?2 WHERE id = ?1 AND {condicao}");
        Ok(self.con.execute(&sql, params![id, agora])? == 1)
    }

    /// Tarefas abertas, da mais antiga para a mais nova.
    pub fn abertas(&self) -> Resultado<Vec<Tarefa>> {
        self.listar("estado = 'aberta' AND ?1 = ?1", 0)
    }

    /// Caixa de propostas ainda válidas.
    pub fn propostas(&self, agora: i64) -> Resultado<Vec<Tarefa>> {
        self.listar("estado = 'proposta' AND expira > ?1", agora)
    }

    fn listar(&self, condicao: &str, agora: i64) -> Resultado<Vec<Tarefa>> {
        let sql = format!("SELECT id, texto, estado, origem, criada, expira FROM tarefa WHERE {condicao} ORDER BY criada, id");
        let mut st = self.con.prepare(&sql)?;
        st.query_map([agora], |r| {
            Ok(Tarefa {
                id: r.get(0)?,
                texto: r.get(1)?,
                estado: Estado::de(&r.get::<_, String>(2)?),
                origem: r.get(3)?,
                criada: r.get(4)?,
                expira: r.get(5)?,
            })
        })?
        .collect()
    }

    /// Apaga propostas vencidas. Devolve quantas.
    pub fn limpar(&mut self, agora: i64) -> Resultado<usize> {
        apagar_vencidas(&self.con, agora)
    }
}

/// WAL fica gravado no arquivo: só o primeiro a abrir troca. A troca ignora o `busy_timeout` quando outro
/// processo abre o banco novo junto, então insiste até [`ESPERA`].
fn ligar_wal(con: &Connection) -> Resultado<()> {
    let inicio = std::time::Instant::now();
    loop {
        let r = con.query_row("PRAGMA journal_mode", [], |r| r.get::<_, String>(0)).and_then(|m| {
            if m.eq_ignore_ascii_case("wal") { Ok(m) } else { con.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0)) }
        });
        match r {
            Ok(m) if m.eq_ignore_ascii_case("wal") => return Ok(()),
            Ok(m) => {
                tracing::warn!("tarefas: journal_mode = {m}, não WAL");
                return Ok(());
            }
            Err(Error::SqliteFailure(e, _)) if e.code == rusqlite::ErrorCode::DatabaseBusy && inicio.elapsed() < ESPERA => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    }
}

fn apagar_vencidas(con: &Connection, agora: i64) -> Resultado<usize> {
    con.execute("DELETE FROM tarefa WHERE estado = 'proposta' AND expira <= ?1", [agora])
}

/// Aplica as migrações que faltam, uma transação por versão. Seguro com dois processos abrindo juntos.
fn migrar(con: &mut Connection, migracoes: &[&str]) -> Resultado<()> {
    let alvo = migracoes.len() as i64;
    loop {
        let tx = con.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let versao: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if versao > alvo {
            // shortcut: rusqlite não tem erro "de usuário" sem feature extra; troque por um tipo próprio se o app precisar distinguir.
            return Err(Error::InvalidParameterName(format!("banco de tarefas v{versao} é mais novo que o app (v{alvo})")));
        }
        if versao == alvo {
            return Ok(());
        }
        tx.execute_batch(migracoes[versao as usize])?;
        tx.pragma_update(None, "user_version", versao + 1)?;
        tx.commit()?;
        tracing::info!("tarefas: banco migrado para v{}", versao + 1);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static N: AtomicU32 = AtomicU32::new(0);

    struct Arquivo(PathBuf);
    impl Arquivo {
        fn novo() -> Arquivo {
            let p = std::env::temp_dir().join(format!("eavely-tasks-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&p);
            Arquivo(p.join("tarefas.db"))
        }
    }
    impl Drop for Arquivo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn adicionar_listar_concluir() {
        let a = Arquivo::novo();
        let mut b = Banco::abrir(&a.0).unwrap();
        let Criacao::Nova(id) = b.adicionar("  Revisar   o PR ", None, T0).unwrap() else { panic!() };
        assert_eq!(b.adicionar("revisar o pr", None, T0).unwrap(), Criacao::Duplicada(id));
        assert_eq!(b.adicionar(" \n ", None, T0).unwrap(), Criacao::TextoVazio);
        assert_eq!(b.abertas().unwrap()[0].texto, "Revisar o PR");
        assert!(b.concluir(id, T0 + 1).unwrap());
        assert!(!b.concluir(id, T0 + 2).unwrap(), "já feita");
        assert!(b.abertas().unwrap().is_empty());
        // Feita não bloqueia criar de novo.
        assert!(matches!(b.adicionar("Revisar o PR", None, T0 + 3).unwrap(), Criacao::Nova(_)));
    }

    #[test]
    fn proposta_so_vira_tarefa_com_aceite_e_vence() {
        let a = Arquivo::novo();
        let mut b = Banco::abrir(&a.0).unwrap();
        let Criacao::Nova(p) = b.propor("Escrever testes", Some("claude-code C:\\proj"), T0).unwrap() else { panic!() };
        assert!(b.abertas().unwrap().is_empty(), "proposta não é tarefa");
        assert_eq!(b.propostas(T0).unwrap()[0].expira, Some(T0 + VALIDADE_MS));
        assert!(b.aceitar(p, T0 + 1).unwrap());
        assert_eq!(b.abertas().unwrap()[0].estado, Estado::Aberta);
        // Já é tarefa aberta: propor de novo é duplicata.
        assert_eq!(b.propor("escrever TESTES", Some("x"), T0 + 2).unwrap(), Criacao::Duplicada(p));

        let Criacao::Nova(q) = b.propor("Outra", Some("x"), T0).unwrap() else { panic!() };
        assert!(b.propostas(T0 + VALIDADE_MS - 1).unwrap().iter().any(|t| t.id == q));
        assert!(b.propostas(T0 + VALIDADE_MS).unwrap().is_empty(), "venceu");
        assert!(!b.aceitar(q, T0 + VALIDADE_MS).unwrap(), "vencida não aceita");
        assert_eq!(b.limpar(T0 + VALIDADE_MS).unwrap(), 1);
        // Vencida some: pode ser proposta de novo.
        assert!(matches!(b.propor("Outra", Some("x"), T0 + VALIDADE_MS).unwrap(), Criacao::Nova(_)));
    }

    #[test]
    fn recusada_nao_volta_dentro_da_validade() {
        let a = Arquivo::novo();
        let mut b = Banco::abrir(&a.0).unwrap();
        let Criacao::Nova(p) = b.propor("Refatorar tudo", Some("x"), T0).unwrap() else { panic!() };
        assert!(b.recusar(p, T0 + 10).unwrap());
        assert_eq!(b.propor("Refatorar tudo", Some("x"), T0 + 20).unwrap(), Criacao::Duplicada(p));
        // O usuário pode criar a mesma à mão.
        assert!(matches!(b.adicionar("Refatorar tudo", None, T0 + 30).unwrap(), Criacao::Nova(_)));
        b.concluir(b.abertas().unwrap()[0].id, T0 + 40).unwrap();
        assert!(matches!(b.propor("Refatorar tudo", Some("x"), T0 + 10 + VALIDADE_MS + 1).unwrap(), Criacao::Nova(_)));
    }

    #[test]
    fn limite_por_dia_conta_24h() {
        let a = Arquivo::novo();
        let mut b = Banco::abrir(&a.0).unwrap();
        for i in 0..LIMITE_POR_DIA {
            assert!(matches!(b.propor(&format!("p{i}"), Some("x"), T0 + i).unwrap(), Criacao::Nova(_)));
        }
        assert_eq!(b.propor("mais uma", Some("x"), T0 + 100).unwrap(), Criacao::LimiteDoDia);
        // Recusar não devolve vaga.
        let id = b.propostas(T0 + 100).unwrap()[0].id;
        b.recusar(id, T0 + 100).unwrap();
        assert_eq!(b.propor("mais uma", Some("x"), T0 + 200).unwrap(), Criacao::LimiteDoDia);
        // Tarefa do usuário não tem limite.
        assert!(matches!(b.adicionar("minha", None, T0 + 200).unwrap(), Criacao::Nova(_)));
        // 24 h depois da primeira, abre vaga.
        assert!(matches!(b.propor("mais uma", Some("x"), T0 + DIA_MS).unwrap(), Criacao::Nova(_)));
    }

    #[test]
    fn migracao_so_para_frente_e_banco_novo_demais_recusado() {
        let a = Arquivo::novo();
        drop(Banco::abrir(&a.0).unwrap());
        let mut con = Connection::open(&a.0).unwrap();
        assert_eq!(con.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        // Uma v2 de mentira: só a migração que falta roda, e a tarefa antiga fica.
        con.execute("INSERT INTO tarefa (texto, chave, estado, criada, mudou) VALUES ('a', 'a', 'aberta', 1, 1)", []).unwrap();
        migrar(&mut con, &[MIGRACOES[0], "ALTER TABLE tarefa ADD COLUMN cor TEXT"]).unwrap();
        assert_eq!(con.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
        assert_eq!(con.query_row("SELECT count(*) FROM tarefa", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        drop(con);
        // O app (v1) não abre um banco v2 nem mexe nele.
        assert!(Banco::abrir(&a.0).is_err());
        let con = Connection::open(&a.0).unwrap();
        assert_eq!(con.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    }

    #[test]
    fn migracao_que_falha_nao_deixa_meio_banco() {
        let a = Arquivo::novo();
        std::fs::create_dir_all(a.0.parent().unwrap()).unwrap();
        let mut con = Connection::open(&a.0).unwrap();
        assert!(migrar(&mut con, &["CREATE TABLE ok (x); CREATE TABLE ok (y);"]).is_err());
        assert_eq!(con.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        assert_eq!(con.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'ok'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    }

    #[test]
    fn ilha_e_cli_escrevendo_ao_mesmo_tempo() {
        let a = Arquivo::novo();
        // Os dois abrem o banco novo juntos (os dois tentam migrar).
        let fios: Vec<_> = (0..2)
            .map(|quem| {
                let c = a.0.clone();
                std::thread::spawn(move || {
                    let mut b = Banco::abrir(&c).unwrap();
                    for i in 0..100 {
                        let r = if quem == 0 { b.adicionar(&format!("ilha {i}"), None, T0 + i) } else { b.adicionar(&format!("cli {i}"), Some("cli"), T0 + i) };
                        assert!(matches!(r.unwrap(), Criacao::Nova(_)));
                        // Os dois também tentam a mesma tarefa: só um ganha.
                        b.adicionar(&format!("comum {i}"), None, T0 + i).unwrap();
                    }
                })
            })
            .collect();
        for f in fios {
            f.join().unwrap();
        }
        let b = Banco::abrir(&a.0).unwrap();
        assert_eq!(b.abertas().unwrap().len(), 300);
    }
}
