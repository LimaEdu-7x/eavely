//! Pomodoro (ORIGINAL DO EAVELY): máquina de estados pura, sem relógio próprio (recebe o
//! instante em ms) e sem Makepad. Mora no núcleo
//!: o tempo sobrevive à janela destruída em tela cheia. O núcleo chama [`Pomodoro::vencer`]
//! a cada passo e põe [`Pomodoro::prazo`] no `proximo_prazo`.
//!
//! Contrato com a interface:
//! - Estado lido: [`Pomodoro::fase`], [`Pomodoro::ciclo`], [`Config::ciclos`], [`Pomodoro::restante`],
//!   [`Pomodoro::rodando`] / [`Pomodoro::pausado`], [`Pomodoro::prazo`] (absoluto, em ms do núcleo).
//! - Ações (`AcaoPomodoro`): `Principal` (começar/pausar/continuar), `Parar` (reiniciar a rodada), `Pular`,
//!   `Configurar(Config)` (durações, ciclos, avanço automático).
//! - Fim de fase: `Efeito::FimDeFase(Fase)` (o runtime toca o som; o Eavy reage) e `Estado::pomodoro_aviso`.

use crate::Instante;

pub const FOCO_MS: Instante = 25 * 60_000;
pub const PAUSA_MS: Instante = 5 * 60_000;
pub const PAUSA_LONGA_MS: Instante = 15 * 60_000;
/// Focos por rodada: depois do 4º vem a pausa longa.
pub const CICLOS: u8 = 4;

/// Durações e ciclos configuráveis (padrão = 25/5/15, 4 focos, sem avanço automático).
/// Limites do Eavely antigo: foco 1–180 min, pausa 1–60, longa 1–120, ciclos 2–8.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    pub foco_min: u32,
    pub pausa_min: u32,
    pub pausa_longa_min: u32,
    pub ciclos: u8,
    /// `true`: a próxima fase começa sozinha. `false`: para no fim e espera "Continuar".
    pub auto: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config { foco_min: 25, pausa_min: 5, pausa_longa_min: 15, ciclos: CICLOS, auto: false }
    }
}

impl Config {
    /// Ajusta cada campo para dentro dos limites (o que a interface mandar, o núcleo aceita sem quebrar).
    pub fn validada(self) -> Config {
        Config {
            foco_min: self.foco_min.clamp(1, 180),
            pausa_min: self.pausa_min.clamp(1, 60),
            pausa_longa_min: self.pausa_longa_min.clamp(1, 120),
            ciclos: self.ciclos.clamp(2, 8),
            auto: self.auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fase {
    Foco,
    /// Pausa curta.
    Pausa,
    PausaLonga,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relogio {
    Parado,
    Rodando { fim: Instante },
    Pausado { resta: Instante },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pomodoro {
    pub fase: Fase,
    /// Foco atual na rodada, de 1 a `cfg.ciclos`.
    pub ciclo: u8,
    pub relogio: Relogio,
    pub cfg: Config,
    /// Duração da fase em curso, fixada quando ela começou (trocar a config no meio não muda o que ela vale).
    /// 0 com o relógio parado.
    pub dur_fase: Instante,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Pomodoro { fase: Fase::Foco, ciclo: 1, relogio: Relogio::Parado, cfg: Config::default(), dur_fase: 0 }
    }
}

impl Pomodoro {
    /// Duração de `fase` com a configuração atual, em ms.
    pub fn duracao(&self, fase: Fase) -> Instante {
        let min = match fase {
            Fase::Foco => self.cfg.foco_min,
            Fase::Pausa => self.cfg.pausa_min,
            Fase::PausaLonga => self.cfg.pausa_longa_min,
        };
        min as Instante * 60_000
    }

    /// Duração da fase atual.
    fn dur(&self) -> Instante {
        self.duracao(self.fase)
    }

    pub fn ativo(&self) -> bool {
        self.relogio != Relogio::Parado
    }

    pub fn rodando(&self) -> bool {
        matches!(self.relogio, Relogio::Rodando { .. })
    }

    pub fn pausado(&self) -> bool {
        matches!(self.relogio, Relogio::Pausado { .. })
    }

    /// Começar (parado) / Pausar (rodando) / Continuar (pausado): o botão primário.
    pub fn principal(&mut self, agora: Instante) {
        self.relogio = match self.relogio {
            Relogio::Parado => {
                self.dur_fase = self.dur();
                Relogio::Rodando { fim: agora + self.dur_fase }
            }
            Relogio::Rodando { fim } => Relogio::Pausado { resta: fim.saturating_sub(agora) },
            Relogio::Pausado { resta } => Relogio::Rodando { fim: agora + resta },
        };
    }

    /// Pula para a próxima fase, rodando.
    pub fn pular(&mut self, agora: Instante) {
        self.avancar();
        self.dur_fase = self.dur();
        self.relogio = Relogio::Rodando { fim: agora + self.dur_fase };
    }

    /// Reinicia a rodada (volta ao primeiro foco, parado). Mantém a configuração.
    pub fn parar(&mut self) {
        *self = Pomodoro { cfg: self.cfg, ..Pomodoro::default() };
    }

    /// Troca durações, ciclos e avanço automático (já validados). Com o relógio correndo, o prazo da fase
    /// atual não muda: vale da próxima fase.
    pub fn configurar(&mut self, cfg: Config) {
        self.cfg = cfg.validada();
    }

    pub fn restante(&self, agora: Instante) -> Instante {
        match self.relogio {
            Relogio::Parado => self.dur(),
            Relogio::Rodando { fim } => fim.saturating_sub(agora),
            Relogio::Pausado { resta } => resta,
        }
    }

    /// 0 no início da fase, 1 no fim (a barra do cartão). Em curso, mede contra a duração de quando começou.
    pub fn progresso(&self, agora: Instante) -> f32 {
        let total = if self.ativo() { self.dur_fase } else { self.dur() }.max(1);
        1.0 - self.restante(agora) as f32 / total as f32
    }

    /// Tempo já focado no foco em curso (rodando ou pausado), sem o tempo pausado e limitado a `dur_fase`.
    /// 0 em pausa ou parado.
    pub fn focado(&self, agora: Instante) -> Instante {
        if self.fase == Fase::Foco && self.ativo() { self.dur_fase.saturating_sub(self.restante(agora)) } else { 0 }
    }

    /// Quando a fase vence (para o `proximo_prazo`).
    pub fn prazo(&self) -> Option<Instante> {
        match self.relogio {
            Relogio::Rodando { fim } => Some(fim),
            _ => None,
        }
    }

    /// Vence a fase se o prazo passou. Devolve a fase que acabou e quanto ela durou (a duração de quando
    /// começou). Com `cfg.auto`, segue rodando na próxima; sem ele, para parada na próxima fase e espera "Continuar".
    pub fn vencer(&mut self, agora: Instante) -> Option<(Fase, Instante)> {
        let Relogio::Rodando { fim } = self.relogio else { return None };
        if agora < fim {
            return None;
        }
        let acabou = (self.fase, self.dur_fase);
        self.avancar();
        self.dur_fase = if self.cfg.auto { self.dur() } else { 0 };
        self.relogio = if self.cfg.auto { Relogio::Rodando { fim: fim + self.dur_fase } } else { Relogio::Parado };
        Some(acabou)
    }

    fn avancar(&mut self) {
        (self.fase, self.ciclo) = match self.fase {
            Fase::Foco if self.ciclo >= self.cfg.ciclos => (Fase::PausaLonga, self.ciclo),
            Fase::Foco => (Fase::Pausa, self.ciclo),
            Fase::Pausa => (Fase::Foco, self.ciclo + 1),
            Fase::PausaLonga => (Fase::Foco, 1),
        };
    }
}

/// "24:13": minutos e segundos que faltam, arredondando para cima (o 0:00 só aparece no fim).
pub fn mmss(ms: Instante) -> String {
    let s = ms.div_ceil(1000);
    format!("{:02}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn auto() -> Config {
        Config { auto: true, ..Config::default() }
    }

    #[test]
    fn comeca_pausa_continua() {
        let mut p = Pomodoro::default();
        assert_eq!(p.restante(0), FOCO_MS);
        p.principal(1_000);
        assert_eq!(p.restante(61_000), FOCO_MS - 60_000);
        p.principal(61_000);
        assert_eq!(p.restante(999_999), FOCO_MS - 60_000, "pausado não anda");
        assert!(p.pausado() && !p.rodando());
        p.principal(100_000);
        assert_eq!(p.prazo(), Some(100_000 + FOCO_MS - 60_000));
        assert!(p.rodando());
    }

    #[test]
    fn rodada_de_4_focos_e_pausa_longa_com_auto() {
        let mut p = Pomodoro { cfg: auto(), ..Pomodoro::default() };
        p.principal(0);
        let mut fases = Vec::new();
        let mut t = 0;
        for _ in 0..9 {
            t = p.prazo().unwrap();
            fases.push(p.vencer(t).unwrap().0);
        }
        use Fase::*;
        assert_eq!(fases, [Foco, Pausa, Foco, Pausa, Foco, Pausa, Foco, PausaLonga, Foco]);
        assert_eq!((p.fase, p.ciclo), (Pausa, 1));
        assert!(p.vencer(t).is_none(), "não vence duas vezes");
    }

    #[test]
    fn sem_auto_para_no_fim_e_espera_continuar() {
        let mut p = Pomodoro::default();
        p.principal(0);
        assert_eq!(p.vencer(FOCO_MS), Some((Fase::Foco, FOCO_MS)));
        assert_eq!((p.fase, p.relogio, p.prazo()), (Fase::Pausa, Relogio::Parado, None));
        assert_eq!(p.restante(FOCO_MS), PAUSA_MS, "a pausa começa cheia, parada");
        assert_eq!(p.vencer(FOCO_MS + PAUSA_MS), None, "parada não vence sozinha");
        p.principal(FOCO_MS);
        assert_eq!(p.prazo(), Some(FOCO_MS + PAUSA_MS));
    }

    #[test]
    fn durações_e_ciclos_configurados() {
        let mut p = Pomodoro::default();
        p.configurar(Config { foco_min: 50, pausa_min: 10, pausa_longa_min: 20, ciclos: 2, auto: true });
        p.principal(0);
        assert_eq!(p.prazo(), Some(50 * 60_000));
        let mut fases = Vec::new();
        for _ in 0..4 {
            let t = p.prazo().unwrap();
            fases.push(p.vencer(t).unwrap().0);
        }
        use Fase::*;
        assert_eq!(fases, [Foco, Pausa, Foco, PausaLonga], "2 focos e a longa");
        assert_eq!(p.duracao(Fase::PausaLonga), 20 * 60_000, "longa com a duração configurada");
    }

    #[test]
    fn configurar_limita_os_valores() {
        let c = Config { foco_min: 0, pausa_min: 999, pausa_longa_min: 0, ciclos: 1, auto: false }.validada();
        assert_eq!((c.foco_min, c.pausa_min, c.pausa_longa_min, c.ciclos), (1, 60, 1, 2));
    }

    #[test]
    fn configurar_com_relogio_correndo_nao_mexe_no_prazo() {
        let mut p = Pomodoro::default();
        p.principal(0);
        p.configurar(Config { foco_min: 1, ..Config::default() });
        assert_eq!(p.prazo(), Some(FOCO_MS), "a fase em curso mantém o prazo");
        assert_eq!(p.vencer(FOCO_MS), Some((Fase::Foco, FOCO_MS)), "e vale a duração de quando começou");
    }

    #[test]
    fn barra_mede_contra_a_duracao_de_quando_comecou() {
        let mut p = Pomodoro::default();
        p.principal(0);
        p.configurar(Config { foco_min: 50, ..Config::default() });
        assert_eq!(p.progresso(FOCO_MS / 2), 0.5, "metade de 25, não um quarto de 50");
        p.parar();
        assert_eq!((p.progresso(0), p.restante(0)), (0.0, 50 * 60_000), "parado mostra a duração nova");
    }

    #[test]
    fn pular_e_parar_mantem_a_configuracao() {
        let mut p = Pomodoro::default();
        p.configurar(Config { foco_min: 40, ..Config::default() });
        p.pular(0);
        assert_eq!((p.fase, p.restante(0)), (Fase::Pausa, PAUSA_MS));
        p.parar();
        assert_eq!(p.fase, Fase::Foco);
        assert_eq!(p.cfg.foco_min, 40);
        assert!(!p.ativo());
    }

    #[test]
    fn tempo_em_mm_ss() {
        assert_eq!(mmss(FOCO_MS), "25:00");
        assert_eq!(mmss(1_453_001), "24:14");
        assert_eq!(mmss(0), "00:00");
    }
}
