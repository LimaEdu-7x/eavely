//! Vista de tarefas: ORIGINAL DO EAVELY, SEM REFERÊNCIA. Lógica pura: as linhas visíveis,
//! o "+N", a seleção pelo teclado e a ação de cada gesto.

use eavely_core::{Acao, AcaoTarefa};
use eavely_tasks::Lista;

/// Até 4 linhas visíveis; o resto vira "+N" (§7.5).
pub const MAX_LINHAS: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Linha {
    pub id: i64,
    pub texto: String,
    /// Proposta da IA: texto --dim e botão "Aceitar".
    pub proposta: bool,
}

/// Abertas primeiro (ordem do banco), depois as propostas. Devolve as visíveis e quantas sobraram.
pub fn linhas(l: &Lista) -> (Vec<Linha>, usize) {
    linhas_ate(l, MAX_LINHAS)
}

/// Como `linhas`, com no máximo `max` visíveis (o cartão da direita do overview, com mídia, cabe menos).
pub fn linhas_ate(l: &Lista, max: usize) -> (Vec<Linha>, usize) {
    let todas: Vec<Linha> = l
        .abertas
        .iter()
        .map(|t| Linha { id: t.id, texto: t.texto.clone(), proposta: false })
        .chain(l.propostas.iter().map(|t| Linha { id: t.id, texto: t.texto.clone(), proposta: true }))
        .collect();
    let resto = todas.len().saturating_sub(max);
    (todas.into_iter().take(max).collect(), resto)
}

/// Espaço na aberta = concluir; Enter na proposta = aceitar (§7.5). O resto não faz nada.
pub fn acao(linha: &Linha, enter: bool) -> Option<Acao> {
    match (linha.proposta, enter) {
        (false, false) => Some(Acao::Tarefa(AcaoTarefa::Concluir(linha.id))),
        (true, true) => Some(Acao::Tarefa(AcaoTarefa::Aceitar(linha.id))),
        _ => None,
    }
}

/// Linha do aviso discreto na compacta: "Tarefa proposta: X" ou "Já existe: X".
pub fn linha_aviso(texto: &str, duplicada: bool, i: crate::Idioma) -> String {
    let chave = if duplicada { "tarefas.aviso_duplicada" } else { "tarefas.aviso_nova" };
    crate::t(i, chave, &[("texto", texto)])
}

/// ↑/↓ movem a seleção dentro das linhas visíveis (sem dar a volta).
pub fn mover(sel: Option<usize>, n: usize, desce: bool) -> Option<usize> {
    if n == 0 {
        return None;
    }
    Some(match (sel, desce) {
        (None, _) => 0,
        (Some(i), true) => (i + 1).min(n - 1),
        (Some(i), false) => i.saturating_sub(1),
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use eavely_tasks::{Estado, Tarefa};

    fn t(id: i64, estado: Estado) -> Tarefa {
        Tarefa { id, texto: format!("t{id}"), estado, origem: None, criada: 0, expira: None }
    }

    #[test]
    fn abertas_depois_propostas_ate_4_e_mais_n() {
        let l = Lista { abertas: vec![t(1, Estado::Aberta), t(2, Estado::Aberta), t(3, Estado::Aberta)], propostas: vec![t(9, Estado::Proposta), t(8, Estado::Proposta)] };
        let (v, resto) = linhas(&l);
        assert_eq!(v.iter().map(|x| (x.id, x.proposta)).collect::<Vec<_>>(), [(1, false), (2, false), (3, false), (9, true)]);
        assert_eq!(resto, 1);
    }

    #[test]
    fn espaco_conclui_e_enter_aceita() {
        let aberta = Linha { id: 1, texto: "a".into(), proposta: false };
        let prop = Linha { id: 2, texto: "b".into(), proposta: true };
        assert_eq!(acao(&aberta, false), Some(Acao::Tarefa(AcaoTarefa::Concluir(1))));
        assert_eq!(acao(&prop, true), Some(Acao::Tarefa(AcaoTarefa::Aceitar(2))));
        assert_eq!(acao(&aberta, true), None);
    }

    #[test]
    fn aviso_de_nova_e_de_duplicata() {
        use crate::Idioma::Pt;
        assert_eq!(linha_aviso("Revisar o PR", false, Pt), "Tarefa proposta: Revisar o PR");
        assert_eq!(linha_aviso("Revisar o PR", true, Pt), "Já existe: Revisar o PR");
    }

    #[test]
    fn selecao_nao_da_a_volta() {
        assert_eq!(mover(None, 3, true), Some(0));
        assert_eq!(mover(Some(2), 3, true), Some(2));
        assert_eq!(mover(Some(0), 3, false), Some(0));
        assert_eq!(mover(Some(1), 0, true), None);
    }
}
