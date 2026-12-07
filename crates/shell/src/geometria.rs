//! Regras de posição da ilha, sem Windows.
//! Tudo em px físicos, menos o que diz DIP.

/// Retângulo em px físicos (left, top, right, bottom), como o RECT do Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn contem(&self, x: i32, y: i32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn largura(&self) -> i32 {
        self.r - self.l
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// HMONITOR como número (identidade).
    pub id: isize,
    pub r: Rect,
    pub primario: bool,
    pub dpi: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plano {
    /// Ilha visível neste monitor.
    Em(Monitor),
    /// Todos os monitores com janela maximizada (não é tela cheia): só o TRAÇO de 240 x 6 DIP no topo deste
    /// monitor, visível. O mouse na faixa revela a ilha (`Em`); ao sair, volta ao traço.
    Traco(Monitor),
    /// Sem monitor nenhum (não deveria acontecer): escondida.
    Escondida,
    /// Tela cheia: a interface é destruída (motivo para o log).
    Destruida(&'static str),
}

/// Faixa invisível que revela a ilha: 240 x 6 DIP no topo, centrada. Valor do Coucou
/// (MIT, Copyright (c) 2026 Louis Raillé): windows/src/core/layout.ts:71-72 e src/style.css:62-69.
/// Área de hover do mini notch (Eavely antigo, layout.rs:17): 58 x 6 DIP no topo; abre na hora ao entrar.
pub const FAIXA: (i32, i32) = (58, 6);
/// Zona "perto" (68 x 11 DIP, island.rs:509-513): com a ilha revelada, o mouse nela não a recolhe.
pub const FAIXA_PERTO: (i32, i32) = (68, 11);
/// Janela do traço (app maximizado): corpo preto 56 x 5 DIP + flares de 4 DIP de cada lado = 64 x 5 (island.rs:634,
/// `(bw + 2 * fl) * s`). A UI desenha o corpo dentro desta janela; sem a folga, os flares saem cortados.
pub const TRACO: (i32, i32) = (56 + 2 * 4, 5);
/// Margem da histerese: quem está dentro só sai passando 4 DIP além da borda (oscilação).
pub const HISTERESE: i32 = 4;
/// Eavely antigo (island.rs:637-674): a ilha revelada recolhe 1000 ms depois que o mouse sai.
pub const ATRASO_RECOLHER_MS: u32 = 1000;
/// Ilha aberta com CLIQUE num monitor com app maximizado: fica no mínimo 4 s depois de o mouse sair (3 a 5 s).
/// Aberta só pelo hover continua em [`ATRASO_RECOLHER_MS`].
pub const ATRASO_CLIQUE_MS: u32 = 4000;

/// Como a casca leva a janela de um plano a outro, para a mola rodar sempre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Troca {
    /// Aplica já (escondida, tela cheia, primeiro plano, mesmo lugar).
    Direto,
    /// Traço → ilha: aplica já (janela grande, ilha ainda fechada) e abre com a mola de abrir.
    AbrirDoTraco,
    /// A janela ainda mostra a ilha: fecha com a mola no lugar e só depois encolhe para o traço.
    FecharAntes,
    /// Mudou de monitor: recolhe DIRETO (sem mola de fechar) no velho, aplica no novo e entra recolhida com a
    /// mola de abrir (nunca reabre no modo de antes: a ilha expandida não volta expandida).
    TrocarMonitor,
}

/// Decide a [`Troca`] de `aplicado` (o plano que a janela mostra) para `novo`.
pub fn troca(aplicado: Option<Plano>, novo: Plano) -> Troca {
    match (aplicado, novo) {
        (Some(Plano::Traco(_)), Plano::Em(_)) => Troca::AbrirDoTraco,
        (Some(Plano::Em(_)), Plano::Traco(_)) => Troca::FecharAntes,
        (Some(Plano::Em(a)), Plano::Em(b)) if a.id != b.id => Troca::TrocarMonitor,
        _ => Troca::Direto,
    }
}

/// DIP → px físicos, arredondado.
pub fn escala(v: i32, dpi: u32) -> i32 {
    (v * dpi as i32 + 48) / 96
}

/// Monitor fixo escolhido nas Configurações: a ilha só enxerga ele (traço, faixa e tela cheia dele).
/// Sem escolha, ou com o escolhido desligado: todos (automático).
pub fn so_o_fixo(mut mons: Vec<Monitor>, fixo: Option<isize>) -> Vec<Monitor> {
    if let Some(id) = fixo
        && mons.iter().any(|m| m.id == id)
    {
        mons.retain(|m| m.id == id);
    }
    mons
}

/// Tela cheia → destrói; revelada pela faixa → fica nela; senão o primeiro monitor livre
/// (primário antes); todos ocupados (maximizados) → traço no primário. `mons` vem com o primário primeiro.
pub fn decidir(mons: &[Monitor], ocupados: &[isize], tela_cheia: Option<&'static str>, revelada: Option<isize>) -> Plano {
    if let Some(motivo) = tela_cheia {
        return Plano::Destruida(motivo);
    }
    if let Some(m) = revelada.and_then(|r| mons.iter().find(|m| m.id == r)) {
        return Plano::Em(*m);
    }
    if let Some(m) = mons.iter().find(|m| !ocupados.contains(&m.id)) {
        return Plano::Em(*m);
    }
    mons.first().map_or(Plano::Escondida, |m| Plano::Traco(*m))
}

/// Ponto dentro de um retângulo (w x h DIP) no topo do monitor, centrado na horizontal.
pub fn no_topo(x: i32, y: i32, m: &Monitor, (w, h): (i32, i32)) -> bool {
    let centro = (m.r.l + m.r.r) / 2;
    (x - centro).abs() < escala(w, m.dpi) / 2 && y >= m.r.t && y < m.r.t + escala(h, m.dpi)
}

/// Área estável da ilha revelada: pílula ∪ zona "perto" (68 x 11), alargada pela `margem` (DIP) quando o mouse já está dentro.
pub fn na_area(x: i32, y: i32, m: &Monitor, pilula: (i32, i32), margem: i32) -> bool {
    let (pw, ph) = pilula;
    let (fw, fh) = FAIXA_PERTO;
    no_topo(x, y, m, (pw + 2 * margem, ph + margem)) || no_topo(x, y, m, (fw + 2 * margem, fh + margem))
}

/// O WH_MOUSE_LL entrega a posição antes de o Windows prender o cursor (y = -1 contra a borda).
/// Ponto fora de todos os monitores é preso ao mais próximo, como o cursor.
pub fn prender_ponto(x: i32, y: i32, mons: &[Monitor]) -> (i32, i32) {
    if mons.is_empty() || mons.iter().any(|m| m.r.contem(x, y)) {
        return (x, y);
    }
    let dist = |r: &Rect| {
        let dx = (r.l - x).max(0).max(x - (r.r - 1));
        let dy = (r.t - y).max(0).max(y - (r.b - 1));
        dx as i64 * dx as i64 + dy as i64 * dy as i64
    };
    let r = mons.iter().map(|m| m.r).min_by_key(dist).unwrap();
    (x.clamp(r.l, r.r - 1), y.clamp(r.t, r.b - 1))
}

/// Canto de cima, à esquerda, de uma janela de `w_px` de largura centrada no topo do monitor.
pub fn centro_topo(m: &Monitor, w_px: i32) -> (i32, i32) {
    (m.r.l + (m.r.largura() - w_px) / 2, m.r.t)
}

/// Janela em primeiro plano cobre algum monitor inteiro (vídeo e jogo sem borda).
pub fn cobre_monitor(j: &Rect, mons: &[Monitor]) -> bool {
    mons.iter().any(|m| j.l <= m.r.l && j.t <= m.r.t && j.r >= m.r.r && j.b >= m.r.b)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn mon(id: isize, l: i32, r: i32, primario: bool, dpi: u32) -> Monitor {
        Monitor { id, r: Rect { l, t: 0, r, b: 1080 }, primario, dpi }
    }
    fn dois() -> Vec<Monitor> {
        vec![mon(1, 0, 1920, true, 96), mon(2, 1920, 3286, false, 144)]
    }

    #[test]
    fn decide_monitor_livre_escondida_e_tela_cheia() {
        let m = dois();
        assert_eq!(decidir(&m, &[], None, None), Plano::Em(m[0]));
        assert_eq!(decidir(&m, &[1], None, None), Plano::Em(m[1]), "primário ocupado: vai pro outro");
        assert_eq!(decidir(&m, &[1, 2], None, None), Plano::Traco(m[0]), "maximizado em todos: o traço, no primário");
        assert_eq!(decidir(&[], &[], None, None), Plano::Escondida, "sem monitor nenhum");
        assert_eq!(decidir(&m, &[1, 2], None, Some(1)), Plano::Em(m[0]), "revelada fica no ocupado");
        assert_eq!(decidir(&m, &[], Some("D3D"), Some(1)), Plano::Destruida("D3D"), "tela cheia vence");
        assert_eq!(decidir(&m, &[], None, Some(99)), Plano::Em(m[0]), "revelada num monitor que sumiu");
        // Monitor fixo: fica nele mesmo ocupado (traço); desligado, volta ao automático.
        assert_eq!(so_o_fixo(m.to_vec(), Some(2)), vec![m[1]]);
        assert_eq!(decidir(&so_o_fixo(m.to_vec(), Some(2)), &[2], None, None), Plano::Traco(m[1]));
        assert_eq!(so_o_fixo(m.to_vec(), Some(99)), m.to_vec());
        assert_eq!(so_o_fixo(m.to_vec(), None), m.to_vec());
    }

    #[test]
    fn faixa_so_no_centro_do_topo() {
        let m = mon(1, 0, 1920, true, 96);
        assert!(no_topo(960, 0, &m, FAIXA));
        assert!(no_topo(935, 5, &m, FAIXA));
        assert!(!no_topo(930, 0, &m, FAIXA), "borda lateral exata (58 DIP) fica fora");
        assert!(!no_topo(960, 6, &m, FAIXA));
        assert!(!no_topo(10, 0, &m, FAIXA), "canto não revela");
        let m150 = mon(2, 0, 1920, true, 144);
        assert!(no_topo(960 + 42, 8, &m150, FAIXA), "DIP vira px pelo DPI");
    }

    #[test]
    fn troca_de_plano_fecha_antes_de_encolher_ou_mudar_de_monitor() {
        let m = dois();
        let (em0, em1, tr0) = (Plano::Em(m[0]), Plano::Em(m[1]), Plano::Traco(m[0]));
        assert_eq!(troca(Some(tr0), em0), Troca::AbrirDoTraco, "traço → ilha abre com a mola");
        assert_eq!(troca(Some(em0), tr0), Troca::FecharAntes, "ilha → traço fecha antes de encolher");
        assert_eq!(troca(Some(em1), em0), Troca::TrocarMonitor, "troca de monitor: recolhe direto, entra recolhida");
        assert_eq!(troca(Some(em0), em0), Troca::Direto);
        assert_eq!(troca(None, em0), Troca::Direto, "primeiro plano");
        assert_eq!(troca(Some(em0), Plano::Destruida("D3D")), Troca::Direto, "tela cheia some na hora");
        assert_eq!(troca(Some(tr0), Plano::Escondida), Troca::Direto);
    }

    #[test]
    fn traco_cabe_o_corpo_e_os_flares() {
        assert_eq!(TRACO, (64, 5), "56 de corpo + 4 de flare de cada lado, altura 5");
    }

    #[test]
    fn histerese_de_4_dip_na_saida() {
        let m = mon(1, 0, 1920, true, 96);
        let pilula = (288, 32);
        // Logo abaixo da pílula: fora sem margem, dentro com a margem de quem já estava dentro.
        assert!(!na_area(960, 33, &m, pilula, 0));
        assert!(na_area(960, 33, &m, pilula, HISTERESE));
        assert!(!na_area(960, 36, &m, pilula, HISTERESE));
    }

    #[test]
    fn ponto_fora_da_tela_e_preso() {
        let m = dois();
        assert_eq!(prender_ponto(960, -1, &m), (960, 0), "y = -1 do gancho contra a borda");
        assert_eq!(prender_ponto(5000, 500, &m), (3285, 500));
        assert_eq!(prender_ponto(100, 100, &m), (100, 100));
    }

    #[test]
    fn centro_e_tela_cheia() {
        let m = dois();
        assert_eq!(centro_topo(&m[1], 1080), (1920 + (1366 - 1080) / 2, 0));
        assert!(cobre_monitor(&Rect { l: -8, t: -8, r: 1928, b: 1088 }, &m));
        assert!(!cobre_monitor(&Rect { l: 0, t: 0, r: 1920, b: 1040 }, &m), "maximizada com a barra não cobre");
    }
}
