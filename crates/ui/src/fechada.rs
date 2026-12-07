//! Conteúdo da ilha fechada e da compacta (porte de src/core/closed.ts e island.ts:1546-1556).
//! Sem Makepad: a hora entra pronta (`Agora`), a largura do texto entra medida.

use crate::textos::{t, Idioma};

/// O que a ilha fechada mostra (closed.ts:12). Padrão de fábrica: só o Eavy (closed.ts:17-18, state.ts:184).
/// Fora da v1: `claude` (uso do plano, com o ponto colorido): o Estado não tem o uso do plano.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EstiloFechada {
    #[default]
    Eavy,
    Hora,
    DataHora,
    Musica,
    /// Só a forma preta, sem nada dentro.
    Vazia,
    /// Nada fica no topo: a ilha entra na borda (184 × 0; layout.ts:127-130).
    Escondida,
}

/// Hora local, já lida do sistema. `dia_semana`: 0 = domingo (SYSTEMTIME.wDayOfWeek).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agora {
    pub dia_semana: u8,
    pub dia: u8,
    pub mes: u8,
    pub hora: u8,
    pub minuto: u8,
}

/// Nota antes da música (`::before { content: "♪" }`, style.css:274-279). Símbolo, não texto traduzível.
pub const NOTA: &str = "♪";

impl Agora {
    /// `toLocaleTimeString(idioma, {hour: 2-digit, minute: 2-digit})` (closed.ts:49-51): 24 h no pt-BR, 12 h no en-US.
    pub fn hora_txt(&self, i: Idioma) -> String {
        if t(i, "hora.relogio", &[]) == "12" {
            let h = match self.hora % 12 {
                0 => 12,
                h => h,
            };
            format!("{:02}:{:02} {}", h, self.minuto, if self.hora < 12 { "AM" } else { "PM" })
        } else {
            format!("{:02}:{:02}", self.hora, self.minuto)
        }
    }
    /// Ilha parada (não existe no Coucou): "14:32  sáb 05/12".
    pub fn parada_txt(&self, i: Idioma) -> String {
        let semana = t(i, &format!("semana.{}", self.dia_semana % 7), &[]);
        let (hora, dia, mes) = (self.hora_txt(i), format!("{:02}", self.dia), format!("{:02}", self.mes));
        t(i, "parada.formato", &[("hora", &hora), ("semana", semana.trim_end_matches('.')), ("dia", &dia), ("mes", &mes)])
    }
    /// `toLocaleDateString(idioma, {weekday: short, day: numeric, month: short})` (closed.ts:69).
    pub fn data_txt(&self, i: Idioma) -> String {
        let semana = t(i, &format!("semana.{}", self.dia_semana % 7), &[]);
        let mes = t(i, &format!("mes.{}", self.mes), &[]);
        t(i, "data.formato", &[("semana", &semana), ("dia", &self.dia.to_string()), ("mes", &mes)])
    }
}

/// Uma linha da ilha fechada (closed.ts:32-38). `nota` = "♪" verde antes do texto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConteudoFechada {
    pub texto: String,
    pub nota: bool,
}

/// O que a ilha fechada escreve, ou None (só o Eavy, vazia ou escondida). A música sem título cai na
/// hora: a ilha nunca fica em branco de surpresa (closed.ts:59-83).
pub fn conteudo_fechada(estilo: EstiloFechada, agora: Agora, musica: Option<(&str, &str)>, i: Idioma) -> Option<ConteudoFechada> {
    let simples = |texto| Some(ConteudoFechada { texto, nota: false });
    match estilo {
        EstiloFechada::Eavy | EstiloFechada::Vazia | EstiloFechada::Escondida => None,
        EstiloFechada::Hora => simples(agora.hora_txt(i)),
        EstiloFechada::DataHora => simples(relogio_compacta(agora, i)),
        EstiloFechada::Musica => match musica {
            Some((titulo, artista)) if !titulo.is_empty() => {
                let texto = if artista.is_empty() { titulo.to_string() } else { format!("{titulo} · {artista}") };
                Some(ConteudoFechada { texto, nota: true })
            }
            _ => simples(agora.hora_txt(i)),
        },
    }
}

/// Relógio da compacta: data e hora (island.ts:1551-1554). Só aparece se ligado (showClock, padrão false; state.ts:183).
/// O Coucou junta com 2 espaços, mas `white-space: nowrap` os colapsa em 1 na tela (style.css:230,249).
pub fn relogio_compacta(agora: Agora, i: Idioma) -> String {
    format!("{} {}", agora.data_txt(i), agora.hora_txt(i))
}

/// Largura da ilha fechada para um texto de `texto_w` px (0 = sem texto); `extras` = nota e gap (closed.ts:86-90).
pub fn largura_fechada(texto_w: f32, extras: f32) -> f32 {
    if texto_w <= 0.0 {
        return 80.0; // CLOSED_MIN_W
    }
    (texto_w + extras + 2.0 * 16.0).ceil().clamp(80.0, 280.0) // CLOSED_PAD 16, CLOSED_MAX_W 280
}

#[cfg(test)]
mod testes {
    use super::*;

    const SAB: Agora = Agora { dia_semana: 6, dia: 29, mes: 11, hora: 9, minuto: 5 };

    const PT: Idioma = Idioma::Pt;

    #[test]
    fn hora_e_data_em_pt_br() {
        assert_eq!(SAB.hora_txt(PT), "09:05");
        assert_eq!(SAB.data_txt(PT), "sáb., 29 de nov.");
        assert_eq!(relogio_compacta(SAB, PT), "sáb., 29 de nov. 09:05");
    }

    #[test]
    fn texto_da_ilha_parada() {
        assert_eq!(SAB.parada_txt(PT), "09:05  sáb 29/11");
        assert_eq!(SAB.parada_txt(Idioma::En), "09:05 AM  Sat 11/29");
    }

    #[test]
    fn hora_e_data_em_en_us() {
        let en = Idioma::En;
        assert_eq!(relogio_compacta(SAB, en), "Sat, Nov 29 09:05 AM");
        let meia_noite = Agora { hora: 0, minuto: 7, ..SAB };
        assert_eq!(meia_noite.hora_txt(en), "12:07 AM");
        let tarde = Agora { hora: 13, minuto: 30, ..SAB };
        assert_eq!(tarde.hora_txt(en), "01:30 PM");
        assert_eq!(tarde.hora_txt(PT), "13:30");
    }

    #[test]
    fn padrao_so_o_eavy_sem_texto() {
        assert_eq!(EstiloFechada::default(), EstiloFechada::Eavy);
        assert_eq!(conteudo_fechada(EstiloFechada::Eavy, SAB, None, PT), None);
        assert_eq!(conteudo_fechada(EstiloFechada::Vazia, SAB, None, PT), None);
    }

    #[test]
    fn musica_com_nota_e_sem_musica_cai_na_hora() {
        let c = conteudo_fechada(EstiloFechada::Musica, SAB, Some(("Song", "Band")), PT).unwrap();
        assert_eq!(c, ConteudoFechada { texto: "Song · Band".into(), nota: true });
        let c = conteudo_fechada(EstiloFechada::Musica, SAB, Some(("Song", "")), PT).unwrap();
        assert_eq!(c.texto, "Song");
        let c = conteudo_fechada(EstiloFechada::Musica, SAB, None, PT).unwrap();
        assert_eq!(c, ConteudoFechada { texto: "09:05".into(), nota: false });
    }

    #[test]
    fn largura_entre_80_e_280() {
        assert_eq!(largura_fechada(0.0, 0.0), 80.0);
        assert_eq!(largura_fechada(10.0, 0.0), 80.0);
        assert_eq!(largura_fechada(60.2, 0.0), 93.0);
        assert_eq!(largura_fechada(900.0, 0.0), 280.0);
    }
}
