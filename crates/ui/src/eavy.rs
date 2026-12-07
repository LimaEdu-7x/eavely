//! Porte do Coucou (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou): windows/src/mochi/engine.ts,
//! core/layout.ts e island/island.ts.
//!
//! Eavy = Mochi do Coucou + 3 traços.
//! (798a4ef): motor (src/mochi/engine.ts), lugar na ilha (layout.ts:148-179), vida na fechada,
//! carinho, tapa e tonto (island.ts:945-963, 1163-1240, 1441-1452). Caminhos relativos a coucou/windows/.
//! Quem manda no modo e na vista é a `Forma`.
//! Estados: `idle`, `approval` (olho wide, pulo, selo "!") e `dizzy`.
//! `question` (inclinado, selo sem o "?").
//! `finished` (olho feliz, giro, selo de ponto, sem a faísca).
//! PENDENTE (engine.ts:95-105): working/thinking/error/sleeping,
//! respiração do mini (isMini, engine.ts:662-664), mãos, partículas, arrastar.

use crate::forma::{Forma, Modo, Mola, Vista};
use eavely_core::Instante;
use std::f32::consts::PI;

// ── Curvas (src/core/anim.ts:6-16) ────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
pub enum Ease {
    Out,
    InOut,
    Back,
    Lin,
}

impl Ease {
    pub fn f(self, t: f32) -> f32 {
        match self {
            Ease::Out => 1.0 - (1.0 - t).powi(3),
            Ease::InOut => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::Back => {
                let c1 = 1.7;
                let c3 = c1 + 1.0;
                1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
            }
            Ease::Lin => t,
        }
    }
}

/// Sorteio com semente: o --quadro reproduz o mesmo instante sempre.
#[derive(Clone, Debug)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.max(1))
    }
    /// [0, 1)
    pub fn sortear(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32) / ((1u64 << 24) as f32)
    }
}

// ── Motor (src/mochi/engine.ts) ───────────────────────────────────────────────

const EYE_W: f32 = 0.25; // engine.ts:66
const EYE_H: f32 = 0.27; // engine.ts:67
const EYE_SP: f32 = 0.37; // engine.ts:68
const EYE_P: f32 = -0.12; // engine.ts:69
pub const BASE_TOP: [f32; 3] = [0.929, 0.929, 0.937]; // #EDEDEF engine.ts:70
pub const BASE_BOTTOM: [f32; 3] = [0.769, 0.773, 0.792]; // #C4C5CA engine.ts:71
pub const INK: [f32; 3] = [26.0 / 255.0, 20.0 / 255.0, 18.0 / 255.0]; // #1A1412 engine.ts:72
const COL_IDLE: [f32; 3] = [0.902, 0.914, 0.933]; // engine.ts:76
const COL_DIZZY: [f32; 3] = [0.957, 0.447, 0.714]; // engine.ts:86
pub const APPROVAL: [f32; 3] = [0.961, 0.647, 0.141]; // #F5A524 engine.ts:80, layout.ts:190
pub const QUESTION: [f32; 3] = [0.133, 0.827, 0.933]; // C.question engine.ts:81
pub const FINISHED: [f32; 3] = [52.0 / 255.0, 211.0 / 255.0, 153.0 / 255.0]; // #34D399 layout.ts:194
pub const HEART: [f32; 3] = [1.0, 77.0 / 255.0, 109.0 / 255.0]; // #FF4D6D engine.ts:1041
/// 3 traços do Eavy (m1-motor.js:763): #BFB6A3 a 85 %.
pub const TRACE: [f32; 4] = [191.0 / 255.0, 182.0 / 255.0, 163.0 / 255.0, 0.85];
/// Bochechas (engine.ts:828-840).
pub const BLUSH: [f32; 3] = [1.0, 120.0 / 255.0, 150.0 / 255.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EyeShape {
    Pill,
    /// Aprovação: pílula 1,16 × 1,12 (engine.ts:988-990).
    Wide,
    Line,
    Spiral,
    Happy,
    Heart,
    /// Surpresa, piscadela e orgulho (emotes do hero das Configurações).
    Dot,
    Wink,
    Star,
    /// Dormindo.
    Closed,
}

/// Emotes sorteados no hero (engine.ts:458-503; hero.ts `EMOTES`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Emote {
    Amor,
    Feliz,
    Piscadela,
    Orgulho,
    Surpresa,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Voa {
    Coracao,
    Estrela,
    Z,
}

/// Coração, estrela ou "z" que sobe do Eavy (engine.ts:505-520), em frações do raio.
#[derive(Clone, Copy, Debug)]
pub struct Particula {
    pub tipo: Voa,
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub idade: f32,
    pub vida: f32,
    pub giro: f32,
    pub tam: f32,
}
pub const STAR: [f32; 3] = [247.0 / 255.0, 179.0 / 255.0, 43.0 / 255.0];
/// `C.working` (engine.ts:77).
pub const WORKING: [f32; 3] = [0.231, 0.62, 1.0];
/// `C.thinking` (engine.ts:78).
pub const THINKING: [f32; 3] = [0.545, 0.361, 0.965];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BotState {
    Idle,
    /// Pedido de permissão esperando (engine.ts:99): âmbar, tinta 0,78, olho wide, selo "!", pula.
    Approval,
    /// Pergunta esperando (engine.ts:100): ciano, tinta 0,75, olho pílula, inclinado 0,17, selo "?".
    Question,
    /// Terminou (engine.ts:102): verde, tinta 0,35, olho feliz, selo de ponto, um giro ao entrar.
    Finished,
    Dizzy,
    /// Pensando (engine.ts:97): olha para o canto, selo de três pontos.
    Thinking,
    /// Trabalhando: como o pensando, em azul e sem olhar para o canto.
    Working,
    /// Dormindo (engine.ts:104): olhos fechados, respira e solta "z".
    Sleeping,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prop {
    Open,
    Sy,
    Sx,
    Oy,
    Roll,
    Blush,
    Tilt,
    Es,
    Hands,
}
const NPROPS: usize = 9;
const PROPS: [Prop; NPROPS] = [Prop::Open, Prop::Sy, Prop::Sx, Prop::Oy, Prop::Roll, Prop::Blush, Prop::Tilt, Prop::Es, Prop::Hands];

#[derive(Clone, Debug)]
struct Tween {
    keys: Vec<(f32, f32, Ease)>,
    index: usize,
    from: f32,
    start: f64,
}

#[derive(Clone, Debug)]
pub struct Engine {
    pub open: f32,
    pub sx: f32,
    pub sy: f32,
    pub ox: f32,
    pub oy: f32,
    pub roll: f32,
    pub tilt: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub es: f32,
    pub blush: f32,
    pub tint: f32,
    pub tg_es: f32,
    pub col: [f32; 3],
    col_t: [f32; 3],
    pub state: BotState,
    eye_override: Option<EyeShape>,
    eye_override_until: f64,
    pub look_x: f32,
    pub look_y: f32,
    /// "Reduzir movimento": sem pulo, giro, inclinação, squash nem suavização; o piscar fica.
    pub reduzido: bool,
    /// Música tocando (island.ts:1416-1424): dança a 112 BPM; `nivel_danca` entra em 0,3 s e sai em 0,5 s.
    pub dancando: bool,
    pub nivel_danca: f32,
    /// Corpo de cor chapada (a pílula da música em foco: verde do app, island.ts:1388-1394). None = degradê do Mochi.
    pub cor_corpo: Option<[f32; 3]>,
    tweens: [Option<Tween>; NPROPS],
    t0: f64,
    next_blink: f64,
    slap_times: Vec<f64>,
    /// Piscada dupla (setTimeout 230 ms, engine.ts:685).
    blink_timers: Vec<f64>,
    /// Aceno (engine.ts:399-431): mãos 0..1, janela do balanço e (início, passos já dados).
    pub hands: f32,
    pub wave_start: f64,
    pub wave_until: f64,
    greet: Option<(f64, u8)>,
    pub particulas: Vec<Particula>,
    proximo_z: f64,
}

impl Engine {
    pub fn new(rng: &mut Rng, now: f64) -> Self {
        Engine {
            open: 1.0,
            sx: 1.0,
            sy: 1.0,
            ox: 0.0,
            oy: 0.0,
            roll: 0.0,
            tilt: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            es: 1.0,
            blush: 0.0,
            tint: 0.0,
            tg_es: 1.0,
            col: COL_IDLE,
            col_t: COL_IDLE,
            state: BotState::Idle,
            eye_override: None,
            eye_override_until: 0.0,
            look_x: 0.0,
            look_y: 0.0,
            reduzido: false,
            dancando: false,
            nivel_danca: 0.0,
            cor_corpo: None,
            tweens: Default::default(),
            t0: now - rng.sortear() as f64 * 5.0,               // engine.ts:265
            next_blink: now + 1.5 + rng.sortear() as f64 * 2.0, // engine.ts:266
            slap_times: Vec::new(),
            blink_timers: Vec::new(),
            hands: 0.0,
            wave_start: 0.0,
            wave_until: 0.0,
            greet: None,
            particulas: Vec::new(),
            proximo_z: 0.0,
        }
    }

    fn get(&mut self, p: Prop) -> &mut f32 {
        match p {
            Prop::Open => &mut self.open,
            Prop::Sy => &mut self.sy,
            Prop::Sx => &mut self.sx,
            Prop::Oy => &mut self.oy,
            Prop::Roll => &mut self.roll,
            Prop::Blush => &mut self.blush,
            Prop::Tilt => &mut self.tilt,
            Prop::Es => &mut self.es,
            Prop::Hands => &mut self.hands,
        }
    }
    fn locked(&self, p: Prop) -> bool {
        self.tweens[p as usize].is_some()
    }

    /// engine.ts:588-593. Com movimento reduzido só o piscar e as bochechas animam (§5).
    fn anim(&mut self, p: Prop, keys: &[(f32, f32, Ease)], now: f64) {
        if self.reduzido && !matches!(p, Prop::Open | Prop::Blush) {
            return;
        }
        let from = *self.get(p);
        self.tweens[p as usize] = Some(Tween { keys: keys.to_vec(), index: 0, from, start: now });
    }

    pub fn eye_shape(&self) -> EyeShape {
        self.eye_override.unwrap_or(match self.state {
            BotState::Idle | BotState::Question | BotState::Thinking | BotState::Working => EyeShape::Pill,
            BotState::Sleeping => EyeShape::Closed,
            BotState::Approval => EyeShape::Wide,
            BotState::Finished => EyeShape::Happy,
            BotState::Dizzy => EyeShape::Spiral,
        })
    }

    /// engine.ts:280-317 (idle, approval e dizzy)
    pub fn set_state(&mut self, next: BotState, now: f64) {
        if self.state == next {
            return;
        }
        self.state = next;
        match next {
            BotState::Idle => {
                self.col_t = COL_IDLE;
                self.tint = 0.0;
                self.blink(now);
            }
            BotState::Approval => {
                self.col_t = APPROVAL;
                self.tint = 0.78;
                self.anim(Prop::Oy, &[(-0.2, 150.0, Ease::Out), (0.0, 300.0, Ease::Back)], now); // engine.ts:301-303
            }
            BotState::Question => {
                self.col_t = QUESTION;
                self.tint = 0.75;
                self.blink(now); // engine.ts:307-309
            }
            BotState::Finished => {
                self.col_t = FINISHED;
                self.tint = 0.35;
                self.do_roll(950.0, 1.0, now); // engine.ts:291-294 (a faísca de 500 ms fica de fora: partículas)
            }
            BotState::Working => {
                self.col_t = WORKING;
                self.tint = 0.72;
                self.blink(now);
            }
            BotState::Sleeping => {
                self.col_t = [0.58, 0.635, 0.722];
                self.tint = 0.32;
            }
            BotState::Thinking => {
                self.col_t = THINKING;
                self.tint = 0.72;
                self.blink(now);
            }
            BotState::Dizzy => {
                self.col_t = COL_DIZZY;
                self.tint = 0.7;
                self.do_roll(1300.0, 2.0, now); // engine.ts:304-306
            }
        }
    }

    /// engine.ts:350-353
    pub fn blink(&mut self, now: f64) {
        if self.locked(Prop::Open) {
            return;
        }
        self.anim(Prop::Open, &[(0.06, 70.0, Ease::InOut), (1.0, 130.0, Ease::Out)], now);
    }

    /// engine.ts:355-360 (o impulso físico só move roupas: fora daqui)
    pub fn squash(&mut self, now: f64) {
        self.anim(Prop::Sy, &[(0.78, 70.0, Ease::Out), (1.1, 130.0, Ease::Out), (1.0, 170.0, Ease::InOut)], now);
        self.anim(Prop::Sx, &[(1.16, 70.0, Ease::Out), (0.95, 130.0, Ease::Out), (1.0, 170.0, Ease::InOut)], now);
    }

    /// engine.ts:374-392. Devolve true quando vira tonto (3 tapas em 1,7 s).
    pub fn slap(&mut self, now: f64) -> bool {
        // interruptGreet (engine.ts:433-439).
        if self.hands > 0.01 || now < self.wave_until {
            (self.greet, self.wave_start, self.wave_until) = (None, 0.0, 0.0);
            self.anim(Prop::Hands, &[(0.0, 150.0, Ease::InOut)], now);
        }
        if self.state == BotState::Dizzy {
            return false;
        }
        self.slap_times.retain(|s| now - s < 1.7);
        self.slap_times.push(now);
        self.squash(now);
        if self.slap_times.len() >= 3 {
            self.slap_times.clear();
            true
        } else {
            self.eye_override = Some(EyeShape::Line);
            self.eye_override_until = now + 0.8;
            false
        }
    }

    fn do_roll(&mut self, ms: f32, turns: f32, now: f64) {
        self.roll = 0.0;
        self.anim(Prop::Roll, &[(2.0 * PI * turns, ms, Ease::InOut)], now);
    }

    /// engine.ts:458-500 (love e happy). Partículas (corações) ficam de fora.
    pub fn emote_love(&mut self, now: f64) {
        let d = 1.8;
        self.eye_override = Some(EyeShape::Heart);
        self.eye_override_until = now + d as f64;
        self.anim(Prop::Blush, &[(1.0, 300.0, Ease::Out), (1.0, (d - 0.6) * 1000.0, Ease::Lin), (0.0, 300.0, Ease::InOut)], now);
        self.anim(Prop::Oy, &[(-0.1, 160.0, Ease::Out), (0.0, 300.0, Ease::Back)], now);
    }
    pub fn emote_happy(&mut self, now: f64) {
        self.eye_override = Some(EyeShape::Happy);
        self.eye_override_until = now + 1.8;
        self.anim(Prop::Blush, &[(0.6, 200.0, Ease::Out), (0.0, 600.0, Ease::InOut)], now);
    }

    fn emitir(&mut self, tipo: Voa, n: u8, rng: &mut Rng) {
        let z = if tipo == Voa::Z { 1.0 } else { 0.0 };
        for i in 0..n {
            self.particulas.push(Particula {
                tipo,
                x: (rng.sortear() - 0.5) * 0.9 + 0.55 * z,
                y: -0.7 - rng.sortear() * 0.2,
                vx: (rng.sortear() - 0.5) * 0.35 + 0.18 * z,
                vy: -(0.45 + rng.sortear() * 0.35),
                idade: -(i as f32) * 0.14,
                vida: 1.3 + rng.sortear() * 0.5,
                giro: rng.sortear() * 2.0 * PI,
                tam: 0.15 + rng.sortear() * 0.08,
            });
        }
    }

    /// `triggerEmote` com as partículas (engine.ts:458-503; a ilha usa `emote_love`/`emote_happy`, sem elas).
    pub fn reagir(&mut self, e: Emote, now: f64, rng: &mut Rng) {
        const D: f32 = 1.8;
        let olho = |s: &mut Self, o: EyeShape| (s.eye_override, s.eye_override_until) = (Some(o), now + D as f64);
        match e {
            Emote::Amor => {
                self.emote_love(now);
                self.emitir(Voa::Coracao, 4, rng);
            }
            Emote::Feliz => self.emote_happy(now),
            Emote::Surpresa => {
                olho(self, EyeShape::Dot);
                self.anim(Prop::Oy, &[(-0.3, 140.0, Ease::Out), (0.0, 380.0, Ease::Back)], now);
                self.anim(Prop::Es, &[(1.25, 120.0, Ease::Out), (1.0, 500.0, Ease::InOut)], now);
            }
            Emote::Orgulho => {
                olho(self, EyeShape::Star);
                self.emitir(Voa::Estrela, 5, rng);
                self.anim(Prop::Tilt, &[(-0.14, 220.0, Ease::Out), (-0.14, (D - 0.5) * 1000.0, Ease::Lin), (0.0, 280.0, Ease::InOut)], now);
                self.anim(Prop::Blush, &[(0.7, 250.0, Ease::Out), (0.7, (D - 0.5) * 1000.0, Ease::Lin), (0.0, 300.0, Ease::InOut)], now);
            }
            Emote::Piscadela => {
                olho(self, EyeShape::Wink);
                self.anim(Prop::Tilt, &[(0.12, 160.0, Ease::Out), (0.12, (D - 0.4) * 1000.0, Ease::Lin), (0.0, 240.0, Ease::InOut)], now);
            }
        }
    }

    /// O aceno, o "coucou" (engine.ts:399-431).
    pub fn cumprimentar(&mut self, now: f64) {
        (self.wave_start, self.wave_until, self.greet) = (now + 0.45, now + 1.55, Some((now, 0)));
        (self.eye_override, self.eye_override_until) = (Some(EyeShape::Happy), now + 2.0);
        self.anim(Prop::Oy, &[(-0.06, 220.0, Ease::Out), (0.0, 220.0, Ease::Back)], now);
    }

    /// Os `setTimeout` do aceno.
    fn passo_aceno(&mut self, now: f64) {
        const QUANDO: [f64; 5] = [0.25, 0.55, 1.5, 1.55, 1.75];
        while let Some((t0, k)) = self.greet {
            let Some(q) = QUANDO.get(k as usize) else {
                self.greet = None;
                return;
            };
            if now < t0 + q {
                return;
            }
            self.greet = Some((t0, k + 1));
            match k {
                0 => {
                    self.anim(Prop::Hands, &[(1.0, 280.0, Ease::Out)], now);
                    self.anim(Prop::Sy, &[(0.95, 100.0, Ease::Out), (1.0, 260.0, Ease::Back)], now);
                    self.anim(Prop::Sx, &[(1.04, 100.0, Ease::Out), (1.0, 260.0, Ease::Back)], now);
                }
                1 | 2 => self.blink(now),
                3 => {
                    self.wave_until = 0.0;
                    self.anim(Prop::Hands, &[(0.0, 200.0, Ease::InOut)], now);
                }
                _ => (self.eye_override, self.eye_override_until) = (Some(EyeShape::Happy), now + 0.3),
            }
        }
    }

    /// engine.ts:597-695
    pub fn update(&mut self, dt: f32, now: f64, rng: &mut Rng) {
        // stepDanceLevel (engine.ts:171-176); com movimento reduzido não dança.
        let alvo_danca = if self.dancando && !self.reduzido { 1.0 } else { 0.0 };
        self.nivel_danca = if self.nivel_danca < alvo_danca {
            (self.nivel_danca + dt / 0.3).min(alvo_danca)
        } else {
            (self.nivel_danca - dt / 0.5).max(alvo_danca)
        };
        self.passo_aceno(now);
        for p in &mut self.particulas {
            p.idade += dt;
        }
        self.particulas.retain(|p| p.idade < p.vida);
        let n = self.blink_timers.len();
        self.blink_timers.retain(|t| *t > now);
        if self.blink_timers.len() < n {
            self.blink(now);
        }

        for (i, p) in PROPS.into_iter().enumerate() {
            let Some(mut tw) = self.tweens[i].take() else { continue };
            let mut done = false;
            let k = tw.keys[tw.index];
            let pr = (((now - tw.start) * 1000.0) as f32 / k.1).clamp(0.0, 1.0);
            *self.get(p) = tw.from + (k.0 - tw.from) * k.2.f(pr);
            if pr >= 1.0 {
                tw.from = k.0;
                tw.index += 1;
                tw.start = now;
                if tw.index >= tw.keys.len() {
                    done = true;
                    if p == Prop::Roll {
                        self.roll = 0.0; // onComplete, engine.ts:396
                    }
                }
            }
            if !done {
                self.tweens[i] = Some(tw);
            }
        }

        let t = (now - self.t0) as f32;
        let mut ty = self.look_x * 0.62; // engine.ts:618
        let mut tp = self.look_y * 0.5; // engine.ts:619
        if self.state == BotState::Thinking {
            (ty, tp) = (ty * 0.35 + 0.55 * 0.55, tp * 0.3 + 0.55 * 0.5); // cfg.look (engine.ts:97,621-624)
        }
        if self.state == BotState::Dizzy {
            ty = (t * 9.0).sin() * 0.25; // engine.ts:630
        }
        if self.state == BotState::Sleeping {
            (ty, tp) = (0.0, -0.14);
        }

        // Pulo da aprovação (engine.ts:654-656).
        let bounce = if self.state == BotState::Approval { -(t * 5.2).sin().abs() * 0.07 } else { 0.0 };
        if self.reduzido {
            // §5: oy = ox = roll = tilt = 0, sx = sy = 1, olhar e cor sem suavização; o tonto não balança.
            (self.oy, self.ox, self.roll, self.tilt, self.sx, self.sy) = (0.0, 0.0, 0.0, 0.0, 1.0, 1.0);
            (self.yaw, self.pitch) = if self.state == BotState::Dizzy { (0.0, 0.0) } else { (self.look_x * 0.62, self.look_y * 0.5) };
            self.es = self.tg_es;
            self.col = self.col_t;
            self.piscar(now, rng);
            return;
        }
        let k_gen = 1.0 - 0.0008f32.powf(dt); // engine.ts:655
        if !self.locked(Prop::Oy) {
            self.oy += (bounce - self.oy) * k_gen;
        }
        let k_look = 1.0 - 0.0025f32.powf(dt); // engine.ts:672
        self.yaw += (ty - self.yaw) * k_look;
        self.pitch += (tp - self.pitch) * k_look;
        let mut tg_tilt = if self.state == BotState::Question { 0.17 } else { 0.0 }; // cfg.tilt (engine.ts:100,647)
        if now > self.wave_start && now < self.wave_until {
            tg_tilt = -0.06 + (2.0 * PI * 1.2 * (now - self.wave_start) as f32).sin() * 0.07; // engine.ts:649-652
        }
        if !self.locked(Prop::Tilt) {
            self.tilt += (tg_tilt - self.tilt) * k_gen;
        }
        // Respiração de quem dorme (engine.ts, `breathes`, amplitude 0,035).
        let folego = if self.state == BotState::Sleeping { (t * 1.8).sin() * 0.035 } else { 0.0 };
        if !self.locked(Prop::Sy) {
            self.sy += (1.0 + folego - self.sy) * k_gen;
        }
        if !self.locked(Prop::Sx) {
            self.sx += (1.0 - folego * 0.57 - self.sx) * k_gen;
        }
        if self.state == BotState::Sleeping && now > self.proximo_z {
            self.proximo_z = now + 1.3;
            self.emitir(Voa::Z, 1, rng);
        }
        if !self.locked(Prop::Es) {
            self.es += (self.tg_es - self.es) * k_gen;
        }
        let k_col = 1.0 - 0.002f32.powf(dt); // engine.ts:680
        for c in 0..3 {
            self.col[c] += (self.col_t[c] - self.col[c]) * k_col;
        }
        self.piscar(now, rng);
    }

    /// Piscar sozinho e fim do olho trocado (engine.ts:682-689). Continua com movimento reduzido (§5).
    fn piscar(&mut self, now: f64, rng: &mut Rng) {
        if now > self.next_blink {
            // engine.ts:682-689
            if !matches!(self.state, BotState::Dizzy | BotState::Sleeping) {
                self.blink(now);
                if rng.sortear() < 0.22 {
                    self.blink_timers.push(now + 0.230);
                }
            } else {
                rng.sortear();
            }
            self.next_blink = now + 2.2 + rng.sortear() as f64 * 3.2;
        }
        if self.eye_override.is_some() && now > self.eye_override_until {
            self.eye_override = None;
        }
    }

    /// Algo ainda se mexe: tween, tonto (espiral contínua), aprovação (pula sem parar, engine.ts:569),
    /// olho trocado ou suavização longe do alvo.
    /// ε = 0,002: menos de 0,1 px no tamanho do Eavy.
    pub fn moving(&self) -> bool {
        const E: f32 = 0.002;
        let longe = |a: f32, b: f32| (a - b).abs() > E;
        if self.reduzido {
            // Sem pulo e sem espiral girando: só piscar e bochechas (tweens) e o olho trocado.
            return self.tweens.iter().any(|t| t.is_some()) || self.eye_override.is_some();
        }
        self.tweens.iter().any(|t| t.is_some())
            || self.nivel_danca > 0.001
            || matches!(self.state, BotState::Approval | BotState::Dizzy)
            || self.eye_override.is_some()
            || longe(self.yaw, self.look_x * 0.62)
            || longe(self.pitch, self.look_y * 0.5)
            || longe(self.oy, 0.0)
            || longe(self.tilt, if self.state == BotState::Question { 0.17 } else { 0.0 })
            || longe(self.sy, 1.0)
            || longe(self.sx, 1.0)
            || longe(self.es, self.tg_es)
            || (0..3).any(|c| longe(self.col[c], self.col_t[c]))
    }

    /// Próximo instante (s) em que algo muda sozinho (piscar).
    fn next_due(&self) -> f64 {
        self.blink_timers.iter().copied().fold(self.next_blink, f64::min)
    }
}

// ── Formas (engine.ts:797-1040) ───────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct Affine {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}
impl Affine {
    pub fn id() -> Self {
        Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 }
    }
    pub fn translate(self, x: f32, y: f32) -> Self {
        self.mul(Affine { e: x, f: y, ..Affine::id() })
    }
    pub fn scale(self, sx: f32, sy: f32) -> Self {
        self.mul(Affine { a: sx, d: sy, ..Affine::id() })
    }
    pub fn rotate(self, r: f32) -> Self {
        let (s, c) = r.sin_cos();
        self.mul(Affine { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 })
    }
    fn mul(self, o: Affine) -> Self {
        Affine {
            a: self.a * o.a + self.c * o.b,
            b: self.b * o.a + self.d * o.b,
            c: self.a * o.c + self.c * o.d,
            d: self.b * o.c + self.d * o.d,
            e: self.a * o.e + self.c * o.f + self.e,
            f: self.b * o.e + self.d * o.f + self.f,
        }
    }
    pub fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        (self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f)
    }
    pub fn scale_len(&self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }
}

/// Polígono (ou polilinha) em coordenadas do painel.
#[derive(Clone, Debug, Default)]
pub struct Poly {
    pub pts: Vec<(f32, f32)>,
    pub closed: bool,
}

impl Poly {
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        if self.pts.is_empty() {
            return (0.0, 0.0, 0.0, 0.0);
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for &(x, y) in &self.pts {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        (x0, y0, x1 - x0, y1 - y0)
    }
}

pub(crate) fn round_rect(m: &Affine, x: f32, y: f32, w: f32, h: f32, r: f32) -> Poly {
    let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
    let mut pts = Vec::with_capacity(40);
    let corners = [(x + w - r, y + r, -PI / 2.0), (x + w - r, y + h - r, 0.0), (x + r, y + h - r, PI / 2.0), (x + r, y + r, PI)];
    for (cx, cy, a0) in corners {
        for i in 0..=8 {
            let a = a0 + (i as f32 / 8.0) * PI / 2.0;
            pts.push(m.apply(cx + a.cos() * r, cy + a.sin() * r));
        }
    }
    Poly { pts, closed: true }
}

pub(crate) fn estrela(m: &Affine, ro: f32, ri: f32) -> Poly {
    let pts = (0..10).map(|i| {
        let (r, a) = (if i % 2 == 1 { ri } else { ro }, -PI / 2.0 + i as f32 * PI / 5.0);
        m.apply(a.cos() * r, a.sin() * r)
    });
    Poly { pts: pts.collect(), closed: true }
}
pub(crate) fn ellipse(m: &Affine, cx: f32, cy: f32, rx: f32, ry: f32) -> Poly {
    let pts = (0..48)
        .map(|i| {
            let a = i as f32 / 48.0 * 2.0 * PI;
            m.apply(cx + a.cos() * rx, cy + a.sin() * ry)
        })
        .collect();
    Poly { pts, closed: true }
}

fn arc(m: &Affine, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Poly {
    let pts = (0..=24)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 24.0;
            m.apply(cx + a.cos() * r, cy + a.sin() * r)
        })
        .collect();
    Poly { pts, closed: false }
}

pub(crate) fn cubic(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), out: &mut Vec<(f32, f32)>) {
    for i in 1..=16 {
        let t = i as f32 / 16.0;
        let u = 1.0 - t;
        out.push((
            u * u * u * p0.0 + 3.0 * u * u * t * p1.0 + 3.0 * u * t * t * p2.0 + t * t * t * p3.0,
            u * u * u * p0.1 + 3.0 * u * u * t * p1.1 + 3.0 * u * t * t * p2.1 + t * t * t * p3.1,
        ));
    }
}

/// #bot-glow: radial-gradient(circle, cor 0%, transparent 62%) + filter: blur(6px) (style.css:147-153,
/// island.ts:1350-1355). O Makepad não tem blur: o desfoque entra nas paradas (convolução gaussiana 1D
/// do perfil ao longo do raio). `raio` = raio do "circle" do CSS. Devolve (posição 0..1, alfa relativo).
pub fn glow_stops(raio: f32) -> Vec<(f32, f32)> {
    let sigma = 6.0f32;
    let r0 = 0.62 * raio;
    let perfil = |r: f32| (1.0 - r.abs() / r0).max(0.0);
    (0..=12)
        .map(|k| {
            let r = (r0 + 3.0 * sigma) * k as f32 / 12.0;
            let (mut soma, mut peso) = (0.0f32, 0.0f32);
            for j in -12..=12 {
                let o = j as f32 * sigma / 4.0;
                let w = (-(o * o) / (2.0 * sigma * sigma)).exp();
                soma += w * perfil(r + o);
                peso += w;
            }
            ((r / raio).min(1.0), soma / peso)
        })
        .collect()
}

/// Olho: preenchido ou traço.
#[derive(Clone, Debug)]
pub struct EyeGeom {
    pub poly: Poly,
    pub stroke: Option<f32>,
    pub color: [f32; 3],
}

/// Mistura linear `a → b` (t = 0 é `a`).
fn misturar(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Tudo o que é preciso para desenhar o Eavy num quadro (coordenadas do painel).
#[derive(Clone, Debug)]
pub struct EavyGeom {
    /// Corpo chapado nesta cor, sem degradê, sombra nem brilho (engine.ts:892-896).
    pub solido: Option<[f32; 3]>,
    /// Topo e base do degradê do corpo quando há cor de música (None = o branco do Mochi).
    pub base: Option<([f32; 3], [f32; 3])>,
    /// Centro do corpo e raios já com sx/sy (para os gradientes).
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub r: f32,
    pub body: Poly,
    pub col: [f32; 3],
    pub tint: f32,
    pub blush: Vec<Poly>,
    pub blush_alpha: f32,
    pub traces: Vec<Poly>,
    pub eyes: Vec<EyeGeom>,
    /// Brilho em volta: (centro x, centro y, diâmetro, cor, opacidade).
    pub glow: Option<(f32, f32, f32, [f32; 3], f32)>,
    /// Selo por cima de tudo (engine.ts:850-851): formas sólidas, na ordem.
    pub badge: Vec<(Poly, [f32; 3])>,
}

impl Engine {
    /// Formas do corpo, traços, bochechas e olhos de um Eavy de largura `w` centrado em (bx, by)
    /// (engine.ts:797-1040 + m1-motor.js:763-764). `t` é o relógio em segundos; sem brilho nem selo.
    pub fn formas(&self, bx: f32, by: f32, w: f32, t: f64, mini: bool) -> EavyGeom {
        let e = self;
        let r = w * 0.3; // engine.ts:798
        let rx = r * 1.14;
        let ry = r * 0.88;
        let cx = bx + e.ox * r;
        let cy = by + e.oy * r + r * 0.06; // engine.ts:801-802 (o canvas centra o corpo em botCy)
        let m = Affine::id().translate(cx, cy).rotate(e.tilt).scale(e.sx, e.sy);
        // Dança (danceTransform + applyDance, engine.ts:182-193,779-789): em volta da base do corpo.
        let m = if e.nivel_danca > 0.001 {
            let (nivel, t) = (e.nivel_danca, (t - e.t0) as f32);
            let batida = t * 112.0 / 60.0;
            let pulo = (PI * batida).sin().abs();
            let pouso = (1.0 - pulo).powi(6);
            let (px, py) = (cx, cy + ry);
            let (dx, dy, rot) = (0.08 * r * (PI * batida).sin() * nivel, -0.2 * r * pulo * nivel, 0.1 * (PI * batida).sin() * nivel);
            let (dsx, dsy) = (1.0 + 0.045 * pouso * nivel, 1.0 - 0.06 * pouso * nivel);
            Affine::id().translate(px + dx, py + dy).rotate(rot).scale(dsx, dsy).translate(-px, -py).mul(m)
        } else {
            m
        };

        // Corpo: superelipse expoente 2,7 (engine.ts:856-882)
        let exp_n = 2.0 / 2.7;
        let body = Poly {
            pts: (0..72)
                .map(|i| {
                    let a = i as f32 / 72.0 * 2.0 * PI;
                    let (sa, ca) = a.sin_cos();
                    m.apply(rx * ca.signum() * ca.abs().powf(exp_n), ry * sa.signum() * sa.abs().powf(exp_n))
                })
                .collect(),
            closed: true,
        };

        // Bochechas (engine.ts:828-840)
        let blush_alpha = 0.5 * e.blush.max(e.tint * 0.5);
        let mut blush = Vec::new();
        if blush_alpha > 0.005 {
            let yo = e.yaw.sin() * rx * 0.8;
            for sd in [-1.0f32, 1.0] {
                blush.push(ellipse(&m, sd * rx * 0.55 + yo, ry * 0.2, r * 0.17, r * 0.1));
            }
        }

        // 3 traços do Eavy (m1-motor.js:763-764): grade de 82×80 com centro em (50, 46)
        let (ux, uy) = (rx / 41.0, ry / 40.0);
        let traces = [64.0f32, 71.0, 78.0]
            .iter()
            .map(|gx| round_rect(&m, (gx - 50.0) * ux, (64.0 - 46.0) * uy, 3.0 * ux, 13.0 * uy, 1.5 * ux))
            .collect();

        // Olhos (engine.ts:940-1040)
        // Dançando: olhos felizes nos estados calmos, fora do mini (engine.ts:943-945).
        let feliz = e.nivel_danca > 0.15 && !mini && matches!(e.state, BotState::Idle | BotState::Finished) && e.eye_override.is_none();
        let shape = if feliz { EyeShape::Happy } else { e.eye_shape() };
        let mut eyes = Vec::new();
        for sd in [-1.0f32, 1.0] {
            let eye_yaw = sd * EYE_SP + e.yaw;
            let mut eye_pitch = EYE_P + e.pitch + e.roll;
            eye_pitch = ((eye_pitch + PI) % (2.0 * PI) + 2.0 * PI) % (2.0 * PI) - PI;
            let cp = eye_pitch.cos();
            if eye_yaw.cos() * cp <= 0.04 {
                continue;
            }
            let ex = eye_yaw.sin() * cp * rx;
            let ey = -eye_pitch.sin() * ry;
            let fx = eye_yaw.cos().max(0.18);
            let fy = cp.max(0.18);
            let ew = r * EYE_W * e.es;
            let eh = r * EYE_H * e.es;
            let em = m.translate(ex, ey).scale(fx, fy);
            let sl = em.scale_len();
            let g = match shape {
                EyeShape::Dot => EyeGeom { poly: ellipse(&em, 0.0, 0.0, ew * 0.45, ew * 0.45), stroke: None, color: INK },
                EyeShape::Star => {
                    let rm = em.rotate((t as f32) * 1.5 * sd);
                    EyeGeom { poly: estrela(&rm, ew * 1.05, ew * 0.46), stroke: None, color: STAR }
                }
                // Piscadela: um olho aberto, o outro feliz (engine.ts:1059-1070).
                EyeShape::Closed => EyeGeom { poly: arc(&em, 0.0, -eh * 0.08, ew * 0.78, PI * 0.15, PI * 0.85), stroke: Some(ew * 0.36 * sl), color: INK },
                EyeShape::Wink if sd < 0.0 => {
                    let hh = (eh * e.open).max(ew * 0.3);
                    EyeGeom { poly: round_rect(&em, -ew / 2.0, -hh / 2.0, ew, hh, (ew / 2.0).min(hh / 2.0)), stroke: None, color: INK }
                }
                EyeShape::Wink => EyeGeom { poly: arc(&em, 0.0, eh * 0.18, ew * 0.82, PI * 1.12, PI * 1.88), stroke: Some(ew * 0.5 * sl), color: INK },
                EyeShape::Pill | EyeShape::Wide => {
                    let (ew, eh) = if shape == EyeShape::Wide { (ew * 1.16, eh * 1.12) } else { (ew, eh) };
                    let hh = (eh * e.open).max(ew * 0.3);
                    EyeGeom { poly: round_rect(&em, -ew / 2.0, -hh / 2.0, ew, hh, (ew / 2.0).min(hh / 2.0)), stroke: None, color: INK }
                }
                EyeShape::Line => {
                    let lm = em.rotate(-sd * 0.2);
                    EyeGeom { poly: round_rect(&lm, -ew * 0.78, -ew * 0.21, ew * 1.56, ew * 0.42, ew * 0.21), stroke: None, color: INK }
                }
                EyeShape::Spiral => {
                    let t = if e.reduzido { 0.0 } else { (t - e.t0) as f32 }; // §5: espiral parada
                    let mut pts = Vec::new();
                    let mut a = 0.0f32;
                    while a < 4.4 * PI {
                        let rr = ew * 0.06 + a * ew * 0.058;
                        let aa = a + t * 9.0 * sd;
                        pts.push(em.apply(aa.cos() * rr, aa.sin() * rr));
                        a += 0.2;
                    }
                    EyeGeom { poly: Poly { pts, closed: false }, stroke: Some(ew * 0.22 * sl), color: INK }
                }
                EyeShape::Happy => {
                    EyeGeom { poly: arc(&em, 0.0, eh * 0.18, ew * 0.82, PI * 1.12, PI * 1.88), stroke: Some(ew * 0.5 * sl), color: INK }
                }
                EyeShape::Heart => {
                    let s = ew * 1.2;
                    let mut pts = vec![(0.0, s * 0.38)];
                    cubic((0.0, s * 0.38), (-s * 1.05, -s * 0.15), (-s * 0.5, -s * 0.95), (0.0, -s * 0.38), &mut pts);
                    cubic((0.0, -s * 0.38), (s * 0.5, -s * 0.95), (s * 1.05, -s * 0.15), (0.0, s * 0.38), &mut pts);
                    let pts = pts.into_iter().map(|(x, y)| em.apply(x, y)).collect();
                    EyeGeom { poly: Poly { pts, closed: true }, stroke: None, color: HEART }
                }
            };
            eyes.push(g);
        }

        // Tinta desligada, conforme os prints: o engine.ts:916-923 pinta a cor do estado embaixo,
        // mas no Coucou rodando o corpo sai branco. A tinta continua valendo para as bochechas.
        // Com música: o mesmo degradê e sombra do Mochi, na cor verde (só esverdeado).
        // Gradiente do corpo: o do Mochi (BASE_TOP/BASE_BOTTOM) ou, com música, o mesmo par esverdeado (topo mais claro).
        let base = e.cor_corpo.map(|c| (misturar(c, [1.0; 3], 0.35), misturar(c, [0.0; 3], 0.25)));
        EavyGeom { cx, cy, rx: rx * e.sx, ry: ry * e.sy, r, body, col: e.cor_corpo.unwrap_or(e.col), tint: 0.0, blush, blush_alpha, traces, eyes, glow: None, badge: Vec::new(), solido: None, base }
    }
}

// ── Eavy na ilha ──────────────────────────────────────────────────────────────

const CLOSED_BOT_D: f32 = 18.0; // closed.ts:26

/// Lugar do Eavy na ilha aberta por vista: (botX, botY fixo, diâmetro) (layout.ts:75-106).
fn lugar_aberta(v: Vista) -> (f32, Option<f32>, f32) {
    match v {
        Vista::Overview => (68.0, None, 58.0),
        Vista::Vazia => (70.0, None, 62.0),
        Vista::Aprovacao | Vista::Pergunta { .. } => (62.0, None, 56.0),
        // layout.ts `update`: o mesmo lugar do "terminou".
        Vista::Terminou | Vista::Atualizacao => (62.0, None, 58.0),
        Vista::Tonto => (76.0, None, 66.0),
        Vista::Upload => (140.0, Some(104.0), 62.0),
        // Originais do Eavely: tarefas como a aprovação.
        Vista::Tarefas => (62.0, None, 56.0),
        Vista::Pomodoro => (62.0, None, 58.0), // como o terminou
        Vista::Configuracoes => (62.0, None, 56.0),
    }
}

pub struct Eavy {
    pub engine: Engine,
    rng: Rng,
    /// Relógio (s).
    t: f64,
    /// Centro (relativo à ilha) e `bot_size` = diâmetro / 0,6 (island.ts:1330-1332), com a mola da ilha.
    bx: Mola,
    by: Mola,
    tam: Mola,
    modo: Modo,
    /// Na ilha fechada, o Eavy só aparece no estilo padrão (só o Eavy; closed.ts:59-65).
    pub na_fechada: bool,
    /// Prateleira com arquivos: o Eavy sai do meio da zona de soltar para x 62.
    pub prateleira_cheia: bool,
    /// Overview com mídia: o lugar do overview do Coucou, x 68 e diâmetro 58 (layout.ts:75).
    pub com_midia: bool,
    /// Música tocando com a vista de música inteira: o Eavy vai para o centro do cabeçalho.
    pub musica_cheia: bool,
    mouse: (f32, f32),
    vida: Option<f64>,
    olhar_fechada: (f32, f32),
    acordado_ate: f64,
    amor: Option<f64>,
    ultimo_amor: f64,
    sobre: bool,
    inicio_hover: (f32, f32),
    recuperar: Option<f64>,
    vista_antes: Option<Vista>,
}

impl Eavy {
    /// Nasce assentado no lugar da forma atual.
    pub fn new(seed: u64, forma: &Forma) -> Self {
        let mut rng = Rng::new(seed);
        let engine = Engine::new(&mut rng, 0.0);
        let mut e = Eavy {
            engine,
            rng,
            t: 0.0,
            bx: Mola::new(0.0),
            by: Mola::new(0.0),
            tam: Mola::new(0.0),
            modo: forma.modo(),
            na_fechada: true,
            prateleira_cheia: false,
            com_midia: false,
            musica_cheia: false,
            mouse: (crate::forma::PAINEL_W / 2.0, crate::forma::PAINEL_H - 10.0),
            vida: None,
            olhar_fechada: (0.0, 0.0),
            acordado_ate: 0.0,
            amor: None,
            ultimo_amor: -100.0,
            sobre: false,
            inicio_hover: (0.0, 0.0),
            recuperar: None,
            vista_antes: None,
        };
        let (x, y, d) = e.alvo(forma);
        (e.bx, e.by, e.tam) = (Mola::new(x), Mola::new(y), Mola::new(d / 0.6));
        e.agendar_vida();
        e
    }

    /// layout.ts:148-179 → (cx, cy, diâmetro), relativo à ilha.
    fn alvo(&self, f: &Forma) -> (f32, f32, f32) {
        let r = f.retangulo();
        match f.modo() {
            // Parada: o x da compacta, na ponta esquerda.
            Modo::Fechada if f.parada => (40.0, r.h / 2.0, CLOSED_BOT_D),
            Modo::Fechada => (r.w / 2.0, r.h / 2.0, CLOSED_BOT_D),
            Modo::Compacta => (40.0, 16.0, 20.0),
            Modo::Aberta => {
                let (x, y, d) = match f.vista() {
                    Vista::Upload if self.prateleira_cheia => (62.0, None, 56.0),
                    // Música inteira: o Eavy no centro do cabeçalho (entre as abas e a engrenagem), d 26.
                    Vista::Tarefas if self.musica_cheia => return (r.w / 2.0, 25.0, 26.0),
                    Vista::Tarefas if self.com_midia => lugar_aberta(Vista::Overview),
                    v => lugar_aberta(v),
                };
                // Centro do cartão de 84 (topo 8 + cabeçalho 34 = 42; layout.ts:172-175)
                let cy = y.unwrap_or(42.0 + (r.h - 42.0 - 84.0) / 2.0 + 84.0 / 2.0);
                (x, cy, d)
            }
        }
    }

    /// Centro e diâmetro em coordenadas do painel.
    pub fn lugar(&self, f: &Forma) -> (f32, f32, f32) {
        let r = f.retangulo();
        (r.x + self.bx.valor, r.y + self.by.valor, self.tam.valor * 0.6)
    }

    fn acerta(&self, f: &Forma, x: f32, y: f32) -> bool {
        let (cx, cy, _) = self.lugar(f);
        let r = self.tam.valor / 2.0; // island.ts:1192
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    }

    fn visivel(&self, f: &Forma) -> bool {
        f.modo() != Modo::Fechada || (self.na_fechada && f.retangulo().h > 0.5)
    }

    /// island.ts:945-963: na ilha fechada o Eavy pisca ou olha em volta sozinho.
    fn agendar_vida(&mut self) {
        if self.modo != Modo::Fechada {
            self.vida = None;
            self.olhar_fechada = (0.0, 0.0);
            return;
        }
        self.vida = Some(self.t + 2.5 + self.rng.sortear() as f64 * 3.5);
    }

    /// Mouse em coordenadas do painel: olhar, carinho (island.ts:1163-1190).
    pub fn mouse(&mut self, x: f32, y: f32, f: &Forma) {
        self.mouse = (x, y);
        let sobre = f.modo() == Modo::Aberta && self.engine.state == BotState::Idle && self.acerta(f, x, y);
        if sobre && !self.sobre && self.t - self.ultimo_amor >= 6.0 {
            self.inicio_hover = (x, y);
            self.engine.blink(self.t);
            self.engine.tg_es = 1.08;
            self.amor = Some(self.t + 1.9);
        }
        if !sobre && self.sobre {
            self.amor = None;
            self.engine.tg_es = 1.0;
        }
        self.sobre = sobre;
        if sobre && (x - self.inicio_hover.0).hypot(y - self.inicio_hover.1) > 40.0 {
            self.inicio_hover = (x, y);
            self.amor = Some(self.t + 1.9);
        }
    }

    /// Olhar já no alvo (sem a suavização): o mouse estava ali antes do 1º quadro (--quadro).
    pub fn assentar_olhar(&mut self, f: &mut Forma) {
        self.sub_passo(0.0, f);
        self.engine.yaw = self.engine.look_x * 0.62;
        self.engine.pitch = self.engine.look_y * 0.5;
    }

    /// Clique na ilha aberta: tapa no Eavy. 3 em 1,7 s = tonto, vista "tonto" por 3,3 s (island.ts:1200-1240).
    /// Devolve true se acertou o Eavy (o clique não vai para a ilha).
    pub fn clique(&mut self, x: f32, y: f32, f: &mut Forma) -> bool {
        if f.modo() != Modo::Aberta || !self.acerta(f, x, y) {
            return false;
        }
        self.amor = None;
        self.engine.tg_es = 1.0;
        if self.engine.slap(self.t) {
            self.engine.set_state(BotState::Dizzy, self.t);
            self.vista_antes = Some(f.vista());
            f.set_vista(Vista::Tonto);
            self.recuperar = Some(self.t + 3.3);
        }
        true
    }

    /// Anda até `agora` (ms) junto com a forma, em passos de no máx. 4 ms.
    /// Fim de fase do Pomodoro: comemoração (o mesmo emote feliz do fim do tonto).
    pub fn comemorar(&mut self) {
        self.engine.emote_happy(self.t);
    }

    pub fn passo(&mut self, agora: Instante, f: &mut Forma) {
        let alvo = agora as f64 / 1000.0;
        // Volta de um sono longo (ilha escondida na tela cheia): não refaz os minutos parados em passos de 4 ms;
        // anda só o último meio segundo (o resto não muda nada visível: piscar e vida voltam a contar dali).
        if alvo - self.t > 1.0 {
            // Uma atualização com o intervalo inteiro: as suavizações convergem e as animações terminam.
            let pulo = alvo - 0.5;
            self.vida = self.vida.map(|v| v.max(pulo));
            self.engine.update((pulo - self.t) as f32, pulo, &mut self.rng);
            self.t = pulo;
        }
        let mut andou = false;
        while self.t < alvo {
            let prox = (self.t + 0.004).min(alvo);
            f.passo((prox * 1000.0).round() as Instante);
            let dt = (prox - self.t) as f32;
            self.t = prox;
            self.sub_passo(dt, f);
            andou = true;
        }
        // Sem tempo para andar (o 1º quadro, em 0 ms): lê o estado e o olhar mesmo assim.
        if !andou {
            self.sub_passo(0.0, f);
        }
    }

    fn sub_passo(&mut self, dt: f32, f: &mut Forma) {
        let now = self.t;
        if f.modo() != self.modo {
            self.modo = f.modo();
            self.agendar_vida();
        }
        if self.vida.is_some_and(|v| v <= now) {
            if self.rng.sortear() < 0.55 {
                self.engine.blink(now);
            } else {
                self.olhar_fechada = ((self.rng.sortear() * 2.0 - 1.0) * 0.8, (self.rng.sortear() * 2.0 - 1.0) * 0.3);
            }
            self.acordado_ate = now + 0.7;
            self.agendar_vida();
        }
        if self.amor.is_some_and(|a| a <= now) {
            self.amor = None;
            if self.sobre && now - self.ultimo_amor >= 6.0 {
                self.ultimo_amor = now;
                self.engine.emote_love(now);
            }
        }
        if self.recuperar.is_some_and(|r| r <= now) {
            self.recuperar = None;
            self.engine.set_state(BotState::Idle, now);
            if f.vista() == Vista::Tonto {
                f.set_vista(self.vista_antes.take().filter(|v| *v != Vista::Tonto).unwrap_or(Vista::Overview));
            }
            self.engine.emote_happy(now);
        }

        // Estado do Mochi a partir do alerta (island.ts: effectiveState). O tonto manda até recuperar.
        let quer = match (f.presa(), f.vista()) {
            (true, Vista::Aprovacao) => BotState::Approval,
            (true, Vista::Pergunta { .. }) => BotState::Question,
            (_, Vista::Terminou) => BotState::Finished,
            _ => BotState::Idle,
        };
        if self.engine.state != BotState::Dizzy && self.engine.state != quer {
            self.engine.set_state(quer, now);
        }

        let (x, y, d) = self.alvo(f);
        (self.bx.alvo, self.by.alvo, self.tam.alvo) = (x, y, d / 0.6);
        if self.engine.reduzido {
            // §5: o Eavy salta para o lugar novo, sem mola.
            (self.bx, self.by, self.tam) = (Mola::new(x), Mola::new(y), Mola::new(d / 0.6));
        } else {
            self.bx.passo(dt);
            self.by.passo(dt);
            self.tam.passo(dt);
        }

        // olhar: island.ts:1441-1452
        if f.modo() == Modo::Fechada {
            (self.engine.look_x, self.engine.look_y) = self.olhar_fechada;
        } else {
            let (bx, by, _) = self.lugar(f);
            self.engine.look_x = ((self.mouse.0 - bx) / 260.0).tanh();
            self.engine.look_y = -((self.mouse.1 - by) / 200.0).tanh();
        }
        self.engine.update(dt, now, &mut self.rng);
    }

    /// Algo se mexe? Falso = pode dormir até `proximo_prazo`.
    pub fn animando(&self) -> bool {
        !self.bx.assentou() || !self.by.assentou() || !self.tam.assentou() || self.engine.moving() || self.t < self.acordado_ate
    }

    /// Próximo instante (ms) em que o Eavy muda sozinho: piscar, vida na fechada, carinho, recuperação.
    pub fn proximo_prazo(&self) -> Instante {
        let s = [self.vida, self.amor, self.recuperar].into_iter().flatten().fold(self.engine.next_due(), f64::min);
        (s * 1000.0).ceil() as Instante
    }

    /// Brilho por estado (layout.ts:181-212, island.ts:1346-1355): só com a ilha aberta.
    fn brilho(&self, f: &Forma) -> Option<([f32; 3], f32)> {
        if f.modo() != Modo::Aberta {
            return None;
        }
        Some(match (self.engine.state, f.vista()) {
            (BotState::Dizzy, _) => ([1.0; 3], 0.0),
            (BotState::Approval, _) => (APPROVAL, 0.65),
            (_, Vista::Pergunta { .. }) => ([1.0; 3], 0.65),
            (_, Vista::Terminou) => (FINISHED, 0.65),
            _ => ([1.0; 3], 0.15),
        })
    }

    /// Formas do quadro (engine.ts:797-1040 + m1-motor.js:763-764). None = não aparece.
    pub fn geom(&self, f: &Forma) -> Option<EavyGeom> {
        if !self.visivel(f) {
            return None;
        }
        let e = &self.engine;
        let (bx, by, d) = self.lugar(f);
        let w = self.tam.valor.round().max(1.0); // island.ts:1362-1363
        let mini = f.modo() != Modo::Aberta;
        let mut g = e.formas(bx, by, w, self.t, mini);
        let (cx, cy, r) = (g.cx, g.cy, g.r);
        let glow = self.brilho(f).map(|(c, o)| (bx, by, d * 2.2, c, o));
        // Selo "!" do pedido de aprovação (engine.ts:99, 1200-1277); no tonto não tem (engine.ts:105).
        let mut badge = Vec::new();
        // (cor, raio do anel preto, raio do disco): bang/question 0,3/0,23; dot 0,2/0,135 (engine.ts:1262-1287)
        let selo = match e.state {
            BotState::Approval => Some((APPROVAL, 0.3, 0.23)),
            BotState::Question => Some((QUESTION, 0.3, 0.23)),
            BotState::Finished => Some((FINISHED, 0.2, 0.135)),
            _ => None,
        };
        if let Some((cor, anel, disco)) = selo
            && f.modo() != Modo::Fechada
        {
            let mini = f.modo() != Modo::Aberta; // isMini: o Mochi da compacta
            let bs = if mini { 1.25 } else { 1.0 };
            let bm = Affine::id().translate(cx - r * 0.72 * e.sx, cy - r * 0.72 * e.sy).scale(bs, bs);
            badge.push((ellipse(&bm, 0.0, 0.0, r * anel, r * anel), [0.0; 3]));
            badge.push((ellipse(&bm, 0.0, 0.0, r * disco, r * disco), cor));
            // shortcut: o "?" da pergunta (engine.ts:1276) ainda não é desenhado: só anel e disco ciano.
            if !mini && e.state == BotState::Approval {
                // shortcut: o "!" (900, R*0,32 px, engine.ts:1273-1276) vira barra + ponto; trocar por texto se o compare acusar o selo.
                let (fs, y0) = (r * 0.32, r * 0.02);
                badge.push((round_rect(&bm, -0.065 * fs, y0 - 0.36 * fs, 0.13 * fs, 0.48 * fs, 0.065 * fs), [1.0; 3]));
                badge.push((ellipse(&bm, 0.0, y0 + 0.27 * fs, 0.075 * fs, 0.075 * fs), [1.0; 3]));
            }
        }
        (g.glow, g.badge) = (glow, badge);
        Some(g)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use eavely_core::{Estado, Origem, Pedido};

    #[test]
    fn tonto_com_3_toques_em_1_7s() {
        let mut rng = Rng::new(1);
        let mut e = Engine::new(&mut rng, 0.0);
        assert!(!e.slap(0.0));
        assert!(!e.slap(0.5));
        assert!(e.slap(1.0));
        let mut e = Engine::new(&mut rng, 0.0);
        e.slap(0.0);
        e.slap(1.0);
        assert!(!e.slap(1.8), "o primeiro toque já saiu da janela de 1,7 s");
    }

    #[test]
    fn cor_de_musica_chega_ao_corpo() {
        // Causa do Eavy branco: a cor de música ia só para `col` (tinta de estado, zerada no repouso) e o corpo
        // usava sempre o branco. Agora ela vira o degradê do corpo (`base`), e some quando não há mídia.
        let f = Forma::new(Modo::Aberta, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.engine.cor_corpo = Some([0.118, 0.843, 0.376]);
        let (topo, base) = e.geom(&f).unwrap().base.expect("base verde");
        assert!(topo[1] > topo[0] && topo[1] > topo[2], "topo verde: {topo:?}");
        assert!(base[1] > base[0] && base[1] > base[2], "base verde: {base:?}");
        e.engine.cor_corpo = None;
        assert!(e.geom(&f).unwrap().base.is_none());
    }

    #[test]
    fn lugar_por_modo() {
        let f = Forma::new(Modo::Compacta, Vista::Overview);
        let e = Eavy::new(1, &f);
        assert_eq!(e.lugar(&f), (216.0 + 40.0, 16.0, 20.0));
        let f = Forma::new(Modo::Aberta, Vista::Aprovacao);
        let e = Eavy::new(1, &f);
        let (x, y, d) = e.lugar(&f);
        assert_eq!((x, d), (40.0 + 62.0, 56.0));
        assert!((y - 101.0).abs() < 1e-3, "centro do cartão: {y}");
    }

    #[test]
    fn some_na_fechada_com_texto() {
        let f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        assert!(e.geom(&f).is_some());
        e.na_fechada = false;
        assert!(e.geom(&f).is_none());
    }

    #[test]
    fn tres_tapas_poem_tonto_e_volta_em_3_3_s() {
        let mut f = Forma::new(Modo::Aberta, Vista::Aprovacao);
        let mut e = Eavy::new(1, &f);
        let (x, y, _) = e.lugar(&f);
        for i in 0..3 {
            e.passo(i * 200, &mut f);
            assert!(e.clique(x, y, &mut f));
        }
        assert_eq!(f.vista(), Vista::Tonto);
        assert_eq!(e.engine.state, BotState::Dizzy);
        assert!(e.geom(&f).unwrap().badge.is_empty());
        e.passo(400 + 3_400, &mut f);
        assert_eq!(e.engine.state, BotState::Idle);
        assert_eq!(f.vista(), Vista::Aprovacao);
    }

    #[test]
    fn selo_so_com_pedido_preso() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.passo(10, &mut f);
        assert!(e.geom(&f).unwrap().badge.is_empty());
        let mut s = Estado::default();
        s.pendentes.push(Pedido {
            id: "a".into(),
            agente: "claude-code".into(),
            ferramenta: None,
            entrada: None,
            cwd: None,
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        });
        f.ler(&s);
        e.passo(20, &mut f);
        assert_eq!(e.engine.state, BotState::Approval);
        assert_eq!(e.engine.eye_shape(), EyeShape::Wide);
        assert_eq!(e.engine.tint, 0.78);
        assert_eq!(e.geom(&f).unwrap().badge.len(), 4);
        assert_eq!(e.geom(&f).unwrap().glow.unwrap().3, APPROVAL);
        assert!(e.animando(), "pula sem parar enquanto espera");
    }

    #[test]
    fn reduzir_movimento_sem_pulo_nem_giro_e_dorme() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.engine.reduzido = true;
        let mut s = Estado::default();
        s.pendentes.push(Pedido {
            id: "a".into(),
            agente: "claude-code".into(),
            ferramenta: None,
            entrada: None,
            cwd: None,
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        });
        f.ler(&s);
        e.passo(700, &mut f);
        assert_eq!(e.engine.state, BotState::Approval);
        assert_eq!((e.engine.oy, e.engine.roll), (0.0, 0.0), "sem pulo nem salto");
        assert!(!e.animando() || e.engine.open < 1.0, "parado, a não ser piscando");
        // Tonto: sem as 2 voltas.
        let (x, y, _) = e.lugar(&f);
        for i in 0..3 {
            e.passo(800 + i * 100, &mut f);
            e.clique(x, y, &mut f);
        }
        e.passo(1_200, &mut f);
        assert_eq!((e.engine.state, e.engine.roll), (BotState::Dizzy, 0.0));
    }

    #[test]
    fn terminou_fica_verde_feliz_e_dorme() {
        let mut f = Forma::new(Modo::Aberta, Vista::Terminou);
        let mut e = Eavy::new(1, &f);
        e.passo(10, &mut f);
        assert_eq!((e.engine.state, e.engine.eye_shape()), (BotState::Finished, EyeShape::Happy));
        assert_eq!(e.geom(&f).unwrap().badge.len(), 2, "selo de ponto: anel e disco");
        e.passo(5_000, &mut f);
        assert!(!e.animando(), "sem pulo: dorme entre as piscadas");
    }

    #[test]
    fn volta_de_sono_longo_sem_refazer_os_minutos() {
        let mut f = Forma::new(Modo::Fechada, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.passo(100, &mut f);
        let antes = std::time::Instant::now();
        e.passo(10 * 60_000, &mut f);
        assert!(antes.elapsed().as_millis() < 50, "10 min de sono não podem custar 150 mil passos");
        assert!(e.proximo_prazo() > 10 * 60_000 - 1_000, "o piscar volta a contar dali");
    }

    #[test]
    fn parado_dorme_ate_piscar() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.passo(1_000, &mut f);
        let p = e.proximo_prazo();
        assert!(p > 1_000 && p <= 3_500, "1º piscar entre 1,5 e 3,5 s: {p}");
    }
}
