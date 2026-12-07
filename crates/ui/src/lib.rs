//! Interface do Eavely: lógica pura (sem Makepad), testável. O desenho mora no binário (main.rs).
//! Contrato: a interface só LÊ o `Estado` do núcleo e manda `Acao` (crates/core).

pub mod app;
pub mod aprovacao;
mod config;
pub mod eavy;
pub mod fechada;
pub mod icones;
pub mod pergunta;
pub mod tarefas;
pub mod forma;
pub mod textos;
mod tropa;

pub use eavely_core::{Acao, Estado, Ilha, Instante};
pub use textos::{t, Idioma};
pub use fechada::{conteudo_fechada, largura_fechada, relogio_compacta, Agora, ConteudoFechada, EstiloFechada, NOTA};
pub use forma::{Forma, Modo, RetanguloIlha, Vista};

/// Relógio injetável: real ao vivo, fixo no `--quadro` (o instante pedido, sempre igual).
#[derive(Clone, Copy, Debug)]
pub enum Relogio {
    /// `inicio` = 1º tempo visto do Makepad (s). Conta a partir dele.
    Real { inicio: Option<f64> },
    Fixo { ms: Instante },
}

impl Relogio {
    /// Recebe o tempo do Makepad (s, `NextFrame.time`) e devolve ms do relógio.
    pub fn agora(&mut self, tempo_s: f64) -> Instante {
        match self {
            Relogio::Fixo { ms } => *ms,
            Relogio::Real { inicio } => {
                let i = *inicio.get_or_insert(tempo_s);
                ((tempo_s - i).max(0.0) * 1000.0) as Instante
            }
        }
    }
}

/// O que fazer depois de um quadro ("dorme parado").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sono {
    /// Algo anima: pede o próximo quadro.
    Quadro,
    /// Nada anima: dorme até o primeiro prazo (ms a partir de agora).
    Ate(Instante),
    /// Nada anima e nada vence: só acorda com evento (mouse, teclado, Estado novo).
    Sempre,
}

/// `idle_for`: quanto a interface pode dormir. `prazos` = instantes futuros que mudam o desenho
/// (piscar do Eavy, prazo do pedido...). Prazo já vencido conta como animar agora.
pub fn idle_for(animando: bool, prazos: impl IntoIterator<Item = Instante>, agora: Instante) -> Sono {
    if animando {
        return Sono::Quadro;
    }
    match prazos.into_iter().min() {
        None => Sono::Sempre,
        Some(p) if p <= agora => Sono::Quadro,
        Some(p) => Sono::Ate(p - agora),
    }
}

/// Lembra a última `versao` desenhada: só redesenha quando o núcleo publicar uma nova.
#[derive(Clone, Copy, Debug, Default)]
pub struct Leitura {
    versao: Option<u64>,
}

impl Leitura {
    pub fn mudou(&mut self, e: &Estado) -> bool {
        let novo = self.versao != Some(e.versao);
        self.versao = Some(e.versao);
        novo
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn anima_pede_quadro_mesmo_com_prazo() {
        assert_eq!(idle_for(true, [5_000], 0), Sono::Quadro);
    }

    #[test]
    fn parado_sem_prazo_dorme_sempre() {
        assert_eq!(idle_for(false, [], 100), Sono::Sempre);
    }

    #[test]
    fn parado_dorme_ate_o_menor_prazo() {
        assert_eq!(idle_for(false, [900, 400, 2_000], 100), Sono::Ate(300));
    }

    #[test]
    fn prazo_vencido_acorda_ja() {
        assert_eq!(idle_for(false, [100], 100), Sono::Quadro);
        assert_eq!(idle_for(false, [50], 100), Sono::Quadro);
    }

    #[test]
    fn relogio_fixo_nao_anda() {
        let mut r = Relogio::Fixo { ms: 1400 };
        assert_eq!(r.agora(0.0), 1400);
        assert_eq!(r.agora(99.0), 1400);
    }

    #[test]
    fn relogio_real_conta_do_primeiro_quadro() {
        let mut r = Relogio::Real { inicio: None };
        assert_eq!(r.agora(10.0), 0);
        assert_eq!(r.agora(10.25), 250);
    }

    #[test]
    fn leitura_so_muda_com_versao_nova() {
        let mut l = Leitura::default();
        let mut e = Estado::default();
        assert!(l.mudou(&e), "1º estado sempre desenha");
        assert!(!l.mudou(&e));
        e.versao = 1;
        assert!(l.mudou(&e));
    }
}
