//! Vista de aprovação (porte de src/views/views.ts:536-605). Lógica pura: o que mostrar,
//! quais botões, trava de clique e teclas. O desenho mora no binário (main.rs).

// ANTIGRAVITY: agente que ganha o 3º botão "Responder no terminal" (views.ts:593,602).
use eavely_core::{suporta_sempre, Escolha, Instante, Origem, Pedido, ANTIGRAVITY, CLAUDE_CODE};

/// Cliques nos primeiros 600 ms de um pedido novo são ignorados (views.ts:539,564-573).
pub const TRAVA_MS: Instante = 600;

/// Agente que ganha o 3º botão "Responder no terminal" (views.ts:593,602).
/// Um botão da linha de ações, na ordem da tela.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Botao {
    pub escolha: Escolha,
    /// Chave do texto em crates/ui/i18n.
    pub chave: &'static str,
    /// Selo de atalho (`kbd`), se tiver.
    pub tecla: Option<&'static str>,
    pub primario: bool,
}

/// O que a vista mostra para um pedido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aprovacao {
    pub id: String,
    /// Nome na linha "quem": terminal do Maestri, senão a pasta do projeto, senão o agente.
    pub nome: String,
    /// Bloco de código: "ferramenta · comando", só um dos dois, ou "…" (views.ts:587).
    pub codigo: Option<String>,
    pub botoes: Vec<Botao>,
    /// Aviso discreto: veio do Maestri e não deu para saber se é o Maestro.
    pub origem_incerta: bool,
}

/// Veio de um terminal do Maestri sem saber se é o Maestro.
pub fn origem_incerta(p: &Pedido) -> bool {
    p.origem.maestro_desconhecido()
}

/// Nome na linha "quem": nome do terminal no Maestri, senão a última pasta
/// do `cwd`, senão o agente por extenso. Nunca `origem.terminal` (é o UUID).
pub fn nome_de(agente: &str, cwd: Option<&str>, origem: &Origem) -> String {
    if let Some(n) = origem.nome.as_deref().filter(|s| !s.trim().is_empty()) {
        return n.to_string();
    }
    let pasta = cwd.and_then(|c| c.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next()).filter(|s| !s.is_empty());
    match (pasta, agente) {
        (Some(p), _) => p.to_string(),
        (None, CLAUDE_CODE) => "Claude Code".into(),
        (None, ANTIGRAVITY) => "Antigravity".into(),
        (None, outro) => outro.to_string(),
    }
}

impl Aprovacao {
    pub fn de(p: &Pedido) -> Self {
        let nome = nome_de(&p.agente, p.cwd.as_deref(), &p.origem);
        let codigo = match (p.ferramenta.as_deref(), p.entrada.as_deref()) {
            (Some(f), Some(e)) => Some(format!("{f} · {e}")),
            (f, e) => e.or(f).map(str::to_string),
        };
        // Negar (N) e Permitir (Y), nessa ordem (views.ts:598-601). Sempre: desvio intencional, só quem suporta.
        let mut botoes = vec![
            Botao { escolha: Escolha::Negar, chave: "aprovacao.negar", tecla: Some("N"), primario: false },
            Botao { escolha: Escolha::Permitir, chave: "aprovacao.permitir", tecla: Some("Y"), primario: true },
        ];
        if suporta_sempre(&p.agente) {
            botoes.push(Botao { escolha: Escolha::Sempre, chave: "aprovacao.sempre", tecla: None, primario: false });
        }
        if p.agente == ANTIGRAVITY {
            botoes.push(Botao { escolha: Escolha::NoTerminal, chave: "aprovacao.no_terminal", tecla: None, primario: false });
        }
        Aprovacao { id: p.id.clone(), nome, codigo, botoes, origem_incerta: origem_incerta(p) }
    }
}

/// Lembra quando o pedido atual apareceu (relógio da interface) para a trava de 600 ms.
#[derive(Clone, Debug, Default)]
pub struct Trava {
    id: Option<String>,
    desde: Instante,
}

impl Trava {
    /// Chamar a cada quadro com o pedido na tela.
    pub fn ver(&mut self, id: Option<&str>, agora: Instante) {
        if self.id.as_deref() != id {
            self.id = id.map(str::to_string);
            self.desde = agora;
        }
    }
    pub fn livre(&self, agora: Instante) -> bool {
        self.id.is_some() && agora >= self.desde + TRAVA_MS
    }
    /// Quando a trava solta (para o `idle_for` acordar e o botão poder responder).
    pub fn prazo(&self) -> Option<Instante> {
        self.id.as_ref().map(|_| self.desde + TRAVA_MS)
    }
}

/// Y = Permitir, N = Negar (desvio intencional por acessibilidade). Esc é da Forma (dobrar).
pub fn tecla(c: char) -> Option<Escolha> {
    match c.to_ascii_lowercase() {
        'y' => Some(Escolha::Permitir),
        'n' => Some(Escolha::Negar),
        _ => None,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido(agente: &str) -> Pedido {
        Pedido {
            id: "p1".into(),
            agente: agente.into(),
            ferramenta: Some("Bash".into()),
            entrada: Some("cargo build --release".into()),
            cwd: Some(r"C:\Projetos\eavely\".into()),
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        }
    }

    #[test]
    fn codigo_e_nome_como_no_coucou() {
        let a = Aprovacao::de(&pedido("claude-code"));
        assert_eq!(a.codigo.as_deref(), Some("Bash · cargo build --release"));
        assert_eq!(a.nome, "eavely", "sem terminal: a pasta do projeto");
        let mut p = pedido("claude-code");
        p.origem.terminal = Some("69ded0ed-uuid".into());
        p.entrada = None;
        let a = Aprovacao::de(&p);
        assert_eq!((a.nome.as_str(), a.codigo.as_deref()), ("eavely", Some("Bash")), "nunca o UUID do terminal");
        p.origem.nome = Some("Back-end".into());
        assert_eq!(Aprovacao::de(&p).nome, "Back-end", "nome do canvas na frente");
        p.origem.nome = None;
        p.ferramenta = None;
        p.cwd = None;
        let a = Aprovacao::de(&p);
        assert_eq!((a.nome.as_str(), a.codigo), ("Claude Code", None));
    }

    #[test]
    fn botoes_por_agente() {
        let esc = |a: &str| Aprovacao::de(&pedido(a)).botoes.iter().map(|b| b.escolha).collect::<Vec<_>>();
        assert_eq!(esc("claude-code"), [Escolha::Negar, Escolha::Permitir, Escolha::Sempre]);
        assert_eq!(esc("codex"), [Escolha::Negar, Escolha::Permitir]);
        assert_eq!(esc("antigravity"), [Escolha::Negar, Escolha::Permitir, Escolha::NoTerminal]);
        let a = Aprovacao::de(&pedido("claude-code"));
        assert!(a.botoes[1].primario && !a.botoes[0].primario);
    }

    #[test]
    fn trava_de_600_ms_por_pedido() {
        let mut t = Trava::default();
        assert!(!t.livre(0), "sem pedido");
        t.ver(Some("a"), 1_000);
        assert!(!t.livre(1_599));
        assert!(t.livre(1_600));
        t.ver(Some("a"), 2_000);
        assert!(t.livre(2_000), "mesmo pedido não reinicia");
        t.ver(Some("b"), 2_000);
        assert!(!t.livre(2_100), "pedido novo reinicia");
        assert_eq!(t.prazo(), Some(2_600));
    }

    #[test]
    fn nota_so_com_maestri_sem_saber_o_maestro() {
        let mut p = pedido("claude-code");
        assert!(!Aprovacao::de(&p).origem_incerta, "fora do Maestri");
        p.origem.terminal = Some("t".into());
        assert!(Aprovacao::de(&p).origem_incerta);
        p.origem.maestro = Some(true);
        assert!(!Aprovacao::de(&p).origem_incerta);
    }

    #[test]
    fn teclas_y_e_n() {
        assert_eq!(tecla('Y'), Some(Escolha::Permitir));
        assert_eq!(tecla('n'), Some(Escolha::Negar));
        assert_eq!(tecla('x'), None);
    }
}
