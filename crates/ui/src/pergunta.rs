//! Vista de pergunta (porte de src/views/views.ts:607-704). Lógica pura: em que questão
//! estamos, o que já foi respondido, o que está marcado (várias escolhas) e a `Acao` final.

use eavely_core::{Acao, Aviso, Escolha, Estado, Questao, TipoAviso};

/// A primeira pergunta esperando no Estado (o núcleo abre e prende a ilha por ela).
pub fn da_vez(e: &Estado) -> Option<(&Aviso, &[Questao])> {
    e.avisos.iter().find_map(|a| match &a.tipo {
        TipoAviso::Pergunta { questoes } => Some((a, questoes.as_slice())),
        _ => None,
    })
}

/// Onde estamos na pergunta da tela. Recomeça quando chega outra pergunta (views.ts:655-660).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progresso {
    id: String,
    indice: usize,
    respostas: Vec<Vec<String>>,
    marcadas: Vec<String>,
}

/// O que mostrar agora.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tela<'a> {
    /// Sem opções: só a pergunta e "Responda no seu terminal." (views.ts:643-652).
    TextoLivre { texto: &'a str },
    /// Questão `indice` de `total`, com as opções; `marcadas` só nas de várias escolhas.
    Opcoes { indice: usize, total: usize, questao: &'a Questao },
}

impl Progresso {
    /// Chamar a cada quadro com a pergunta da vez.
    pub fn ver(&mut self, id: &str) {
        if self.id != id {
            *self = Progresso { id: id.to_string(), ..Default::default() };
        }
    }

    pub fn tela<'a>(&self, questoes: &'a [Questao]) -> Tela<'a> {
        let q = &questoes[self.indice.min(questoes.len().saturating_sub(1))];
        // Alguma questão sem opções = texto livre: a ilha só aponta o terminal (contrato do core).
        if questoes.iter().any(|q| q.opcoes.is_empty()) {
            return Tela::TextoLivre { texto: &q.texto };
        }
        Tela::Opcoes { indice: self.indice, total: questoes.len(), questao: q }
    }

    pub fn marcada(&self, opcao: &str) -> bool {
        self.marcadas.iter().any(|m| m == opcao)
    }

    /// Clique numa opção. Escolha única responde e passa; várias escolhas marca/desmarca (views.ts:675-683).
    /// Devolve o `Responder` quando foi a última questão.
    pub fn escolher(&mut self, questoes: &[Questao], opcao: &str) -> Option<Acao> {
        let q = questoes.get(self.indice)?;
        if q.multipla {
            match self.marcadas.iter().position(|m| m == opcao) {
                Some(i) => {
                    self.marcadas.remove(i);
                }
                None => self.marcadas.push(opcao.to_string()),
            }
            return None;
        }
        self.proxima(questoes, vec![opcao.to_string()])
    }

    /// "OK" das várias escolhas: só com algo marcado (views.ts:687-692). Mantém a ordem das opções.
    pub fn pronto(&mut self, questoes: &[Questao]) -> Option<Acao> {
        let q = questoes.get(self.indice)?;
        if !q.multipla || self.marcadas.is_empty() {
            return None;
        }
        let r = q.opcoes.iter().filter(|o| self.marcada(o)).cloned().collect();
        self.proxima(questoes, r)
    }

    fn proxima(&mut self, questoes: &[Questao], r: Vec<String>) -> Option<Acao> {
        self.respostas.push(r);
        self.marcadas.clear();
        self.indice += 1;
        (self.indice >= questoes.len()).then(|| Acao::Responder { id: self.id.clone(), respostas: std::mem::take(&mut self.respostas) })
    }
}

/// "Responder no terminal" (views.ts:694-701): solta o hook sem resposta. O núcleo tira a pergunta e
/// devolve `SemDecisao`; antes desse commit chegar, o núcleo só ignora.
pub fn no_terminal(id: &str) -> Acao {
    Acao::Decidir { id: id.to_string(), escolha: Escolha::NoTerminal }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn q(texto: &str, opcoes: &[&str], multipla: bool) -> Questao {
        Questao { texto: texto.into(), opcoes: opcoes.iter().map(|s| s.to_string()).collect(), multipla, permite_outro: false }
    }

    #[test]
    fn escolha_unica_passa_e_a_ultima_responde() {
        let qs = [q("Onde?", &["Dev", "Prod"], false), q("Quando?", &["Já", "Depois"], false)];
        let mut p = Progresso::default();
        p.ver("q1");
        assert_eq!(p.tela(&qs), Tela::Opcoes { indice: 0, total: 2, questao: &qs[0] });
        assert_eq!(p.escolher(&qs, "Prod"), None);
        assert_eq!(p.tela(&qs), Tela::Opcoes { indice: 1, total: 2, questao: &qs[1] });
        let r = p.escolher(&qs, "Já");
        assert_eq!(r, Some(Acao::Responder { id: "q1".into(), respostas: vec![vec!["Prod".into()], vec!["Já".into()]] }));
    }

    #[test]
    fn varias_escolhas_marcam_e_ok_responde_na_ordem_das_opcoes() {
        let qs = [q("Quais?", &["A", "B", "C"], true)];
        let mut p = Progresso::default();
        p.ver("q");
        assert_eq!(p.pronto(&qs), None, "OK desligado sem nada marcado");
        p.escolher(&qs, "C");
        p.escolher(&qs, "A");
        p.escolher(&qs, "B");
        p.escolher(&qs, "B");
        assert!(p.marcada("A") && !p.marcada("B"));
        assert_eq!(p.pronto(&qs), Some(Acao::Responder { id: "q".into(), respostas: vec![vec!["A".into(), "C".into()]] }));
    }

    #[test]
    fn pergunta_nova_recomeca() {
        let qs = [q("1", &["a"], false), q("2", &["b"], false)];
        let mut p = Progresso::default();
        p.ver("x");
        p.escolher(&qs, "a");
        p.ver("y");
        assert_eq!(p.tela(&qs), Tela::Opcoes { indice: 0, total: 2, questao: &qs[0] });
    }

    #[test]
    fn sem_opcoes_e_texto_livre() {
        let qs = [q("Qual o nome?", &[], false)];
        assert_eq!(Progresso::default().tela(&qs), Tela::TextoLivre { texto: "Qual o nome?" });
    }
}
