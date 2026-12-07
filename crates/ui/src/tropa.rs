//! Porte do Coucou (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou):
//! windows/src/hub/hero.ts e frames.ts, mochi/engine.ts (desenho) e mochi/outfits.ts (óculos e coroa).
//!
//! A faixa viva do topo das Configurações: porte de coucou/windows/src/hub/hero.ts (fundo que respira,
//! partículas que fogem do ponteiro e os Eavys que andam, saltam, olham, acenam e reagem ao toque).
//! O motor é o mesmo da ilha (`eavy.rs`). Quem decide quando há quadro é o `config.rs` (frames.ts).
//! Fora do porte: a voz do ditado (não há ditado), o cachecol do Geral e, na coroa,
//! a sombra na cabeça e o reflexo.

use makepad_widgets::makepad_draw::DrawVector;
use makepad_widgets::*;

use crate::app::{desenhar_eavy, hex, poly, preencher, solida, tracar};
use crate::eavy::{ellipse, estrela, Affine, BotState, Emote, Engine, Poly, Rng, Voa, BASE_BOTTOM, BASE_TOP, HEART, STAR, THINKING, WORKING};

/// `MochiSpec`: (cor, largura do desenho, onde começa 0..1, estado, anda, roupa).
type Spec = (u32, f32, f32, BotState, bool, Roupa);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Roupa {
    Nada,
    Escuros,
    Redondos,
    Coroa,
}

const fn m(cor: u32, tam: f32, inicio: f32) -> Spec {
    (cor, tam, inicio, BotState::Idle, true, Roupa::Nada)
}
const fn veste(cor: u32, tam: f32, inicio: f32, r: Roupa) -> Spec {
    (cor, tam, inicio, BotState::Idle, true, r)
}
const fn faz(cor: u32, tam: f32, inicio: f32, estado: BotState, anda: bool) -> Spec {
    (cor, tam, inicio, estado, anda, Roupa::Nada)
}

/// `THEMES` (hero.ts), pelo nome da página no `config.rs`. Avisos e Pomodoro são só do Eavely:
/// ficam com o elenco de `pills` e de `chat`, como antes.
fn elenco(tema: &str) -> Vec<Spec> {
    use BotState::{Sleeping, Thinking, Working};
    match tema {
        "huds" | "abas" => vec![m(0xf5a524, 44.0, 0.05), m(0x3b9eff, 44.0, 0.3), m(0x34d399, 44.0, 0.55), m(0xe07950, 44.0, 0.8), m(0xa78bfa, 44.0, 1.0)],
        "agentes" => vec![faz(0x3b9eff, 56.0, 0.1, Working, false), faz(0xe07950, 50.0, 0.5, Thinking, false), m(0x34d399, 50.0, 0.9)],
        "pomodoro" | "chat" => vec![faz(0xe07950, 58.0, 0.3, Thinking, false), m(0xf5f6f8, 48.0, 0.85)],
        "integracoes" => vec![m(0x7c5cff, 54.0, 0.15), m(0x22d3ee, 46.0, 0.55), m(0xf7b32b, 42.0, 0.95)],
        "atalhos" => vec![veste(0x6366f1, 56.0, 0.2, Roupa::Escuros), m(0xf5f6f8, 46.0, 0.8)],
        "mail" => vec![faz(0x2f8cff, 58.0, 0.2, Working, true), m(0xf5f6f8, 46.0, 0.7), m(0xf5a524, 40.0, 1.0)],
        "regras" => vec![veste(0x34d399, 56.0, 0.3, Roupa::Redondos), m(0x8e939c, 46.0, 0.85)],
        "proibidas" => vec![veste(0xff453a, 54.0, 0.25, Roupa::Escuros), faz(0xf5f6f8, 44.0, 0.8, Sleeping, false)],
        "vip" => vec![veste(0xf5a524, 60.0, 0.3, Roupa::Coroa), m(0x2f8cff, 46.0, 0.85)],
        _ => vec![m(0xf5f6f8, 60.0, 0.4), m(0xfb923c, 46.0, 0.85)],
    }
}

/// Trecho do chão onde andam (`troupe(…, width = 340)`).
const LARGURA: f32 = 340.0;
const EMOTES: [Emote; 5] = [Emote::Amor, Emote::Feliz, Emote::Piscadela, Emote::Orgulho, Emote::Surpresa];

struct Andarilho {
    e: Engine,
    rng: Rng,
    spec: Spec,
    x: f32,
    alvo: f32,
    dir: f32,
    salto: f32,
    v_salto: f32,
    pausa: f32,
    proximo: f32,
}

struct Ponto {
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
    r: f32,
    fundo: f32,
    fase: f32,
    branco: bool,
}

pub struct Tropa {
    pub tema: &'static str,
    cor: u32,
    andarilhos: Vec<Andarilho>,
    pontos: Vec<Ponto>,
    rng: Rng,
    /// Ponteiro sobre a faixa, em coordenadas dela.
    pub ponteiro: Option<(f32, f32)>,
    forca: f32,
    /// Largura e altura da faixa (sem a borda).
    w: f32,
    h: f32,
    t: f64,
}

impl Tropa {
    pub fn nova(tema: &'static str, cor: u32, w: f32, h: f32) -> Self {
        let mut rng = Rng::new(cor as u64 + 7);
        // `seed` (hero.ts): de 24 a 90 partículas conforme a área.
        let n = (w * h / 2600.0).clamp(24.0, 90.0).round() as usize;
        let pontos = (0..n)
            .map(|_| Ponto {
                x: rng.sortear() * w,
                y: rng.sortear() * h,
                vx: (rng.sortear() - 0.5) * 6.0,
                vy: -2.0 - rng.sortear() * 6.0,
                r: 0.5 + rng.sortear() * 1.4,
                fundo: 0.35 + rng.sortear() * 0.65,
                fase: rng.sortear() * std::f32::consts::TAU,
                branco: rng.sortear() < 0.35,
            })
            .collect();
        let (esq, dir) = ((w - LARGURA - 18.0).max(0.0), w - 18.0);
        let andarilhos = elenco(tema)
            .into_iter()
            .enumerate()
            .map(|(k, spec)| {
                let mut r = Rng::new((cor as u64) << 8 | (k as u64 + 1));
                let mut e = Engine::new(&mut r, 0.0);
                e.set_state(spec.3, 0.0);
                let x = esq + spec.1 / 2.0 + (dir - esq - spec.1) * spec.2;
                let (pausa, proximo) = (1.0 + r.sortear() * 2.0, 2.0 + r.sortear() * 4.0);
                Andarilho { e, rng: r, spec, x, alvo: x, dir: 1.0, salto: 0.0, v_salto: 0.0, pausa, proximo }
            })
            .collect();
        Tropa { tema, cor, andarilhos, pontos, rng, ponteiro: None, forca: 0.0, w, h, t: 0.0 }
    }

    /// Um quadro (`draw` do `backdrop` e da `troupe`). `dt` já limitado a 0,05 s.
    pub fn passo(&mut self, dt: f32) {
        self.t += dt as f64;
        let (t, w, h) = (self.t as f32, self.w, self.h);
        self.forca += ((self.ponteiro.is_some() as u8 as f32) - self.forca) * (dt * 4.0).min(1.0);
        for p in &mut self.pontos {
            p.x += p.vx * dt * p.fundo;
            p.y += p.vy * dt * p.fundo;
            if let Some((px, py)) = self.ponteiro {
                let (dx, dy) = (p.x - px, p.y - py);
                let d = dx.hypot(dy);
                if self.forca > 0.01 && d < 140.0 && d > 0.1 {
                    let empurrao = (1.0 - d / 140.0) * 90.0 * self.forca * dt;
                    p.x += dx / d * empurrao;
                    p.y += dy / d * empurrao;
                }
            }
            if p.y < -4.0 {
                p.y = h + 4.0;
            }
            if p.y > h + 4.0 {
                p.y = -4.0;
            }
            if p.x < -4.0 {
                p.x = w + 4.0;
            }
            if p.x > w + 4.0 {
                p.x = -4.0;
            }
        }
        let (esq, dir) = ((w - LARGURA - 18.0).max(0.0), w - 18.0);
        let agora = self.t;
        for a in &mut self.andarilhos {
            let (_, s, inicio, _, anda, _) = a.spec;
            let (lo, hi) = (esq + s / 2.0, dir - s / 2.0);
            if anda {
                if (a.alvo - a.x).abs() < 1.0 {
                    a.pausa -= dt;
                    if a.pausa <= 0.0 {
                        a.alvo = lo + self.rng.sortear() * (hi - lo).max(1.0);
                        a.pausa = 1.5 + self.rng.sortear() * 3.5;
                    }
                } else {
                    let passo = (a.alvo - a.x).signum() * (a.alvo - a.x).abs().min(28.0 * dt);
                    a.x += passo;
                    if passo != 0.0 {
                        a.dir = passo.signum();
                    }
                    // Um quique no andar.
                    if a.salto == 0.0 && a.v_salto == 0.0 {
                        a.v_salto = 70.0;
                    }
                }
            }
            a.proximo -= dt;
            if a.proximo <= 0.0 {
                a.proximo = 4.0 + a.rng.sortear() * 6.0;
                let sorte = a.rng.sortear();
                if sorte < 0.35 {
                    a.v_salto = 200.0;
                } else if sorte < 0.6 {
                    let e = EMOTES[(a.rng.sortear() * 5.0) as usize % 5];
                    a.e.reagir(e, agora, &mut a.rng);
                } else if sorte < 0.75 {
                    a.e.cumprimentar(agora);
                }
            }
            // Salto balístico.
            if a.v_salto != 0.0 || a.salto > 0.0 {
                a.v_salto -= 900.0 * dt;
                a.salto = (a.salto + a.v_salto * dt).max(0.0);
                if a.salto == 0.0 && a.v_salto < 0.0 {
                    a.v_salto = 0.0;
                    a.e.squash(agora);
                }
            }
            // Olhos: o ponteiro quando está na faixa; senão, para onde andam.
            (a.e.look_x, a.e.look_y) = match self.ponteiro {
                Some((px, py)) => (((px - a.x) / 160.0).clamp(-1.0, 1.0), ((py - (h - s * 0.6)) / 120.0).clamp(-1.0, 1.0)),
                None => (a.dir * 0.5, 0.1 + 0.1 * (t + inicio * 7.0).sin()),
            };
            a.e.update(dt, agora, &mut a.rng);
        }
    }

    /// Toque na faixa: quem estiver embaixo leva o tapa e salta.
    pub fn clique(&mut self, px: f32) {
        for a in &mut self.andarilhos {
            if (px - a.x).abs() < a.spec.1 * 0.4 {
                a.e.slap(self.t);
                a.v_salto = 260.0;
            }
        }
    }

    /// O preto, a cor que respira e as partículas, na caixa (x, y) da faixa.
    pub fn desenhar_fundo(&self, dv: &mut DrawVector, x: f32, y: f32, raio: f32) {
        let (w, h, t) = (self.w, self.h, self.t as f32);
        let c = hex(self.cor);
        let parada = |o: f32, a: f32| GradientStop::new(o, c[0], c[1], c[2], a);
        dv.rounded_rect(x, y, w, h, raio);
        preencher(dv, solida(hex(0x020203), 1.0));
        dv.rounded_rect(x, y, w, h, raio);
        preencher(dv, VectorPaint::linear_gradient(x + w, y, x + w * 0.35, y + h, vec![parada(0.0, 0.1), parada(1.0, 0.0)]));
        let folego = 0.85 + 0.15 * (t * 0.9).sin();
        let alcance = w.max(h) * 0.55 * folego;
        dv.rounded_rect(x, y, w, h, raio);
        preencher(dv, VectorPaint::radial_gradient(x + w * 0.92, y - h * 0.15, alcance, alcance, vec![parada(0.0, 0.3 * folego), parada(0.5, 0.08), parada(1.0, 0.0)]));
        for p in &self.pontos {
            let mut alfa = (0.22 + 0.5 * (0.5 + 0.5 * (t * (1.2 + p.fundo) + p.fase).sin())) * p.fundo;
            let mut r = p.r;
            if let Some((px, py)) = self.ponteiro {
                let d = (p.x - px).hypot(p.y - py);
                if self.forca > 0.01 && d < 200.0 {
                    let perto = (1.0 - d / 200.0) * self.forca;
                    alfa += perto * 0.6;
                    r *= 1.0 + perto * 0.8;
                }
            }
            // O corte da faixa (clip): o que está na margem não é desenhado.
            if p.x < 4.0 || p.y < 4.0 || p.x > w - 4.0 || p.y > h - 4.0 {
                continue;
            }
            let tom = if p.branco { [1.0; 3] } else { c };
            if r > 1.1 {
                dv.circle(x + p.x, y + p.y, r * 2.6);
                preencher(dv, solida(tom, alfa.min(1.0) * 0.12));
            }
            dv.circle(x + p.x, y + p.y, r);
            preencher(dv, solida(tom, alfa.min(1.0)));
        }
    }

    /// Os Eavys no chão da faixa.
    pub fn desenhar(&self, dv: &mut DrawVector, x: f32, y: f32) {
        let chao = y + self.h - 8.0;
        for a in &self.andarilhos {
            let (cor, s, ..) = a.spec;
            // Sombra no chão.
            dv.ellipse(x + a.x, chao - 1.0, s * 0.3, s * 0.05);
            preencher(dv, solida([0.0; 3], 0.35 * (1.0 - (a.salto / 60.0).min(1.0))));
            desenhar_andarilho(dv, &a.e, hex(cor), [x + a.x, chao - s * 0.28 - a.salto], s, self.t, a.spec.5);
        }
    }
}

/// Um Eavy de cor chapada num quadrado de lado `s` centrado em (bx, by) (`engine.draw`): mãos atrás,
/// corpo e rosto, óculos, selo de "pensando" e corações/estrelas.
pub fn desenhar_andarilho(dv: &mut DrawVector, e: &Engine, cor: [f32; 3], [bx, by]: [f32; 2], s: f32, t: f64, roupa: Roupa) {
    let mut g = e.formas(bx, by, s, t, false);
    g.solido = Some(cor);
    let (cx, cy, r) = (g.cx, g.cy, g.r);
    maos(dv, e, cor, cx, cy, r, t);
    if roupa == Roupa::Coroa {
        coroa(dv, e, cx, cy, r, false);
    }
    desenhar_eavy(dv, &g, 0.0, 0.0);
    match roupa {
        Roupa::Escuros | Roupa::Redondos => oculos(dv, e, cx, cy, r, roupa == Roupa::Redondos),
        Roupa::Coroa => coroa(dv, e, cx, cy, r, true),
        Roupa::Nada => {}
    }
    if matches!(e.state, BotState::Thinking | BotState::Working) {
        // Selo de três pontos (engine.ts:1224-1236).
        let (sx, sy) = (cx - r * 0.72 * e.sx, cy - r * 0.72 * e.sy);
        let (pw, ph) = (r * 0.72, r * 0.36);
        dv.rounded_rect(sx - pw / 2.0, sy - ph / 2.0, pw, ph, ph / 2.0);
        preencher(dv, solida(if e.state == BotState::Working { WORKING } else { THINKING }, 1.0));
        for i in 0..3 {
            let fase = (t as f32 * 2.4 - i as f32 * 0.22).rem_euclid(1.0);
            dv.circle(sx + (i as f32 - 1.0) * r * 0.18, sy, r * 0.055 * (1.0 + 0.4 * (fase * std::f32::consts::TAU).sin().max(0.0)));
            preencher(dv, solida([1.0; 3], 1.0));
        }
    }
    // Corações, estrelas e "z" (engine.ts:1291-1336).
    for p in e.particulas.iter().filter(|p| p.idade > 0.0) {
        let k = p.idade / p.vida;
        let alfa = if k < 0.2 { k / 0.2 } else { 1.0 - (k - 0.2) / 0.8 }.clamp(0.0, 1.0);
        let (px, py) = (cx + (p.x + p.vx * p.idade) * r * 1.3, cy + (p.y + p.vy * p.idade) * r * 1.3);
        let tam = r * p.tam * (1.0 + k * 0.4);
        if p.tipo == Voa::Z {
            // O "z" em traço (o Coucou escreve a letra).
            let q = tam * 0.55;
            poly(dv, &Poly { pts: vec![(px - q, py - q), (px + q, py - q), (px - q, py + q), (px + q, py + q)], closed: false }, 0.0, 0.0);
            tracar(dv, hex(0xd1dbeb), alfa, tam * 0.28);
        } else if p.tipo == Voa::Estrela {
            poly(dv, &estrela(&Affine::id().translate(px, py).rotate(p.giro + p.idade * 2.0), tam, tam * 0.45), 0.0, 0.0);
            preencher(dv, solida(STAR, alfa));
        } else {
            let m = Affine::id().translate(px, py).rotate((p.idade * 6.0).sin() * 0.3);
            let mut pts = vec![(0.0, tam * 0.38)];
            crate::eavy::cubic((0.0, tam * 0.38), (-tam * 1.05, -tam * 0.15), (-tam * 0.5, -tam * 0.95), (0.0, -tam * 0.38), &mut pts);
            crate::eavy::cubic((0.0, -tam * 0.38), (tam * 0.5, -tam * 0.95), (tam * 1.05, -tam * 0.15), (0.0, tam * 0.38), &mut pts);
            poly(dv, &Poly { pts: pts.into_iter().map(|(x, y)| m.apply(x, y)).collect(), closed: true }, 0.0, 0.0);
            preencher(dv, solida(HEART, alfa));
        }
    }
}

/// As mãos do aceno, atrás do corpo (engine.ts:1131-1198).
fn maos(dv: &mut DrawVector, e: &Engine, cor: [f32; 3], cx: f32, cy: f32, r: f32, t: f64) {
    if e.hands <= 0.01 || r <= 14.0 {
        return;
    }
    let (rx, ry) = (r * 1.14, r * 0.88);
    let (alto, hw, hh) = (2.0 * ry, rx * e.sx, ry * e.sy);
    let (mw, mh) = (0.3 * ry * e.hands, 0.26 * ry * e.hands);
    let acenando = t >= e.wave_start && e.wave_start > 0.0 && t < e.wave_until;
    let wt = (t - e.wave_start) as f32;
    let claro = if cor == [1.0; 3] { BASE_TOP } else { [0, 1, 2].map(|i| cor[i] + (1.0 - cor[i]) * 0.35) };
    let escuro = if cor == [1.0; 3] { BASE_BOTTOM } else { cor };
    for lado in [-1.0f32, 1.0] {
        let (mut lx, mut ly, mut giro) = (lado * hw * 1.08, hh * 0.7, 0.0);
        if acenando && lado > 0.0 {
            let sobe = 1.0 - (1.0 - (wt / 0.18).min(1.0)).powi(3);
            let (ax, ay) = (hw * 1.1 + (13.0 * wt).cos() * 0.06 * alto, -hh * 0.15 - (13.0 * wt).sin() * 0.14 * alto);
            (lx, ly, giro) = (lx + (ax - lx) * sobe, ly + (ay - ly) * sobe, (-0.5 + (13.0 * wt).sin() * 0.35) * sobe);
        } else if acenando {
            ly += (6.0 * wt).sin() * 0.04 * alto;
        }
        let (sn, cs) = e.tilt.sin_cos();
        let (px, py) = (cx + cs * lx - sn * ly, cy + sn * lx + cs * ly);
        let m = Affine::id().translate(px, py).rotate(giro);
        let mao = ellipse(&m, 0.0, 0.0, mw, mh);
        poly(dv, &mao, 0.0, 0.0);
        preencher(dv, VectorPaint::linear_gradient(px + mw * 0.7, py - mh * 0.85, px - mw * 0.8, py + mh * 0.9, vec![GradientStop::new(0.0, claro[0], claro[1], claro[2], 1.0), GradientStop::new(1.0, escuro[0], escuro[1], escuro[2], 1.0)]));
        poly(dv, &mao, 0.0, 0.0);
        tracar(dv, [0.0; 3], 0.08, 1.0);
    }
}

/// Óculos escuros ou redondos presos aos olhos de verdade (outfits.ts `sunglasses`, `roundGlasses`).
fn oculos(dv: &mut DrawVector, e: &Engine, cx: f32, cy: f32, r: f32, redondos: bool) {
    let (rx, ry) = (r * 1.14, r * 0.88);
    let corpo = Affine::id().translate(cx, cy).rotate(e.tilt).scale(e.sx, e.sy);
    let (w, h) = if redondos { (r * 0.56, r * 0.56) } else { (r * 0.62, r * 0.46) };
    // (lado, x, y, achatamento x, y) como os olhos do motor.
    let olhos: Vec<(f32, f32, f32, f32, f32)> = [-1.0f32, 1.0]
        .into_iter()
        .filter_map(|lado| {
            let (guinada, arfagem) = (lado * 0.37 + e.yaw, -0.12 + e.pitch + e.roll);
            (guinada.cos() * arfagem.cos() > 0.04).then(|| (lado, guinada.sin() * arfagem.cos() * rx, -arfagem.sin() * ry, guinada.cos().max(0.18), arfagem.cos().max(0.18)))
        })
        .collect();
    let escuro = hex(if redondos { 0x8a4b12 } else { 0x111317 });
    let linha = |dv: &mut DrawVector, pts: &[(f32, f32)], esp: f32| {
        poly(dv, &Poly { pts: pts.iter().map(|&(x, y)| corpo.apply(x, y)).collect(), closed: false }, 0.0, 0.0);
        tracar(dv, escuro, 1.0, esp);
    };
    if let [l, d] = olhos[..] {
        let ponte = [(l.1 + w / 2.0 * l.3 * 0.9, l.2 - h * 0.18), ((l.1 + d.1) / 2.0, (l.2 + d.2) / 2.0 - h * 0.3), (d.1 - w / 2.0 * d.3 * 0.9, d.2 - h * 0.18)];
        linha(dv, &ponte, r * 0.07);
    }
    for o in &olhos {
        linha(dv, &[(o.1 + o.0 * w / 2.0 * o.3, o.2 - h * 0.2), (o.0 * rx, o.2 - h * 0.35)], r * 0.06);
    }
    for o in &olhos {
        let m = corpo.translate(o.1, o.2).scale(o.3, o.4);
        if redondos {
            let aro = ellipse(&m, 0.0, 0.0, w / 2.0, w / 2.0);
            poly(dv, &aro, 0.0, 0.0);
            preencher(dv, solida(hex(0xbee1ff), 0.18));
            poly(dv, &aro, 0.0, 0.0);
            tracar(dv, hex(0x9a5a1a), 1.0, r * 0.065);
            continue;
        }
        let lente = crate::eavy::round_rect(&m, -w / 2.0, -h / 2.0, w, h, h * 0.42);
        poly(dv, &lente, 0.0, 0.0);
        preencher(dv, solida(escuro, 0.82));
        poly(dv, &lente, 0.0, 0.0);
        tracar(dv, hex(0x0b0c0f), 1.0, r * 0.05);
        poly(dv, &Poly { pts: vec![m.apply(-w * 0.28, -h * 0.05), m.apply(-w * 0.05, -h * 0.3)], closed: false }, 0.0, 0.0);
        tracar(dv, [1.0; 3], 0.45, r * 0.05);
    }
}

/// Coroa (outfits.ts `crownPart`): a metade de trás vai antes do corpo, a da frente depois, com as pedras.
fn coroa(dv: &mut DrawVector, e: &Engine, cx: f32, cy: f32, r: f32, frente: bool) {
    use std::f32::consts::PI;
    const BASE: f32 = 0.46;
    const TOPO: f32 = 0.66;
    const PONTA: f32 = 0.42;
    let (rx, ry) = (r * 1.14, r * 0.88);
    let corpo = Affine::id().translate(cx, cy).rotate(e.tilt).scale(e.sx, e.sy);
    // `proj`: ponto da cabeça para o plano, com a profundidade.
    let proj = |(x, y, z): (f32, f32, f32)| {
        let (sn, cs) = e.yaw.sin_cos();
        let (x1, z1) = (x * cs + z * sn, -x * sn + z * cs);
        let (sp, cp) = (-0.3 + e.pitch * 0.4).sin_cos();
        (x1 * rx, -(y * cp + z1 * sp) * ry, -y * sp + z1 * cp)
    };
    // `surf`: ponto na superfície à altura y e longitude `lon`.
    let surf = |y: f32, lon: f32, s: f32| {
        let raio = (1.0 - y.abs().min(1.0).powf(2.7)).powf(1.0 / 2.7) * s;
        (raio * lon.sin(), y, raio * lon.cos())
    };
    let mut gomos: Vec<[(f32, f32); 2]> = (0..=120)
        .filter_map(|i| {
            let lon = -PI + i as f32 / 120.0 * 2.0 * PI;
            let b = proj(surf(BASE, lon, 1.06));
            let fase = (lon + PI) / (2.0 * PI) * 8.0;
            let pico = (1.0 - (fase.fract() - 0.5).abs() * 2.0).max(0.0).powf(1.6);
            let (tx, _, tz) = surf(TOPO, lon, 1.06);
            let c = proj((tx * (1.0 - 0.08 * pico), TOPO + PONTA * pico, tz * (1.0 - 0.08 * pico)));
            let vale = if frente { b.2 >= 0.0 } else { b.2 < 0.02 };
            vale.then_some([(b.0, b.1), (c.0, c.1)])
        })
        .collect();
    if gomos.len() < 2 {
        return;
    }
    gomos.sort_by(|a, b| a[0].0.total_cmp(&b[0].0));
    let pts = gomos.iter().map(|g| g[1]).chain(gomos.iter().rev().map(|g| g[0])).map(|(x, y)| corpo.apply(x, y)).collect();
    poly(dv, &Poly { pts, closed: true }, 0.0, 0.0);
    let parada = |o: f32, c: u32| {
        let c = hex(c);
        GradientStop::new(o, c[0], c[1], c[2], 1.0)
    };
    let cores = if frente { vec![parada(0.0, 0xffe58a), parada(0.5, 0xfbbf24), parada(1.0, 0xd08a0b)] } else { vec![parada(0.0, 0xc98a12), parada(1.0, 0x8a5a06)] };
    preencher(dv, VectorPaint::linear_gradient(cx, cy - ry * 1.05, cx, cy - ry * 0.45, cores));
    if !frente {
        return;
    }
    for k in 0..8 {
        let lon = -PI + (k as f32 + 0.5) / 8.0 * 2.0 * PI;
        let (tx, _, tz) = surf(TOPO, lon, 1.06);
        let ponta = proj((tx * 0.92, TOPO + PONTA, tz * 0.92));
        let meio = proj(surf((BASE + TOPO) / 2.0, lon, 1.06 * 1.01));
        if meio.2 <= 0.12 {
            continue;
        }
        let q = r * 0.055;
        poly(dv, &ellipse(&corpo, ponta.0, ponta.1 - q * 0.5, q, q), 0.0, 0.0);
        preencher(dv, solida(hex(0xf2c94c), 1.0));
        let g = r * 0.075;
        poly(dv, &ellipse(&corpo, meio.0, meio.1, g * meio.2.max(0.35), g), 0.0, 0.0);
        preencher(dv, solida(hex([0xef4444, 0x3b82f6, 0x22c55e, 0xa855f7][k % 4]), 1.0));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn andam_dentro_do_trecho_e_saltam() {
        let mut t = Tropa::nova("geral", 0x8e939c, 790.0, 168.0);
        let antes: Vec<f32> = t.andarilhos.iter().map(|a| a.x).collect();
        assert!((antes[0] - 574.0).abs() < 1.0, "posição do R01: {}", antes[0]);
        let (mut saltou, mut andou) = (false, false);
        for _ in 0..60 * 30 {
            t.passo(1.0 / 60.0);
            for (k, a) in t.andarilhos.iter().enumerate() {
                assert!(a.x >= 790.0 - 358.0 && a.x <= 790.0 - 18.0, "saiu do chão: {}", a.x);
                saltou |= a.salto > 10.0;
                andou |= (a.x - antes[k]).abs() > 20.0;
            }
        }
        assert!(saltou && andou);
    }

    #[test]
    fn toque_faz_saltar_e_pensando_nao_anda() {
        let mut t = Tropa::nova("chat", 0xe07950, 790.0, 168.0);
        let x = t.andarilhos[0].x;
        t.clique(x);
        t.passo(0.05);
        assert!(t.andarilhos[0].salto > 5.0);
        for _ in 0..600 {
            t.passo(1.0 / 60.0);
        }
        assert_eq!(t.andarilhos[0].x, x, "quem pensa fica parado");
    }

    #[test]
    fn particulas_fogem_do_ponteiro() {
        let mut t = Tropa::nova("geral", 0x8e939c, 790.0, 168.0);
        let (px, py) = (t.pontos[0].x + 3.0, t.pontos[0].y);
        t.ponteiro = Some((px, py));
        let d0 = (t.pontos[0].x - px).hypot(t.pontos[0].y - py);
        for _ in 0..30 {
            t.passo(1.0 / 60.0);
        }
        assert!((t.pontos[0].x - px).hypot(t.pontos[0].y - py) > d0 + 5.0);
    }
}
