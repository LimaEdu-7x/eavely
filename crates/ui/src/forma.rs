//! Porte do Coucou (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou):
//! windows/src/core/layout.ts, island/fsm.ts, island/island.ts e island/update.ts.
//!
//! Forma da ilha: FSM (porte de src/island/fsm.ts), tamanhos por vista (src/core/layout.ts)
//! e a animação entre eles (mola 0,5/0,72 ao crescer, closeCurve 340 ms ao encolher; anim.ts).
//! Caminhos do Coucou relativos a coucou/windows/. Sem Makepad: o relógio entra por argumento (ms).
//! Fora da v1: a saudação (`coucou`). "Abrir ao passar o mouse" entra.

use eavely_core::{Acao, Estado, Instante, TipoAviso};

/// Painel fixo (layout.ts:58-59). A ilha fica centrada no topo dele.
pub const PAINEL_W: f32 = 720.0;
pub const PAINEL_H: f32 = 320.0;
pub(crate) const NOTCH_W: f32 = 184.0; // layout.ts:62 (fechada "escondida")
const COMPACT_W: f32 = 288.0; // layout.ts:64
const NOTCH_H: f32 = 32.0; // layout.ts:63
/// Largura da fechada quando parada: a da compacta, para o hover não mover o Eavy nem o relógio.
pub const LARGURA_PARADA: f32 = COMPACT_W;
const EXPANDED_W: f32 = 640.0; // layout.ts:65
const ROUNDED_CORNER: f32 = 14.0; // layout.ts:67
const EXPANDED_CORNER: f32 = 22.0; // layout.ts:68
const CLOSED_W: f32 = 80.0; // closed.ts:24 (só o Eavy, padrão `mochi`)
const CLOSED_H: f32 = 24.0; // closed.ts:23
const CLOSED_R: f32 = 10.0; // island.ts:858
/// Margem do teste "mouse dentro da ilha" (island.ts:47).
pub const MARGEM_MOUSE: f32 = 14.0;
const PETIT_HIDE_MS: Instante = 60_000; // fsm.ts:25
/// Quanto a compacta fica revelada por um aviso de HUD (o HUD em si dura `HUD_MS` = 1,5 s). Desenho nosso.
const HUD_REVELA_MS: Instante = 2_500;
const HOME_COLLAPSE_MS: Instante = 15_000; // fsm.ts:53
const HOVER_OPEN_MS: Instante = 500; // fsm.ts:40
const HOVER_CLOSE_MS: Instante = 600; // fsm.ts:38
/// Transição de opacidade do #content: 0,2 s ease-in-out (style.css:305).
const CONTEUDO_S: f32 = 0.2;

/// Estado da FSM (fsm.ts:4, sem `coucou`). Hidden = ilha fechada (o Eavy pequeno no topo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Fechada,
    Compacta,
    Aberta,
}

/// Vista da ilha aberta. Altura: layout.ts:74-107; pergunta com opções: layout.ts:114, island.ts:861-863.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vista {
    Overview,
    Vazia,
    Aprovacao,
    Pergunta { opcoes: bool },
    Terminou,
    /// Cartão da atualização: a pergunta da 1ª vez, a versão nova, o download ou o erro.
    Atualizacao,
    Tonto,
    Upload,
    /// Originais do Eavely.
    Tarefas,
    Pomodoro,
    /// Configurações (engrenagem do cabeçalho): Pomodoro, sistema e atalho. Não é aba; fecha com ✕ ou Esc.
    Configuracoes,
}

impl Vista {
    pub fn altura(self) -> f32 {
        match self {
            Vista::Pergunta { opcoes: true } | Vista::Tarefas => 200.0,
            // Ajustes rápidos: 3 chaves de 27, a linha do Pomodoro e o botão "Todas as configurações".
            Vista::Configuracoes => 214.0,
            // Pomodoro: cabeçalho, tempo, barra, botões e chips; o painel Personalizado (4 linhas de 28) cabe acima
            // dos chips. 250, e não 232: com 232 as linhas do painel entravam por cima dos chips.
            Vista::Pomodoro => 250.0,
            Vista::Upload => 176.0,
            _ => 160.0,
        }
    }
}

/// Retângulo atual da ilha em DIP, relativo ao canto superior esquerdo do painel 720 × 320.
/// Só os cantos de BAIXO são arredondados (`raio`). Muda a cada quadro da animação.
/// Para a casca (crates/shell) ajustar janela e região.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RetanguloIlha {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub raio: f32,
}

// ── Curvas e mola (anim.ts) ───────────────────────────────────────────────────

/// cubic-bezier por bisseção, 12 iterações (anim.ts:25-41).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let cx = |t: f32| (1.0 - t).powi(2) * 3.0 * t * x1 + 3.0 * (1.0 - t) * t * t * x2 + t.powi(3);
    let cy = |t: f32| (1.0 - t).powi(2) * 3.0 * t * y1 + 3.0 * (1.0 - t) * t * t * y2 + t.powi(3);
    let (mut lo, mut hi, mut t) = (0.0f32, 1.0f32, x);
    for _ in 0..12 {
        if cx(t) < x { lo = t } else { hi = t }
        t = (lo + hi) / 2.0;
    }
    cy(t)
}

/// Mola (anim.ts:49-89), integrada em passos de 1/240 s.
#[derive(Clone, Debug)]
pub(crate) struct Mola {
    pub(crate) valor: f32,
    pub(crate) alvo: f32,
    pub(crate) vel: f32,
    /// Rigidez e amortecimento (mola do estilingue do Eavely antigo: abrir k 144 c 10,6; fechar k 272 c 21).
    k: f32,
    c: f32,
}

/// Mola ao abrir (k 144, c 10,6) e ao fechar (k 272, c 21): estilingue, com overshoot.
const MOLA_ABRIR: (f32, f32) = (144.0, 10.6);
const MOLA_FECHAR: (f32, f32) = (272.0, 21.0);

impl Mola {
    pub(crate) fn new(v: f32) -> Self {
        Mola { valor: v, alvo: v, vel: 0.0, k: MOLA_ABRIR.0, c: MOLA_ABRIR.1 }
    }
    /// Escolhe a mola do sentido: fechar (encolher) usa a mais rígida.
    pub(crate) fn sentido(&mut self, fechando: bool) {
        (self.k, self.c) = if fechando { MOLA_FECHAR } else { MOLA_ABRIR };
    }
    pub(crate) fn assentou(&self) -> bool {
        (self.alvo - self.valor).abs() < 0.01 && self.vel.abs() < 0.05
    }
    pub(crate) fn passo(&mut self, dt: f32) {
        let n = (dt * 240.0).ceil().max(1.0) as usize;
        let h = dt / n as f32;
        for _ in 0..n {
            let acc = self.k * (self.alvo - self.valor) - self.c * self.vel;
            self.vel += acc * h;
            self.valor += self.vel * h;
        }
    }
}

/// Valor que cresce com mola e encolhe com curva (anim.ts:95-155, island.ts:867-879).
#[derive(Clone, Debug)]
struct Animado {
    mola: Mola,
    /// Some((de, para, início s)) = curva de 340 ms em andamento.
    curva: Option<(f32, f32, f64)>,
    andando: bool,
}

impl Animado {
    fn new(v: f32) -> Self {
        Animado { mola: Mola::new(v), curva: None, andando: false }
    }
    fn valor(&self) -> f32 {
        self.mola.valor
    }
    /// Estilingue: abrir e fechar usam a mesma mola (com overshoot nos dois sentidos). A curva de 340 ms
    /// (closeCurve) não é mais disparada; o ramo de `passo` que a lê fica sem uso até uma limpeza.
    fn ir(&mut self, v: f32, encolhendo: bool, _t: f64) {
        self.mola.alvo = v;
        self.andando = true;
        self.curva = None;
        self.mola.sentido(encolhendo);
    }
    fn passo(&mut self, dt: f32, t: f64) {
        if !self.andando {
            return;
        }
        match self.curva {
            Some((de, para, ini)) => {
                let p = (((t - ini) as f32) / 0.340).clamp(0.0, 1.0);
                self.mola.valor = de + (para - de) * cubic_bezier(0.45, 0.0, 0.2, 1.0, p); // closeCurve, anim.ts:16
                if p >= 1.0 {
                    self.mola.valor = para; // a bisseção para em 0,99999
                    self.curva = None;
                    self.andando = false;
                }
            }
            None => {
                self.mola.passo(dt);
                if self.mola.assentou() {
                    self.mola.valor = self.mola.alvo;
                    self.mola.vel = 0.0;
                    self.andando = false;
                }
            }
        }
    }
}

/// Fade do HUD de volume, ida ou volta: 150 ms apagando + 150 ms acendendo.
const HUD_FADE_S: f32 = 0.3;
const EASE_IN_OUT: [f32; 4] = [0.42, 0.0, 0.58, 1.0];
const EASE_IN: [f32; 4] = [0.42, 0.0, 1.0, 1.0];
const EASE_OUT: [f32; 4] = [0.0, 0.0, 0.58, 1.0];
const LINEAR: [f32; 4] = [0.0, 0.0, 1.0, 1.0];
/// "Reduzir movimento": todo fade vira 120 ms linear.
const REDUZIDO_S: f32 = 0.12;

/// Transição CSS de opacidade: sai do valor atual, com atraso e curva.
#[derive(Clone, Copy, Debug)]
struct Fade {
    de: f32,
    para: f32,
    ini: f64,
    dur: f32,
    atraso: f32,
    curva: [f32; 4],
}

impl Fade {
    fn parado(v: f32) -> Self {
        Fade { de: v, para: v, ini: 0.0, dur: 1.0, atraso: 0.0, curva: EASE_IN_OUT }
    }
    fn valor(&self, t: f64) -> f32 {
        let p = ((((t - self.ini) as f32) - self.atraso) / self.dur).clamp(0.0, 1.0);
        if p >= 1.0 {
            return self.para; // a bisseção para em 0,99999
        }
        let [x1, y1, x2, y2] = self.curva;
        self.de + (self.para - self.de) * cubic_bezier(x1, y1, x2, y2, p)
    }
    fn ativo(&self, t: f64) -> bool {
        self.de != self.para && ((t - self.ini) as f32) < self.atraso + self.dur
    }
    fn ir(&mut self, para: f32, t: f64, dur: f32, atraso: f32, curva: [f32; 4]) {
        if para != self.para {
            *self = Fade { de: self.valor(t), para, ini: t, dur, atraso, curva };
        }
    }
}

// ── Forma ─────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct Forma {
    modo: Modo,
    vista: Vista,
    /// Alerta esperando resposta: a ilha não fecha sozinha (fsm.ts:31,166,175).
    presa: bool,
    petit_hide: Option<Instante>,
    home_collapse: Option<Instante>,
    /// "Abrir ao passar o mouse" (Configurações → Geral; desligado de fábrica, fsm.ts:32-36).
    pub abrir_no_hover: bool,
    /// Quanto a ilha aberta espera, depois de o mouse sair, para recolher (Configurações; `Ajustes.recolher_s`).
    pub recolher_ms: Instante,
    /// O que o cartão de atualização tem a dizer ("?" ou a versão); `None`: nada.
    oferta: Option<String>,
    /// Chaves dos HUDs (Configurações, página 2; ligadas de fábrica). Copiadas do núcleo a cada quadro.
    pub hud_volume: bool,
    pub hud_bateria: bool,
    /// Qual HUD é o último aviso (volume; senão, bateria) e o volume do aviso anterior, para saber o que mudou.
    pub hud_e_volume: bool,
    hud_vol: Option<(u8, bool)>,
    /// "Reduzir movimento" (desligado de fábrica): troca direta de tamanho
    /// e fades de 120 ms lineares.
    pub reduzir_movimento: bool,
    /// App maximizado: a ilha abre pelo traço (ver `mouse_entrou`). Copiado da casca a cada quadro.
    pub traco: bool,
    /// Ilha parada (nada acontecendo): Eavy na ponta esquerda e o relógio na direita. Escrito pelo desenho.
    pub parada: bool,
    /// A ilha abriu pelo traço: recolhe 1000 ms depois de o mouse sair.
    veio_do_traco: bool,
    /// Tocando algo: a vista inicial vira o overview com o cartão de mídia, de 160 como o Coucou.
    com_midia: bool,
    /// Aberta pelo hover, até o usuário clicar dentro (fsm.ts:41-44).
    por_hover: bool,
    hover_open: Option<Instante>,
    w: Animado,
    h: Animado,
    r: Animado,
    /// Opacidade do #content (style.css:305), da linha da fechada (style.css:252-259) e do relógio da compacta (style.css:233).
    conteudo: Fade,
    texto_fechada: Fade,
    relogio: Fade,
    /// Entrada/saída do HUD (0 a 1) e o nível da barra de volume (0 a 1).
    hud_fade: Fade,
    hud_nivel: Fade,
    /// #header: some na vista tonto, 0,2 s ease-in-out (views.ts:172, style.css:314).
    cabecalho: Fade,
    /// Tamanho da ilha fechada (w, h, r): muda com o texto e com o estilo "escondida" (`set_fechada`).
    fechada: (f32, f32, f32),
    /// Último instante visto (ms) e quantos avisos o Estado tinha.
    t: Instante,
    avisos: usize,
    /// Último `hud.ultimo_aviso_ms` visto: um valor novo revela a ilha fechada (volume e bateria).
    hud: Option<u64>,
    /// Último `aberta_pelo_usuario` visto: só a subida reabre (ex.: interface recriada depois da tela cheia).
    aberta_usuario: bool,
    /// Linhas de ladrilhos da prateleira (1 = 176 px; cada linha a mais soma 88 px). Ver `set_linhas`.
    linhas: u32,
}

impl Forma {
    /// Começa assentada (sem animação) no modo pedido.
    pub fn new(modo: Modo, vista: Vista) -> Self {
        let mut f = Forma {
            modo,
            vista,
            presa: false,
            linhas: 1,
            petit_hide: None,
            home_collapse: None,
            abrir_no_hover: false,
            recolher_ms: HOME_COLLAPSE_MS,
            oferta: None,
            reduzir_movimento: false,
            traco: false,
            parada: false,
            veio_do_traco: false,
            com_midia: false,
            por_hover: false,
            hover_open: None,
            w: Animado::new(0.0),
            h: Animado::new(0.0),
            r: Animado::new(0.0),
            conteudo: Fade::parado(0.0),
            texto_fechada: Fade::parado(0.0),
            relogio: Fade::parado(0.0),
            hud_fade: Fade::parado(0.0),
            hud_nivel: Fade::parado(0.0),
            cabecalho: Fade::parado(if vista == Vista::Tonto { 0.0 } else { 1.0 }),
            fechada: (CLOSED_W, CLOSED_H, CLOSED_R),
            t: 0,
            avisos: 0,
            hud: None,
            hud_volume: true,
            hud_bateria: true,
            hud_e_volume: false,
            hud_vol: None,
            aberta_usuario: false,
        };
        let (w, h, r) = f.alvo();
        f.w = Animado::new(w);
        f.h = Animado::new(h);
        f.r = Animado::new(r);
        let um = |m: Modo| if modo == m { 1.0 } else { 0.0 };
        f.conteudo = Fade::parado(um(Modo::Aberta));
        f.texto_fechada = Fade::parado(um(Modo::Fechada));
        f.relogio = Fade::parado(um(Modo::Compacta));
        f
    }

    /// Ilha fechada com texto de largura `Some(w)` (use `fechada::largura_fechada`; só o Eavy = 80),
    /// ou `None` = escondida, entra na borda (layout.ts:127-130). Encolhe/cresce com a curva (island.ts:1563-1564);
    /// `animar = false` só na 1ª medida (a ilha já nasce do tamanho do texto).
    pub fn set_fechada(&mut self, largura: Option<f32>, animar: bool) {
        let novo = match largura {
            Some(w) => (w, CLOSED_H, CLOSED_R),
            None => (NOTCH_W, 0.0, ROUNDED_CORNER),
        };
        if novo == self.fechada {
            return;
        }
        self.fechada = novo;
        if self.modo != Modo::Fechada {
            return;
        }
        if animar {
            self.animar(true);
        } else {
            let (w, h, r) = novo;
            (self.w, self.h, self.r) = (Animado::new(w), Animado::new(h), Animado::new(r));
        }
    }

    pub fn modo(&self) -> Modo {
        self.modo
    }
    /// Alerta esperando resposta (pedido ou pergunta).
    pub fn presa(&self) -> bool {
        self.presa
    }
    pub fn vista(&self) -> Vista {
        self.vista
    }

    /// Tamanho-alvo (island.ts:856-865).
    fn alvo(&self) -> (f32, f32, f32) {
        match self.modo {
            Modo::Fechada => self.fechada,
            Modo::Compacta => (COMPACT_W, NOTCH_H, ROUNDED_CORNER),
            Modo::Aberta => {
                let h = if self.com_midia && self.vista == Vista::Tarefas { 160.0 } else { self.altura_vista() }; // layout.ts:75
                (EXPANDED_W, h, EXPANDED_CORNER)
            }
        }
    }

    pub fn retangulo(&self) -> RetanguloIlha {
        let w = self.w.valor();
        RetanguloIlha { x: (PAINEL_W - w) / 2.0, y: 0.0, w, h: self.h.valor(), raio: self.r.valor() }
    }

    fn ts(&self) -> f64 {
        self.t as f64 / 1000.0
    }

    pub fn opacidade_conteudo(&self) -> f32 {
        self.conteudo.valor(self.ts())
    }
    /// Linha de texto da ilha fechada (só desenha se o estilo tiver texto).
    pub fn opacidade_texto_fechada(&self) -> f32 {
        self.texto_fechada.valor(self.ts())
    }
    /// Relógio da compacta (só desenha se "mostrar relógio" estiver ligado).
    pub fn opacidade_relogio(&self) -> f32 {
        self.relogio.valor(self.ts())
    }
    /// Cabeçalho da ilha aberta: mora no #content (some com ele) e some também no tonto.
    pub fn opacidade_cabecalho(&self) -> f32 {
        self.opacidade_conteudo() * self.cabecalho.valor(self.ts())
    }

    /// HUD na tela ou não. O de volume entra e sai em fade e a barra corre 150 ms até o nível (o do Eavely antigo);
    /// o de bateria troca direto. Aparecendo do zero, a barra já nasce no nível.
    pub fn hud_ir(&mut self, ligado: bool, volume: bool, nivel: f32) {
        let (t, alvo) = (self.ts(), if ligado { 1.0 } else { 0.0 });
        if !volume {
            self.hud_fade = Fade::parado(alvo);
            return;
        }
        if ligado {
            if self.reduzir_movimento || self.hud_fade.valor(t) == 0.0 {
                self.hud_nivel = Fade::parado(nivel);
            } else {
                self.hud_nivel.ir(nivel, t, 0.15, 0.0, EASE_OUT);
            }
        }
        let dur = if self.reduzir_movimento { REDUZIDO_S } else { HUD_FADE_S };
        self.hud_fade.ir(alvo, t, dur, 0.0, LINEAR);
    }
    /// Progresso do HUD: a 1ª metade apaga o que estava na linha, a 2ª acende o HUD (nunca sobrepõe).
    pub fn progresso_hud(&self) -> f32 {
        self.hud_fade.valor(self.ts())
    }
    pub fn nivel_hud(&self) -> f32 {
        self.hud_nivel.valor(self.ts())
    }

    /// Algo anima? Falso = a interface pode dormir até `proximo_prazo`.
    pub fn animando(&self) -> bool {
        let t = self.ts();
        let fade = [self.conteudo, self.texto_fechada, self.relogio, self.cabecalho, self.hud_fade, self.hud_nivel].iter().any(|f| f.ativo(t));
        self.w.andando || self.h.andando || self.r.andando || fade
    }

    /// Próximo temporizador da FSM (para o `idle_for`).
    pub fn proximo_prazo(&self) -> Option<Instante> {
        [self.petit_hide, self.home_collapse, self.hover_open].into_iter().flatten().min()
    }

    fn transicao(&mut self, para: Modo) {
        if para == self.modo {
            return;
        }
        let ordem = |m: Modo| m as u8;
        let encolhendo = ordem(para) < ordem(self.modo);
        self.modo = para;
        self.animar(encolhendo);
        let (t, um) = (self.ts(), |m: Modo| if para == m { 1.0 } else { 0.0 });
        if self.reduzir_movimento {
            for (fade, v) in [(&mut self.conteudo, um(Modo::Aberta)), (&mut self.relogio, um(Modo::Compacta)), (&mut self.texto_fechada, um(Modo::Fechada))] {
                fade.ir(v, t, REDUZIDO_S, 0.0, LINEAR);
            }
            return;
        }
        self.conteudo.ir(um(Modo::Aberta), t, CONTEUDO_S, 0.0, EASE_IN_OUT);
        self.relogio.ir(um(Modo::Compacta), t, 0.25, 0.0, EASE_IN_OUT);
        // .on: 0,3 s ease-out depois de 0,12 s; sem .on: 0,18 s ease-in (style.css:252-259)
        if para == Modo::Fechada {
            self.texto_fechada.ir(1.0, t, 0.3, 0.12, EASE_OUT);
        } else {
            self.texto_fechada.ir(0.0, t, 0.18, 0.0, EASE_IN);
        }
    }

    fn animar(&mut self, encolhendo: bool) {
        let (w, h, r) = self.alvo();
        if self.reduzir_movimento {
            (self.w, self.h, self.r) = (Animado::new(w), Animado::new(h), Animado::new(r)); // troca direta (§5)
            return;
        }
        let t = self.t as f64 / 1000.0;
        self.w.ir(w, encolhendo, t);
        self.h.ir(h, encolhendo, t);
        self.r.ir(r, encolhendo, t);
    }

    fn cancelar(&mut self) {
        self.petit_hide = None;
        self.home_collapse = None;
        self.hover_open = None;
    }

    /// Abertura forçada (alerta, Esc, clique, estado do núcleo) zera o "aberta pelo hover".
    fn forcar(&mut self, para: Modo) {
        self.por_hover = false;
        self.veio_do_traco = false;
        self.cancelar();
        self.transicao(para);
    }

    fn agendar_hover_open(&mut self) {
        if self.abrir_no_hover && !self.presa {
            self.hover_open = Some(self.t + HOVER_OPEN_MS);
        }
    }

    // Entradas (fsm.ts:67-158) --------------------------------------------------

    /// Mouse em coordenadas do painel (DIP). Faz o entrou/saiu com a margem do Coucou.
    pub fn mouse(&mut self, x: f32, y: f32, dentro_antes: bool) -> bool {
        let r = self.retangulo();
        let m = MARGEM_MOUSE;
        let dentro = x >= r.x - m && x <= r.x + r.w + m && y >= r.y - m && y <= r.y + r.h + m;
        if dentro && !dentro_antes {
            self.mouse_entrou();
        }
        if !dentro && dentro_antes {
            self.mouse_saiu();
        }
        dentro
    }

    pub fn mouse_entrou(&mut self) {
        match self.modo {
            // Traço (app maximizado): o mouse no traço abre na hora, e a ilha recolhe 1000 ms
            // depois de sair (`veio_do_traco`).
            // Só no modo "abrir passando o mouse"; no modo clique, o traço mostra a compacta e o clique abre.
            Modo::Fechada if self.traco && self.abrir_no_hover => {
                self.cancelar();
                self.transicao(Modo::Aberta);
                self.por_hover = true;
                self.veio_do_traco = true;
            }
            Modo::Fechada => {
                self.cancelar();
                self.transicao(Modo::Compacta);
                self.agendar_hover_open();
            }
            Modo::Compacta => {
                self.petit_hide = None;
                self.agendar_hover_open();
            }
            Modo::Aberta => self.home_collapse = None,
        }
    }

    pub fn mouse_saiu(&mut self) {
        self.hover_open = None;
        if self.presa {
            return;
        }
        match self.modo {
            Modo::Fechada => {}
            Modo::Compacta => self.petit_hide = Some(self.t + PETIT_HIDE_MS),
            Modo::Aberta => {
                let ms = if self.veio_do_traco {
                    1_000
                } else if self.por_hover {
                    HOVER_CLOSE_MS
                } else {
                    self.recolher_ms
                };
                self.home_collapse = Some(self.t + ms);
            }
        }
    }

    /// Clique na compacta abre. Abrir de propósito vai ao núcleo (sobrevive à tela cheia); hover e
    /// recolher automático não vão. Clique dentro da aberta pelo hover a
    /// torna uma aberta normal (fsm.ts:133-138).
    pub fn clique(&mut self) -> Option<Acao> {
        match self.modo {
            Modo::Compacta => {
                self.forcar(Modo::Aberta);
                Some(Acao::AbrirIlha)
            }
            Modo::Aberta if self.por_hover => {
                self.por_hover = false;
                self.veio_do_traco = false; // clicou: vale a regra do clique (4 s no monitor maximizado), não a de 1 s
                if self.home_collapse.is_some() {
                    self.home_collapse = Some(self.t + self.recolher_ms);
                }
                Some(Acao::AbrirIlha)
            }
            _ => None,
        }
    }

    /// Abrir pelo teclado ou pelo Narrador (Enter, "apertar"), de qualquer modo. É de propósito: vai ao núcleo.
    pub fn abrir(&mut self) -> Option<Acao> {
        if self.modo == Modo::Aberta {
            return self.clique(); // aberta pelo hover vira aberta normal
        }
        self.forcar(Modo::Aberta);
        Some(Acao::AbrirIlha)
    }

    /// Esc com a ilha aberta: dobra para compacta; um alerta continua esperando (island.ts:1091-1095).
    pub fn escape(&mut self) -> Option<Acao> {
        if self.modo != Modo::Aberta {
            return None;
        }
        self.forcar(Modo::Compacta);
        Some(Acao::FecharIlha)
    }

    /// Começou/parou de tocar: a vista inicial muda de 200 (só tarefas) para 160 (overview com mídia).
    pub fn set_midia(&mut self, on: bool) {
        if self.com_midia != on {
            self.com_midia = on;
            if self.modo == Modo::Aberta && self.vista == Vista::Tarefas {
                self.animar(on);
            }
        }
    }

    /// Altura da vista; a prateleira cresce 88 px por linha de ladrilhos além da primeira (shortcut: sem teto próprio, o teto é o do app).
    fn altura_vista(&self) -> f32 {
        if self.vista == Vista::Upload { 176.0 + 88.0 * (self.linhas.max(1) - 1) as f32 } else { self.vista.altura() }
    }

    /// Quantas linhas de ladrilhos a prateleira tem agora. Muda a altura com mola, se a ilha estiver aberta na prateleira.
    pub fn set_linhas(&mut self, n: u32) {
        let n = n.max(1);
        if self.linhas == n {
            return;
        }
        self.linhas = n;
        if self.modo == Modo::Aberta && self.vista == Vista::Upload {
            self.animar(false);
        }
    }

    /// Troca de vista: a ilha aberta cresce/encolhe para a nova altura com mola.
    pub fn set_vista(&mut self, v: Vista) {
        if self.vista == v {
            return;
        }
        self.vista = v;
        let t = self.ts();
        let (dur, curva) = if self.reduzir_movimento { (REDUZIDO_S, LINEAR) } else { (0.2, EASE_IN_OUT) };
        self.cabecalho.ir(if v == Vista::Tonto { 0.0 } else { 1.0 }, t, dur, 0.0, curva);
        if self.modo == Modo::Aberta {
            self.animar(false);
        }
    }

    /// Atualização (island/update.ts `offer`): oferta nova abre a ilha no cartão, se nada mais estiver nela;
    /// um pedido de permissão ou pergunta vem sempre antes. Sem oferta, o cartão sai.
    pub fn oferecer(&mut self, oferta: Option<String>) {
        if self.oferta == oferta {
            return;
        }
        self.oferta = oferta;
        if self.presa {
            return;
        }
        let livre = matches!(self.vista, Vista::Overview | Vista::Tarefas | Vista::Atualizacao);
        if self.oferta.is_some() && livre && self.modo != Modo::Aberta {
            self.set_vista(Vista::Atualizacao);
            self.forcar(Modo::Aberta);
            self.home_collapse = Some(self.t + self.recolher_ms);
        } else if self.oferta.is_none() && self.vista == Vista::Atualizacao {
            self.set_vista(Vista::Tarefas);
        }
    }

    /// Lê o Estado do núcleo. Alerta (pedido ou qualquer pergunta; core f6e984d) abre e prende (forceHome);
    /// fim do alerta dobra para compacta (forcePetit); aviso novo sem resposta só revela (reveal).
    /// "Terminou" é discreto: revela, não abre.
    pub fn ler(&mut self, e: &Estado) {
        let pergunta = e.avisos.iter().find_map(|a| match &a.tipo {
            TipoAviso::Pergunta { questoes } => Some(questoes.iter().any(|q| !q.opcoes.is_empty())),
            _ => None,
        });
        let alerta = if !e.pendentes.is_empty() {
            Some(Vista::Aprovacao)
        } else {
            pergunta.map(|opcoes| Vista::Pergunta { opcoes })
        };
        if e.aberta_pelo_usuario && !self.aberta_usuario && self.modo != Modo::Aberta {
            self.forcar(Modo::Aberta);
        }
        self.aberta_usuario = e.aberta_pelo_usuario;
        match alerta {
            Some(v) => {
                self.set_vista(v);
                if !self.presa {
                    self.presa = true;
                    self.forcar(Modo::Aberta);
                }
            }
            None if self.presa => {
                self.presa = false;
                self.forcar(Modo::Compacta);
                self.petit_hide = Some(self.t + PETIT_HIDE_MS);
            }
            None => {}
        }
        // Sem alerta: a vista é o "terminou" (discreto) ou a inicial, que no
        // Eavely é a de tarefas (§7.5: o Eavely não tem a lista de sessões do overview do Coucou).
        // O tonto manda até recuperar (eavy.rs).
        // A prateleira e o Pomodoro, escolhidos pelo usuário nas abas, ficam até ele trocar.
        if alerta.is_none() && !matches!(self.vista, Vista::Tonto | Vista::Upload | Vista::Pomodoro | Vista::Configuracoes) {
            let terminou = e.avisos.iter().any(|a| a.tipo == TipoAviso::Terminou);
            let inicial = if self.oferta.is_some() { Vista::Atualizacao } else { Vista::Tarefas };
            self.set_vista(if terminou { Vista::Terminou } else { inicial });
        }
        if e.avisos.len() > self.avisos && self.modo == Modo::Fechada {
            self.forcar(Modo::Compacta);
            self.petit_hide = Some(self.t + PETIT_HIDE_MS);
        }
        self.avisos = e.avisos.len();
        // HUD de volume/bateria: aviso novo revela a fechada, só por 2,5 s (o HUD dura 1,5 s); não abre.
        // Na compacta, só estende um prazo já armado (sem prazo = mouse em cima: não passa a fechar sozinha).
        let vol = Some((e.hud.volume_pct.unwrap_or(0), e.hud.mudo));
        if e.hud.ultimo_aviso_ms != self.hud {
            self.hud = e.hud.ultimo_aviso_ms;
            self.hud_e_volume = self.hud_vol != vol;
            let ligado = if self.hud_e_volume { self.hud_volume } else { self.hud_bateria };
            if ligado && !self.presa {
                let ate = self.t + HUD_REVELA_MS;
                if self.modo == Modo::Fechada {
                    self.forcar(Modo::Compacta);
                    self.petit_hide = Some(ate);
                } else if self.modo == Modo::Compacta {
                    self.petit_hide = self.petit_hide.map(|p| p.max(ate));
                }
            }
        }
        self.hud_vol = vol;
    }

    /// Volta de um sono (> 100 ms sem quadro): anda o relógio até `agora` ANTES de aplicar uma entrada. Sem isso a
    /// transição nasce com o `t` velho e a mola integra o buraco inteiro no quadro seguinte (a ilha "só aparece").
    /// Dentro de uma animação (quadros de ~16 ms) não faz nada: o Eavy continua andando a forma em passos finos.
    pub fn acordar(&mut self, agora: Instante) {
        if agora > self.t + 100 {
            self.passo(agora);
        }
    }

    /// Traço → ilha (a casca já pôs a janela grande): com "abrir passando o mouse", abre da fechada com a mola de
    /// abrir, como o mouse no traço, e recolhe 1000 ms depois se o mouse não entrar (o `mouse_entrou` na aberta
    /// cancela). No modo clique só aparece a compacta; o clique abre.
    pub fn abrir_do_traco(&mut self) {
        self.cancelar();
        if !self.abrir_no_hover {
            self.transicao(Modo::Compacta);
            if !self.presa {
                self.petit_hide = Some(self.t + 1_000);
            }
            return;
        }
        self.transicao(Modo::Aberta);
        self.por_hover = true;
        self.veio_do_traco = true;
        if !self.presa {
            self.home_collapse = Some(self.t + 1_000);
        }
    }

    /// A ilha está aberta por clique (ou teclado): a casca espera mais para recolhê-la ao tirar o mouse.
    pub fn aberta_por_clique(&self) -> bool {
        self.modo == Modo::Aberta && !self.por_hover
    }

    /// Mudou de monitor: recolhe DIRETO (sem mola de fechar) e entra recolhida no novo com a mola de abrir, saindo
    /// da borda como a fechada escondida. Nunca volta expandida.
    pub fn trocar_de_monitor(&mut self) {
        self.por_hover = false;
        self.veio_do_traco = false;
        self.cancelar();
        self.modo = Modo::Fechada;
        let (w, h, r) = (NOTCH_W, 0.0, ROUNDED_CORNER);
        (self.w, self.h, self.r) = (Animado::new(w), Animado::new(h), Animado::new(r));
        (self.conteudo, self.relogio) = (Fade::parado(0.0), Fade::parado(0.0));
        if self.reduzir_movimento {
            self.texto_fechada = Fade::parado(1.0);
        } else {
            self.texto_fechada = Fade::parado(0.0);
            let t = self.ts();
            self.texto_fechada.ir(1.0, t, 0.3, 0.12, EASE_OUT);
        }
        self.animar(false);
    }

    /// Antes de encolher para o traço ou mudar de monitor: fecha com a mola, no lugar (a casca espera assentar).
    pub fn fechar_para_trocar(&mut self) {
        self.por_hover = false;
        self.veio_do_traco = false;
        self.cancelar();
        self.transicao(Modo::Fechada);
    }

    /// No monitor novo: volta ao modo de antes com a mola de abrir.
    pub fn reabrir(&mut self, m: Modo) {
        self.forcar(m);
    }

    /// Anda o relógio até `agora` (ms): vence temporizadores e anima. Passos de no máx. 50 ms.
    pub fn passo(&mut self, agora: Instante) {
        while self.t < agora {
            let prox = (self.t + 50).min(agora);
            if self.petit_hide.is_some_and(|p| p <= prox) {
                self.t = self.petit_hide.unwrap();
                self.petit_hide = None;
                if self.modo == Modo::Compacta && !self.presa {
                    self.transicao(Modo::Fechada);
                }
                continue;
            }
            if self.home_collapse.is_some_and(|p| p <= prox) {
                self.t = self.home_collapse.unwrap();
                self.home_collapse = None;
                if self.modo == Modo::Aberta && !self.presa {
                    self.por_hover = false;
                    self.transicao(Modo::Compacta);
                }
                continue;
            }
            if self.hover_open.is_some_and(|p| p <= prox) {
                self.t = self.hover_open.unwrap();
                self.hover_open = None;
                if self.modo == Modo::Compacta && !self.presa && self.abrir_no_hover {
                    self.cancelar();
                    self.por_hover = true;
                    self.transicao(Modo::Aberta);
                }
                continue;
            }
            let dt = (prox - self.t) as f32 / 1000.0;
            self.t = prox;
            let ts = self.t as f64 / 1000.0;
            self.w.passo(dt, ts);
            self.h.passo(dt, ts);
            self.r.passo(dt, ts);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use eavely_core::{Aviso, Origem, Pedido, Questao};

    fn pedido() -> Pedido {
        Pedido {
            id: "a".into(),
            agente: "claude-code".into(),
            ferramenta: Some("Bash".into()),
            entrada: None,
            cwd: None,
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        }
    }
    fn aviso(tipo: TipoAviso) -> Aviso {
        Aviso { id: "t".into(), tipo, agente: "claude-code".into(), texto: None, cwd: None, origem: Origem::default() }
    }
    fn assentar(f: &mut Forma, ms: Instante) {
        let t = f.t + ms;
        f.passo(t);
    }

    /// Bug do "só aparece": depois de um sono longo, a entrada não pode nascer com o `t` velho.
    #[test]
    fn acordar_antes_da_entrada_nao_pula_a_mola() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.passo(0);
        let fechada = f.retangulo().w;
        f.acordar(60_000);
        f.mouse_entrou();
        f.passo(60_016);
        let w = f.retangulo().w;
        assert!(w - fechada < (COMPACT_W - fechada) / 2.0, "a mola já chegou: {w}");
        // Mesmo caminho pelo hover do tique (mouse() entrando de fora).
        let mut g = Forma::new(Modo::Fechada, Vista::Overview);
        g.passo(0);
        g.acordar(60_000);
        let r = g.retangulo();
        assert!(g.mouse(r.x + r.w / 2.0, 1.0, false));
        g.passo(60_016);
        assert!(g.retangulo().w - fechada < (COMPACT_W - fechada) / 2.0, "hover pulou a mola");
        // Dentro de uma animação, acordar não anda o relógio (o Eavy anda em passos finos).
        let t = f.t;
        f.acordar(t + 16);
        assert_eq!(f.t, t);
    }

    #[test]
    fn traco_para_aberta_parte_da_fechada_com_valores_intermediarios() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        assentar(&mut f, 1_000);
        let fechada = f.retangulo().w;
        f.abrir_no_hover = true;
        f.abrir_do_traco();
        assert_eq!(f.modo(), Modo::Aberta);
        assentar(&mut f, 16);
        let w1 = f.retangulo().w;
        assert!(w1 > fechada && w1 < EXPANDED_W, "1º quadro já no fim: {w1}");
        assentar(&mut f, 50);
        assert!(f.retangulo().w > w1);
        // Sem o mouse entrar, recolhe sozinha depois de 1 s.
        assentar(&mut f, 1_100);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    /// Aberta por clique = regra de 4 s; no hover, clicar também vira a regra do clique.
    #[test]
    fn aberta_por_clique_so_depois_do_clique() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.abrir_no_hover = true;
        f.abrir_do_traco();
        assert!(!f.aberta_por_clique(), "aberta só pelo hover: 1 s");
        f.clique();
        assert!(f.aberta_por_clique(), "clicou no notch: regra do clique");
        f.mouse_saiu();
        assert_eq!(f.home_collapse, Some(f.t + HOME_COLLAPSE_MS), "sem o 1 s do traço");
        let mut g = Forma::new(Modo::Compacta, Vista::Overview);
        g.clique();
        assert!(g.aberta_por_clique(), "modo clique: compacta → clique abre");
    }

    /// Modo clique: o traço revela só a compacta (não abre sozinho).
    #[test]
    fn traco_no_modo_clique_mostra_a_compacta() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.abrir_do_traco();
        assert_eq!(f.modo(), Modo::Compacta);
        let mut g = Forma::new(Modo::Fechada, Vista::Overview);
        g.traco = true;
        g.mouse_entrou();
        assert_eq!(g.modo(), Modo::Compacta, "mouse no traço sem hover: compacta");
    }

    /// Itens 1 e 2: troca de monitor recolhe direto e entra recolhida (nunca expandida), com a mola de abrir.
    #[test]
    fn trocar_de_monitor_recolhe_direto_e_entra_recolhida() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.clique();
        assentar(&mut f, 2_000);
        assert_eq!(f.modo(), Modo::Aberta);
        f.trocar_de_monitor();
        assert_eq!(f.modo(), Modo::Fechada, "volta recolhida");
        assert_eq!(f.retangulo().h, 0.0, "recolheu direto: nada da ilha velha sobra");
        assert!(f.animando(), "e abre com a mola");
        assentar(&mut f, 16);
        let h1 = f.retangulo().h;
        assert!(h1 > 0.0 && h1 < CLOSED_H + 1.0, "1º quadro já anda: {h1}");
        assentar(&mut f, 2_000);
        assert!(!f.animando());
        assert_eq!(f.modo(), Modo::Fechada);
        assert!((f.retangulo().w - CLOSED_W).abs() < 1.0);
    }

    #[test]
    fn troca_de_monitor_fecha_e_reabre() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.clique();
        assentar(&mut f, 2_000);
        f.fechar_para_trocar();
        assert_eq!(f.modo(), Modo::Fechada);
        assert!(f.animando());
        assentar(&mut f, 2_000);
        assert!(!f.animando());
        f.reabrir(Modo::Aberta);
        assert_eq!(f.modo(), Modo::Aberta);
        assert!(f.animando());
    }

    #[test]
    fn fechada_mouse_entra_vira_compacta() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.mouse_entrou();
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn compacta_clique_abre_e_cresce_com_mola() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.clique();
        assert_eq!(f.modo(), Modo::Aberta);
        assert!(f.animando());
        // A mola passa do alvo (overshoot) antes de assentar: 0,5/0,72 é subamortecida.
        let mut maior = 0.0f32;
        for _ in 0..40 {
            assentar(&mut f, 16);
            maior = maior.max(f.retangulo().w);
        }
        assert!(maior > 640.0, "mola sem overshoot: {maior}");
        assentar(&mut f, 2_000);
        assert!(!f.animando());
        assert_eq!(f.retangulo(), RetanguloIlha { x: 40.0, y: 0.0, w: 640.0, h: 160.0, raio: 22.0 });
    }

    #[test]
    fn clique_fora_da_compacta_nao_faz_nada() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.clique();
        assert_eq!(f.modo(), Modo::Fechada);
    }

    #[test]
    fn encolher_usa_mola_estilingue_com_overshoot() {
        // Estilingue: fechar também é mola, com overshoot para baixo do alvo; assenta sozinha.
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        f.escape();
        assert_eq!(f.modo(), Modo::Compacta);
        let mut menor = f32::MAX;
        for _ in 0..200 {
            assentar(&mut f, 20);
            menor = menor.min(f.retangulo().w);
        }
        assert!(menor < 288.0 - 1.0, "a mola passa do alvo ao fechar: {menor}");
        assert_eq!(f.retangulo().w, 288.0, "assenta no alvo");
        assert!(!f.animando());
    }

    #[test]
    fn aberta_mouse_sai_recolhe_em_15_s() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        f.mouse_saiu();
        assert_eq!(f.proximo_prazo(), Some(15_000));
        f.passo(14_999);
        assert_eq!(f.modo(), Modo::Aberta);
        f.passo(15_000);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn x_recolhe_mesmo_com_mouse_em_cima() {
        // Coucou (island.ts closeBtn → actions.collapse → forcePetit): o ✕ dobra na hora, sem esperar o mouse sair.
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        f.mouse(300.0, 20.0, false);
        assert_eq!(f.escape(), Some(Acao::FecharIlha));
        assentar(&mut f, 1_000);
        assert_eq!(f.modo(), Modo::Compacta, "o ✕ recolhe com o mouse dentro");
    }

    #[test]
    fn aberta_por_clique_com_mouse_dentro_recolhe_15_s_depois_que_sai() {
        // A ilha abre por clique com o cursor em cima: fica aberta enquanto ele está dentro, e recolhe 15 s após sair.
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.mouse(300.0, 20.0, false);
        f.clique();
        assentar(&mut f, 60_000);
        assert_eq!(f.modo(), Modo::Aberta, "com o mouse dentro não recolhe");
        assert!(!f.mouse(-100.0, -100.0, true), "saiu");
        assentar(&mut f, 15_000);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn mouse_volta_cancela_o_recolher() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        f.mouse_saiu();
        f.mouse_entrou();
        assert_eq!(f.proximo_prazo(), None);
        f.passo(60_000);
        assert_eq!(f.modo(), Modo::Aberta);
    }

    #[test]
    fn compacta_mouse_sai_fecha_em_60_s() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.mouse_saiu();
        f.passo(59_999);
        assert_eq!(f.modo(), Modo::Compacta);
        f.passo(60_000);
        assert_eq!(f.modo(), Modo::Fechada);
    }

    #[test]
    fn pedido_abre_prende_e_resposta_dobra() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        e.pendentes.push(pedido());
        f.ler(&e);
        assert_eq!((f.modo(), f.vista()), (Modo::Aberta, Vista::Aprovacao));
        f.mouse_saiu();
        f.passo(120_000);
        assert_eq!(f.modo(), Modo::Aberta, "presa: não recolhe");
        e.pendentes.clear();
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn esc_dobra_o_alerta_mas_ele_segue_preso() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        e.pendentes.push(pedido());
        f.ler(&e);
        f.escape();
        f.mouse_saiu();
        assert_eq!(f.proximo_prazo(), None, "compacta presa não fecha");
        f.clique();
        assert_eq!((f.modo(), f.vista()), (Modo::Aberta, Vista::Aprovacao));
    }

    #[test]
    fn pergunta_com_opcoes_abre_com_200() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        let q = Questao { texto: "?".into(), opcoes: vec!["A".into(), "B".into()], multipla: false, permite_outro: false };
        e.avisos.push(aviso(TipoAviso::Pergunta { questoes: vec![q] }));
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Aberta);
        assentar(&mut f, 3_000);
        assert_eq!(f.retangulo().h, 200.0);
    }

    #[test]
    fn terminou_e_discreto_so_revela() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        e.avisos.push(aviso(TipoAviso::Terminou));
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Compacta);
        f.passo(60_000);
        assert_eq!(f.modo(), Modo::Fechada);
    }

    #[test]
    fn hud_de_volume_entra_e_sai_em_fade_e_depois_dorme() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.passo(1_000);
        f.hud_ir(true, true, 0.4);
        assert_eq!((f.progresso_hud(), f.nivel_hud()), (0.0, 0.4), "a barra nasce no nível");
        assert!(f.animando());
        f.passo(1_150);
        assert!((f.progresso_hud() - 0.5).abs() < 0.01);
        f.passo(1_300);
        assert_eq!(f.progresso_hud(), 1.0);
        assert!(!f.animando(), "parado: sem quadros");
        f.hud_ir(true, true, 0.8);
        f.passo(1_375);
        assert!(f.nivel_hud() > 0.4 && f.nivel_hud() < 0.8);
        f.passo(1_450);
        assert_eq!(f.nivel_hud(), 0.8);
        f.hud_ir(false, true, 0.0);
        f.passo(1_750);
        assert_eq!((f.progresso_hud(), f.nivel_hud()), (0.0, 0.8), "sai sem mexer a barra");
        assert!(!f.animando());
        f.hud_ir(true, false, 0.0);
        assert_eq!((f.progresso_hud(), f.animando()), (1.0, false), "bateria: direto");
    }

    #[test]
    fn aviso_de_hud_revela_a_fechada_por_2_5_s_sem_abrir() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Fechada, "sem aviso: nada");
        e.hud.ultimo_aviso_ms = Some(300);
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Compacta);
        f.passo(2_500);
        assert_eq!(f.modo(), Modo::Fechada);
    }

    #[test]
    fn aviso_de_hud_na_compacta_renova_o_prazo_de_fechar() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        let mut e = Estado::default();
        f.ler(&e);
        f.mouse_saiu();
        let fim = f.proximo_prazo().unwrap();
        f.passo(fim - 500);
        e.hud.ultimo_aviso_ms = Some(300);
        f.ler(&e);
        assert_eq!(f.proximo_prazo(), Some(fim - 500 + 2_500));
        f.mouse_entrou();
        e.hud.ultimo_aviso_ms = Some(600);
        f.ler(&e);
        assert_eq!(f.proximo_prazo(), None, "mouse em cima: o HUD não arma o fechar");
    }

    #[test]
    fn hud_desligado_nao_revela_e_o_outro_segue() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        f.ler(&e);
        f.hud_volume = false;
        (e.hud.volume_pct, e.hud.ultimo_aviso_ms) = (Some(40), Some(300));
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Fechada, "volume desligado");
        e.hud.ultimo_aviso_ms = Some(600); // volume igual: é bateria
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Compacta, "bateria segue ligada");
        f.passo(5_000);
        f.hud_bateria = false;
        e.hud.ultimo_aviso_ms = Some(900);
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Fechada, "bateria desligada");
    }

    #[test]
    fn trocar_vista_aberta_anima_altura() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        f.set_vista(Vista::Upload);
        assert!(f.animando());
        assentar(&mut f, 3_000);
        assert_eq!(f.retangulo().h, 176.0);
    }

    #[test]
    fn clique_e_esc_de_proposito_vao_ao_nucleo() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        assert_eq!(f.clique(), Some(Acao::AbrirIlha));
        assert_eq!(f.escape(), Some(Acao::FecharIlha));
        assert_eq!(f.escape(), None);
    }

    #[test]
    fn tempo_para_recolher_vem_das_configuracoes() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        assert_eq!(f.recolher_ms, HOME_COLLAPSE_MS, "padrão do Coucou");
        f.recolher_ms = 30_000;
        f.clique();
        f.mouse_saiu();
        assert_eq!(f.home_collapse, Some(f.t + 30_000));
    }

    #[test]
    fn aberta_pelo_usuario_reabre_so_na_subida() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado { aberta_pelo_usuario: true, ..Default::default() };
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Aberta, "interface recriada volta aberta");
        f.mouse_saiu();
        f.passo(15_000);
        assert_eq!(f.modo(), Modo::Compacta);
        e.versao = 2;
        f.ler(&e);
        assert_eq!(f.modo(), Modo::Compacta, "o mesmo true não reabre");
    }

    #[test]
    fn pergunta_sem_opcoes_tambem_abre_com_160() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        let q = Questao { texto: "?".into(), opcoes: vec![], multipla: false, permite_outro: false };
        e.avisos.push(aviso(TipoAviso::Pergunta { questoes: vec![q] }));
        f.ler(&e);
        assert_eq!((f.modo(), f.vista()), (Modo::Aberta, Vista::Pergunta { opcoes: false }));
        assentar(&mut f, 3_000);
        assert_eq!(f.retangulo().h, 160.0);
    }

    #[test]
    fn hover_desligado_nao_abre() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.mouse_entrou();
        f.passo(5_000);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn hover_abre_em_500_ms_e_recolhe_em_600() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.abrir_no_hover = true;
        f.mouse_entrou();
        f.passo(499);
        assert_eq!(f.modo(), Modo::Compacta);
        f.passo(500);
        assert_eq!(f.modo(), Modo::Aberta);
        f.mouse_saiu();
        assert_eq!(f.proximo_prazo(), Some(1_100));
        f.passo(1_100);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn hover_sai_antes_de_500_cancela() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.abrir_no_hover = true;
        f.mouse_entrou();
        f.passo(300);
        f.mouse_saiu();
        f.passo(1_000);
        assert_eq!(f.modo(), Modo::Compacta);
    }

    #[test]
    fn clique_na_aberta_pelo_hover_vira_aberta_normal() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.abrir_no_hover = true;
        f.mouse_entrou();
        f.passo(500);
        assert_eq!(f.clique(), Some(Acao::AbrirIlha));
        f.mouse_saiu();
        assert_eq!(f.proximo_prazo(), Some(500 + 15_000));
    }

    #[test]
    fn hover_nao_abre_com_alerta_preso() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        f.abrir_no_hover = true;
        let mut e = Estado::default();
        e.pendentes.push(pedido());
        f.ler(&e);
        f.escape();
        f.mouse_entrou();
        assert_eq!(f.proximo_prazo(), None);
    }

    #[test]
    fn mouse_usa_margem_de_14() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        // Compacta: x de 216 a 504, altura 32. 14 abaixo ainda é dentro; 15 já é fora.
        assert!(f.mouse(360.0, 46.0, false));
        assert!(!f.mouse(360.0, 47.0, true));
        assert_eq!(f.proximo_prazo(), Some(60_000));
    }

    #[test]
    fn com_midia_a_inicial_tem_160() {
        let mut f = Forma::new(Modo::Aberta, Vista::Tarefas);
        assert_eq!(f.retangulo().h, 200.0);
        f.set_midia(true);
        assentar(&mut f, 1_000);
        assert_eq!(f.retangulo().h, 160.0);
    }

    #[test]
    fn reduzir_movimento_troca_tamanho_direto_e_fade_de_120_ms() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.reduzir_movimento = true;
        f.clique();
        assert_eq!((f.retangulo().w, f.retangulo().h), (640.0, 160.0), "sem mola");
        f.passo(60);
        assert!((f.opacidade_conteudo() - 0.5).abs() < 0.01, "linear: metade em 60 ms");
        f.passo(130);
        assert_eq!(f.opacidade_conteudo(), 1.0);
        assert!(!f.animando());
    }

    #[test]
    fn terminou_e_discreto_e_vira_a_vista_ao_abrir() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        e.avisos.push(aviso(TipoAviso::Terminou));
        f.ler(&e);
        assert_eq!((f.modo(), f.vista()), (Modo::Compacta, Vista::Terminou), "não abre sozinho");
        f.clique();
        assert_eq!((f.modo(), f.vista()), (Modo::Aberta, Vista::Terminou));
        e.avisos.clear();
        f.ler(&e);
        assert_eq!(f.vista(), Vista::Tarefas);
    }

    #[test]
    fn fim_do_pedido_tira_a_vista_de_aprovacao() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Estado::default();
        e.pendentes.push(pedido());
        f.ler(&e);
        e.pendentes.clear();
        f.ler(&e);
        assert_eq!((f.modo(), f.vista()), (Modo::Compacta, Vista::Tarefas));
    }

    #[test]
    fn abrir_pelo_teclado_de_qualquer_modo() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        assert_eq!(f.abrir(), Some(Acao::AbrirIlha));
        assert_eq!(f.modo(), Modo::Aberta);
        assert_eq!(f.abrir(), None, "já aberta");
    }

    #[test]
    fn fechada_segue_o_texto_e_escondida_entra_na_borda() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        assert_eq!(f.retangulo().w, 80.0);
        f.set_fechada(Some(100.0), false);
        assert!(!f.animando());
        assert_eq!(f.retangulo().w, 100.0, "1ª medida: nasce do tamanho");
        f.set_fechada(Some(120.0), true);
        assert!(f.animando());
        // A mola (estilingue) assenta em ~2 s; a fechada não tem curva de 340 ms.
        assentar(&mut f, 3_000);
        assert_eq!((f.retangulo().w, f.retangulo().h, f.retangulo().raio), (120.0, 24.0, 10.0));
        f.set_fechada(None, true);
        assentar(&mut f, 3_000);
        assert_eq!((f.retangulo().w, f.retangulo().h, f.retangulo().raio), (184.0, 0.0, 14.0));
        // Na compacta só guarda: aplica ao fechar.
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        f.set_fechada(Some(150.0), true);
        assert!(!f.animando());
    }

    #[test]
    fn texto_da_fechada_espera_120_ms_e_relogio_some_ao_fechar() {
        let mut f = Forma::new(Modo::Compacta, Vista::Overview);
        assert_eq!((f.opacidade_relogio(), f.opacidade_texto_fechada()), (1.0, 0.0));
        f.mouse_saiu();
        f.passo(60_000);
        assert_eq!(f.modo(), Modo::Fechada);
        f.passo(60_100);
        assert_eq!(f.opacidade_texto_fechada(), 0.0, "atraso de 0,12 s");
        assert!(f.opacidade_relogio() < 1.0);
        f.passo(60_440);
        assert_eq!((f.opacidade_relogio(), f.opacidade_texto_fechada()), (0.0, 1.0));
        // A mola do tamanho assenta depois dos fades (estilingue, ver `encolher_usa_mola_estilingue_com_overshoot`).
        f.passo(64_000);
        assert!(!f.animando());
    }

    #[test]
    fn oferta_de_atualizacao_abre_uma_vez_e_some() {
        let mut f = Forma::new(Modo::Fechada, Vista::Tarefas);
        f.oferecer(Some("0.2.0".into()));
        assert_eq!((f.modo(), f.vista()), (Modo::Aberta, Vista::Atualizacao));
        f.escape();
        f.oferecer(Some("0.2.0".into()));
        assert_eq!(f.modo(), Modo::Compacta, "a mesma oferta não reabre");
        f.oferecer(None);
        assert_eq!(f.vista(), Vista::Tarefas);
    }
}
