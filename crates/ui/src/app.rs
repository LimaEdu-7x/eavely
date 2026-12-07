//! Porte do Coucou (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou):
//! windows/src/views/ (cartões, inclusive update.ts) e island/.
//!
//! Janela da interface (Makepad). Dois jeitos de rodar:
//! - `rodar(ponte, caixas)`: o app de verdade (`app/eavely`). O `Estado` vem da ponte, as ações vão para ela.
//! - `fake()`: o binário `eavely-ui`, com o núcleo rodando aqui dentro sobre um `Estado` fake.
//!
//! `eavely-ui` abre a janela com o Estado fake (fechada). `eavely-ui --quadro <tela> <ms> [--saida <png>]
//! [--recorte x y w h] [--idioma en]` desenha fora da tela, salva o quadro e sai.
//!
//! Telas: fechada, compacta, aberta (assentadas); abrir (clique na compacta em 0 ms),
//! fechar (Esc na aberta em 0 ms), aprovacao (pedido chega em 0 ms com a ilha fechada).
//! Opções da fechada/compacta (Configurações do Coucou): fechada_hora, fechada_datahora, fechada_musica,
//! fechada_vazia, fechada_escondida, compacta_relogio, hud_volume, hud_mudo. No --quadro a hora é fixa: sáb., 29 de nov., 09:41.

use crate::aprovacao::{self, Aprovacao, Trava};
use crate::pergunta::{self, Progresso, Tela};
use crate::eavy::{self, Eavy, EavyGeom, Poly};
use crate::icones;
use crate::forma::{Mola, LARGURA_PARADA};
use crate::{
    conteudo_fechada, idle_for, largura_fechada, relogio_compacta, t, Agora, EstiloFechada, Estado, Forma, Idioma, Leitura, Modo,
    Relogio, Sono, Vista, NOTA,
};
use eavely_core::pomodoro::{self, Fase};
use eavely_core::{AcaoPomodoro, AcaoSistema, Atualizacao, ComandoMidia, FaseAtualizacao};
use crate::tarefas;
use eavely_core::{
    Acao, AcaoTarefa, Ajustes, Aviso, CLAUDE_CODE, Caixa, Entrada as EntradaNucleo, Escolha, Evento, Origem, Pedido, Ponte, Questao,
    TipoAviso,
};
use eavely_core::AcaoShelf;
use eavely_shelf::Prateleira;
use eavely_tasks::{Lista, Tarefa};
use eavely_media::Midia;
use eavely_shell::geometria::{self, Plano, Troca};
use eavely_shell::janela;
use std::sync::{Arc, OnceLock};
use ::windows::Win32::Foundation::HWND;
use ::windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use ::windows::core::PCWSTR;

/// O que o runtime publica para a interface além do `Estado`.
pub struct Caixas {
    /// Onde pôr a ilha (None até a casca decidir).
    pub plano: Arc<Caixa<Option<Plano>>>,
    /// O que toca no Windows (ilha fechada "música", cartão de mídia).
    pub midia: Arc<Caixa<Option<Midia>>>,
    /// Tarefas abertas e propostas (vista inicial).
    pub tarefas: Arc<Caixa<Lista>>,
    /// Configurações que a interface lê (reduzir movimento, abrir no hover, idioma…).
    pub ajustes: Arc<Caixa<Ajustes>>,
    /// File shelf: as cópias guardadas.
    pub shelf: Arc<Caixa<Prateleira>>,
}

/// HWND da ilha depois da casca (0 antes): o arrastar para fora precisa dele, e quem o acha é o App.
static HWND_ILHA: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Plano do traço (app maximizado): a casca escreve, o desenho lê. Com ele, a janela é só a faixa de 240 x 6.
static TRACO_ATIVO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Entregue por `rodar` antes da janela abrir; o widget lê no início.
static LIGACAO: OnceLock<(Arc<Ponte>, Caixas)> = OnceLock::new();

/// Abre a interface ligada ao runtime e só volta quando a janela fecha. Chamar uma vez, da thread principal.
pub fn rodar(ponte: Arc<Ponte>, caixas: Caixas) {
    if LIGACAO.set((ponte, caixas)).is_err() {
        panic!("eavely_ui::rodar chamado duas vezes");
    }
    main();
}

static CONFIG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Janela de Configurações (`eavely.exe --config`): janela comum do Windows, sem ilha, casca nem runtime.
/// Processo separado; só volta quando a janela fecha.
pub fn rodar_config(canal: eavely_common::Canal, titulo: String) {
    let _ = crate::config::ALVO.set((canal, titulo));
    CONFIG.store(true, Ordering::Relaxed);
    main();
}

/// Interface sozinha, com o núcleo fake (binário `eavely-ui`, `--quadro`).
pub fn fake() {
    // `--atlas N` escolhe o lado do atlas de glifos do Makepad (padrão 2048 × 2048; raster.rs:62-69).
    let a: Vec<String> = std::env::args().collect();
    if let Some(n) = a.iter().position(|s| s == "--atlas").and_then(|i| a.get(i + 1)) {
        // SAFETY: ainda não há outra thread (o Makepad nasce no `main()` abaixo).
        unsafe { std::env::set_var("MAKEPAD_TEXT_ATLAS_SIZE", n) };
    }
    // `--config-fake <geral|huds|pomodoro|atalhos|sem_ilha>`: a janela de Configurações sem a ilha (para quadros).
    if let Some(p) = a.iter().position(|s| s == "--config-fake").and_then(|i| a.get(i + 1)) {
        let _ = crate::config::FALSO.set(p.clone());
        CONFIG.store(true, Ordering::Relaxed);
    }
    main(); // o `fn main` gerado pelo `app_main!` liga o laço do Makepad na thread principal
}
use makepad_widgets::makepad_platform::a11y_tree;
use makepad_widgets::makepad_draw::vector::{GradientStop, LineCap, LineJoin, VectorPaint};
use makepad_widgets::makepad_draw::DrawVector;
use makepad_widgets::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// Semente do sorteio do Eavy (piscar, vida na fechada): fixa, quadro reproduzível.
const SEMENTE: u64 = 7;

pub(crate) fn solida(c: [f32; 3], a: f32) -> VectorPaint {
    VectorPaint::solid(c[0], c[1], c[2], a)
}
fn parada(o: f32, c: [f32; 3], a: f32) -> GradientStop {
    GradientStop::new(o, c[0], c[1], c[2], a)
}
/// Preenche o caminho atual e o limpa (padrão do svg/render.rs do Makepad).
pub(crate) fn preencher(dv: &mut DrawVector, p: VectorPaint) {
    dv.cur_gradient_row_v = match &p {
        VectorPaint::Solid { .. } => -1.0,
        VectorPaint::LinearGradient { stops, .. } | VectorPaint::RadialGradient { stops, .. } => dv.add_gradient_row(stops),
    };
    dv.set_paint(p);
    dv.fill();
    dv.cur_gradient_row_v = -1.0;
    dv.path.clear();
}
pub(crate) fn tracar(dv: &mut DrawVector, c: [f32; 3], a: f32, w: f32) {
    dv.cur_gradient_row_v = -1.0;
    dv.set_paint(solida(c, a));
    dv.stroke_opts(w, LineCap::Round, LineJoin::Round, 4.0, 1.0);
    dv.path.clear();
}
pub(crate) fn poly(dv: &mut DrawVector, p: &Poly, ox: f32, oy: f32) {
    for (i, &(x, y)) in p.pts.iter().enumerate() {
        if i == 0 {
            dv.move_to(x + ox, y + oy)
        } else {
            dv.line_to(x + ox, y + oy)
        }
    }
    if p.closed {
        dv.close();
    }
}

/// #bot-glow (style.css:147-153; island.ts:1346-1355): radial "circle" com o blur(6px) nas paradas.
fn brilho(dv: &mut DrawVector, (bx, by, d, c, a): (f32, f32, f32, [f32; 3], f32)) {
    if a <= 0.001 {
        return;
    }
    let r = d / 2.0 * std::f32::consts::SQRT_2;
    let paradas = eavy::glow_stops(r);
    let ext = (d / 2.0).max(paradas.last().map_or(0.0, |p| p.0 * r));
    dv.rect(bx - ext, by - ext, 2.0 * ext, 2.0 * ext);
    let mut st: Vec<GradientStop> = paradas.iter().map(|&(p, k)| parada(p, c, a * k)).collect();
    st.push(parada(1.0, c, 0.0));
    preencher(dv, VectorPaint::radial_gradient(bx, by, r, r, st));
}

/// Eavy → formas preenchidas (engine.ts:797-938 + m1-motor.js:763-764).
pub(crate) fn desenhar_eavy(dv: &mut DrawVector, g: &EavyGeom, ox: f32, oy: f32) {
    let (cx, cy) = (g.cx + ox, g.cy + oy);
    let bb = g.body.bbox();
    let (bb_y, bb_h) = (bb.1 + oy, bb.3);
    // Corpo chapado (pílula da música em foco, engine.ts:892-896): sem degradê, sombra nem brilho.
    if let Some(c) = g.solido {
        poly(dv, &g.body, ox, oy);
        preencher(dv, solida(c, 1.0));
        return desenhar_rosto(dv, g, ox, oy);
    }
    // corpo: gradiente #EDEDEF → #C4C5CA (engine.ts:896-900); com música, o mesmo degradê no verde (`g.base`).
    let (topo, base) = g.base.unwrap_or((eavy::BASE_TOP, eavy::BASE_BOTTOM));
    poly(dv, &g.body, ox, oy);
    preencher(
        dv,
        VectorPaint::linear_gradient(cx + 0.7 * g.rx, cy - 0.85 * g.ry, cx - 0.8 * g.rx, cy + 0.9 * g.ry, vec![parada(0.0, topo, 1.0), parada(1.0, base, 1.0)]),
    );
    // tinta do estado (engine.ts:916-922): de baixo (forte) para cima (some)
    if g.tint > 0.01 {
        poly(dv, &g.body, ox, oy);
        preencher(dv, VectorPaint::linear_gradient(cx, bb_y + bb_h, cx, bb_y, vec![parada(0.0, g.col, 0.72 * g.tint), parada(1.0, g.col, 0.0)]));
    }
    // sombra interna: raios 0,15R → 1,25R, parada 0,6 (engine.ts:925-929)
    let r1 = 1.25 * g.r;
    let k = (0.15 * g.r + 0.6 * (r1 - 0.15 * g.r)) / r1;
    poly(dv, &g.body, ox, oy);
    preencher(dv, VectorPaint::radial_gradient(cx, cy, r1, r1, vec![parada(0.0, [0.0; 3], 0.0), parada(k, [0.0; 3], 0.0), parada(1.0, [0.0; 3], 0.2)]));
    // brilho (engine.ts:932-936)
    poly(dv, &g.body, ox, oy);
    preencher(
        dv,
        VectorPaint::radial_gradient(cx + 0.34 * g.rx, cy - 0.46 * g.ry, 0.42 * g.r, 0.42 * g.r, vec![parada(0.0, [1.0; 3], 0.55), parada(1.0, [1.0; 3], 0.0)]),
    );
    desenhar_rosto(dv, g, ox, oy);
}

/// Traço aberto em pedaços de até 3 pontos. Com 4 ou mais, o Makepad (rev 506ec05, `collapse_inner_folds`)
/// calcula um canto interno para curvas mais fechadas que o traço, como o miolo da espiral do tonto, e em
/// certos ângulos joga esse vértice a dezenas de larguras: o "risco gigante". As pontas redondas emendam.
fn pedacos(pts: &[(f32, f32)]) -> impl Iterator<Item = &[(f32, f32)]> {
    (0..pts.len().saturating_sub(1)).step_by(2).map(|i| &pts[i..(i + 3).min(pts.len())])
}

/// Traços, bochechas, olhos e selo do Eavy, por cima do corpo.
fn desenhar_rosto(dv: &mut DrawVector, g: &EavyGeom, ox: f32, oy: f32) {
    // 3 traços do Eavy (m1-motor.js:763-764)
    let tc = eavy::TRACE;
    for t in &g.traces {
        poly(dv, t, ox, oy);
        preencher(dv, solida([tc[0], tc[1], tc[2]], tc[3]));
    }
    for b in &g.blush {
        poly(dv, b, ox, oy);
        preencher(dv, solida(eavy::BLUSH, g.blush_alpha));
    }
    for e in &g.eyes {
        match e.stroke {
            Some(w) => {
                for p in pedacos(&e.poly.pts) {
                    poly(dv, &Poly { pts: p.to_vec(), closed: false }, ox, oy);
                    tracar(dv, e.color, 1.0, w);
                }
            }
            None => {
                poly(dv, &e.poly, ox, oy);
                preencher(dv, solida(e.color, 1.0));
            }
        }
    }
    // selo por cima (engine.ts:850-851)
    for (p, c) in &g.badge {
        poly(dv, p, ox, oy);
        preencher(dv, solida(*c, 1.0));
    }
}

/// Painel fixo (src/core/layout.ts:58-59).
const PANEL_W: f32 = 720.0;
const PANEL_H: f32 = 320.0;
const K: f32 = 0.552_284_8; // arco de 90° em cúbica

/// Quadros desenhados (o --quadro só captura depois do primeiro).
static DESENHOS: AtomicU32 = AtomicU32::new(0);
static ERRADOS: AtomicU32 = AtomicU32::new(0);

app_main!(App, font_set: Latin);

script_mod! {
    use mod.prelude.widgets.*

    // Capa da mídia (.np-art, style.css:2793-2828): a imagem cobre 36 × 36 com cantos de raio 6.
    let DrawCapa = set_type_default() do #(DrawCapa::script_shader(vm)){
        ..mod.draw.DrawQuad
        image: texture_2d(float)
        pixel: fn(){
            let s = self.rect_size
            let p = self.pos * s
            let q = abs(p - s * 0.5) - (s * 0.5 - vec2(6.0, 6.0))
            let d = length(max(q, vec2(0.0, 0.0))) - 6.0
            let m = clamp(0.5 - d, 0.0, 1.0)
            let c = self.image.sample(self.pos)
            return vec4(c.rgb * c.a * m, c.a * m)
        }
    }

    let IlhaBase = #(IlhaUi::register_widget(vm))
    let IlhaUi = set_type_default() do IlhaBase{
        width: Fill
        height: Fill
        // 12px = 9pt e 11px = 8,25pt (o Makepad mede em pt: 96/72). O peso 600 entra no draw_walk.
        fechado +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        nota +: { text_style: mod.text.TextStyle{ font_size: 8.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        relogio_txt +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        // Telas: .who-row 12px (nome 600), .code 12px mono, .btn 12.5px 500, .kbd 10.5px,
        // .title 15px 600, .sub 13px. Os pesos entram no draw_walk.
        nome +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        txt +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        mono +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/consola.ttf") asc: -0.1 desc: 0.0} } } }
        btn +: { text_style: mod.text.TextStyle{ font_size: 9.375 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        kbd +: { text_style: mod.text.TextStyle{ font_size: 7.875 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        tit +: { text_style: mod.text.TextStyle{ font_size: 11.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        sub +: { text_style: mod.text.TextStyle{ font_size: 9.75 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        // .link-btn 500 11px (style.css:476-481)
        link +: { text_style: mod.text.TextStyle{ font_size: 8.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        // .drop-title 500 13px e .drop-tags 400 11px (style.css:1654-1675)
        soltar +: { text_style: mod.text.TextStyle{ font_size: 9.75 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        // Tempos da mídia 400 9,5px = 7,125pt (style.css:2872)
        mini +: { text_style: mod.text.TextStyle{ font_size: 7.125 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        // Tempo do Pomodoro 600 22px = 16,5pt (§7.6)
        tempo +: { text_style: mod.text.TextStyle{ font_size: 16.5 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        etiqueta +: { text_style: mod.text.TextStyle{ font_size: 8.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
    }

    #(App::script_component(vm)){
        ui: Root{
            main_window := Window{
                window.title: "Eavely"
                window.inner_size: vec2(720, 320)
                // Nasce fora da tela. A casca (crates/shell) põe no topo.
                window.position: vec2(-32000, -32000)
                window.topmost: true
                window.transparent: true
                show_caption_bar: false
                chrome: mod.widgets.WindowChrome.None
                pass.clear_color: vec4(0.0, 0.0, 0.0, 0.0)
                body +: {
                    ilha := IlhaUi{}
                }
            }
        }
    }
}

struct Quadro {
    tela: String,
    ms: u64,
    saida: String,
    recorte: Option<[u32; 4]>,
    idioma: Idioma,
    /// `--lote`: (instante, arquivo de saída) em ordem crescente.
    lote: Vec<(u64, String)>,
    /// Pasta dos prints do `--lote` (fundo do `--sobre-ref`).
    ref_dir: Option<String>,
}

fn quadro() -> Option<Quadro> {
    let a: Vec<String> = std::env::args().collect();
    let pos = |f: &str| a.iter().position(|s| s == f);
    let i = pos("--quadro")?;
    let tela = a.get(i + 1).cloned().expect("falta <tela>");
    let ms = a.get(i + 2).and_then(|s| s.parse().ok()).expect("falta <ms>");
    let saida = pos("--saida").and_then(|j| a.get(j + 1)).cloned().unwrap_or_else(|| format!("{tela}_100_{ms}.png"));
    let recorte = pos("--recorte").map(|j| {
        let v: Vec<u32> = a[j + 1..j + 5].iter().map(|s| s.parse().expect("--recorte x y w h")).collect();
        [v[0], v[1], v[2], v[3]]
    });
    let idioma = match pos("--idioma").and_then(|j| a.get(j + 1)).map(String::as_str) {
        Some("en") => Idioma::En,
        _ => Idioma::Pt,
    };
    // `--lote <pasta-ref> <pasta-saída>`: todos os <tela>_100_<ms>.png dos prints, em ordem, no mesmo processo.
    let lote: Vec<(u64, String)> = pos("--lote")
        .map(|j| {
            let (refs, saida) = (a[j + 1].clone(), a[j + 2].clone());
            let prefixo = format!("{tela}_100_");
            let mut v: Vec<(u64, String)> = std::fs::read_dir(&refs)
                .expect("--lote: pasta dos prints")
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter_map(|n| {
                    let ms = n.strip_prefix(&prefixo)?.strip_suffix(".png")?.parse().ok()?;
                    Some((ms, format!("{saida}/{n}")))
                })
                .collect();
            v.sort();
            v
        })
        .unwrap_or_default();
    let (ms, saida) = lote.first().cloned().unwrap_or((ms, saida));
    QUADRO_ALVO.store(ms, Ordering::Relaxed);
    let ref_dir = pos("--lote").and_then(|j| a.get(j + 1)).cloned();
    Some(Quadro { tela, ms, saida, recorte, idioma, lote, ref_dir })
}

/// `--quadro`/`--lote`: o instante pedido agora e o último que o desenho já mostrou (a captura espera os dois baterem).
static QUADRO_ALVO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static QUADRO_DESENHADO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// Entrada de um roteiro (coordenadas do painel 720 × 320).
#[derive(Clone, Copy, Debug)]
enum Entrada {
    Mover(f32, f32),
    Clique(f32, f32),
    Esc,
    /// Enter/Espaço no foco ou "apertar" do Narrador.
    Apertar(Gesto),
}

/// O que um alvo do teclado/Narrador faz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesto {
    /// A ilha: abre; aberta, dobra (como o Esc).
    Ilha,
    /// Botão da aprovação.
    Decidir(Escolha),
    /// ⌃ do cartão: dobra e o pedido segue esperando (views.ts:541-552).
    Dobrar,
    /// Pergunta: opção `i` da questão na tela, "OK" das várias escolhas, "Responder no terminal".
    Opcao(usize),
    Pronto,
    PerguntaNoTerminal,
    /// ✕ do cabeçalho (views.ts:137): recolhe, como o Esc.
    Fechar,
    /// Cartão de atualização (views/update.ts).
    Versao(Resposta),
    /// Terminou: "Abrir terminal" e "OK" (views.ts:736-740).
    AbrirTerminal,
    TerminouOk,
    /// Tarefas: linha `i` (aberta: concluir) e "Aceitar" da proposta `i` (§7.5).
    Tarefa(usize),
    Aceitar(usize),
    /// Aba `i` do cabeçalho: 0 Início (tarefas), 2 Soltar (prateleira), 3 Pomodoro. A 1 (Perguntar) fica para o chat.
    Aba(usize),
    /// Controles da mídia (§7.8).
    Midia(ComandoMidia),
    /// Prateleira: ladrilho `i` (apertar = começa a arrastar a cópia para fora) e o ✕ dele (§7.7).
    Ladrilho(usize),
    Remover(usize),
    /// Pomodoro: Começar/Pausar/Continuar, Pular, Parar (§7.6).
    PomoPrincipal,
    PomoPular,
    PomoParar,
    /// Prateleira: "+N" (abre a lista toda) e "menos" (volta a uma linha), e a lixeira "Limpar tudo".
    Expandir,
    LimparTudo,
    /// Pomodoro: chip predefinido `i` (0 = 25/5, 1 = 50/10), "Personalizado" (abre os ajustes) e "Automático".
    PomoPreset(usize),
    PomoPersonalizado,
    PomoAuto,
    /// Pomodoro personalizado: `−`/`+` do campo, em passos (5 min; 1 para pausa e ciclos).
    PomoAjuste(Campo, i32),
    /// Confirmação dentro do cartão ("Reiniciar o pomodoro?"): aplica a mudança pendente ou cancela.
    PomoConfirmar,
    PomoCancelar,
    /// Engrenagem do cabeçalho: abre as Configurações; nas Configurações, "Iniciar com o Windows" e "Reduzir movimento".
    AbrirConfig,
    AbrirNoHover,
    /// "Todas as configurações": pede à ilha a janela (outro processo).
    JanelaConfig,
    HudVolume,
    HudBateria,
    /// Valor de um stepper: o clique abre a digitação (Enter confirma, Esc cancela).
    EditarValor(Campo),
    /// Tempo do Pomodoro clicável (borda sutil). O clique abre a edição livre quando o teclado chegar.
    EditarTempo,
    /// Volume do app que toca: o botão de mudo (o slider usa `vol_rect`, sem gesto próprio).
    MidiaMudo,
}

/// Botões do cartão de atualização.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Resposta {
    /// "Sim, me avise" e "Não, obrigado" (a pergunta da 1ª vez).
    Sim,
    Nao,
    Agora,
    /// "Depois", e o "OK" do erro.
    Depois,
}

/// O que o cartão da ilha tem a dizer: "?" (a pergunta), a versão nova, ou nada. Sem `versao` o núcleo ainda
/// não publicou os ajustes. Versão nova só com a checagem aceita (whats-new.ts `updateWaiting`) ou com o
/// download em curso (pedido pela janela).
fn oferta(a: &Atualizacao) -> Option<String> {
    match &a.nova {
        _ if perguntar(a) => (!a.versao.is_empty()).then(|| "?".into()),
        Some(v) if baixando(a) || (a.checar == Some(true) && !a.adiada) => Some(v.clone()),
        _ => None,
    }
}

fn baixando(a: &Atualizacao) -> bool {
    matches!(a.fase, FaseAtualizacao::Baixando(_) | FaseAtualizacao::Reiniciando)
}

/// O cartão mostra a pergunta enquanto não há resposta, mesmo que "Verificar" já tenha achado versão nova;
/// só um download em curso passa na frente. Vale para a oferta e para o desenho.
fn perguntar(a: &Atualizacao) -> bool {
    a.checar.is_none() && !baixando(a)
}

/// Estado inventado, só para `--quadro atualizar_*` e `--config-fake` (o download ainda não existe).
pub(crate) fn atualizacao_simulada(qual: &str) -> Atualizacao {
    let nova = Atualizacao { checar: Some(true), versao: "0.1.0".into(), nova: Some("0.2.0".into()), notas: "Chat na ilha e atalhos novos.".into(), ..Atualizacao::default() };
    match qual {
        "pergunta" => Atualizacao { versao: "0.1.0".into(), ..Atualizacao::default() },
        "nova" => nova,
        "baixando" => Atualizacao { fase: FaseAtualizacao::Baixando(42), ..nova },
        "erro" => Atualizacao { erro: Some("A assinatura do download não confere.".into()), ..nova },
        _ => Atualizacao { checar: Some(true), versao: "0.2.0".into(), anterior: Some("0.1.0".into()), ultima_ms: Some(1), ..Atualizacao::default() },
    }
}

/// Campo do Pomodoro ajustado no cartão "Personalizado".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Campo {
    Foco,
    Pausa,
    Longa,
    Ciclos,
}

/// Ilha aberta em DIP da janela ([l, t, r, b]); None quando fechada. Lido pela casca (vigia) para o clique fora.
/// Pedido da bandeja (outra thread), lido no tique de 30 Hz.
static PEDIDO_ABRIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PEDIDO_CONFIG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Abrir a ilha, ou abrir já nas Configurações.
pub fn pedir_abrir(config: bool) {
    PEDIDO_CONFIG.store(config, Ordering::Relaxed);
    PEDIDO_ABRIR.store(true, Ordering::Relaxed);
}

pub static RETANGULO_ILHA: std::sync::Mutex<Option<[f32; 4]>> = std::sync::Mutex::new(None);

/// Capa no cartão de mídia expandido (era 36; 48 aproveita a altura do cartão de 160).
const COVER_MIDIA: f32 = 44.0;
/// Capa e pílula de mídia na ilha recolhida (Coucou: pílula de 28 px, borda branca 14 %, style.css:775-786).
const CAPA_PILULA: f32 = 20.0;

/// Prateleira: ladrilho 64, gap 8, área de x 116 até a margem 16 de uma ilha de 640 (508 px).
const LADO_LADRILHO: f32 = 64.0;
const GAP_LADRILHOS: f32 = 8.0;
const AREA_LADRILHOS: f32 = 508.0;
/// Largura do "+N" quando ele divide a linha com os ladrilhos.
const MAIS_W: f32 = 28.0;
/// Altura de cada linha a mais da prateleira (64 + 4 + nome + respiro).
const PASSO_LINHA: f32 = 88.0;
/// Linhas visíveis da vista estendida: 176 + 88 = 264 px, dentro dos 320 px da janela. Mais que isso, rolagem.
const LINHAS_VISIVEIS_PRATELEIRA: usize = 2;

/// Quantos ladrilhos mostrar, a partir de que índice, e em quantas linhas. Recolhida: se não cabem todos, o último
/// lugar vira "+N". Estendida: duas linhas por página; o último lugar é "menos" e a roda rola a página (`rolagem`).
fn ladrilhos_layout(n: usize, expandida: bool, rolagem: usize) -> (usize, usize, usize) {
    let cap = ((AREA_LADRILHOS + GAP_LADRILHOS) / (LADO_LADRILHO + GAP_LADRILHOS)).floor() as usize;
    if expandida {
        let pagina = LINHAS_VISIVEIS_PRATELEIRA * cap - 1; // o último lugar é o "menos"
        if n <= pagina {
            (0, n, (n + 1).div_ceil(cap))
        } else {
            (rolagem.min(n - pagina), pagina, LINHAS_VISIVEIS_PRATELEIRA)
        }
    } else if n <= cap {
        (0, n, 1)
    } else {
        // k ladrilhos + gap + "+N" cabem em AREA: k*64 + (k-1)*8 + 8 + MAIS_W <= AREA.
        (0, ((AREA_LADRILHOS - MAIS_W) / (LADO_LADRILHO + GAP_LADRILHOS)).floor() as usize, 1)
    }
}

/// Envio do volume no máximo a cada 33 ms durante o arrasto (~30/s); o último sai ao soltar. A tela não espera.
const VOL_INTERVALO_MS: u64 = 33;
/// Quanto o valor local do volume segura a barra depois de soltar, esperando a mídia confirmar.
const VOL_SEGURA_MS: u64 = 1500;

/// Volume a mostrar: o local (`(valor, idade ms)`) enquanto arrasta ou até a mídia confirmar (igual) ou vencer.
/// None = volta a seguir o da mídia.
fn volume_mostrado(local: Option<(u8, u64)>, arrastando: bool, midia: u8) -> Option<u8> {
    let (v, idade) = local?;
    (arrastando || (v != midia && idade < VOL_SEGURA_MS)).then_some(v)
}

#[cfg(test)]
mod testes_espera {
    use super::*;

    /// FecharAntes: não posiciona enquanto a ilha não fecha e assenta; o teto destrava.
    #[test]
    fn so_aplica_com_a_ilha_fechada_e_parada() {
        assert!(!espera_pronta(Modo::Aberta, true, 0));
        assert!(!espera_pronta(Modo::Fechada, true, 300), "fechando, ainda anda");
        assert!(espera_pronta(Modo::Fechada, false, 300));
        assert!(!espera_pronta(Modo::Aberta, false, ESPERA_MAX_MS - 1), "o mouse reabriu: espera o teto");
        assert!(espera_pronta(Modo::Aberta, false, ESPERA_MAX_MS));
    }
}

#[cfg(test)]
mod testes_volume {
    use super::volume_mostrado;

    #[test]
    fn barra_segue_o_mouse_e_solta_quando_a_midia_confirma() {
        assert_eq!(volume_mostrado(Some((70, 5)), true, 30), Some(70), "arrastando: local na hora");
        assert_eq!(volume_mostrado(Some((70, 200)), false, 30), Some(70), "soltou: segura até a mídia chegar");
        assert_eq!(volume_mostrado(Some((70, 200)), false, 70), None, "mídia confirmou");
        assert_eq!(volume_mostrado(Some((70, 2000)), false, 30), None, "venceu: segue a mídia");
        assert_eq!(volume_mostrado(None, false, 30), None);
    }
}

/// Giro da capa ao trocar de faixa (Eavely antigo): encolhe em 130 ms, reabre em 450 ms; outra troca em menos de
/// 640 ms não gira de novo. O texto faz crossfade de 300 ms.
const GIRO_FECHA_MS: u64 = 130;
const GIRO_ABRE_MS: u64 = 450;
const GIRO_TRAVA_MS: u64 = 640;
const GIRO_TEXTO_MS: u64 = 300;

/// Escala da largura da capa `ms` depois da troca e se já mostra a capa nova. Encolhe com 1 − (1 − min)·x²,
/// troca exatamente no ponto mais fino (130 ms) e reabre com ease-out cúbico até 1.
fn giro_capa(ms: u64, min: f32) -> (f32, bool) {
    if ms < GIRO_FECHA_MS {
        let x = ms as f32 / GIRO_FECHA_MS as f32;
        (1.0 - (1.0 - min) * x * x, false)
    } else {
        let p = ((ms - GIRO_FECHA_MS) as f32 / GIRO_ABRE_MS as f32).min(1.0);
        (min + (1.0 - min) * (1.0 - (1.0 - p).powi(3)), true)
    }
}

/// Giro da capa em curso: início (ms da tela), capa e (título, artista) da faixa anterior.
struct Giro {
    inicio: u64,
    capa: Option<Texture>,
    texto: Option<(String, String)>,
}

#[cfg(test)]
mod testes_giro {
    use super::*;

    #[test]
    fn encolhe_troca_no_mais_fino_e_reabre_ate_1() {
        let min = 2.0 / 84.0;
        let fim = GIRO_FECHA_MS + GIRO_ABRE_MS;
        let mut antes = f32::MAX;
        for ms in 0..GIRO_FECHA_MS {
            let (s, nova) = giro_capa(ms, min);
            assert!(s <= antes && !nova, "encolhe com a capa velha ({ms} ms)");
            antes = s;
        }
        assert_eq!(giro_capa(GIRO_FECHA_MS, min), (min, true), "troca no ponto mais fino");
        let mut antes = min;
        for ms in GIRO_FECHA_MS..=fim {
            let (s, nova) = giro_capa(ms, min);
            assert!(s >= antes && nova, "reabre com a capa nova ({ms} ms)");
            antes = s;
        }
        assert_eq!(giro_capa(fim, min).0, 1.0);
        assert_eq!(giro_capa(fim + 500, min).0, 1.0);
    }
}

/// Pontos de página da shelf: (páginas, atual). Cada giro da roda rola uma linha, então cada posição de rolagem
/// é uma página. Recolhida, ou tudo cabendo, é 1 página (sem pontos).
fn paginas_prateleira(n: usize, expandida: bool, rolagem: usize) -> (usize, usize) {
    let cap = ((AREA_LADRILHOS + GAP_LADRILHOS) / (LADO_LADRILHO + GAP_LADRILHOS)).floor() as usize;
    let pagina = LINHAS_VISIVEIS_PRATELEIRA * cap - 1;
    if !expandida || n <= pagina {
        return (1, 0);
    }
    let max = n - pagina;
    (max.div_ceil(cap) + 1, rolagem.min(max).div_ceil(cap))
}

#[cfg(test)]
mod testes_foco_hoje {
    use super::texto_foco_hoje;
    use crate::textos::Idioma;

    #[test]
    fn formato_do_hoje() {
        assert_eq!(texto_foco_hoje(Idioma::Pt, 0), "Hoje: 0m");
        assert_eq!(texto_foco_hoje(Idioma::Pt, 25 * 60_000), "Hoje: 25m focado");
        assert_eq!(texto_foco_hoje(Idioma::Pt, 100 * 60_000), "Hoje: 1h 40m focado");
    }
}

#[cfg(test)]
mod testes_prateleira {
    use super::{ladrilhos_layout, paginas_prateleira};

    #[test]
    fn pontos_um_por_posicao_de_rolagem() {
        assert_eq!(paginas_prateleira(40, false, 0), (1, 0), "recolhida: sem pontos");
        assert_eq!(paginas_prateleira(13, true, 0), (1, 0), "cabe tudo: sem pontos");
        // 40 itens: rola até 27, de 7 em 7 (0, 7, 14, 21, 27) = 5 páginas.
        assert_eq!(paginas_prateleira(40, true, 0), (5, 0));
        assert_eq!(paginas_prateleira(40, true, 7), (5, 1));
        assert_eq!(paginas_prateleira(40, true, 27), (5, 4), "fim");
        assert_eq!(paginas_prateleira(40, true, 99), (5, 4));
    }

    #[test]
    fn recolhida_mostra_mais_que_antes() {
        // Antes eram 5 + "+N"; agora 7 cabem sem "+N" (7*64 + 6*8 = 496 <= 508) e, com mais, são 6 + "+N".
        assert_eq!(ladrilhos_layout(7, false, 0), (0, 7, 1), "7 cabem sem +N");
        assert_eq!(ladrilhos_layout(8, false, 0), (0, 6, 1), "8: 6 + +N");
        assert_eq!(ladrilhos_layout(0, false, 0), (0, 0, 1));
    }

    #[test]
    fn estendida_tem_duas_linhas_e_rola() {
        // 7 por linha; "menos" ocupa um lugar. Até 13 itens cabem nas 2 linhas; depois, rolagem por página.
        assert_eq!(ladrilhos_layout(6, true, 0), (0, 6, 1));
        assert_eq!(ladrilhos_layout(7, true, 0), (0, 7, 2));
        assert_eq!(ladrilhos_layout(40, true, 0), (0, 13, 2), "primeira página");
        assert_eq!(ladrilhos_layout(40, true, 10), (10, 13, 2), "rolou 10");
        assert_eq!(ladrilhos_layout(40, true, 99), (27, 13, 2), "a rolagem para no fim");
    }
}

#[cfg(test)]
mod testes_roda {
    use super::{pagina_da_roda, roda_avanca};
    use crate::forma::Vista;

    #[test]
    fn roda_para_baixo_avanca() {
        assert!(roda_avanca(120.0), "baixo = próxima");
        assert!(!roda_avanca(-120.0), "cima = anterior");
    }

    #[test]
    fn roda_passa_pelas_abas_e_para_nos_extremos() {
        // Para baixo (avançar) vai à direita: Início, Soltar, Pomodoro. Para cima volta.
        assert_eq!(pagina_da_roda(Vista::Tarefas, true), Some(Vista::Upload));
        assert_eq!(pagina_da_roda(Vista::Upload, true), Some(Vista::Pomodoro));
        assert_eq!(pagina_da_roda(Vista::Pomodoro, true), None, "fim: não dá a volta");
        assert_eq!(pagina_da_roda(Vista::Pomodoro, false), Some(Vista::Upload));
        assert_eq!(pagina_da_roda(Vista::Tarefas, false), None, "início: não dá a volta");
    }

    #[test]
    fn fora_das_abas_a_roda_nao_troca() {
        assert_eq!(pagina_da_roda(Vista::Configuracoes, true), None, "configurações rolam, não trocam");
        assert_eq!(pagina_da_roda(Vista::Aprovacao, true), None);
        assert_eq!(pagina_da_roda(Vista::Pergunta { opcoes: true }, false), None);
        assert_eq!(pagina_da_roda(Vista::Tonto, true), None);
    }
}

/// Gesto da pergunta → ação do núcleo (views.ts:626-701). Fora da pergunta, nada.
fn gesto_pergunta(e: &Estado, p: &mut Progresso, g: Gesto) -> Option<Acao> {
    let (aviso, questoes) = pergunta::da_vez(e)?;
    p.ver(&aviso.id);
    match g {
        Gesto::Opcao(i) => {
            let Tela::Opcoes { questao, .. } = p.tela(questoes) else { return None };
            let opcao = questao.opcoes.get(i)?.clone();
            p.escolher(questoes, &opcao)
        }
        Gesto::Pronto => p.pronto(questoes),
        Gesto::PerguntaNoTerminal => Some(pergunta::no_terminal(&aviso.id)),
        _ => None,
    }
}

/// Cena fake por tela (só para o --quadro e o modo livre).
struct Cena {
    forma: Forma,
    estado: Estado,
    estilo: EstiloFechada,
    relogio: bool,
    mouse0: (f32, f32),
    /// (instante ms, entrada), em ordem.
    roteiro: Vec<(u64, Entrada)>,
    lista: Lista,
}

/// Capa fake (PNG 72 × 72, verde com uma faixa vermelha, como a do print 07) para a cena `midia`.
fn capa_fake() -> Arc<[u8]> {
    let (w, h) = (72u32, 72u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let faixa = (x as i32 - y as i32).abs() < 10 && x > 30;
            px.extend_from_slice(if faixa { &[214, 51, 61, 255] } else { &[34, 139, 84, 255] });
        }
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().expect("png");
        wr.write_image_data(&px).expect("png");
    }
    out.into()
}

/// Tarefas fake: 3 abertas e 3 propostas (6 = 4 visíveis + "+2").
fn lista_fake() -> Lista {
    let t = |id, texto: &str, estado| Tarefa { id, texto: texto.into(), estado, origem: None, criada: 0, expira: None };
    use eavely_tasks::Estado::{Aberta, Proposta};
    Lista {
        abertas: vec![t(1, "Revisar o PR da casca", Aberta), t(2, "Rodar o roteiro do Narrador", Aberta), t(3, "Medir a memória em 30 min", Aberta)],
        propostas: vec![t(4, "Escrever o teste da pergunta em texto livre", Proposta), t(5, "Atualizar o CHANGELOG", Proposta), t(6, "Fechar a issue #12", Proposta)],
    }
}

/// Pedido de exemplo: a sessão gravada no Coucou vira o nome do terminal. `maestro` = None dá a nota
/// "não consegui saber se é o Maestro" (cena `aprovacao_incerta`).
fn pedido_fake(maestro: Option<bool>) -> Pedido {
    Pedido {
        id: "fake".into(),
        agente: "claude-code".into(),
        ferramenta: Some("Bash".into()),
        entrada: Some("cargo build --release".into()),
        cwd: None,
        // A referência mostra o id da sessão na linha "quem": aqui ele vem como o nome do terminal, para o compare.
        origem: Origem {
            terminal: Some("44db64e0-f5c5-4246-b4c4-e04a1fafd443".into()),
            nome: Some("44db64e0-f5c5-4246-b4c4-e04a1fafd443".into()),
            maestro,
            ..Origem::default()
        },
        chegou: 0,
        prazo: 0,
    }
}

/// Pergunta fake: duas questões (uma escolha, depois várias), ou uma em texto livre.
fn pergunta_fake(livre: bool) -> Aviso {
    let q = |texto: &str, opcoes: &[&str], multipla| Questao {
        texto: texto.into(),
        opcoes: opcoes.iter().map(|s| s.to_string()).collect(),
        multipla,
        permite_outro: false,
    };
    let questoes = if livre {
        vec![q("Qual nome você quer para o branch?", &[], false)]
    } else {
        vec![q("Em qual ambiente devo publicar?", &["Dev", "Homologação", "Produção"], false), q("O que incluir?", &["Testes", "Docs", "Changelog"], true)]
    };
    Aviso {
        id: "q".into(),
        tipo: TipoAviso::Pergunta { questoes },
        agente: "claude-code".into(),
        texto: None,
        cwd: Some(r"C:\Projetos\eavely".into()),
        origem: Origem::default(),
    }
}

/// Terminou de exemplo.
fn terminou_fake() -> Aviso {
    Aviso {
        id: "t".into(),
        tipo: TipoAviso::Terminou,
        agente: CLAUDE_CODE.into(),
        texto: Some("Build concluído com sucesso.".into()),
        cwd: None,
        origem: Origem { terminal: Some("44db64e0-f5c5-4246-b4c4-e04a1fafd443".into()), maestro: Some(true), ..Origem::default() },
    }
}

/// O pedido entra pelo núcleo (ele marca chegada e prazo), como faria o serviço de agentes.
fn chegar(e: &mut Estado, p: Pedido) {
    e.passo(EntradaNucleo::Evento(Evento::PedidoChegou(p)), 0);
}

fn avisar(e: &mut Estado, a: Aviso) {
    e.passo(EntradaNucleo::Evento(Evento::AvisoChegou(a)), 0);
}

/// Os sufixos ligam as opções da ilha fechada/compacta (padrão: só o Eavy, sem relógio).
/// `revelar` e `tonto`: roteiros (tempos do tonto medidos na referência).
fn cena(tela: &str) -> Option<Cena> {
    let base = |forma, estilo, relogio| Cena {
        forma,
        estado: Estado { versao: 1, ..Default::default() },
        estilo,
        relogio,
        mouse0: (PANEL_W / 2.0, PANEL_H - 10.0),
        roteiro: Vec::new(),
        lista: Lista::default(),
    };
    let fechada = |estilo| Some(base(Forma::new(Modo::Fechada, Vista::Overview), estilo, false));
    let eavy = EstiloFechada::Eavy;
    let mut c = match tela {
        "fechada" => return fechada(eavy),
        "fechada_hora" => return fechada(EstiloFechada::Hora),
        "fechada_datahora" => return fechada(EstiloFechada::DataHora),
        "fechada_musica" => return fechada(EstiloFechada::Musica),
        "fechada_vazia" => return fechada(EstiloFechada::Vazia),
        "fechada_escondida" => return fechada(EstiloFechada::Escondida),
        "compacta" => base(Forma::new(Modo::Compacta, Vista::Overview), eavy, false),
        "compacta_relogio" => base(Forma::new(Modo::Compacta, Vista::Overview), eavy, true),
        "hud_volume" | "hud_mudo" => base(Forma::new(Modo::Compacta, Vista::Overview), eavy, false),
        "aberta" => base(Forma::new(Modo::Aberta, Vista::Overview), eavy, false),
        "configuracoes" => base(Forma::new(Modo::Aberta, Vista::Configuracoes), eavy, false),
        "abrir" => {
            let mut f = Forma::new(Modo::Compacta, Vista::Overview);
            f.clique();
            base(f, eavy, false)
        }
        "fechar" => {
            let mut f = Forma::new(Modo::Aberta, Vista::Overview);
            f.escape();
            base(f, eavy, false)
        }
        "aprovacao" => base(Forma::new(Modo::Fechada, Vista::Overview), eavy, false),
        "revelar" | "tonto" | "aprovacao_incerta" | "permitir" => base(Forma::new(Modo::Aberta, Vista::Aprovacao), eavy, false),
        "pergunta" | "responder" | "pergunta_terminal" => base(Forma::new(Modo::Aberta, Vista::Pergunta { opcoes: true }), eavy, false),
        "pergunta_livre" => base(Forma::new(Modo::Aberta, Vista::Pergunta { opcoes: false }), eavy, false),
        "terminou" => base(Forma::new(Modo::Aberta, Vista::Terminou), eavy, false),
        "atualizar_pergunta" | "atualizar_nova" | "atualizar_baixando" | "atualizar_erro" => base(Forma::new(Modo::Aberta, Vista::Atualizacao), eavy, false),
        "terminou_discreto" | "tarefa_nova" | "tarefa_duplicada" => base(Forma::new(Modo::Fechada, Vista::Overview), eavy, false),
        "foco" => base(Forma::new(Modo::Fechada, Vista::Overview), eavy, false),
        "tarefas" | "tarefas_vazia" | "concluir" => base(Forma::new(Modo::Aberta, Vista::Tarefas), eavy, false),
        "soltar" | "prateleira" => base(Forma::new(Modo::Aberta, Vista::Upload), eavy, false),
        "midia" => base(Forma::new(Modo::Aberta, Vista::Tarefas), eavy, false),
        "pomodoro" => base(Forma::new(Modo::Aberta, Vista::Pomodoro), eavy, false),
        "pomodoro_compacta" => base(Forma::new(Modo::Compacta, Vista::Pomodoro), eavy, false),
        _ => return None,
    };
    let topo = (PANEL_W / 2.0, 16.0);
    let mochi = (108.0, 101.0);
    match tela {
        "aprovacao" => chegar(&mut c.estado, pedido_fake(Some(true))),
        "aprovacao_incerta" => chegar(&mut c.estado, pedido_fake(None)),
        "pergunta" => avisar(&mut c.estado, pergunta_fake(false)),
        // "Responder no terminal" tem que fechar o cartão (o núcleo tira a pergunta).
        "pergunta_terminal" => {
            avisar(&mut c.estado, pergunta_fake(false));
            c.roteiro = vec![(300, Entrada::Apertar(Gesto::PerguntaNoTerminal))];
        }
        "pergunta_livre" => avisar(&mut c.estado, pergunta_fake(true)),
        // Aberta à mão (como no Coucou); no Eavely o terminou não abre sozinho.
        "terminou" => {
            avisar(&mut c.estado, terminou_fake());
            c.estado.passo(EntradaNucleo::Acao(Acao::AbrirIlha), 0);
        }
        "terminou_discreto" => avisar(&mut c.estado, terminou_fake()),
        // `ultimo_aviso_ms` no futuro: o HUD (1,5 s) fica na tela em qualquer instante do --quadro.
        "hud_volume" | "hud_mudo" => {
            c.estado.hud.volume_pct = Some(65);
            c.estado.hud.mudo = tela == "hud_mudo";
            c.estado.hud.ultimo_aviso_ms = Some(60_000);
            // O --quadro anda tudo num quadro só: o fade começa em 0 aqui para 75/225 ms mostrarem o meio dele.
            c.forma.hud_ir(true, true, if c.estado.hud.mudo { 0.0 } else { 0.65 });
        }
        // O task add/MCP avisa na compacta (some em 6 s).
        "tarefa_nova" | "tarefa_duplicada" => avisar(
            &mut c.estado,
            Aviso {
                id: "ta".into(),
                tipo: TipoAviso::Tarefa { duplicada: tela == "tarefa_duplicada" },
                agente: "eavely-cli".into(),
                texto: Some("Revisar o PR da casca".into()),
                cwd: None,
                origem: Origem::default(),
            },
        ),
        "tarefas" | "midia" => c.lista = lista_fake(),
        // Atalho global (Win+Alt+E): o núcleo abre a ilha e liga o foco do teclado; o anel vai para a 1ª tarefa.
        "foco" => {
            c.lista = lista_fake();
            c.estado.passo(EntradaNucleo::Acao(Acao::FocarIlha), 0);
        }
        // Começa em 0 ms: no quadro de 47 s (de --quadro pomodoro 47000) faltam 24:13.
        "pomodoro" | "pomodoro_compacta" => c.roteiro = vec![(0, Entrada::Apertar(Gesto::PomoPrincipal))],
        // Conclui a 1ª aberta e aceita a 1ª proposta (que vira a 3ª linha depois de concluir).
        "concluir" => {
            c.lista = lista_fake();
            c.roteiro = vec![(300, Entrada::Apertar(Gesto::Tarefa(0))), (500, Entrada::Apertar(Gesto::Aceitar(2)))];
        }
        // Produção (escolha única passa), depois marca Testes e Changelog e OK: sai ResponderPergunta.
        "responder" => {
            avisar(&mut c.estado, pergunta_fake(false));
            let ap = |g| Entrada::Apertar(g);
            c.roteiro = vec![(300, ap(Gesto::Opcao(2))), (500, ap(Gesto::Opcao(0))), (600, ap(Gesto::Opcao(2))), (700, ap(Gesto::Pronto))];
        }
        // Y antes da trava (300 ms, ignorado) e depois (700 ms): o efeito sai no stdout e a ilha dobra.
        "permitir" => {
            chegar(&mut c.estado, pedido_fake(Some(true)));
            let y = Entrada::Apertar(Gesto::Decidir(Escolha::Permitir));
            c.roteiro = vec![(300, y), (700, y)];
        }
        "revelar" => {
            chegar(&mut c.estado, pedido_fake(Some(true)));
            // shortcut: o cursor da referência em y=500 fica fora do painel; vira y=319 até a casca ler o cursor global.
            c.mouse0 = (PANEL_W / 2.0, 319.0);
            c.roteiro = vec![(200, Entrada::Mover(PANEL_W / 2.0, 1.0)), (1700, Entrada::Mover(PANEL_W / 2.0, 319.0))];
        }
        "tonto" => {
            chegar(&mut c.estado, pedido_fake(Some(true)));
            c.mouse0 = (PANEL_W / 2.0, 600.0);
            c.roteiro = vec![(0, Entrada::Mover(topo.0, topo.1)), (775, Entrada::Mover(mochi.0, mochi.1))];
            c.roteiro.extend((0..5).map(|i| (825 + 205 * i, Entrada::Clique(mochi.0, mochi.1))));
            c.roteiro.push((2580, Entrada::Esc));
        }
        _ => {}
    }
    Some(c)
}

/// SYSTEMTIME (minwinbase.h).
#[repr(C)]
#[derive(Default)]
struct SystemTime {
    w_year: u16,
    w_month: u16,
    w_day_of_week: u16,
    w_day: u16,
    w_hour: u16,
    w_minute: u16,
    w_second: u16,
    w_milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(t: *mut SystemTime);
}

/// Hora local do sistema e quantos ms faltam para o minuto virar.
fn hora_local() -> (Agora, u64) {
    let mut st = SystemTime::default();
    unsafe { GetLocalTime(&mut st) }; // só escreve na struct que passamos
    let agora = Agora {
        dia_semana: st.w_day_of_week as u8,
        dia: st.w_day as u8,
        mes: st.w_month as u8,
        hora: st.w_hour as u8,
        minuto: st.w_minute as u8,
    };
    (agora, 60_000 - (st.w_second as u64 * 1000 + st.w_milliseconds as u64).min(59_999))
}

fn mudou_minuto(ultima: &mut Option<Agora>) -> bool {
    let h = Some(hora_local().0);
    std::mem::replace(ultima, h) != h
}

/// Hora fixa do --quadro: sábado, 29 de novembro, 09:41.
const HORA_QUADRO: Agora = Agora { dia_semana: 6, dia: 29, mes: 11, hora: 9, minuto: 41 };

#[derive(Script, ScriptHook)]
pub struct App {
    #[live]
    ui: WidgetRef,
    /// Só no app de verdade: a casca (crates/shell) aplicada na janela do Makepad.
    #[rust]
    casca: Casca,
}

/// Estado da casca.
#[derive(Default)]
struct Casca {
    /// Janela a reaplicar o visual depois da casca (o alfa do DComp só liga assim).
    janela: Option<WindowId>,
    hwnd: Option<HWND>,
    /// Primeiro plano antes de a ilha existir (o Makepad ativa ao criar: devolve depois).
    anterior: Option<HWND>,
    /// Quadros até pôr na tela (o visual reaplicado precisa assentar).
    depois: u32,
    pronta: bool,
    /// Plano que a janela mostra (o aplicado). Durante a `espera`, segue o velho.
    plano: Option<Plano>,
    forma: Option<janela::Forma>,
    /// FecharAntes: o plano novo espera a ilha fechar e assentar (teto `ESPERA_MAX_MS`).
    espera: Option<Espera>,
}

/// Troca adiada até a ilha fechar no lugar (encolher para o traço ou mudar de monitor).
struct Espera {
    novo: Plano,
    /// Modo de antes de fechar (volta a ele se a troca for cancelada).
    modo: Modo,
    desde: std::time::Instant,
}

/// Teto da espera do FecharAntes: a mola de fechar assenta bem antes; isto só evita ficar preso (ex.: o mouse reabriu).
const ESPERA_MAX_MS: u128 = 700;

/// A troca adiada já pode ser aplicada? Ilha fechada e parada, ou o teto passou.
fn espera_pronta(modo: Modo, animando: bool, ms: u128) -> bool {
    (modo == Modo::Fechada && !animando) || ms >= ESPERA_MAX_MS
}

impl Casca {
    fn quadro(&mut self, cx: &mut Cx, event: &Event, plano: Option<Plano>, ilha: Option<&mut IlhaUi>) {
        let anterior = *self.anterior.get_or_insert_with(janela::primeiro_plano);
        if self.hwnd.is_none() && DESENHOS.load(Ordering::Relaxed) > 0 {
            let titulo: Vec<u16> = "Eavely".encode_utf16().chain(Some(0)).collect();
            let Ok(h) = (unsafe { FindWindowW(PCWSTR::null(), PCWSTR(titulo.as_ptr())) }) else { return };
            janela::aplicar(h);
            HWND_ILHA.store(h.0 as isize, Ordering::Relaxed);
            if let Some(id) = self.janela.take() {
                let mut v = cx.windows[id].window_visuals();
                v.transparent = true;
                cx.push_unique_platform_op(CxOsOp::SetWindowVisuals(id, v));
                cx.redraw_all();
            }
            self.hwnd = Some(h);
            self.depois = 30;
        }
        let Some(h) = self.hwnd else { return };
        if self.depois > 0 && matches!(event, Event::NextFrame(_)) {
            self.depois -= 1;
            if self.depois == 0 {
                janela::tirar_quadro_dwm(h);
                janela::devolver_foco(h, anterior);
                self.pronta = true;
            }
        }
        if !self.pronta {
            return;
        }
        let Some(ilha) = ilha else { return };
        let Some(fo) = ilha.forma.as_ref() else { return };
        let (modo, animando) = (fo.modo(), fo.animando());
        let r = fo.retangulo();
        let mut forma = janela::Forma { x: r.x, y: r.y, w: r.w, h: r.h, raio: r.raio };
        let mut pedido = None;
        let alvo = self.espera.as_ref().map_or(self.plano, |e| Some(e.novo));
        if plano != alvo {
            match plano.map(|p| geometria::troca(self.plano, p)) {
                // Fecha no lugar e espera; se já esperava, troca só o pendente (o modo lembrado e o relógio ficam).
                Some(Troca::FecharAntes) => {
                    let (modo0, desde) = self.espera.as_ref().map_or((modo, std::time::Instant::now()), |e| (e.modo, e.desde));
                    self.espera = Some(Espera { novo: plano.expect("troca só com plano"), modo: modo0, desde });
                    pedido = Some(PedidoForma::Fechar);
                }
                // Voltou ao plano aplicado no meio da espera: cancela e reabre como estava.
                _ if plano == self.plano => {
                    if let Some(e) = self.espera.take()
                        && e.modo != Modo::Fechada
                    {
                        pedido = Some(PedidoForma::Reabrir(e.modo));
                    }
                }
                // Outro monitor: a janela vai já, com a forma escondida (nada da ilha velha aparece no novo), e a
                // forma recolhe direto e entra com a mola no próximo quadro.
                Some(Troca::TrocarMonitor) => {
                    self.espera = None;
                    forma = janela::Forma { x: (crate::forma::PAINEL_W - crate::forma::NOTCH_W) / 2.0, y: 0.0, w: crate::forma::NOTCH_W, h: 0.0, raio: forma.raio };
                    self.aplicar(cx, h, plano, forma);
                    pedido = Some(PedidoForma::TrocarMonitor);
                }
                Some(Troca::AbrirDoTraco) => {
                    self.espera = None;
                    self.aplicar(cx, h, plano, forma);
                    pedido = Some(PedidoForma::AbrirDoTraco);
                }
                _ => {
                    self.espera = None;
                    self.aplicar(cx, h, plano, forma);
                }
            }
        }
        if let Some(e) = &self.espera {
            if espera_pronta(modo, animando, e.desde.elapsed().as_millis()) {
                let e = self.espera.take().expect("espera");
                self.aplicar(cx, h, Some(e.novo), forma);
            } else {
                let _ = cx.new_next_frame(); // segue olhando a forma até assentar (ou o teto)
            }
        }
        if let Some(p) = pedido {
            ilha.pedido_forma = Some(p);
            let _ = cx.new_next_frame();
        }
        if let Some(Plano::Em(m)) = self.plano
            && self.forma != Some(forma)
        {
            janela::regiao(h, m.dpi, forma); // a região segue a forma a cada quadro da animação
            self.forma = Some(forma);
        }
    }

    /// Põe a janela no plano (posição, tamanho e região) e liga ou desliga o desenho do traço.
    fn aplicar(&mut self, cx: &mut Cx, h: HWND, plano: Option<Plano>, forma: janela::Forma) {
        self.plano = plano;
        self.forma = None;
        match plano {
            Some(Plano::Em(m)) => {
                janela::posicionar(h, &m, (crate::forma::PAINEL_W, crate::forma::PAINEL_H), forma);
                self.forma = Some(forma);
            }
            // shortcut: tela cheia esconde em vez de destruir e recriar a janela; destruir entra com o roteiro manual.
            Some(Plano::Escondida | Plano::Destruida(_)) => janela::esconder(h),
            // Traço (app maximizado): janela de TRACO (64 x 5 DIP) com a região exata do desenho (`draw_walk`).
            Some(Plano::Traco(m)) => janela::posicionar_traco(h, &m),
            None => {}
        }
        // O desenho da faixa (`draw_walk`) segue o plano: redesenha a janela quando o traço entra ou sai.
        let traco = matches!(plano, Some(Plano::Traco(_)));
        if traco != TRACO_ATIVO.swap(traco, Ordering::Relaxed) {
            cx.redraw_all();
        }
    }
}

impl MatchEvent for App {
    fn handle_startup(&mut self, cx: &mut Cx) {
        if let Some((ponte, caixas)) = LIGACAO.get() {
            // App de verdade: o Estado vem da ponte; as caixas acordam a interface pelo sinal do Makepad.
            let w = self.ui.widget(cx, ids!(ilha));
            let mut ilha = w.borrow_mut::<IlhaUi>().expect("widget ilha");
            let forma = Forma::new(Modo::Fechada, Vista::Overview);
            ilha.eavy = Some(Eavy::new(SEMENTE, &forma));
            ilha.forma = Some(forma);
            ilha.estado = (*ponte.estado()).clone();
            ilha.ponte = Some(ponte.clone());
            let sinal = ilha.sinal.clone();
            ponte.ao_mudar({
                let s = sinal.clone();
                move || s.set()
            });
            caixas.midia.ao_mudar({
                let s = sinal.clone();
                move || s.set()
            });
            caixas.tarefas.ao_mudar({
                let s = sinal.clone();
                move || s.set()
            });
            caixas.ajustes.ao_mudar({
                let s = sinal.clone();
                move || s.set()
            });
            caixas.shelf.ao_mudar({
                let s = sinal.clone();
                move || s.set()
            });
            caixas.plano.ao_mudar(move || sinal.set());
            // Arquivos soltos do Explorer (WM_DROPFILES na casca, thread da janela): vão para a prateleira.
            let p = ponte.clone();
            eavely_shell::soltar::ao_soltar(move |caminhos| p.acao(Acao::Shelf(AcaoShelf::Adicionar(caminhos))));
            return;
        }
        let q = quadro();
        let tela = q.as_ref().map_or("fechada", |q| q.tela.as_str());
        let Some(c) = cena(tela) else {
            eprintln!(
                "erro: tela desconhecida: {tela} (fechada, fechada_hora, fechada_datahora, fechada_musica, fechada_vazia, \
                 fechada_escondida, compacta, compacta_relogio, aberta, abrir, fechar, aprovacao, aprovacao_incerta, permitir, pergunta, pergunta_livre, pergunta_terminal, responder, terminou, terminou_discreto, tarefa_nova, tarefa_duplicada, hud_volume, hud_mudo, configuracoes, atualizar_pergunta, atualizar_nova, atualizar_baixando, atualizar_erro, foco, tarefas, tarefas_vazia, concluir, soltar, prateleira, midia, pomodoro, pomodoro_compacta, revelar, tonto)"
            );
            std::process::exit(1)
        };
        let w = self.ui.widget(cx, ids!(ilha));
        let mut ilha = w.borrow_mut::<IlhaUi>().expect("widget ilha");
        // shortcut: "Reduzir movimento" só por flag no modo fake; no app vem do Config quando o runtime publicar.
        let mut c = c;
        let reduzir = std::env::args().any(|a| a == "--reduzir");
        c.forma.reduzir_movimento = reduzir;
        let mut eavy = Eavy::new(SEMENTE, &c.forma);
        eavy.engine.reduzido = reduzir;
        eavy.na_fechada = c.estilo == EstiloFechada::Eavy;
        eavy.mouse(c.mouse0.0, c.mouse0.1, &c.forma);
        eavy.assentar_olhar(&mut c.forma);
        ilha.eavy = Some(eavy);
        ilha.forma = Some(c.forma);
        ilha.estado = c.estado;
        ilha.estilo = c.estilo;
        ilha.mostrar_relogio = c.relogio;
        ilha.roteiro = c.roteiro;
        ilha.lista = c.lista;
        ilha.musica = Some(("Clair de Lune".into(), "Debussy".into()));
        if tela == "prateleira" {
            let item = |id, nome: &str, pasta| eavely_shelf::Item {
                id,
                nome: nome.into(),
                tamanho: 1,
                pasta,
                caminho: std::path::PathBuf::from(nome),
                criado_ms: 0,
                expira_ms: 0,
                excluido: false,
            };
            ilha.prateleira = Prateleira {
                itens: vec![
                    item(1, "relatorio.pdf", false),
                    item(2, "captura.png", false),
                    item(3, "notas", true),
                    item(4, "main.rs", false),
                    item(5, "roteiro.docx", false),
                    item(6, "extra.zip", false),
                ],
                erro: None,
                icones: Default::default(),
            };
        }
        if let Some(qual) = tela.strip_prefix("atualizar_") {
            ilha.atualizacao = atualizacao_simulada(qual);
            if let Some(f) = ilha.forma.as_mut() {
                f.oferecer(oferta(&atualizacao_simulada(qual)));
            }
            ilha.dev = qual == "nova";
        }
        if tela == "midia" {
            // A faixa como no Coucou.
            ilha.midia = Some(Midia {
                app: "Spotify.exe".into(),
                titulo: "Stolen Dance".into(),
                artista: "Milky Chance · Sadnecessary".into(),
                tocando: true,
                capa: Some(capa_fake()),
                posicao_ms: Some(68_000),
                duracao_ms: Some(309_000),
                aleatorio: Some(false),
                repetir: Some(eavely_media::Repetir::Nao),
                volume_pct: Some(70),
                mudo: Some(false),
            });
        }
        if let Some(q) = q {
            ilha.relogio = Relogio::Fixo { ms: q.ms };
            ilha.hora_fixa = Some(HORA_QUADRO);
            ilha.idioma = q.idioma;
            ilha.congelada = true;
            capturar(q);
        }
    }
}

/// Desenho da capa da mídia (shader no `script_mod!`).
#[derive(Script, ScriptHook, Debug)]
#[repr(C)]
pub struct DrawCapa {
    #[deref]
    draw_super: DrawQuad,
}

#[derive(Script, ScriptHook, Widget)]
pub struct IlhaUi {
    #[uid]
    uid: WidgetUid,
    #[walk]
    walk: Walk,
    #[redraw]
    #[live]
    dv: DrawVector,
    #[live]
    fechado: DrawText,
    #[live]
    nota: DrawText,
    #[live]
    relogio_txt: DrawText,
    #[live]
    nome: DrawText,
    #[live]
    txt: DrawText,
    #[live]
    mono: DrawText,
    #[live]
    btn: DrawText,
    #[live]
    kbd: DrawText,
    #[live]
    tit: DrawText,
    #[live]
    sub: DrawText,
    #[live]
    link: DrawText,
    #[live]
    soltar: DrawText,
    #[live]
    etiqueta: DrawText,
    #[live]
    tempo: DrawText,
    #[live]
    mini: DrawText,
    #[live]
    capa: DrawCapa,
    /// Textura da capa, refeita só quando os bytes mudam (chave = endereço do Arc).
    #[rust]
    capa_tex: Option<(usize, Texture)>,
    /// Onde desenhar a capa neste quadro (depois das formas, antes do texto).
    #[rust]
    capa_ret: Option<[f32; 4]>,
    /// O que toca no Windows (caixa do runtime; no fake, uma faixa de exemplo).
    #[rust]
    midia: Option<Midia>,
    /// Quando (relógio da tela) a mídia foi publicada: a barra anda a partir daí enquanto toca.
    #[rust]
    midia_em: u64,
    /// Trava de 600 ms do pedido na tela (views.ts:539).
    #[rust]
    trava: Trava,
    /// Questão atual, respostas e marcadas da pergunta na tela.
    #[rust]
    progresso: Progresso,
    /// Tarefas da vista inicial (caixa do runtime; no fake, uma lista local) e a linha selecionada pelo teclado.
    #[rust]
    lista: Lista,
    #[rust]
    sel_tarefa: Option<usize>,
    /// File shelf (caixa do runtime; no fake, itens de exemplo).
    #[rust]
    prateleira: Prateleira,
    /// Alvo com o mouse em cima (botão secundário clareia: style.css:457-459).
    #[rust]
    hover: Option<usize>,
    /// Último instante do relógio da interface (ms), para a trava e o núcleo.
    #[rust]
    agora: u64,
    #[rust]
    peso_ok: bool,
    /// shortcut: fixo em PT fora do --quadro; o runtime lê `Config::idioma` (crates/common).
    #[rust(Idioma::Pt)]
    idioma: Idioma,
    /// O que o Narrador e o Tab enxergam, refeito a cada desenho: (nome, papel, caixa na janela, gesto).
    #[rust]
    alvos: Vec<(String, a11y_tree::Role, [f32; 4], Option<Gesto>)>,
    /// Índice em `alvos` com o foco do teclado.
    #[rust]
    foco: Option<usize>,
    /// Último `Estado::foco_teclado` visto: na subida (atalho global), o anel vai para o 1º alvo.
    #[rust]
    foco_teclado_antes: bool,
    #[rust]
    focar_primeiro: bool,
    /// Configurações → Geral do Coucou: ilha fechada (padrão só o Eavy) e relógio na compacta (padrão desligado).
    #[rust]
    estilo: EstiloFechada,
    #[rust]
    mostrar_relogio: bool,
    /// (título, artista) do que toca. shortcut: fake; a mídia do Windows (crates/media) entra com o runtime.
    #[rust]
    musica: Option<(String, String)>,
    /// Hora fixa no --quadro (quadro reproduzível); None = hora local do sistema.
    #[rust]
    hora_fixa: Option<Agora>,
    /// Texto da fechada já medido: (texto, texto cortado com "…", largura do cortado).
    #[rust]
    medida: Option<(String, String, f32)>,
    /// A largura da fechada já foi aplicada uma vez (depois disso, muda animando).
    #[rust]
    medido: bool,
    /// Último minuto desenhado (redesenha quando vira).
    #[rust]
    ultima_hora: Option<Agora>,
    /// O Eavy por cima do texto (2ª camada).
    #[live]
    dv2: DrawVector,
    #[rust]
    eavy: Option<Eavy>,
    /// Roteiro do --quadro ainda por aplicar.
    #[rust]
    roteiro: Vec<(u64, Entrada)>,
    #[rust]
    mouse_dentro: bool,
    /// Prateleira: "+N" aberto (todos os ladrilhos em linhas).
    #[rust]
    prateleira_expandida: bool,
    /// Rolagem da vista estendida (índice do primeiro arquivo da página) e o cartão da prateleira no quadro (DIP).
    #[rust]
    prateleira_rolagem: usize,
    /// Pontos de página da shelf: posição animada (mola curta; o valor é o índice da página) e o último instante (ms).
    #[rust(Mola::new(0.0))]
    pontos: Mola,
    #[rust]
    pontos_t: u64,
    /// Digitação de um valor de stepper: o campo e o texto digitado até agora (só dígitos).
    #[rust]
    edicao: Option<(Campo, String)>,
    #[rust]
    prateleira_rect: Option<[f32; 4]>,
    /// Aperto do mouse num ladrilho: (x, y, índice). Só vira arrasto depois de 4 px; sem movimento, é clique.
    #[rust]
    pressione: Option<(f32, f32, usize)>,
    /// Olhar pelo cursor fora da ilha: relógio de 30 Hz e a última posição lida (só pede quadro se ela mudou).
    #[rust]
    olhar_timer: Timer,
    #[rust]
    ultimo_cursor: Option<(f32, f32)>,
    /// Cliques fora da ilha (vigia da casca) e o instante em que a ilha deve recolher (400 ms depois).
    #[rust]
    cliques_fora: Option<std::sync::mpsc::Receiver<()>>,
    #[rust]
    fechar_fora_em: Option<std::time::Instant>,
    /// Cartão do Pomodoro em "Personalizado" (ajustes no lugar do tempo) e se o aviso de fim de fase já foi visto.
    #[rust]
    pomo_personalizado: bool,
    #[rust]
    pomo_aviso_antes: bool,
    /// Mudança de tempo ou reset pedida com o timer em curso: espera o "Reiniciar" da confirmação no cartão.
    #[rust]
    pomo_pendente: Option<Acao>,
    /// Foco de teclado armado pelo mouse (sobre o valor de um stepper ou digitando), para ligar/desligar só na troca.
    #[rust]
    foco_armado: bool,
    /// Volume local otimista: o valor que o mouse pôs e quando. A barra mostra ele na hora, sem esperar o Estado.
    #[rust]
    vol_local: Option<(u8, std::time::Instant)>,
    /// Ícones reais da prateleira: textura por `Item::id` (feita uma vez) e a fila do quadro (retângulo, id).
    #[rust]
    icones_tex: std::collections::HashMap<u64, Texture>,
    #[rust]
    icones_ret: Vec<([f32; 4], u64)>,
    /// Arrastar um arquivo sobre a ilha (vigia da casca): abre a ilha direto na vista do File shelf.
    #[rust]
    arrastar_rx: Option<std::sync::mpsc::Receiver<()>>,
    /// Arrasto que saiu da zona sem soltar: volta à vista de antes (só se a ilha ainda está no File shelf).
    #[rust]
    arrastar_saiu_rx: Option<std::sync::mpsc::Receiver<()>>,
    #[rust]
    vista_antes_arrastar: Option<Vista>,
    /// Último `Ajustes` lido do núcleo (iniciar com o Windows e reduzir movimento), copiado a cada quadro.
    /// Vista de música inteira (música tocando, aba de tarefas, sem alerta): calculada a cada quadro.
    #[rust]
    musica_inteira: bool,
    /// Slider de volume do app (retângulo da trilha em DIP da janela; None sem o slider na tela), arrasto e envio
    /// limitado a 1 por 120 ms; o último valor sai ao soltar.
    #[rust]
    vol_rect: Option<[f32; 4]>,
    #[rust]
    vol_arrastando: bool,
    #[rust]
    vol_envio: Option<std::time::Instant>,
    #[rust]
    vol_pendente: Option<u8>,
    /// Volume mostrado (anda até o do app, suave) e o giro da capa da última troca de faixa.
    #[rust]
    vol_exibido: f32,
    #[rust]
    giro: Option<Giro>,
    /// Barra de progresso: alvo (DIP da janela), duração da faixa, arrasto, último ajuste (ms, instante) e envio
    /// limitado a 1 por 120 ms (o último sai ao soltar).
    #[rust]
    prog_rect: Option<[f32; 4]>,
    #[rust]
    prog_dur: u64,
    #[rust]
    prog_arrastando: bool,
    #[rust]
    seek_em: Option<(u64, u64)>,
    #[rust]
    prog_pendente: Option<u64>,
    #[rust]
    ajustes_reduzir: bool,
    /// HUD: se o HUD está na tela agora (o tipo do aviso e as chaves moram na `Forma`).
    #[rust]
    hud_on: bool,
    /// (progresso, nível) do último desenho: o quadro final do fade também precisa ser desenhado.
    hud_desenhado: (f32, f32),
    /// "Relógio na ilha parada" desligado nas Configurações (invertido: o padrão é ligado).
    #[rust]
    sem_relogio_parado: bool,
    /// Atualização e canal, como o núcleo publicou.
    #[rust]
    atualizacao: Atualizacao,
    #[rust]
    dev: bool,
    /// "Abrir ao passar o mouse" (Configurações; ligado de fábrica). Copiado do núcleo a cada quadro.
    #[rust(true)]
    ajustes_hover: bool,
    /// Último aperto num ladrilho: (instante do evento em s, índice). Usado para o duplo clique.
    #[rust]
    ultimo_ladrilho: Option<(f64, usize)>,
    /// Última troca de página pela roda: os giros seguintes em até 250 ms não trocam (trackpad manda vários).
    #[rust]
    ultima_pagina: Option<std::time::Instant>,
    /// A ilha estava escondida (tela cheia) no último quadro: ao voltar, redesenha.
    #[rust]
    escondida: bool,
    /// App de verdade: ações vão para cá. None = núcleo fake aqui dentro.
    #[rust]
    ponte: Option<Arc<Ponte>>,
    /// Acorda a interface quando o runtime publica (chamado de outra thread).
    #[rust]
    sinal: SignalToUI,
    /// Canto do widget na janela (o mouse chega em coordenadas da janela).
    #[rust]
    origem: (f32, f32),
    #[rust]
    estado: Estado,
    #[rust]
    forma: Option<Forma>,
    #[rust]
    leitura: Leitura,
    #[rust(Relogio::Real { inicio: None })]
    relogio: Relogio,
    /// --quadro: redesenha sempre (a captura espera o quadro certo).
    #[rust]
    congelada: bool,
    #[rust]
    despertador: Timer,
    /// Pedido da casca à forma (troca de plano), aplicado no próximo quadro com o relógio em dia.
    #[rust]
    pedido_forma: Option<PedidoForma>,
}

/// O que a casca pede à forma numa troca de plano (`geometria::troca`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum PedidoForma {
    AbrirDoTraco,
    Fechar,
    Reabrir(Modo),
    /// Outro monitor: recolhe direto e entra recolhida com a mola.
    TrocarMonitor,
}

/// Retângulo com só os cantos de baixo arredondados (#island, style.css:73-81).
fn ilha_path(dv: &mut DrawVector, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w / 2.0).min(h).max(0.0);
    dv.move_to(x, y);
    dv.line_to(x + w, y);
    dv.line_to(x + w, y + h - r);
    dv.bezier_to(x + w, y + h - r + K * r, x + w - r + K * r, y + h, x + w - r, y + h);
    dv.line_to(x + r, y + h);
    dv.bezier_to(x + r - K * r, y + h, x, y + h - r + K * r, x, y + h - r);
    dv.close();
}

/// Aplica uma entrada à forma e ao Eavy (coordenadas do painel). O Eavy pega o clique antes da ilha (island.ts:1200).
/// Devolve a `Acao` de propósito (abrir/dobrar) para o núcleo. Botões da aprovação não passam aqui (`IlhaUi::apertar`).
fn aplicar(e: Entrada, f: &mut Forma, eavy: &mut Eavy, dentro: &mut bool) -> Option<Acao> {
    match e {
        Entrada::Mover(x, y) => {
            *dentro = f.mouse(x, y, *dentro);
            eavy.mouse(x, y, f);
            None
        }
        Entrada::Clique(x, y) => {
            aplicar(Entrada::Mover(x, y), f, eavy, dentro);
            if !eavy.clique(x, y, f) && *dentro { f.clique() } else { None }
        }
        Entrada::Esc | Entrada::Apertar(Gesto::Dobrar | Gesto::Fechar) => f.escape(),
        Entrada::Apertar(Gesto::Ilha) => {
            if f.modo() == Modo::Aberta {
                f.escape()
            } else {
                f.abrir()
            }
        }
        // Botões dos cartões: decididos no IlhaUi (precisam do Estado).
        Entrada::Apertar(_) => None,
    }
}

impl IlhaUi {
    /// Manda uma ação ao núcleo. shortcut: o núcleo roda aqui dentro sobre o `Estado` fake (é o `eavely-core` de verdade);
    /// o canal com o runtime (Arc<Estado> publicado + fila de ações) entra com o `app/eavely`.
    fn nucleo(&mut self, cx: &mut Cx, a: Acao) {
        match &self.ponte {
            // O runtime aplica com o relógio do núcleo e publica o Estado novo (acorda pelo sinal).
            Some(p) => p.acao(a),
            // Fake: o banco de tarefas é do runtime; aqui a lista local faz o mesmo.
            None if matches!(a, Acao::Tarefa(_)) => {
                println!("efeito: {a:?}");
                aplicar_tarefa_fake(&mut self.lista, a);
            }
            None => {
                for ef in self.estado.passo(EntradaNucleo::Acao(a), self.agora) {
                    println!("efeito: {ef:?}");
                }
            }
        }
        cx.new_next_frame();
    }

    /// Relógio para comparar com o `Estado` (prazos, Pomodoro): no app, o do núcleo (`Ponte::agora`); no fake, o da
    /// tela, que é o mesmo que o núcleo local usa.
    fn agora_nucleo(&self) -> u64 {
        self.ponte.as_ref().map_or(self.agora, |p| p.agora())
    }

    /// Prévia da posição pela x na barra `r` (fração × duração). Enquanto arrasta, só a bolinha e a barra andam: a
    /// música segue. O único `Posicao` sai ao soltar (em MouseUp).
    fn posicao_em(&mut self, cx: &mut Cx, x: f32, r: [f32; 4], dur: u64) {
        if dur == 0 {
            return;
        }
        let frac = ((x - r[0]) / r[2]).clamp(0.0, 1.0) as f64;
        let ms = (frac * dur as f64).round() as u64;
        self.seek_em = Some((ms, self.agora));
        self.prog_pendente = Some(ms);
        self.redraw(cx);
    }

    /// Textura do ícone real do item (RGBA 32 × 32 → PNG → textura), feita uma vez por item. None = ícone inválido.
    fn icone_textura(&mut self, cx: &mut Cx2d, id: u64, icone: &eavely_shelf::Icone) -> Option<Texture> {
        if let Some(tex) = self.icones_tex.get(&id) {
            return Some(tex.clone());
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, icone.w, icone.h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut wr = enc.write_header().ok()?;
            wr.write_image_data(&icone.rgba[..]).ok()?;
        }
        let img = makepad_widgets::makepad_draw::image_cache::decode_image_from_data(&out).ok()?;
        let tex = img.into_new_texture(cx);
        self.icones_tex.insert(id, tex.clone());
        Some(tex)
    }

    /// Arrastar sobre a ilha (um `()` por arquivo que entra): abre a ilha direto no File shelf, se não há alerta preso.
    fn arrastar_sobre(&mut self, cx: &mut Cx) {
        let Some(rx) = self.arrastar_rx.as_ref() else { return };
        if rx.try_iter().count() == 0 {
            return;
        }
        let Some(f) = self.forma.as_mut() else { return };
        if f.presa() {
            return;
        }
        // Guarda a vista de antes na primeira entrada do arrasto (as seguintes não sobrescrevem).
        if self.vista_antes_arrastar.is_none() {
            self.vista_antes_arrastar = Some(f.vista());
        }
        f.set_vista(Vista::Upload);
        if let Some(a) = f.abrir() {
            self.nucleo(cx, a);
        }
        cx.new_next_frame();
    }

    /// O arrasto saiu da zona sem soltar: volta à vista de antes, se a ilha ainda está no File shelf.
    fn arrastar_saiu(&mut self, cx: &mut Cx) {
        let Some(rx) = self.arrastar_saiu_rx.as_ref() else { return };
        if rx.try_iter().count() == 0 {
            return;
        }
        let antes = self.vista_antes_arrastar.take();
        if let (Some(f), Some(v)) = (self.forma.as_mut(), antes)
            && f.vista() == Vista::Upload
        {
            f.set_vista(v);
            cx.new_next_frame();
        }
    }

    /// Quanto a lista estendida da prateleira pode rolar (0 = cabe toda nas duas linhas).
    fn rolagem_max_prateleira(&self) -> usize {
        let cap = ((AREA_LADRILHOS + GAP_LADRILHOS) / (LADO_LADRILHO + GAP_LADRILHOS)).floor() as usize;
        let pagina = LINHAS_VISIVEIS_PRATELEIRA * cap - 1;
        self.prateleira.itens.len().saturating_sub(pagina)
    }

    /// A roda sobre a prateleira estendida rola a lista (em vez de trocar de página) só se há o que rolar.
    fn prateleira_rola(&self) -> bool {
        self.prateleira_expandida && self.rolagem_max_prateleira() > 0
    }

    /// Rola a vista estendida da prateleira uma linha (7 arquivos) por giro, sem passar do fim.
    fn rolar_prateleira(&mut self, cx: &mut Cx, d: i64) {
        let cap = ((AREA_LADRILHOS + GAP_LADRILHOS) / (LADO_LADRILHO + GAP_LADRILHOS)).floor() as i64;
        let max = self.rolagem_max_prateleira() as i64;
        self.prateleira_rolagem = (self.prateleira_rolagem as i64 + d * cap).clamp(0, max) as usize;
        cx.new_next_frame(); // a mola dos pontos de página anda nos quadros seguintes
        self.redraw(cx);
    }

    /// Roda sobre o notch aberto: troca de página (um giro = uma página, 250 ms entre trocas).
    /// Não troca com alerta preso, fora da ilha, nem nas vistas sem páginas (Configurações, Tonto, Terminou).
    fn roda_de_pagina(&mut self, cx: &mut Cx, x: f32, y: f32, avancar: bool) {
        if self.ultima_pagina.is_some_and(|t| t.elapsed() < INTERVALO_PAGINA) {
            return;
        }
        let Some(f) = self.forma.as_ref() else { return };
        let r = f.retangulo();
        if f.modo() != Modo::Aberta || f.presa() || !dentro_de([r.x, r.y, r.w, r.h], x, y) {
            return;
        }
        let Some(v) = pagina_da_roda(f.vista(), avancar) else { return };
        if let Some(f) = self.forma.as_mut() {
            f.set_vista(v);
        }
        self.ultima_pagina = Some(std::time::Instant::now());
        cx.new_next_frame();
        self.redraw(cx);
    }

    /// Entrada depois de um sono: o relógio da forma anda até o instante do evento antes de a entrada mudar o modo.
    fn acordar_forma(&mut self, tempo_s: f64) {
        let agora = self.relogio.agora(tempo_s);
        if let Some(f) = self.forma.as_mut() {
            f.acordar(agora);
        }
    }

    /// Sai da digitação sem aplicar nada (Esc, clique fora, janela perdeu o foco): volta ao valor anterior.
    fn descartar_edicao(&mut self, cx: &mut Cx) {
        if self.edicao.take().is_some() {
            self.foco_armado = false;
            janela::foco_de_teclado(false);
            self.redraw(cx);
        }
    }

    /// Confirma o valor digitado: fora dos limites, vai ao limite mais próximo. O núcleo grava o config.
    fn confirmar_valor(&mut self, cx: &mut Cx, campo: Campo, buf: &str) {
        let Ok(v) = buf.parse::<u32>() else { return };
        let (lo, hi) = faixa_campo(campo);
        let nova = com_campo(self.estado.pomodoro.cfg, campo, v.clamp(lo, hi));
        self.pomo_pedir(cx, AcaoPomodoro::Configurar(nova));
    }

    /// Mudar o tempo, resetar ou pular mexem na etapa: com o timer rodando ou pausado no meio, pergunta antes no
    /// cartão. Parado no início, aplica direto. Valor igual ao atual não faz nada.
    fn pomo_pedir(&mut self, cx: &mut Cx, a: AcaoPomodoro) {
        match pomo_decidir(&self.estado.pomodoro, &a) {
            None => {}
            Some(true) => {
                self.pomo_pendente = Some(Acao::Pomodoro(a));
                self.redraw(cx);
            }
            Some(false) => self.nucleo(cx, Acao::Pomodoro(a)),
        }
    }

    /// Duração da fase atual ±1 min (roda sobre o tempo). O núcleo valida os limites e grava o config.
    fn ajustar_duracao(&mut self, cx: &mut Cx, d: i64) {
        let c = self.estado.pomodoro.cfg;
        let nova = match self.estado.pomodoro.fase {
            Fase::Foco => pomodoro::Config { foco_min: (c.foco_min as i64 + d).clamp(1, 180) as u32, ..c },
            Fase::Pausa => pomodoro::Config { pausa_min: (c.pausa_min as i64 + d).clamp(1, 60) as u32, ..c },
            Fase::PausaLonga => pomodoro::Config { pausa_longa_min: (c.pausa_longa_min as i64 + d).clamp(1, 120) as u32, ..c },
        };
        if self.pomo_pendente.is_none() {
            self.pomo_pedir(cx, AcaoPomodoro::Configurar(nova));
        }
    }

    /// Volume do app pela posição x na trilha `r`. O envio sai no máximo a cada 120 ms; o último valor sai ao soltar.
    fn volume_em(&mut self, cx: &mut Cx, x: f32, r: [f32; 4], forcar: bool) {
        let pct = (((x - r[0]) / r[2]).clamp(0.0, 1.0) * 100.0).round() as u8;
        let agora = std::time::Instant::now();
        // A barra segue o mouse na hora (valor local), sem esperar o Estado voltar do núcleo.
        self.vol_local = Some((pct, agora));
        self.vol_exibido = pct as f32;
        let pode = self.vol_envio.is_none_or(|t| agora.duration_since(t) >= std::time::Duration::from_millis(VOL_INTERVALO_MS));
        if pode || forcar {
            self.vol_envio = Some(agora);
            self.vol_pendente = None;
            self.nucleo(cx, Acao::Midia(ComandoMidia::Volume(pct)));
        } else {
            self.vol_pendente = Some(pct);
        }
        self.redraw(cx);
    }

    /// Chips e ajustes do Pomodoro: manda a `Configurar` ao núcleo (ele valida os limites). O prazo da fase em
    /// curso não muda. "Personalizado" só abre/fecha os ajustes na tela.
    fn pomo_ajuste(&mut self, cx: &mut Cx, g: Gesto) {
        let c = self.estado.pomodoro.cfg;
        let nova = match g {
            Gesto::PomoPreset(0) => pomodoro::Config { foco_min: 25, pausa_min: 5, pausa_longa_min: 15, ciclos: 4, auto: c.auto },
            Gesto::PomoPreset(_) => pomodoro::Config { foco_min: 50, pausa_min: 10, pausa_longa_min: 15, ciclos: 4, auto: c.auto },
            // "Avançar sozinho" não mexe no tempo: vai direto, sem confirmação.
            Gesto::PomoAuto => return self.nucleo(cx, Acao::Pomodoro(AcaoPomodoro::Configurar(pomodoro::Config { auto: !c.auto, ..c }))),
            Gesto::PomoPersonalizado => {
                self.pomo_personalizado = !self.pomo_personalizado;
                cx.new_next_frame();
                return;
            }
            Gesto::PomoAjuste(campo, d) => {
                let d = d as i64;
                match campo {
                    Campo::Foco => pomodoro::Config { foco_min: (c.foco_min as i64 + 5 * d).clamp(1, 180) as u32, ..c },
                    Campo::Pausa => pomodoro::Config { pausa_min: (c.pausa_min as i64 + d).clamp(1, 60) as u32, ..c },
                    Campo::Longa => pomodoro::Config { pausa_longa_min: (c.pausa_longa_min as i64 + 5 * d).clamp(1, 120) as u32, ..c },
                    Campo::Ciclos => pomodoro::Config { ciclos: (c.ciclos as i64 + d).clamp(2, 8) as u8, ..c },
                }
            }
            _ => return,
        };
        self.pomo_pedir(cx, AcaoPomodoro::Configurar(nova));
    }

    /// Duplo clique (ou Enter) num ladrilho: abre com o programa padrão (ShellExecuteW).
    fn abrir_item(&mut self, i: usize) {
        let Some(item) = self.prateleira.itens.get(i) else { return };
        if let Err(e) = eavely_shell::soltar::abrir(&item.caminho) {
            println!("abrir {}: {e}", item.nome);
        }
    }

    /// Arrasto de um ladrilho para fora (Explorer). Chamado só depois de 4 px de movimento com o botão apertado.
    fn arrastar_item(&mut self, i: usize) {
        let Some(item) = self.prateleira.itens.get(i).cloned() else { return };
        // Excluído: o original não existe mais para copiar; não arrasta.
        if item.excluido {
            return;
        }
        let h = HWND_ILHA.load(Ordering::Relaxed);
        if h != 0 {
            // Vai para o wndproc da casca (thread dona da janela): daqui o laço do OLE ficava preso. O Explorer copia; o original fica.
            eavely_shell::soltar::arrastar_fora(h, item.caminho.clone());
        } else {
            println!("arrastar {} (fake: sem janela da casca)", item.nome);
        }
    }

    /// Fim de fase do Pomodoro (o núcleo põe `pomodoro_aviso`): o Eavy comemora uma vez. Com a ilha aberta, o aviso
    /// é dispensado (a fase nova já aparece no cartão).
    fn aviso_pomodoro(&mut self, cx: &mut Cx) {
        let aviso = self.estado.pomodoro_aviso.is_some();
        if aviso && !self.pomo_aviso_antes {
            if let Some(eavy) = self.eavy.as_mut() {
                eavy.comemorar();
            }
            cx.new_next_frame();
        }
        self.pomo_aviso_antes = aviso;
        if aviso && self.forma.as_ref().is_some_and(|f| f.modo() == Modo::Aberta) {
            self.nucleo(cx, Acao::DispensarAvisos);
        }
    }

    /// Clique fora da ilha aberta: recolhe 400 ms depois. Com alerta preso (pedido/pergunta), a ilha fica (Coucou: pinned).
    fn cliques_fora(&mut self, cx: &mut Cx) {
        let Some(rx) = self.cliques_fora.as_ref() else { return };
        let clicou = rx.try_iter().count() > 0;
        let Some(f) = self.forma.as_ref() else { return };
        if clicou && f.modo() == Modo::Aberta && !f.presa() && self.fechar_fora_em.is_none() {
            self.fechar_fora_em = Some(std::time::Instant::now() + std::time::Duration::from_millis(400));
        }
        if self.fechar_fora_em.is_some_and(|t| std::time::Instant::now() >= t) {
            self.fechar_fora_em = None;
            if let Some(a) = self.forma.as_mut().and_then(|f| f.escape()) {
                self.nucleo(cx, a);
            }
            cx.new_next_frame();
        }
    }

    /// Bandeja: abre como o clique. Espera a casca sair do traço (senão o `abrir_do_traco` viria por cima).
    fn pedido_da_bandeja(&mut self, cx: &mut Cx) {
        if TRACO_ATIVO.load(Ordering::Relaxed) || self.pedido_forma.is_some() || !PEDIDO_ABRIR.swap(false, Ordering::Relaxed) {
            return;
        }
        // O clique na bandeja é um clique fora da ilha: não deixa ele fechar o que acabou de abrir.
        self.fechar_fora_em = None;
        let Some(f) = self.forma.as_mut() else { return };
        let acao = f.abrir();
        if PEDIDO_CONFIG.load(Ordering::Relaxed) && !f.presa() {
            f.set_vista(Vista::Configuracoes);
        }
        (self.foco, self.hover) = (None, None);
        if let Some(a) = acao {
            self.nucleo(cx, a);
        }
        self.redraw(cx);
        cx.new_next_frame();
    }

    /// Olhar pelo cursor fora da ilha, a 30 Hz. Lê o cursor e só pede quadro se a posição mudou;
    /// a animação do olho segue pelo próprio laço de quadros. Pausa com a ilha escondida (tela cheia) e no --quadro.
    fn olhar_pelo_cursor(&mut self, cx: &mut Cx) {
        if self.congelada || self.escondida || self.estado.tela_cheia {
            return;
        }
        let h = HWND_ILHA.load(Ordering::Relaxed);
        let Some((x, y)) = (h != 0).then(|| eavely_shell::cursor::posicao_na_janela(HWND(h as *mut _))).flatten() else { return };
        let (ox, oy) = self.origem;
        let pos = (x - ox, y - oy);
        let (Some(f), Some(eavy)) = (self.forma.as_mut(), self.eavy.as_mut()) else { return };
        // Saída pelo cursor: a janela não recebe MouseMove ao sair, então o recolher automático (15 s) nunca começaria.
        let dentro = f.mouse(pos.0, pos.1, self.mouse_dentro);
        if dentro != self.mouse_dentro {
            self.mouse_dentro = dentro;
            cx.new_next_frame();
        }
        if self.ultimo_cursor != Some(pos) {
            self.ultimo_cursor = Some(pos);
            eavy.mouse(pos.0, pos.1, f);
            cx.new_next_frame();
        }
    }

    /// Botão da aprovação (mouse, teclado ou Narrador). Respeita a trava de 600 ms (views.ts:566-569).
    fn decidir(&mut self, cx: &mut Cx, escolha: Escolha) {
        let pedido = self.estado.pendentes.first().map(|p| p.id.clone());
        let aberta = self.forma.as_ref().is_some_and(|f| f.modo() == Modo::Aberta && f.vista() == Vista::Aprovacao);
        if let (Some(id), true, true) = (pedido, aberta, self.trava.livre(self.agora)) {
            self.nucleo(cx, Acao::Decidir { id, escolha });
        }
    }

    fn entrada_viva(&mut self, cx: &mut Cx, e: Entrada) {
        let (ox, oy) = self.origem;
        // Digitação do stepper: clicar fora do próprio campo descarta o valor digitado (só o Enter aplica).
        if let (Entrada::Clique(x, y), Some((campo, _))) = (e, self.edicao.as_ref())
            && self.alvo_em(x, y) != Some(Gesto::EditarValor(*campo))
        {
            self.descartar_edicao(cx);
        }
        // Barra de progresso: o clique e o arrasto mudam a posição da faixa.
        if let Entrada::Clique(x, y) = e
            && let Some(r) = self.prog_rect
            && dentro_de([r[0], r[1] - 6.0, r[2], r[3] + 12.0], x, y)
        {
            self.prog_arrastando = true;
            let dur = self.prog_dur;
            return self.posicao_em(cx, x, r, dur);
        }
        if let Entrada::Mover(x, _) = e
            && self.prog_arrastando
            && let Some(r) = self.prog_rect
        {
            let dur = self.prog_dur;
            return self.posicao_em(cx, x, r, dur);
        }
        // Slider de volume do app: o clique ajusta e o arrasto (com o botão apertado) segue.
        if let Entrada::Clique(x, y) = e
            && let Some(r) = self.vol_rect
            && dentro_de(r, x, y)
        {
            self.vol_arrastando = true;
            return self.volume_em(cx, x, r, false);
        }
        if let Entrada::Mover(x, _) = e
            && self.vol_arrastando
            && let Some(r) = self.vol_rect
        {
            return self.volume_em(cx, x, r, false);
        }
        if let Entrada::Apertar(Gesto::MidiaMudo) = e {
            self.nucleo(cx, Acao::Midia(ComandoMidia::Mudo));
            return self.redraw(cx);
        }
        // Clique num botão do cartão vai para ele (caixas em coordenadas da janela).
        if let Entrada::Clique(x, y) = e
            && let Some(g) = self.alvo_em(x, y)
        {
            // Ladrilho: só guarda o aperto; o arrasto (4 px) e o duplo clique são decididos em handle_event.
            if let Gesto::Ladrilho(i) = g {
                self.pressione = Some((x, y, i));
                return;
            }
            if g == Gesto::Fechar {
                tracing::info!("ui: clique no ✕ do cabeçalho"); // diagnóstico do ✕ que não fecha
            }
            return self.entrada_viva(cx, Entrada::Apertar(g));
        }
        if let Entrada::Apertar(Gesto::Expandir) = e {
            self.prateleira_expandida = !self.prateleira_expandida;
            self.prateleira_rolagem = 0;
            self.foco = None;
            self.hover = None;
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(Gesto::LimparTudo) = e {
            if self.ponte.is_none() {
                println!("efeito: {:?}", Acao::Shelf(AcaoShelf::Limpar));
                self.prateleira.itens.clear();
            } else {
                self.nucleo(cx, Acao::Shelf(AcaoShelf::Limpar));
            }
            self.hover = None;
            self.redraw(cx);
            return;
        }
        if let Entrada::Mover(x, y) = e {
            let h = self.alvos.iter().position(|a| a.3.is_some_and(|g| g != Gesto::Ilha) && dentro_de(a.2, x, y));
            if h != self.hover {
                self.hover = h;
                self.redraw(cx);
            }
            // Foco de teclado armado com o mouse sobre o valor do stepper: a casca só ativa a
            // janela no clique se o foco já estava armado; armar no próprio clique deixava a digitação sem teclas.
            // Com o atalho global (foco_teclado) a ilha já tem o foco: não mexe.
            let sobre_valor = h.and_then(|i| self.alvos.get(i)).is_some_and(|a| matches!(a.3, Some(Gesto::EditarValor(_))));
            let armar = sobre_valor || self.edicao.is_some();
            if armar != self.foco_armado && !self.estado.foco_teclado {
                self.foco_armado = armar;
                janela::foco_de_teclado(armar);
            }
        }
        if let Entrada::Apertar(Gesto::Decidir(esc)) = e {
            return self.decidir(cx, esc);
        }
        if let Entrada::Apertar(g @ (Gesto::Opcao(_) | Gesto::Pronto | Gesto::PerguntaNoTerminal)) = e {
            if let Some(a) = gesto_pergunta(&self.estado, &mut self.progresso, g) {
                self.nucleo(cx, a);
            }
            self.redraw(cx); // marcadas e questão atual mudaram
            return;
        }
        if let Entrada::Apertar(g @ (Gesto::Tarefa(i) | Gesto::Aceitar(i))) = e {
            let (linhas, _) = tarefas::linhas(&self.lista);
            self.sel_tarefa = Some(i);
            if let Some(a) = linhas.get(i).and_then(|l| tarefas::acao(l, matches!(g, Gesto::Aceitar(_)))) {
                self.nucleo(cx, a);
            }
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(Gesto::Aba(i)) = e {
            let v = match i {
                0 => Some(Vista::Tarefas),
                2 => Some(Vista::Upload),
                3 => Some(Vista::Pomodoro),
                _ => None,
            };
            if let (Some(v), Some(f)) = (v, self.forma.as_mut()) {
                f.set_vista(v);
                cx.new_next_frame();
            }
            self.redraw(cx);
            return;
        }
        // Clique no valor de um stepper: abre a digitação e liga o foco de teclado da ilha.
        if let Entrada::Apertar(Gesto::EditarValor(campo)) = e {
            self.edicao = Some((campo, String::new()));
            if !self.foco_armado {
                self.foco_armado = true;
                janela::foco_de_teclado(true);
            }
            return self.redraw(cx);
        }
        // Engrenagem: abre as Configurações (a vista troca a altura com mola, como as outras abas).
        if let Entrada::Apertar(Gesto::JanelaConfig) = e {
            self.nucleo(cx, Acao::Sistema(AcaoSistema::AbrirConfig));
            return;
        }
        if let Entrada::Apertar(Gesto::AbrirConfig) = e {
            if let Some(f) = self.forma.as_mut() {
                f.set_vista(Vista::Configuracoes);
            }
            self.redraw(cx);
            cx.new_next_frame();
            return;
        }
        // Cartão de atualização: manda ao núcleo; menos o "Atualizar agora", a ilha dobra em seguida.
        let e = match e {
            Entrada::Apertar(Gesto::Versao(r)) => {
                let acao = match r {
                    Resposta::Sim => AcaoSistema::ChecarAtualizacoes(true),
                    Resposta::Nao => AcaoSistema::ChecarAtualizacoes(false),
                    Resposta::Agora => AcaoSistema::AtualizarAgora,
                    Resposta::Depois => AcaoSistema::AdiarAtualizacao,
                };
                self.nucleo(cx, Acao::Sistema(acao));
                if r == Resposta::Agora {
                    return self.redraw(cx);
                }
                Entrada::Esc
            }
            outra => outra,
        };
        // Configurações do sistema: o núcleo grava e devolve o estado (`Ajustes`), que a tela lê no quadro seguinte.
        if let Entrada::Apertar(g @ (Gesto::AbrirNoHover | Gesto::HudVolume | Gesto::HudBateria)) = e {
            let acao = match g {
                Gesto::AbrirNoHover => AcaoSistema::AbrirNoHover(!self.ajustes_hover),
                Gesto::HudVolume => AcaoSistema::HudVolume(!self.forma.as_ref().is_some_and(|f| f.hud_volume)),
                _ => AcaoSistema::HudBateria(!self.forma.as_ref().is_some_and(|f| f.hud_bateria)),
            };
            self.nucleo(cx, Acao::Sistema(acao));
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(g @ (Gesto::PomoPreset(_) | Gesto::PomoPersonalizado | Gesto::PomoAuto | Gesto::PomoAjuste(..))) = e {
            self.pomo_ajuste(cx, g);
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(g @ (Gesto::PomoParar | Gesto::PomoPular)) = e {
            self.pomo_pedir(cx, acao_pomodoro(g));
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(g @ (Gesto::PomoConfirmar | Gesto::PomoCancelar)) = e {
            if let Some(a) = self.pomo_pendente.take().filter(|_| g == Gesto::PomoConfirmar) {
                self.nucleo(cx, a);
            }
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(g @ Gesto::PomoPrincipal) = e {
            self.nucleo(cx, Acao::Pomodoro(acao_pomodoro(g)));
            self.redraw(cx);
            return;
        }
        // Teclado/Narrador (Enter): abre o arquivo. O arrasto com o mouse é `arrastar_item`.
        if let Entrada::Apertar(Gesto::Ladrilho(i)) = e {
            self.abrir_item(i);
            return;
        }
        if let Entrada::Apertar(Gesto::Remover(i)) = e {
            let Some(id) = self.prateleira.itens.get(i).map(|x| x.id) else { return };
            if self.ponte.is_none() {
                println!("efeito: {:?}", Acao::Shelf(AcaoShelf::Remover(id)));
                self.prateleira.itens.retain(|x| x.id != id);
            } else {
                self.nucleo(cx, Acao::Shelf(AcaoShelf::Remover(id)));
            }
            self.hover = None;
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(Gesto::Midia(c)) = e {
            if self.ponte.is_none()
                && let Some(m) = self.midia.as_mut()
            {
                // Fake: o que a mídia do Windows faria (o runtime republica a Midia de verdade).
                println!("efeito: {:?}", Acao::Midia(c));
                match c {
                    ComandoMidia::TocarPausar => m.tocando = !m.tocando,
                    ComandoMidia::Aleatorio => m.aleatorio = m.aleatorio.map(|v| !v),
                    _ => {}
                }
            } else {
                self.nucleo(cx, Acao::Midia(c));
            }
            self.redraw(cx);
            return;
        }
        if let Entrada::Apertar(Gesto::AbrirTerminal) = e {
            // Traz o terminal e fecha o cartão como o OK.
            if let Some(id) = self.estado.avisos.iter().rev().find(|a| a.tipo == TipoAviso::Terminou).map(|a| a.id.clone()) {
                self.nucleo(cx, Acao::AbrirTerminal { id });
            }
            return self.entrada_viva(cx, Entrada::Apertar(Gesto::TerminouOk));
        }
        if let Entrada::Apertar(Gesto::TerminouOk) = e {
            // OK = recolhe e dispensa o aviso (views.ts:739 actions.collapse; no Eavely o aviso sai da compacta também).
            self.nucleo(cx, Acao::DispensarAvisos);
            return self.entrada_viva(cx, Entrada::Esc);
        }
        let e = match e {
            Entrada::Mover(x, y) => Entrada::Mover(x - ox, y - oy),
            Entrada::Clique(x, y) => Entrada::Clique(x - ox, y - oy),
            outra => outra,
        };
        if let (Some(f), Some(eavy)) = (self.forma.as_mut(), self.eavy.as_mut()) {
            let acao = aplicar(e, f, eavy, &mut self.mouse_dentro);
            if let Some(a) = acao {
                self.nucleo(cx, a);
            }
            cx.new_next_frame();
            self.redraw(cx); // o Narrador relê nomes e estados
        }
    }

    /// Botão (não a ilha inteira) sob o ponto, em coordenadas da janela.
    fn alvo_em(&self, x: f32, y: f32) -> Option<Gesto> {
        self.alvos.iter().filter(|a| a.3.is_some_and(|g| g != Gesto::Ilha)).find(|a| dentro_de(a.2, x, y)).and_then(|a| a.3)
    }

    /// Teclado: Tab/Shift+Tab andam entre os alvos com gesto; Enter/Espaço apertam (sem foco, Enter abre a ilha);
    /// Esc dobra. A ilha não pega foco sozinha: o atalho global que a traz é da casca.
    fn tecla(&mut self, cx: &mut Cx, k: &KeyEvent) {
        // Digitação de um valor do Pomodoro: só dígitos; Enter confirma, Esc cancela (e não dobra a ilha).
        if let Some((campo, buf)) = self.edicao.clone() {
            match k.key_code {
                KeyCode::Escape => self.descartar_edicao(cx),
                KeyCode::ReturnKey => {
                    self.edicao = None;
                    self.foco_armado = false;
                    janela::foco_de_teclado(false);
                    self.confirmar_valor(cx, campo, &buf);
                }
                KeyCode::Backspace => {
                    let mut b = buf;
                    b.pop();
                    self.edicao = Some((campo, b));
                }
                other => {
                    if let (Some(d), true) = (digito(other), buf.len() < 3) {
                        let mut b = buf;
                        b.push(d);
                        self.edicao = Some((campo, b));
                    }
                }
            }
            return self.redraw(cx);
        }
        // Tarefas (§7.5): ↑/↓ movem a seleção, Espaço conclui, Enter aceita a proposta.
        let em_tarefas = self.forma.as_ref().is_some_and(|f| f.modo() == Modo::Aberta && f.vista() == Vista::Tarefas);
        if em_tarefas {
            let n = tarefas::linhas(&self.lista).0.len();
            match k.key_code {
                KeyCode::ArrowDown | KeyCode::ArrowUp => {
                    self.sel_tarefa = tarefas::mover(self.sel_tarefa, n, k.key_code == KeyCode::ArrowDown);
                    self.redraw(cx);
                    return;
                }
                KeyCode::Space | KeyCode::ReturnKey if self.sel_tarefa.is_some_and(|i| i < n) => {
                    let i = self.sel_tarefa.unwrap();
                    let g = if k.key_code == KeyCode::Space { Gesto::Tarefa(i) } else { Gesto::Aceitar(i) };
                    return self.entrada_viva(cx, Entrada::Apertar(g));
                }
                _ => {}
            }
        }
        let focaveis: Vec<usize> = self.alvos.iter().enumerate().filter(|(_, a)| a.3.is_some()).map(|(i, _)| i).collect();
        match k.key_code {
            KeyCode::Escape => {
                // Veio pelo atalho global: devolve o foco à janela de antes (o runtime faz) e dobra como sempre.
                if self.estado.foco_teclado {
                    self.nucleo(cx, Acao::SoltarFoco);
                    self.foco = None;
                }
                self.entrada_viva(cx, Entrada::Esc)
            }
            KeyCode::Tab if !focaveis.is_empty() => {
                let atual = self.foco.and_then(|f| focaveis.iter().position(|&i| i == f));
                let n = focaveis.len();
                let prox = match (atual, k.modifiers.shift) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(p), false) => (p + 1) % n,
                    (Some(p), true) => (p + n - 1) % n,
                };
                self.foco = Some(focaveis[prox]);
                self.redraw(cx);
            }
            KeyCode::ReturnKey | KeyCode::Space => {
                let g = self.foco.and_then(|f| self.alvos.get(f)).and_then(|a| a.3);
                match (g, k.key_code) {
                    (Some(g), _) => self.entrada_viva(cx, Entrada::Apertar(g)),
                    (None, KeyCode::ReturnKey) => self.entrada_viva(cx, Entrada::Apertar(Gesto::Ilha)),
                    _ => {}
                }
            }
            // Y = Permitir, N = Negar (desvio intencional por acessibilidade).
            KeyCode::KeyY => self.decidir(cx, Escolha::Permitir),
            KeyCode::KeyN => self.decidir(cx, Escolha::Negar),
            _ => {}
        }
    }
}

/// Faixa aceita na digitação de cada campo do Pomodoro (minutos; ciclos).
fn faixa_campo(c: Campo) -> (u32, u32) {
    match c {
        Campo::Foco => (1, 180),
        Campo::Pausa => (1, 60),
        Campo::Longa => (1, 120),
        Campo::Ciclos => (2, 8),
    }
}

/// Config com o campo trocado pelo valor `v` (os outros campos ficam como estão).
fn com_campo(c: pomodoro::Config, campo: Campo, v: u32) -> pomodoro::Config {
    match campo {
        Campo::Foco => pomodoro::Config { foco_min: v, ..c },
        Campo::Pausa => pomodoro::Config { pausa_min: v, ..c },
        Campo::Longa => pomodoro::Config { pausa_longa_min: v, ..c },
        Campo::Ciclos => pomodoro::Config { ciclos: v as u8, ..c },
    }
}

/// Dígito de uma tecla (0 a 9, teclado principal ou numérico).
fn digito(k: KeyCode) -> Option<char> {
    Some(match k {
        KeyCode::Key0 => '0',
        KeyCode::Key1 => '1',
        KeyCode::Key2 => '2',
        KeyCode::Key3 => '3',
        KeyCode::Key4 => '4',
        KeyCode::Key5 => '5',
        KeyCode::Key6 => '6',
        KeyCode::Key7 => '7',
        KeyCode::Key8 => '8',
        KeyCode::Key9 => '9',
        _ => return None,
    })
}

/// Texto do "Hoje" no cartão do Pomodoro: "Hoje: 1h 40m focado", ou "Hoje: 0m" sem foco concluído hoje.
fn texto_foco_hoje(idi: Idioma, ms: u64) -> String {
    let min = ms / 60_000;
    if min == 0 {
        return t(idi, "pomodoro.hoje_zero", &[]);
    }
    let (h, m) = (min / 60, min % 60);
    let dur = if h > 0 {
        t(idi, "pomodoro.dur_hm", &[("h", &h.to_string()), ("m", &m.to_string())])
    } else {
        t(idi, "pomodoro.dur_m", &[("m", &m.to_string())])
    };
    t(idi, "pomodoro.hoje", &[("t", &dur)])
}

/// Chave de texto do nome da fase do Pomodoro (foco, pausa, pausa longa).
/// Rótulo do botão principal do Pomodoro.
fn chave_principal(p: &pomodoro::Pomodoro) -> &'static str {
    match p.relogio {
        pomodoro::Relogio::Parado => "pomodoro.comecar",
        pomodoro::Relogio::Rodando { .. } => "pomodoro.pausar",
        pomodoro::Relogio::Pausado { .. } => "pomodoro.continuar",
    }
}
fn chave_fase(f: Fase) -> &'static str {
    match f {
        Fase::Foco => "pomodoro.foco",
        Fase::Pausa => "pomodoro.pausa",
        Fase::PausaLonga => "pomodoro.pausa_longa",
    }
}

/// Ação do Pomodoro que mexe na etapa: None = nada muda (config igual à atual); Some(true) = perguntar antes
/// (timer rodando ou pausado no meio); Some(false) = aplicar já (parado no início).
fn pomo_decidir(p: &pomodoro::Pomodoro, a: &AcaoPomodoro) -> Option<bool> {
    if let AcaoPomodoro::Configurar(c) = a
        && *c == p.cfg
    {
        return None;
    }
    Some(p.ativo())
}

#[cfg(test)]
mod testes_pomo_confirmar {
    use super::*;

    #[test]
    fn so_pergunta_com_valor_novo_e_timer_em_curso() {
        let mut p = pomodoro::Pomodoro::default();
        let outro = pomodoro::Config { foco_min: p.cfg.foco_min + 5, ..p.cfg };
        assert_eq!(pomo_decidir(&p, &AcaoPomodoro::Configurar(outro)), Some(false), "parado: aplica direto");
        p.relogio = pomodoro::Relogio::Rodando { fim: 60_000 };
        assert_eq!(pomo_decidir(&p, &AcaoPomodoro::Configurar(p.cfg)), None, "mesmo valor: nada");
        assert_eq!(pomo_decidir(&p, &AcaoPomodoro::Configurar(outro)), Some(true));
        assert_eq!(pomo_decidir(&p, &AcaoPomodoro::Pular), Some(true));
        p.relogio = pomodoro::Relogio::Pausado { resta: 1_000 };
        assert_eq!(pomo_decidir(&p, &AcaoPomodoro::Parar), Some(true), "pausado no meio também");
    }
}

fn acao_pomodoro(g: Gesto) -> AcaoPomodoro {
    match g {
        Gesto::PomoPrincipal => AcaoPomodoro::Principal,
        Gesto::PomoPular => AcaoPomodoro::Pular,
        _ => AcaoPomodoro::Parar,
    }
}

/// O que o runtime faria no banco (crates/tasks), para o modo fake.
fn aplicar_tarefa_fake(l: &mut Lista, a: Acao) {
    let tirar = |v: &mut Vec<Tarefa>, id: i64| v.iter().position(|t| t.id == id).map(|i| v.remove(i));
    match a {
        Acao::Tarefa(AcaoTarefa::Concluir(id)) => {
            tirar(&mut l.abertas, id);
        }
        Acao::Tarefa(AcaoTarefa::Aceitar(id)) => {
            if let Some(mut t) = tirar(&mut l.propostas, id) {
                t.estado = eavely_tasks::Estado::Aberta;
                l.abertas.push(t);
            }
        }
        Acao::Tarefa(AcaoTarefa::Recusar(id)) => {
            tirar(&mut l.propostas, id);
        }
        _ => {}
    }
}

/// Páginas da roda, na ordem das abas do cabeçalho (Início, Soltar, Pomodoro). Configurações fica fora (rola, não troca).
const PAGINAS_RODA: [Vista; 3] = [Vista::Tarefas, Vista::Upload, Vista::Pomodoro];
const INTERVALO_PAGINA: std::time::Duration = std::time::Duration::from_millis(250);

/// Página que um giro leva a partir de `atual`. Para nos extremos (não dá a volta). None: fica.
fn pagina_da_roda(atual: Vista, avancar: bool) -> Option<Vista> {
    let pos = PAGINAS_RODA.iter().position(|v| *v == atual)?;
    let prox = if avancar { pos + 1 } else { pos.checked_sub(1)? };
    PAGINAS_RODA.get(prox).copied()
}

/// Roda para BAIXO (Makepad: `scroll.y > 0`) avança: próxima página / mais itens. Para cima volta.
fn roda_avanca(scroll_y: f64) -> bool {
    scroll_y > 0.0
}

fn dentro_de([bx, by, bw, bh]: [f32; 4], x: f32, y: f32) -> bool {
    x >= bx && x <= bx + bw && y >= by && y <= by + bh
}

/// Fontes das telas.
#[derive(Clone, Copy)]
enum Fonte {
    Nome,
    Txt,
    Mono,
    Btn,
    Kbd,
    Tit,
    Sub,
    Link,
    /// .drop-title 500 13px (style.css:1654-1658)
    Soltar,
    /// .drop-tags span 400 11px (style.css:1669-1675)
    Etiqueta,
    /// Tempo do Pomodoro 600 22px (§7.6)
    Tempo,
    /// Tempos da mídia 400 9,5px (style.css:2867-2875)
    Mini,
}

/// Texto a desenhar depois das formas: (fonte, x, y, cor, alfa, texto).
type Texto = (Fonte, f32, f32, [f32; 3], f32, String);
/// Botão da linha de opções da pergunta: (rótulo, largura, primário, gesto, alfa).
type BotaoOpcao = (String, f32, bool, Gesto, f32);
pub(crate) fn hex(c: u32) -> [f32; 3] {
    [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
}
const INK: u32 = 0xf5f6f8; // --ink (style.css:15)
const INK_2: u32 = 0xf1f2f4; // --ink-2
const DIM: u32 = 0x9398a1; // --dim
const DIM_2: u32 = 0x8e939c; // --dim-2
const DIM_3: u32 = 0x6b7079; // --dim-3
const DIM_4: u32 = 0x5f646d; // --dim-4
const CARD: u32 = 0x141518; // --card

impl IlhaUi {
    fn fonte(&mut self, f: Fonte) -> &mut DrawText {
        match f {
            Fonte::Nome => &mut self.nome,
            Fonte::Txt => &mut self.txt,
            Fonte::Mono => &mut self.mono,
            Fonte::Btn => &mut self.btn,
            Fonte::Kbd => &mut self.kbd,
            Fonte::Tit => &mut self.tit,
            Fonte::Sub => &mut self.sub,
            Fonte::Link => &mut self.link,
            Fonte::Soltar => &mut self.soltar,
            Fonte::Etiqueta => &mut self.etiqueta,
            Fonte::Tempo => &mut self.tempo,
            Fonte::Mini => &mut self.mini,
        }
    }

    /// Corta com "…" para caber em `max` (`.one-line`, style.css:843-849).
    fn cortar(&mut self, cx: &mut Cx2d, f: Fonte, s: &str, max: f32) -> String {
        let t = self.fonte(f);
        if medir(cx, t, s).0 <= max {
            return s.to_string();
        }
        let mut c: String = s.to_string();
        while c.pop().is_some() {
            let r = format!("{}…", c.trim_end());
            if medir(cx, t, &r).0 <= max {
                return r;
            }
        }
        "…".to_string()
    }

    /// #header (views.ts:122-154, style.css:308-363): ícones --dim-2; o ✕ só sem pedido esperando.
    /// Aba ativa: fundo --tab-on, raio 11, 30 × 22 (style.css:317-343).
    fn cabecalho(&mut self, ix: f32, iy: f32, iw: f32, a: f32, fechar: bool, ativa: Option<usize>) {
        if a <= 0.001 {
            return;
        }
        if let Some(k) = ativa {
            self.dv.rounded_rect(ix + icones::x_aba(k) - 15.0, iy + 25.0 - 11.0, 30.0, 22.0, 11.0);
            preencher(&mut self.dv, solida(hex(0x1d1f23), a));
        }
        if a > 0.5 {
            let idi = self.idioma;
            for (k, chave) in [(0, "a11y.aba_inicio"), (2, "a11y.aba_soltar"), (3, "a11y.aba_pomodoro")] {
                let r = [ix + icones::x_aba(k) - 15.0, iy + 25.0 - 11.0, 30.0, 22.0];
                self.alvos.push((t(idi, chave, &[]), a11y_tree::Role::Button, r, Some(Gesto::Aba(k))));
            }
            // Engrenagem: 20 px centrados no desenho de 18 (o mesmo centro de `icones::x_engrenagem`).
            let xg = ix + icones::x_engrenagem(iw, fechar) - 10.0;
            self.alvos.push((t(idi, "a11y.configuracoes", &[]), a11y_tree::Role::Button, [xg, iy + 25.0 - 10.0, 20.0, 20.0], Some(Gesto::AbrirConfig)));
        }
        if fechar && a > 0.5 {
            let x = ix + icones::x_fechar(iw) - 8.5;
            self.alvos.push((t(self.idioma, "a11y.fechar", &[]), a11y_tree::Role::Button, [x, iy + 25.0 - 8.5, 17.0, 17.0], Some(Gesto::Fechar)));
        }
        for (p, w) in icones::cabecalho(iw, fechar) {
            poly(&mut self.dv, &p, ix, iy);
            match w {
                Some(w) => tracar(&mut self.dv, hex(DIM_2), a, w),
                None => preencher(&mut self.dv, solida(hex(DIM_2), a)),
            }
        }
    }

    /// .card + .wash (style.css:396-415): fundo --card, lavagem radial 280 px em 50% 130%, borda --hairline.
    /// Devolve a caixa (x, y, w, h).
    fn cartao(&mut self, ix: f32, iy: f32, iw: f32, ih: f32, wash: ([f32; 3], f32), a: f32) -> (f32, f32, f32, f32) {
        // #content: padding 8 10 10, cabeçalho de 34 (style.css:298-315)
        self.cartao_em((ix + 10.0, iy + 42.0, iw - 20.0, (ih - 52.0).max(0.0)), wash, a)
    }

    /// .card num retângulo qualquer (o overview tem dois).
    fn cartao_em(&mut self, (x, y, w, h): (f32, f32, f32, f32), wash: ([f32; 3], f32), a: f32) -> (f32, f32, f32, f32) {
        self.dv.rounded_rect(x, y, w, h, 20.0);
        preencher(&mut self.dv, solida(hex(CARD), a));
        let (wc, wa) = wash;
        self.dv.rounded_rect(x, y, w, h, 20.0);
        preencher(
            &mut self.dv,
            VectorPaint::radial_gradient(x + w / 2.0, y + h * 1.3, 280.0, 280.0, vec![parada(0.0, wc, wa * a), parada(0.7, wc, 0.0), parada(1.0, wc, 0.0)]),
        );
        self.dv.rounded_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 19.5);
        tracar(&mut self.dv, [1.0; 3], 0.035 * a, 1.0);
        (x, y, w, h)
    }

    /// .btn (style.css:431-445): padding 7 13, gap 7 até o .kbd (padding 0 4, borda 1).
    fn tamanho_botao(&mut self, cx: &mut Cx2d, rotulo: &str, tecla: Option<&str>) -> (f32, f32) {
        let (tw, th) = medir(cx, &self.btn, rotulo);
        let (kw, kh) = tecla.map_or((0.0, 0.0), |k| medir(cx, &self.kbd, k));
        let extra = if tecla.is_some() { 7.0 + kw + 10.0 } else { 0.0 };
        (13.0 + tw + extra + 13.0, 7.0 + th.max(kh) + 7.0)
    }

    /// .btn (style.css:431-474): fundo, selo do atalho e o alvo. Devolve a largura.
    #[allow(clippy::too_many_arguments)]
    fn botao(&mut self, cx: &mut Cx2d, x: f32, y: f32, rotulo: String, tecla: Option<&str>, primario: bool, gesto: Gesto, a: f32, textos: &mut Vec<Texto>) -> f32 {
        let (tw, th) = medir(cx, &self.btn, &rotulo);
        let (kw, kh) = tecla.map_or((0.0, 0.0), |k| medir(cx, &self.kbd, k));
        let (w, h) = self.tamanho_botao(cx, &rotulo, tecla);
        let i = self.alvos.len();
        let hover = self.hover == Some(i);
        let fundo = if primario { solida(hex(INK), a) } else { solida([1.0; 3], a * if hover { 0.15 } else { 0.09 }) };
        self.dv.rounded_rect(x, y, w, h, h / 2.0);
        preencher(&mut self.dv, fundo);
        let cor = if primario { hex(0x0b0c0e) } else { hex(INK_2) };
        textos.push((Fonte::Btn, x + 13.0, y + (h - th) / 2.0, cor, a, rotulo.clone()));
        if let Some(k) = tecla {
            // .kbd (style.css:461-474): raio 4, opacidade .55, borda preta no primário e branca no secundário
            let kx = x + 13.0 + tw + 7.0;
            let ky = y + (h - kh) / 2.0;
            // Caixa = borda 1 + padding 4 + texto + padding 4 + borda 1; o traço passa no meio da borda.
            self.dv.rounded_rect(kx + 0.5, ky + 0.5, kw + 9.0, kh - 1.0, 4.0);
            let borda = if primario { [0.0; 3] } else { [1.0; 3] };
            tracar(&mut self.dv, borda, 0.4 * 0.55 * a, 1.0);
            textos.push((Fonte::Kbd, kx + 5.0, ky, cor, 0.55 * a, k.to_string()));
        }
        self.alvos.push((rotulo, a11y_tree::Role::Button, [x, y, w, h], Some(gesto)));
        w
    }

    /// Vista de aprovação (views.ts:554-605).
    #[allow(clippy::too_many_arguments)]
    fn cartao_aprovacao(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let Some(p) = self.estado.pendentes.first() else { return };
        let ap = Aprovacao::de(p);
        let idi = self.idioma;
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, (hex(0xf5a524), 0.42), a); // amber (layout.ts:245-263)
        // .stack: padding 4 16 4 116, gap 5 (views.ts:114-118, 559)
        let x = cx0 + 116.0;
        let larg = cx0 + cw - 16.0 - x;
        let precisa = t(idi, "aprovacao.precisa", &[]);
        let codigo = ap.codigo.clone().unwrap_or_else(|| t(idi, "aprovacao.sem_comando", &[]));
        let (nw, h1) = medir(cx, &self.nome, &ap.nome);
        let (_, ph) = medir(cx, &self.mono, &codigo);
        let (_, hb) = medir(cx, &self.btn, &precisa);
        let (h2, h3) = (5.0 + ph + 5.0, 7.0 + hb + 7.0);
        let total = h1 + 5.0 + h2 + 5.0 + h3;
        let mut y = cy0 + 4.0 + ((ch - 8.0) - total) / 2.0;

        // .who-row (style.css:861-872): ponto 8 na cor do agente, nome 600 --ink, rótulo --dim-2, gap 7.
        // shortcut: cor do agente = --ink; cor por agente entra com a lista de sessões.
        self.dv.circle(x + 4.0, y + h1 / 2.0, 4.0);
        preencher(&mut self.dv, solida(hex(INK), a));
        textos.push((Fonte::Nome, x + 15.0, y, hex(INK), a, ap.nome.clone()));
        let lx = x + 15.0 + nw + 7.0;
        textos.push((Fonte::Txt, lx, y, hex(DIM_2), a, precisa.clone()));
        let mut nome_a11y = t(idi, "aprovacao.a11y_pedido", &[("agente", &ap.nome), ("pedido", &codigo)]);
        if ap.origem_incerta {
            // Aviso discreto de origem (original do Eavely), --dim-3 depois do rótulo.
            let nota = t(idi, "aprovacao.origem_incerta", &[]);
            let nx = lx + medir(cx, &self.txt, &precisa).0 + 7.0;
            let ate = cx0 + cw - 26.0 - 8.0; // antes do ⌃
            let nota_curta = self.cortar(cx, Fonte::Txt, &nota, (ate - nx).max(0.0));
            textos.push((Fonte::Txt, nx, y, hex(DIM_3), a, nota_curta));
            nome_a11y = format!("{nome_a11y}. {nota}");
        }
        y += h1 + 5.0;

        // .code (style.css:874-886): uma linha com "…", fundo branco .07, borda .06, raio 10, padding 5 10
        self.dv.rounded_rect(x, y, larg, h2, 10.0);
        preencher(&mut self.dv, solida([1.0; 3], 0.07 * a));
        self.dv.rounded_rect(x + 0.5, y + 0.5, larg - 1.0, h2 - 1.0, 9.5);
        tracar(&mut self.dv, [1.0; 3], 0.06 * a, 1.0);
        let codigo_curto = self.cortar(cx, Fonte::Mono, &codigo, larg - 20.0);
        textos.push((Fonte::Mono, x + 10.0, y + 5.0, hex(0xe8e9ec), a, codigo_curto));
        self.alvos.push((nome_a11y, a11y_tree::Role::StaticText, [x, y - h1 - 5.0, larg, h1 + 5.0 + h2], None));
        y += h2 + 5.0;

        // .actions (style.css:898-901): gap 8
        let mut bx = x;
        // `--sem-sempre`: só para o compare medir quanto o desvio intencional do "Sempre" pesa.
        for b in ap.botoes.iter().filter(|b| !(b.escolha == Escolha::Sempre && sem("sempre"))) {
            bx += self.botao(cx, bx, y, t(idi, b.chave, &[]), b.tecla, b.primario, Gesto::Decidir(b.escolha), a, textos) + 8.0;
        }

        self.dobrar(cx0, cy0, cw, a);
    }

    /// ⌃ do cartão (.fold, style.css:483-493,555-560): 16 × 16, topo 8, direita 10, chevronUp --dim-4.
    fn dobrar(&mut self, cx0: f32, cy0: f32, cw: f32, a: f32) {
        let (fx, fy) = (cx0 + cw - 26.0, cy0 + 8.0);
        let i = self.alvos.len();
        let fundo = if self.hover == Some(i) { 0.12 } else { 0.07 };
        self.dv.circle(fx + 8.0, fy + 8.0, 8.0);
        preencher(&mut self.dv, solida([1.0; 3], fundo * a));
        let s = 8.0 / 24.0;
        self.dv.move_to(fx + 4.0 + 5.5 * s, fy + 4.0 + 15.0 * s);
        self.dv.line_to(fx + 4.0 + 12.0 * s, fy + 4.0 + 8.5 * s);
        self.dv.line_to(fx + 4.0 + 18.5 * s, fy + 4.0 + 15.0 * s);
        tracar(&mut self.dv, hex(DIM_4), a, 0.8);
        self.alvos.push((t(self.idioma, "a11y.dobrar", &[]), a11y_tree::Role::Button, [fx, fy, 16.0, 16.0], Some(Gesto::Dobrar)));
    }

    /// Vista de pergunta (views.ts:607-704): lavagem cyan; quem → pergunta → opções.
    #[allow(clippy::too_many_arguments)]
    fn cartao_pergunta(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let Some((aviso, questoes)) = pergunta::da_vez(&self.estado) else { return };
        let (aviso, questoes) = (aviso.clone(), questoes.to_vec());
        self.progresso.ver(&aviso.id);
        let idi = self.idioma;
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, (hex(0x22d3ee), 0.38), a); // cyan (layout.ts:245-263)
        let (x, larg) = (cx0 + 116.0, cw - 116.0 - 16.0);
        let nome = aprovacao::nome_de(&aviso.agente, aviso.cwd.as_deref(), &aviso.origem);
        let tela = self.progresso.tela(&questoes);
        let rotulo = match &tela {
            Tela::TextoLivre { .. } => t(idi, "pergunta.texto_livre", &[]),
            Tela::Opcoes { indice, total, .. } if *total > 1 => {
                t(idi, "pergunta.perguntando_n", &[("i", &(indice + 1).to_string()), ("n", &total.to_string())])
            }
            Tela::Opcoes { .. } => t(idi, "pergunta.perguntando", &[]),
        };
        // shortcut: .title corta em 1 linha; o Coucou deixa 2 linhas (style.css:910-915).
        let titulo = match &tela {
            Tela::TextoLivre { texto } if !texto.is_empty() => texto.to_string(),
            Tela::TextoLivre { .. } => t(idi, "pergunta.sem_texto", &[]),
            Tela::Opcoes { questao, .. } => questao.texto.clone(),
        };
        let titulo = self.cortar(cx, Fonte::Tit, &titulo, larg);

        // Medidas para centrar a pilha (gap 5): quem, título e a linha de baixo (opções ou sub).
        let (nw, h1) = medir(cx, &self.nome, &nome);
        let (_, h2) = medir(cx, &self.tit, &titulo);
        let mut linhas: Vec<Vec<BotaoOpcao>> = vec![Vec::new()];
        let mut hb = 0.0f32;
        let sub = t(idi, "pergunta.no_seu_terminal", &[]);
        if let Tela::Opcoes { questao, .. } = &tela {
            let mut itens: Vec<(String, bool, Gesto, f32)> =
                questao.opcoes.iter().enumerate().map(|(i, o)| (o.clone(), self.progresso.marcada(o), Gesto::Opcao(i), a)).collect();
            if questao.multipla {
                let algum = questao.opcoes.iter().any(|o| self.progresso.marcada(o));
                itens.push((t(idi, "pergunta.ok", &[]), true, Gesto::Pronto, if algum { a } else { 0.4 * a })); // .off (style.css:917-919)
            }
            // .options: gap 6, quebra linha (style.css:904-908)
            let mut usado = 0.0;
            for (r, prim, g, al) in itens {
                let (w, h) = self.tamanho_botao(cx, &r, None);
                hb = h;
                if usado > 0.0 && usado + w > larg {
                    linhas.push(Vec::new());
                    usado = 0.0;
                }
                usado += w + 6.0;
                linhas.last_mut().unwrap().push((r, w, prim, g, al));
            }
        }
        let link = t(idi, "pergunta.no_terminal", &[]);
        let baixo = match &tela {
            Tela::TextoLivre { .. } => medir(cx, &self.sub, &sub).1,
            Tela::Opcoes { .. } => linhas.len() as f32 * (hb + 6.0) - 6.0,
        };
        let total = h1 + 5.0 + h2 + 5.0 + baixo;
        let mut y = cy0 + 4.0 + ((ch - 8.0) - total) / 2.0;

        self.dv.circle(x + 4.0, y + h1 / 2.0, 4.0);
        preencher(&mut self.dv, solida(hex(INK), a));
        textos.push((Fonte::Nome, x + 15.0, y, hex(INK), a, nome.clone()));
        textos.push((Fonte::Txt, x + 15.0 + nw + 7.0, y, hex(DIM_2), a, rotulo.clone()));
        y += h1 + 5.0;
        textos.push((Fonte::Tit, x, y, hex(INK), a, titulo.clone()));
        self.alvos.push((format!("{nome} {rotulo}: {titulo}"), a11y_tree::Role::StaticText, [x, y - h1 - 5.0, larg, h1 + 5.0 + h2], None));
        y += h2 + 5.0;

        match &tela {
            Tela::TextoLivre { .. } => textos.push((Fonte::Sub, x, y, hex(DIM), a, sub.clone())),
            Tela::Opcoes { .. } => {
                let n = linhas.len();
                for (k, linha) in linhas.into_iter().enumerate() {
                    let mut bx = x;
                    for (r, w, prim, g, al) in linha {
                        self.botao(cx, bx, y, r, None, prim, g, al, textos);
                        bx += w + 6.0;
                    }
                    // "Responder no terminal": link #8e939c no fim da última linha (views.ts:694-701)
                    if k + 1 == n {
                        let (lw, lh) = medir(cx, &self.link, &link);
                        let ly = y + (hb - lh) / 2.0;
                        textos.push((Fonte::Link, bx + 4.0, ly, hex(DIM_2), a, link.clone()));
                        self.alvos.push((link.clone(), a11y_tree::Role::Button, [bx + 4.0, ly, lw, lh], Some(Gesto::PerguntaNoTerminal)));
                    }
                    y += hb + 6.0;
                }
            }
        }
        self.dobrar(cx0, cy0, cw, a); // só com pergunta esperando (views.ts:640): toda pergunta prende
    }

    /// Vista terminou (views.ts:733-757): lavagem green, sem ⌃; quem → título → Abrir terminal / OK.
    #[allow(clippy::too_many_arguments)]
    fn cartao_terminou(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let Some(aviso) = self.estado.avisos.iter().rev().find(|a| a.tipo == TipoAviso::Terminou).cloned() else { return };
        let idi = self.idioma;
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, (hex(0x34d399), 0.5), a); // green (layout.ts:245-263)
        let (x, larg) = (cx0 + 116.0, cw - 116.0 - 16.0);
        let nome = aprovacao::nome_de(&aviso.agente, aviso.cwd.as_deref(), &aviso.origem);
        let rotulo = t(idi, if aviso.agente == CLAUDE_CODE { "terminou.claude" } else { "terminou.outro" }, &[]);
        let titulo = aviso.texto.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| t(idi, "terminou.sem_texto", &[]));
        let titulo = self.cortar(cx, Fonte::Tit, &titulo, larg); // .title.one-line
        let (abrir, ok) = (t(idi, "terminou.abrir", &[]), t(idi, "terminou.ok", &[]));
        let (nw, h1) = medir(cx, &self.nome, &nome);
        let (_, h2) = medir(cx, &self.tit, &titulo);
        let (_, hb) = self.tamanho_botao(cx, &abrir, None);
        let total = h1 + 5.0 + h2 + 5.0 + hb;
        let mut y = cy0 + 4.0 + ((ch - 8.0) - total) / 2.0;
        self.dv.circle(x + 4.0, y + h1 / 2.0, 4.0);
        preencher(&mut self.dv, solida(hex(INK), a));
        textos.push((Fonte::Nome, x + 15.0, y, hex(INK), a, nome.clone()));
        textos.push((Fonte::Txt, x + 15.0 + nw + 7.0, y, hex(DIM_2), a, rotulo.clone()));
        y += h1 + 5.0;
        textos.push((Fonte::Tit, x, y, hex(INK), a, titulo.clone()));
        self.alvos.push((format!("{nome} {rotulo}: {titulo}"), a11y_tree::Role::StaticText, [x, y - h1 - 5.0, larg, h1 + 5.0 + h2], None));
        y += h2 + 5.0;
        // "Abrir terminal" (primário) e "OK" (secundário), views.ts:736-740. O runtime traz a janela do terminal
        // (no Maestri, a do Maestri) para frente.
        let w = self.botao(cx, x, y, abrir, None, true, Gesto::AbrirTerminal, a, textos);
        self.botao(cx, x + w + 8.0, y, ok, None, false, Gesto::TerminouOk, a, textos);
    }

    /// Texto em no máximo duas linhas (`.update-line`); a segunda corta com reticências.
    fn duas_linhas(&mut self, cx: &mut Cx2d, s: &str, max: f32) -> Vec<String> {
        let mut primeira = String::new();
        let mut palavras = s.split_whitespace().peekable();
        while let Some(p) = palavras.peek() {
            let com = if primeira.is_empty() { p.to_string() } else { format!("{primeira} {p}") };
            if !primeira.is_empty() && medir(cx, &self.sub, &com).0 > max {
                break;
            }
            primeira = com;
            palavras.next();
        }
        let resto = palavras.collect::<Vec<_>>().join(" ");
        let mut v = vec![self.cortar(cx, Fonte::Sub, &primeira, max)];
        if !resto.is_empty() {
            v.push(self.cortar(cx, Fonte::Sub, &resto, max));
        }
        v
    }

    /// Cartão de atualização (views/update.ts do Coucou, `UpdateCardView`): lavagem verde, Eavy à esquerda.
    /// Sem "Novidades" nem "Baixar no GitHub": o repositório é privado, não há página para abrir.
    #[allow(clippy::too_many_arguments)]
    fn cartao_atualizacao(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let idi = self.idioma;
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, (hex(0x34d399), 0.5), a);
        let (x, larg) = (cx0 + 116.0, cw - 116.0 - 16.0);
        let at = self.atualizacao.clone();
        let tem = t(idi, "versao.voce_tem", &[("v", &at.versao)]);
        let mut barra = None;
        let (titulo, linha, botoes): (String, String, Vec<(&str, Resposta)>) = match (&at.nova, at.fase) {
            _ if perguntar(&at) => (t(idi, "versao.pergunta", &[]), t(idi, "versao.pergunta_linha", &[]), vec![("versao.sim", Resposta::Sim), ("versao.nao", Resposta::Nao)]),
            (Some(v), fase) => {
                let fora = t(idi, "versao.saiu", &[("v", v)]);
                match (fase, &at.erro) {
                    (FaseAtualizacao::Baixando(p), _) => {
                        barra = Some(p.min(100));
                        (fora, t(idi, "versao.baixando", &[("p", &p.to_string())]), vec![])
                    }
                    (FaseAtualizacao::Reiniciando, _) => (fora, t(idi, "versao.instalando", &[]), vec![]),
                    (_, Some(erro)) => (t(idi, "versao.falhou", &[]), erro.clone(), vec![("versao.ok", Resposta::Depois)]),
                    _ => {
                        // headerLine: a 1ª linha das notas e "Você tem X".
                        let destaque = at.notas.lines().map(str::trim).find(|l| !l.is_empty()).map_or_else(|| tem.clone(), |n| format!("{n} · {tem}"));
                        (fora, destaque, vec![("versao.agora", Resposta::Agora), ("versao.depois", Resposta::Depois)])
                    }
                }
            }
            _ => (t(idi, "versao.em_dia", &[]), tem, vec![]),
        };
        let titulo = self.cortar(cx, Fonte::Tit, &titulo, larg);
        let linhas = self.duas_linhas(cx, &linha, larg);
        let (_, h1) = medir(cx, &self.tit, &titulo);
        let (_, h2) = medir(cx, &self.sub, &linha);
        let hb = if botoes.is_empty() { 0.0 } else { self.tamanho_botao(cx, "Ag", None).1 + 5.0 };
        let total = h1 + 5.0 + h2 * linhas.len() as f32 + hb + if barra.is_some() { 9.0 } else { 0.0 };
        let mut y = cy0 + (ch - total) / 2.0;
        textos.push((Fonte::Tit, x, y, hex(INK), a, titulo));
        y += h1 + 5.0;
        for l in linhas {
            textos.push((Fonte::Sub, x, y, hex(DIM), a, l));
            y += h2;
        }
        if let Some(p) = barra {
            let w = larg.min(260.0);
            self.dv.rounded_rect(x, y + 5.0, w, 4.0, 2.0);
            preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
            self.dv.rounded_rect(x, y + 5.0, (w * p as f32 / 100.0).max(4.0), 4.0, 2.0);
            preencher(&mut self.dv, solida(hex(0x34d399), a));
        }
        let mut bx = x;
        for (k, (chave, r)) in botoes.into_iter().enumerate() {
            bx += self.botao(cx, bx, y + 5.0, t(idi, chave, &[]), None, k == 0, Gesto::Versao(r), a, textos) + 8.0;
        }
    }

    /// Vista de tarefas (ORIGINAL DO EAVELY): cartão sem lavagem; cabeçalho "Tarefas" + contagem,
    /// até 4 linhas (círculo 12 + texto), propostas com "Aceitar", "+N"; vazia = título e sub.
    #[allow(clippy::too_many_arguments)]
    fn cartao_tarefas(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        // Com mídia: dois cartões como o overview do Coucou (style.css:497-510): mídia 322 à esquerda, gap 10.
        if self.midia.is_some() {
            let (x, y, w, h) = (ix + 10.0, iy + 42.0, iw - 20.0, (ih - 52.0).max(0.0));
            // Música tocando: o player ocupa o cartão inteiro, sem o cartão de tarefas.
            if self.musica_inteira {
                return self.cartao_midia_inteira(cx, (x, y, w, h), a, textos);
            }
            self.cartao_midia(cx, (x, y, 322.0, h), a, textos);
            let r = self.cartao_em((x + 332.0, y, w - 332.0, h), ([0.0; 3], 0.0), a);
            return self.tarefas_em(cx, r, 14.0, a, textos);
        }
        let r = self.cartao(ix, iy, iw, ih, ([0.0; 3], 0.0), a);
        self.tarefas_em(cx, r, 116.0, a, textos);
    }

    /// Lista de tarefas dentro do cartão `(cx0, cy0, cw, ch)`, começando `esq` à direita da borda.
    fn tarefas_em(&mut self, cx: &mut Cx2d, (cx0, cy0, cw, ch): (f32, f32, f32, f32), esq: f32, a: f32, textos: &mut Vec<Texto>) {
        let idi = self.idioma;
        let (x, larg) = (cx0 + esq, cw - esq - 16.0);
        // Quantas linhas de 24 cabem (cabeçalho ~22 e o "+N" ~14): 4 no cartão de 148, 2 no de 108 (com mídia).
        let cabem = (((ch - 8.0 - 22.0 - 14.0) / 24.0).floor() as usize).clamp(1, tarefas::MAX_LINHAS);
        let (linhas, resto) = tarefas::linhas_ate(&self.lista, cabem);
        if linhas.is_empty() {
            // Vazia: como buildEmpty (views.ts:520-534)
            let (t1, t2) = (t(idi, "tarefas.vazia", &[]), t(idi, "tarefas.vazia_sub", &[]));
            let (_, h1) = medir(cx, &self.tit, &t1);
            let (_, h2) = medir(cx, &self.sub, &t2);
            let y = cy0 + (ch - (h1 + 5.0 + h2)) / 2.0;
            textos.push((Fonte::Tit, x, y, hex(INK), a, t1.clone()));
            textos.push((Fonte::Sub, x, y + h1 + 5.0, hex(DIM), a, t2.clone()));
            self.alvos.push((format!("{t1} {t2}"), a11y_tree::Role::StaticText, [x, y, larg, h1 + 5.0 + h2], None));
            return;
        }
        // Cabeçalho do cartão: ponto --indigo, "Tarefas" 600 12px, contagem 400 11px --dim-3 à direita.
        let titulo = t(idi, "tarefas.titulo", &[]);
        let total = self.lista.abertas.len() + self.lista.propostas.len();
        let contagem = total.to_string();
        let (_, h1) = medir(cx, &self.nome, &titulo);
        const LINHA: f32 = 24.0;
        let mais = (resto > 0).then(|| t(idi, "tarefas.mais", &[("n", &resto.to_string())]));
        let hm = mais.as_ref().map_or(0.0, |m| medir(cx, &self.link, m).1 + 2.0);
        let altura = h1 + 6.0 + LINHA * linhas.len() as f32 + hm;
        let mut y = cy0 + 4.0 + ((ch - 8.0) - altura) / 2.0;
        self.dv.circle(x + 4.0, y + h1 / 2.0, 4.0);
        preencher(&mut self.dv, solida(hex(0x6366f1), a)); // --indigo
        textos.push((Fonte::Nome, x + 15.0, y, hex(INK), a, titulo.clone()));
        let (cw_txt, _) = medir(cx, &self.link, &contagem);
        textos.push((Fonte::Link, x + larg - cw_txt, y + 1.0, hex(DIM_3), a, contagem.clone()));
        y += h1 + 6.0;

        for (k, l) in linhas.iter().enumerate() {
            let selecionada = self.sel_tarefa == Some(k);
            if selecionada {
                self.dv.rounded_rect(x - 6.0, y, larg + 12.0, LINHA, 8.0);
                preencher(&mut self.dv, solida([1.0; 3], 0.07 * a));
            }
            // Círculo 12, borda 1,5 --dim-3
            let (ccx, ccy) = (x + 6.0, y + LINHA / 2.0);
            self.dv.circle(ccx, ccy, 5.25);
            tracar(&mut self.dv, hex(DIM_3), a, 1.5);
            // Proposta: botão pequeno "Aceitar" à direita (padding 4 10, 11px)
            let mut fim = x + larg;
            if l.proposta {
                let r = t(idi, "tarefas.aceitar", &[]);
                let (bw, bh) = medir(cx, &self.link, &r);
                let (w, h) = (bw + 20.0, bh + 8.0);
                let bx = x + larg - w;
                let i = self.alvos.len();
                let fundo = if self.hover == Some(i) { 0.15 } else { 0.09 };
                self.dv.rounded_rect(bx, y + (LINHA - h) / 2.0, w, h, h / 2.0);
                preencher(&mut self.dv, solida([1.0; 3], fundo * a));
                textos.push((Fonte::Link, bx + 10.0, y + (LINHA - bh) / 2.0, hex(INK_2), a, r.clone()));
                self.alvos.push((format!("{r}: {}", l.texto), a11y_tree::Role::Button, [bx, y + (LINHA - h) / 2.0, w, h], Some(Gesto::Aceitar(k))));
                fim = bx - 8.0;
            }
            let texto = self.cortar(cx, Fonte::Txt, &l.texto, fim - (x + 20.0));
            let (_, th) = medir(cx, &self.txt, &texto);
            let cor = if l.proposta { hex(DIM) } else { hex(INK) };
            textos.push((Fonte::Txt, x + 20.0, y + (LINHA - th) / 2.0, cor, a, texto));
            let nome = if l.proposta { t(idi, "a11y.proposta", &[("texto", &l.texto)]) } else { t(idi, "a11y.tarefa", &[("texto", &l.texto)]) };
            // A linha da aberta é um botão (Espaço/clique conclui); a da proposta é texto (o botão é o "Aceitar").
            let gesto = (!l.proposta).then_some(Gesto::Tarefa(k));
            let papel = if l.proposta { a11y_tree::Role::StaticText } else { a11y_tree::Role::Button };
            self.alvos.push((nome, papel, [x - 6.0, y, fim - x + 6.0, LINHA], gesto));
            y += LINHA;
        }
        if let Some(m) = mais {
            textos.push((Fonte::Link, x + 20.0, y + 2.0, hex(DIM_3), a, m));
        }
    }

    /// Configurações (engrenagem): cartão como o da aba de tarefas (style.css: .card, raio 20, --card-flat).
    /// Linhas de 28: rótulo à esquerda; controle à direita (`−` valor `+`, ou um botão "ligado"/"desligado").
    /// Pomodoro (durações, ciclos, automático) manda ao núcleo, que grava o `config.json`; sistema manda `Acao::Sistema`.
    /// shortcut: o atalho do timer é mostrado (padrão do `config.json`), sem tela para trocá-lo ainda.
    #[allow(clippy::too_many_arguments)]
    fn cartao_configuracoes(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let idi = self.idioma;
        let (x0, y0, w0, h0) = (ix + 10.0, iy + 42.0, iw - 20.0, (ih - 52.0).max(0.0));
        self.dv.rounded_rect(x0, y0, w0, h0, 20.0);
        preencher(&mut self.dv, solida(hex(0x0e0f11), a)); // --card-flat
        // Ajustes rápidos; o resto mora na janela de Configurações. Coluna do Eavy à esquerda (116, como no Pomodoro).
        let (x, dir) = (x0 + 116.0, x0 + w0 - 16.0);
        let mut y = y0 + 8.0;
        let (vol, bat) = self.forma.as_ref().map_or((true, true), |f| (f.hud_volume, f.hud_bateria));
        for (chave, ligado, g) in [("cfg.hud_volume", vol, Gesto::HudVolume), ("cfg.hud_bateria", bat, Gesto::HudBateria), ("cfg.hover", self.ajustes_hover, Gesto::AbrirNoHover)] {
            let rotulo = t(idi, chave, &[]);
            self.linha_toggle(cx, x, dir, y, rotulo, ligado, g, a, textos);
            y += 27.0;
        }
        // Pomodoro rápido: o tempo que falta e o botão principal (Começar / Pausar / Continuar).
        let p = self.estado.pomodoro;
        let tempo = format!("{} {}", t(idi, "pomodoro.nome", &[]), pomodoro::mmss(p.restante(self.agora_nucleo())));
        textos.push((Fonte::Txt, x, y + 9.0, hex(INK_2), a, tempo));
        let principal = t(idi, chave_principal(&p), &[]);
        let bw = medir(cx, &self.btn, &principal).0 + 28.0;
        self.botao(cx, dir - bw, y + 2.0, principal, None, true, Gesto::PomoPrincipal, a, textos);
        y += 38.0;
        let todas = t(idi, "cfg.todas", &[]);
        self.botao(cx, x, y, todas, None, false, Gesto::JanelaConfig, a, textos);
    }

    /// Stepper profissional: uma pílula só `[ − │ valor │ + ]` (134 × 26), alinhada à direita em `x_dir`, com
    /// divisores finos e os alvos de − e + de 36 cada. Sem botões encostando.
    #[allow(clippy::too_many_arguments)]
    fn stepper(&mut self, cx: &mut Cx2d, x_dir: f32, y: f32, valor: String, campo: Campo, passo: i32, a: f32, textos: &mut Vec<Texto>) {
        const L: f32 = 134.0;
        const H: f32 = 24.0;
        const B: f32 = 36.0;
        let idi = self.idioma;
        let sx = x_dir - L;
        // Enquanto este campo é digitado, o valor vira o texto digitado com o cursor.
        let editando = self.edicao.as_ref().filter(|(c, _)| *c == campo).map(|(_, b)| b.clone());
        self.alvos.push((format!("{valor}: editar"), a11y_tree::Role::Button, [sx + B, y, L - 2.0 * B, H], Some(Gesto::EditarValor(campo))));
        self.dv.rounded_rect(sx, y, L, H, H / 2.0);
        preencher(&mut self.dv, solida([1.0; 3], 0.07 * a));
        for xd in [sx + B, sx + L - B] {
            self.dv.rounded_rect(xd - 0.5, y + 6.0, 1.0, H - 12.0, 0.5);
            preencher(&mut self.dv, solida([1.0; 3], 0.14 * a));
        }
        let (menos, mais) = (t(idi, "pomodoro.menos", &[]), t(idi, "pomodoro.mais", &[]));
        let (mw, mh) = medir(cx, &self.btn, &menos);
        textos.push((Fonte::Btn, sx + (B - mw) / 2.0, y + (H - mh) / 2.0, hex(INK_2), a, menos.clone()));
        let (pw, ph) = medir(cx, &self.btn, &mais);
        textos.push((Fonte::Btn, sx + L - B + (B - pw) / 2.0, y + (H - ph) / 2.0, hex(INK_2), a, mais.clone()));
        let mostrado = match editando {
            Some(b) => format!("{b}|"),
            None => valor,
        };
        let (vw, vh) = medir(cx, &self.link, &mostrado);
        textos.push((Fonte::Link, sx + B + (L - 2.0 * B - vw) / 2.0, y + (H - vh) / 2.0, hex(INK), a, mostrado));
        self.alvos.push((menos, a11y_tree::Role::Button, [sx, y, B, H], Some(Gesto::PomoAjuste(campo, -passo))));
        self.alvos.push((mais, a11y_tree::Role::Button, [sx + L - B, y, B, H], Some(Gesto::PomoAjuste(campo, passo))));
    }

    /// Linha de liga/desliga: rótulo e um botão à direita ("ligado" aceso, "desligado" apagado).
    #[allow(clippy::too_many_arguments)]
    fn linha_toggle(&mut self, _cx: &mut Cx2d, x: f32, dir: f32, y: f32, rotulo: String, ligado: bool, g: Gesto, a: f32, textos: &mut Vec<Texto>) {
        textos.push((Fonte::Txt, x, y + 4.0, hex(INK_2), a, rotulo.clone()));
        // Switch (iOS/Coucou): trilho 34 x 18 com a bolinha de 14; verde quando ligado. Alvo de 42 x 26, sem encostar nas linhas.
        let (sx, sy) = (dir - 34.0, y + 4.0);
        self.dv.rounded_rect(sx, sy, 34.0, 18.0, 9.0);
        preencher(&mut self.dv, if ligado { solida(hex(0x1db954), a) } else { solida([1.0; 3], 0.18 * a) });
        let kx = if ligado { sx + 34.0 - 9.0 } else { sx + 9.0 };
        self.dv.circle(kx, sy + 9.0, 7.0);
        preencher(&mut self.dv, solida([1.0; 3], a));
        self.alvos.push((rotulo, a11y_tree::Role::Button, [sx - 4.0, y, 42.0, 26.0], Some(g)));
    }

    /// Escala da largura de uma capa de `w` DIP agora e se ela já é a nova (sem giro: 1 e nova).
    fn giro_escala(&self, w: f32) -> (f32, bool) {
        match &self.giro {
            Some(g) => giro_capa(self.agora.saturating_sub(g.inicio), (2.0 / w).min(1.0)),
            None => (1.0, true),
        }
    }

    /// Textura da capa (PNG/JPEG da mídia do Windows), refeita só quando os bytes mudam. Devolve se há capa para desenhar.
    fn preparar_capa(&mut self, cx: &mut Cx2d, m: &Midia) -> bool {
        let chave = m.capa.as_ref().map(|c| c.as_ptr() as usize);
        if let Some(c) = &m.capa
            && self.capa_tex.as_ref().map(|t| t.0) != chave
        {
            self.capa_tex = makepad_widgets::makepad_draw::image_cache::decode_image_from_data(c)
                .ok()
                .map(|img| (chave.unwrap_or(0), img.into_new_texture(cx)));
        }
        m.capa.is_some() && self.capa_tex.is_some()
    }

    /// Pílula de mídia na ilha recolhida, ao lado do Eavy (Coucou: .pill.np-pill, style.css:775-804): capa 20,
    /// título 10px 600 (ticker quando é mais longo que a pílula), play/pause 20 à direita. Toque no play alterna.
    /// shortcut: sem o hover que mostra "próxima" e sem a cor do app na borda.
    /// HUD de volume na compacta: ícone 16 + trilho de 6. Mudo: ícone com X, cinza e barra vazia.
    /// O preenchimento vem de `Forma::nivel_hud` (150 ms até o volume); o ícone troca na hora.
    fn barra_volume(&mut self, cx: &mut Cx2d, [x, y, w, h]: [f32; 4], pct: u8, mudo: bool, a: f32) {
        let cheio = self.hud_desenhado.1;
        let (cor, ca) = if mudo { ([1.0; 3], 0.52) } else { (hex(0x7cc4ff), 1.0) };
        let icone = match pct {
            _ if mudo || pct == 0 => icones::SPEAKER_MUDO,
            1..50 => icones::SPEAKER_BAIXO,
            _ => icones::ICON_SPEAKER_LINE,
        };
        let cy = y + h / 2.0;
        self.dv2.begin();
        for p in icones::icone(icone, 16.0, x + 8.0, cy) {
            poly(&mut self.dv2, &p, 0.0, 0.0);
            tracar(&mut self.dv2, cor, ca * a, 1.6);
        }
        let (tx, tw) = (x + 26.0, w - 26.0);
        self.dv2.rounded_rect(tx, cy - 3.0, tw, 6.0, 3.0);
        preencher(&mut self.dv2, solida([1.0; 3], 0.14 * a));
        if cheio > 0.0 {
            self.dv2.rounded_rect(tx, cy - 3.0, (tw * cheio).max(6.0), 6.0, 3.0);
            preencher(&mut self.dv2, solida(cor, ca * a));
        }
        self.dv2.end(cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn pilula_midia(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let Some(m) = self.midia.clone() else { return };
        let (px, pw, ph) = (ix + 62.0, iw - 124.0, 28.0);
        let py = iy + (ih - ph) / 2.0;
        self.dv.rounded_rect(px, py, pw, ph, ph / 2.0);
        preencher(&mut self.dv, solida(hex(0x0e0f11), a)); // --card-flat
        self.dv.rounded_rect(px + 0.5, py + 0.5, pw - 1.0, ph - 1.0, ph / 2.0 - 0.5);
        tracar(&mut self.dv, [1.0; 3], 0.14 * a, 1.0);
        // Capa (ou a nota verde) com 4 px de respiro.
        let (cxp, cyp) = (px + 4.0, py + (ph - CAPA_PILULA) / 2.0);
        if self.preparar_capa(cx, &m) {
            self.capa_ret = Some([cxp, cyp, CAPA_PILULA, CAPA_PILULA]);
        } else {
            for p in icones::icone(icones::NOTA, 12.0, cxp + CAPA_PILULA / 2.0, cyp + CAPA_PILULA / 2.0) {
                poly(&mut self.dv, &p, 0.0, 0.0);
                preencher(&mut self.dv, solida(hex(0x1db954), a));
            }
        }
        // Título: se cabe, inteiro; se não, uma janela que anda um caractere a cada 250 ms, com 3 espaços entre as voltas.
        let maxw = pw - 30.0 - 30.0;
        let inteiro = medir(cx, &self.etiqueta, &m.titulo).0;
        let texto = if inteiro <= maxw {
            m.titulo.clone()
        } else {
            let chars: Vec<char> = m.titulo.chars().collect();
            let passo = if m.tocando { (self.agora / 250) as usize % (chars.len() + 3) } else { 0 };
            let volta: String = format!("{}   {}", m.titulo, m.titulo).chars().skip(passo).collect();
            self.cortar(cx, Fonte::Etiqueta, &volta, maxw)
        };
        let (_, th) = medir(cx, &self.etiqueta, &texto);
        textos.push((Fonte::Etiqueta, px + 30.0, py + (ph - th) / 2.0, hex(INK_2), a, texto));
        // Play/pause (20 redondo, --ink, ícone --card-flat), à direita.
        let (bx, by) = (px + pw - 24.0, py + ph / 2.0);
        self.dv.circle(bx, by, 10.0);
        preencher(&mut self.dv, solida(hex(INK), a));
        for p in icones::icone(if m.tocando { icones::PAUSE } else { icones::PLAY }, 10.0, bx, by) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            preencher(&mut self.dv, solida(hex(0x0e0f11), a));
        }
        let chave_play = if m.tocando { "a11y.pausar" } else { "a11y.tocar" };
        self.alvos.push((t(self.idioma, chave_play, &[]), a11y_tree::Role::Button, [bx - 10.0, by - 10.0, 20.0, 20.0], Some(Gesto::Midia(ComandoMidia::TocarPausar))));
    }

    /// Vista de música inteira: com música tocando, a ilha abre só no player, ocupando o cartão. Capa grande à
    /// esquerda (84 px); à direita, título, artista, barra de progresso e controles. O Eavy fica no cabeçalho.
    fn cartao_midia_inteira(&mut self, cx: &mut Cx2d, r: (f32, f32, f32, f32), a: f32, textos: &mut Vec<Texto>) {
        let Some(m) = self.midia.clone() else { return };
        let (cx0, cy0, cw, _) = self.cartao_em(r, ([0.0; 3], 0.0), a);
        let verde = hex(0x1db954);
        const CAPA: f32 = 84.0;
        let (x, y) = (cx0 + 12.0, cy0 + 12.0);
        // O fundo da capa gira junto com ela (troca de faixa).
        let s = self.giro_escala(CAPA).0;
        self.dv.rounded_rect(x + CAPA * (1.0 - s) / 2.0, y, CAPA * s, CAPA, (10.0f32).min(CAPA * s / 2.0));
        preencher(&mut self.dv, solida([1.0; 3], 0.06 * a));
        if self.preparar_capa(cx, &m) {
            self.capa_ret = Some([x, y, CAPA, CAPA]);
        } else {
            for p in icones::icone(icones::NOTA, 30.0, x + CAPA / 2.0, y + CAPA / 2.0) {
                poly(&mut self.dv, &p, 0.0, 0.0);
                preencher(&mut self.dv, solida(verde, 0.7 * a));
            }
        }
        // Texto à direita da capa: título (com ponto verde) e artista.
        let tx = x + CAPA + 16.0;
        let larg = cw - (tx - cx0) - 16.0;
        // Título e artista maiores: título em --tit, artista em --txt, aproveitando a largura da coluna.
        let titulo = self.cortar(cx, Fonte::Tit, &m.titulo, larg - 11.0);
        let artista = self.cortar(cx, Fonte::Txt, &m.artista, larg);
        let (_, h1) = medir(cx, &self.tit, &titulo);
        let (_, h2) = medir(cx, &self.txt, &artista);
        self.dv.circle(tx + 3.0, y + h1 / 2.0, 3.0);
        preencher(&mut self.dv, solida(verde, a));
        // Troca de faixa: título e artista passam do antigo ao novo em 300 ms (crossfade).
        let cruza = self.giro.as_ref().and_then(|g| {
            let ms = self.agora.saturating_sub(g.inicio);
            (ms < GIRO_TEXTO_MS).then(|| (ms as f32 / GIRO_TEXTO_MS as f32, g.texto.clone()))
        });
        let a_novo = cruza.as_ref().map_or(a, |(p, _)| a * p);
        if let Some((p, Some((t0, ar0)))) = cruza {
            let (t0, ar0) = (self.cortar(cx, Fonte::Tit, &t0, larg - 11.0), self.cortar(cx, Fonte::Txt, &ar0, larg));
            textos.push((Fonte::Tit, tx + 11.0, y, hex(INK), a * (1.0 - p), t0));
            textos.push((Fonte::Txt, tx, y + h1 + 2.0, hex(DIM_2), a * (1.0 - p), ar0));
        }
        textos.push((Fonte::Tit, tx + 11.0, y, hex(INK), a_novo, titulo.clone()));
        textos.push((Fonte::Txt, tx, y + h1 + 2.0, hex(DIM_2), a_novo, artista.clone()));
        self.alvos.push((t(self.idioma, "a11y.musica", &[("texto", &format!("{} · {}", m.titulo, m.artista))]), a11y_tree::Role::StaticText, [tx, y, larg, h1 + 2.0 + h2], None));
        // Barra de progresso com os tempos (decorrido à esquerda, restante à direita), como no cartão lateral.
        let py = y + 40.0;
        let andou = if m.tocando { self.agora.saturating_sub(self.midia_em) } else { 0 };
        let dur = m.duracao_ms.unwrap_or(0);
        let base = (m.posicao_ms.unwrap_or(0) + andou).min(if dur > 0 { dur } else { u64::MAX });
        // Logo depois de um ajuste (clique ou arrasto), a posição fica no ajuste até a mídia confirmar (1,5 s).
        let pos = match self.seek_em {
            Some((ms0, t0)) if self.agora.saturating_sub(t0) < 1500 => (ms0 + if m.tocando && !self.prog_arrastando { self.agora.saturating_sub(t0) } else { 0 }).min(if dur > 0 { dur } else { u64::MAX }),
            _ => base,
        };
        let ms = |v: u64| format!("{}:{:02}", v / 60_000, v / 1000 % 60);
        let (dec, res) = (ms(pos), format!("-{}", ms(dur.saturating_sub(pos))));
        let (dw, dh) = medir(cx, &self.mini, &dec);
        let (bx, bw) = (tx + 32.0, larg - 32.0 - 34.0);
        // Alvo da barra (faixa de 12 px de altura): clique e arrasto mandam `Posicao` ao núcleo.
        self.prog_rect = Some([bx, py - 1.0, bw, 12.0]);
        self.prog_dur = dur;
        // Tempos em --dim-2 (legíveis; --dim-3 ficava apagado sobre o fundo escuro).
        textos.push((Fonte::Mini, tx + 26.0 - dw, py + (10.0 - dh) / 2.0, hex(DIM_2), a, dec));
        textos.push((Fonte::Mini, bx + bw + 6.0, py + (10.0 - dh) / 2.0, hex(DIM_2), a, res));
        self.dv.rounded_rect(bx, py + 3.5, bw, 3.0, 1.5);
        preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
        if dur > 0 {
            let f = (pos as f32 / dur as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                self.dv.rounded_rect(bx, py + 3.5, bw * f, 3.0, 1.5);
                preencher(&mut self.dv, solida(hex(0xc5c8cd), a));
            }
        }
        // Bolinha (thumb) no fim do progresso: mostra que dá para mexer na posição (a prévia segue o arrasto).
        if dur > 0 {
            let f = (pos as f32 / dur as f32).clamp(0.0, 1.0);
            self.dv.circle(bx + bw * f, py + 5.0, 5.0);
            preencher(&mut self.dv, solida(hex(INK), a));
        }
        // Controles centrados na coluna que sobra depois da faixa de volume (os 116 à direita).
        self.controles_midia(cx, tx, larg - 116.0, y + 56.0, &m, a, textos);
        // Volume do app, à direita da linha de controles: mudo (32) + trilha de 80 com a bolinha. Sem volume
        // (sessão não casada), fica apagado e sem slider (`vol_rect` = None).
        let cy = y + 56.0 + 16.0;
        let xv = tx + larg - 116.0;
        let mudo = m.mudo == Some(true);
        for p in icones::icone(icones::ICON_SPEAKER_LINE, 16.0, xv + 16.0, cy) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            tracar(&mut self.dv, if mudo { hex(DIM_3) } else { hex(DIM_2) }, a * if m.volume_pct.is_some() { 1.0 } else { 0.4 }, 1.6);
        }
        // Mudo: um X sobre o alto-falante.
        if mudo {
            for p in icones::icone(icones::XMARK, 12.0, xv + 26.0, cy - 8.0) {
                poly(&mut self.dv, &p, 0.0, 0.0);
                preencher(&mut self.dv, solida(hex(DIM_2), a));
            }
        }
        let mudo_chave = if mudo { "a11y.desmudar" } else { "a11y.mudo" };
        self.alvos.push((t(self.idioma, mudo_chave, &[]), a11y_tree::Role::Button, [xv, cy - 16.0, 32.0, 32.0], Some(Gesto::MidiaMudo)));
        let (tx_trilha, lt) = (xv + 36.0, 80.0);
        self.dv.rounded_rect(tx_trilha, cy - 1.5, lt, 3.0, 1.5);
        preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
        match m.volume_pct {
            Some(pct) => {
                // Mexendo no slider (ou até a mídia confirmar, no máximo 1,5 s): o valor local, sem animar.
                // Fora disso, o nível exibido anda até o do app (suave; NextFrame pede quadros só enquanto não assenta).
                match volume_mostrado(self.vol_local.map(|(v, t)| (v, t.elapsed().as_millis() as u64)), self.vol_arrastando, pct) {
                    Some(v) => self.vol_exibido = v as f32,
                    None => {
                        self.vol_local = None;
                        self.vol_exibido += (pct as f32 - self.vol_exibido) * 0.3;
                    }
                }
                let f = lt * self.vol_exibido.clamp(0.0, 100.0) / 100.0;
                if f > 0.5 {
                    self.dv.rounded_rect(tx_trilha, cy - 1.5, f, 3.0, 1.5);
                    preencher(&mut self.dv, solida(if mudo { hex(DIM_3) } else { hex(0xc5c8cd) }, a));
                }
                self.dv.circle(tx_trilha + f, cy, 4.0);
                preencher(&mut self.dv, solida(hex(INK), a));
                self.vol_rect = Some([tx_trilha, cy - 8.0, lt, 16.0]);
            }
            None => self.vol_rect = None,
        }
    }

    /// Cartão de mídia (spotify.ts:256-308, style.css:2775-2997): padding 10 12 0 108;
    /// capa 36 + ponto verde + título + artista; tempos e barra; aleatório, anterior, play, próxima, repetir.
    /// shortcut: sem a imagem da capa (mostra a nota), sem volume (a mídia do Windows não dá) e sem o arrastar da barra.
    fn cartao_midia(&mut self, cx: &mut Cx2d, r: (f32, f32, f32, f32), a: f32, textos: &mut Vec<Texto>) {
        let Some(m) = self.midia.clone() else { return };
        let (cx0, cy0, cw, _) = self.cartao_em(r, ([0.0; 3], 0.0), a);
        let verde = hex(0x1db954); // SPOTIFY_GREEN (spotify.ts:10): a cor do app tocando
        let (x, larg) = (cx0 + 108.0, cw - 108.0 - 12.0);
        let mut y = cy0 + 10.0;
        // .np-art 36 × 36, raio 6, rgba(255,255,255,.06), borda interna .08; nota 16 verde 70 %
        self.dv.rounded_rect(x, y, COVER_MIDIA, COVER_MIDIA, 8.0);
        preencher(&mut self.dv, solida([1.0; 3], 0.06 * a));
        self.dv.rounded_rect(x + 0.5, y + 0.5, COVER_MIDIA - 1.0, COVER_MIDIA - 1.0, 7.5);
        tracar(&mut self.dv, [1.0; 3], 0.08 * a, 1.0);
        // A capa de verdade por cima; sem ela, a nota verde (spotify.ts:263-264).
        if self.preparar_capa(cx, &m) {
            self.capa_ret = Some([x, y, COVER_MIDIA, COVER_MIDIA]);
        } else {
            for p in icones::icone(icones::NOTA, 20.0, x + COVER_MIDIA / 2.0, y + COVER_MIDIA / 2.0) {
                poly(&mut self.dv, &p, 0.0, 0.0);
                preencher(&mut self.dv, solida(verde, 0.7 * a));
            }
        }
        // .np-text: título 600 12px --ink com ponto 6 verde (gap 5), artista 400 11px --dim-2, gap 2; padding-right 24
        let tx = x + COVER_MIDIA + 10.0;
        let maxw = larg - COVER_MIDIA - 10.0 - 24.0;
        let titulo = self.cortar(cx, Fonte::Nome, &m.titulo, maxw - 11.0);
        let artista = self.cortar(cx, Fonte::Link, &m.artista, maxw);
        let (_, h1) = medir(cx, &self.nome, &titulo);
        let (_, h2) = medir(cx, &self.etiqueta, &artista);
        let ty = y + (COVER_MIDIA - (h1 + 2.0 + h2)) / 2.0;
        self.dv.circle(tx + 3.0, ty + h1 / 2.0, 3.0);
        preencher(&mut self.dv, solida(verde, a));
        textos.push((Fonte::Nome, tx + 11.0, ty, hex(INK), a, titulo.clone()));
        textos.push((Fonte::Etiqueta, tx, ty + h1 + 2.0, hex(DIM_2), a, artista.clone()));
        self.alvos.push((t(self.idioma, "a11y.musica", &[("texto", &format!("{} · {}", m.titulo, m.artista))]), a11y_tree::Role::StaticText, [x, y, larg, COVER_MIDIA], None));
        y += COVER_MIDIA + 7.0;
        // .np-progress: tempos 9,5px --dim-3 (decorrido à direita em 26, restante à esquerda em 28), gap 6, barra 10
        // A posição chega só quando a mídia publica; entre publicações a barra anda com o relógio enquanto toca.
        let andou = if m.tocando { self.agora.saturating_sub(self.midia_em) } else { 0 };
        let dur = m.duracao_ms.unwrap_or(0);
        let pos = (m.posicao_ms.unwrap_or(0) + andou).min(if dur > 0 { dur } else { u64::MAX });
        let ms = |v: u64| format!("{}:{:02}", v / 60_000, v / 1000 % 60);
        let (dec, res) = (ms(pos), format!("-{}", ms(dur.saturating_sub(pos))));
        let (dw, dh) = medir(cx, &self.mini, &dec);
        textos.push((Fonte::Mini, x + 26.0 - dw, y + (10.0 - dh) / 2.0, hex(DIM_3), a, dec));
        let (bx, bw) = (x + 26.0 + 6.0, larg - 26.0 - 28.0 - 12.0);
        textos.push((Fonte::Mini, bx + bw + 6.0, y + (10.0 - dh) / 2.0, hex(DIM_3), a, res));
        self.dv.rounded_rect(bx, y + 3.5, bw, 3.0, 1.5);
        preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
        if dur > 0 {
            let f = (pos as f32 / dur as f32).clamp(0.0, 1.0);
            if f > 0.0 {
                self.dv.rounded_rect(bx, y + 3.5, bw * f, 3.0, 1.5);
                preencher(&mut self.dv, solida(hex(0xc5c8cd), a));
            }
        }
        y += 10.0 + 4.0;
        self.controles_midia(cx, x, larg, y, &m, a, textos);
    }

    /// Controles do player (`x`, `larg` e `y` do bloco): aleatório, anterior, play, próxima e repetir.
    #[allow(clippy::too_many_arguments)]
    fn controles_midia(&mut self, cx: &mut Cx2d, x: f32, larg: f32, y: f32, m: &Midia, a: f32, textos: &mut Vec<Texto>) {
        let verde = hex(0x1db954); // SPOTIFY_GREEN (spotify.ts:10)
        // Controles: alvo de 32 px, ícone 16, gap 6, centrados no cartão.
        // Estado aceso = verde Spotify (icone) com um ponto embaixo, como o Spotify; repetir tem 3 estados.
        const ALVO: f32 = 36.0;
        let cy = y + ALVO / 2.0;
        let mut bx = x + (larg - (5.0 * ALVO + 4.0 * 6.0)) / 2.0;
        let cinza = hex(0xc5c8cd);
        let repetir = m.repetir.unwrap_or(eavely_media::Repetir::Nao);
        let aleatorio_on = m.aleatorio == Some(true);
        self.controle_midia(cx, bx, cy, icones::ALEATORIO, Some(2.2), if aleatorio_on { verde } else { hex(DIM_2) }, aleatorio_on, None, Gesto::Midia(ComandoMidia::Aleatorio), "a11y.aleatorio", a, textos);
        bx += ALVO + 6.0;
        self.controle_midia(cx, bx, cy, icones::ANTERIOR, None, cinza, false, None, Gesto::Midia(ComandoMidia::Anterior), "a11y.anterior", a, textos);
        bx += ALVO + 6.0;
        // Play/pause: círculo de 32 --ink com o ícone --card-flat no centro.
        self.dv.circle(bx + ALVO / 2.0, cy, ALVO / 2.0);
        preencher(&mut self.dv, solida(hex(INK), a));
        for p in icones::icone(if m.tocando { icones::PAUSE } else { icones::PLAY }, 16.0, bx + ALVO / 2.0, cy) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            preencher(&mut self.dv, solida(hex(0x0e0f11), a));
        }
        let chave_play = if m.tocando { "a11y.pausar" } else { "a11y.tocar" };
        self.alvos.push((t(self.idioma, chave_play, &[]), a11y_tree::Role::Button, [bx, cy - ALVO / 2.0, ALVO, ALVO], Some(Gesto::Midia(ComandoMidia::TocarPausar))));
        bx += ALVO + 6.0;
        self.controle_midia(cx, bx, cy, icones::PROXIMA, None, cinza, false, None, Gesto::Midia(ComandoMidia::Proxima), "a11y.proxima", a, textos);
        bx += ALVO + 6.0;
        // Repetir: Nao (apagado), Lista (aceso) e Faixa (aceso com um "1" no meio do ícone).
        let (rep_on, um) = match repetir {
            eavely_media::Repetir::Nao => (false, false),
            eavely_media::Repetir::Lista => (true, false),
            eavely_media::Repetir::Faixa => (true, true),
        };
        self.controle_midia(cx, bx, cy, icones::REPETIR, Some(2.2), if rep_on { verde } else { hex(DIM_2) }, rep_on, um.then_some("1"), Gesto::Midia(ComandoMidia::Repetir), "a11y.repetir", a, textos);
    }

    /// Um controle do player: alvo de 32 px (clicável), ícone de 16 (traço `traco` ou preenchido) e, se `aceso`,
    /// um ponto verde embaixo. `miolo` é um texto pequeno no centro do ícone (o "1" do repetir de faixa).
    #[allow(clippy::too_many_arguments)]
    fn controle_midia(&mut self, cx: &mut Cx2d, bx: f32, cy: f32, d: &str, traco: Option<f32>, cor: [f32; 3], aceso: bool, miolo: Option<&str>, g: Gesto, chave: &str, a: f32, textos: &mut Vec<Texto>) {
        const ICONE: f32 = 20.0;
        let (ix0, iy0) = (bx + ICONE / 2.0 + 2.0, cy - 3.0); // centro do ícone (3 px acima do centro do alvo, para o ponto caber)
        for p in icones::icone(d, ICONE, ix0, iy0) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            match traco {
                Some(w) => tracar(&mut self.dv, cor, a, w * ICONE / 24.0),
                None => preencher(&mut self.dv, solida(cor, a)),
            }
        }
        if let Some(m) = miolo {
            let (_, h) = medir(cx, &self.mini, m);
            // Ao lado do ícone (o ícone de 16 termina em bx+24), não dentro dele.
            textos.push((Fonte::Mini, bx + 25.0, iy0 - h / 2.0, cor, a, m.to_string()));
        }
        if aceso {
            self.dv.circle(bx + 18.0, cy + 13.0, 2.0);
            preencher(&mut self.dv, solida(hex(0x1db954), a));
        }
        self.alvos.push((t(self.idioma, chave, &[]), a11y_tree::Role::Button, [bx, cy - 18.0, 36.0, 36.0], Some(g)));
    }

    /// Vista do Pomodoro (ORIGINAL DO EAVELY): lavagem red no foco e green na pausa;
    /// quem → tempo → barra → botões.
    #[allow(clippy::too_many_arguments)]
    fn cartao_pomodoro(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let (idi, p, agora) = (self.idioma, self.estado.pomodoro, self.agora_nucleo());
        let c = p.cfg;
        let foco = p.fase == Fase::Foco;
        let wash = if foco { (hex(0xf4505e), 0.55) } else { (hex(0x34d399), 0.5) }; // washRGBA red / green
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, wash, a);
        let (x, larg) = (cx0 + 116.0, cw - 116.0 - 16.0);
        let nome = t(idi, "pomodoro.nome", &[]);
        let fase = t(idi, chave_fase(p.fase), &[]);
        let cor_fase = if foco { hex(0xf4505e) } else { hex(0x34d399) };
        let (nw, h1) = medir(cx, &self.nome, &nome);
        // Cabeçalho: "Pomodoro" + fase à esquerda; à direita o texto "i de n" e uma bolinha por ciclo (cheia = feito ou atual).
        let y = cy0 + 12.0;
        let n = c.ciclos.max(1) as usize;
        let ciclo = t(idi, "pomodoro.ciclo", &[("i", &p.ciclo.to_string()), ("n", &n.to_string())]);
        let (cw_txt, _) = medir(cx, &self.link, &ciclo);
        let bolinhas = n as f32 * 10.0 - 4.0;
        // A fase é cortada com "…" para não passar do "i de n" e das bolinhas (que ficam à direita).
        let x_fase = x + 15.0 + nw + 7.0;
        let fase = self.cortar(cx, Fonte::Txt, &fase, (x + larg - cw_txt - bolinhas - 16.0 - x_fase).max(0.0));
        self.dv.circle(x + 4.0, y + h1 / 2.0, 4.0);
        preencher(&mut self.dv, solida(cor_fase, a));
        textos.push((Fonte::Nome, x + 15.0, y, hex(INK), a, nome.clone()));
        textos.push((Fonte::Txt, x_fase, y, hex(DIM_2), a, fase.clone()));
        let bx0 = x + larg - bolinhas;
        for k in 0..n {
            self.dv.circle(bx0 + k as f32 * 10.0 + 3.0, y + h1 / 2.0, 3.0);
            let cor = if k < p.ciclo as usize { solida(cor_fase, a) } else { solida([1.0; 3], 0.18 * a) };
            preencher(&mut self.dv, cor);
        }
        textos.push((Fonte::Link, bx0 - 8.0 - cw_txt, y + 1.0, hex(DIM_3), a, ciclo.clone()));
        // Meio: tempo, barra e botões; ou, em "Personalizado", os ajustes no lugar deles.
        let mut ym = cy0 + 12.0 + h1 + 5.0;
        // O timer parou sozinho (ou do núcleo) com a confirmação aberta: ela perde o sentido.
        if !p.ativo() {
            self.pomo_pendente = None;
        }
        let confirmando = self.pomo_pendente.is_some();
        if confirmando {
            // Confirmação no lugar do meio do cartão (sem janela nova): pergunta curta e os dois botões.
            let pular = matches!(self.pomo_pendente, Some(Acao::Pomodoro(AcaoPomodoro::Pular)));
            let (chave, botao) = if pular { ("pomodoro.confirmar_pular", "pomodoro.pular") } else { ("pomodoro.confirmar", "pomodoro.parar") };
            let pergunta = t(idi, chave, &[]);
            let (_, hp) = medir(cx, &self.txt, &pergunta);
            textos.push((Fonte::Txt, x, ym + 4.0, hex(INK), a, pergunta.clone()));
            self.alvos.push((pergunta, a11y_tree::Role::StaticText, [x, ym + 4.0, larg, hp], None));
            ym += 4.0 + hp + 10.0;
            let w0 = self.botao(cx, x, ym, t(idi, botao, &[]), None, true, Gesto::PomoConfirmar, a, textos);
            self.botao(cx, x + w0 + 8.0, ym, t(idi, "pomodoro.cancelar", &[]), None, false, Gesto::PomoCancelar, a, textos);
        } else if self.pomo_personalizado {
            let linhas = [
                (t(idi, "pomodoro.foco", &[]), t(idi, "pomodoro.minutos", &[("n", &c.foco_min.to_string())]), Campo::Foco, 5),
                (t(idi, "pomodoro.pausa", &[]), t(idi, "pomodoro.minutos", &[("n", &c.pausa_min.to_string())]), Campo::Pausa, 1),
                (t(idi, "pomodoro.pausa_longa", &[]), t(idi, "pomodoro.minutos", &[("n", &c.pausa_longa_min.to_string())]), Campo::Longa, 5),
                (t(idi, "pomodoro.ciclos_ate", &[]), c.ciclos.to_string(), Campo::Ciclos, 1),
            ];
            for (rotulo, valor, campo, passo) in linhas {
                textos.push((Fonte::Txt, x, ym + 4.0, hex(DIM_2), a, rotulo));
                self.stepper(cx, x + larg, ym, valor, campo, passo, a, textos);
                ym += 30.0; // passo fixo: as 4 linhas acabam bem acima dos chips
            }
        } else {
            let tempo = pomodoro::mmss(p.restante(agora));
            let (tw, ht) = medir(cx, &self.tempo, &tempo);
            // Tempo 600 22px --ink. Roda do mouse sobre ele: ±1 min na duração da fase (sem borda, como no Coucou).
            textos.push((Fonte::Tempo, x, ym, hex(INK), a, tempo.clone()));
            self.alvos.push((format!("{nome}, {fase}, {ciclo}: {tempo}"), a11y_tree::Role::StaticText, [x, ym, larg, ht], None));
            self.alvos.push((t(idi, "a11y.editar_tempo", &[]), a11y_tree::Role::Button, [x - 6.0, ym - 3.0, tw + 12.0, ht + 6.0], Some(Gesto::EditarTempo)));
            ym += ht + 12.0; // respiro entre o tempo e a barra
            // Barra: trilho 3 rgba(255,255,255,.12) raio 999; cheio --ink (foco) ou --green-2 (pausa)
            self.dv.rounded_rect(x, ym, larg, 3.0, 1.5);
            preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
            let cheio = larg * p.progresso(agora).clamp(0.0, 1.0);
            if cheio > 0.5 {
                self.dv.rounded_rect(x, ym, cheio, 3.0, 1.5);
                preencher(&mut self.dv, solida(if foco { hex(INK) } else { hex(0x34d399) }, a));
            }
            ym += 3.0 + 6.0;
            // Botões: principal (primário), Pular e Reiniciar (secundários; Reiniciar só com o relógio ativo)
            let principal = t(idi, chave_principal(&p), &[]);
            let w0 = self.botao(cx, x, ym, principal, None, true, Gesto::PomoPrincipal, a, textos);
            let w1 = self.botao(cx, x + w0 + 8.0, ym, t(idi, "pomodoro.pular", &[]), None, false, Gesto::PomoPular, a, textos);
            if p.ativo() {
                self.botao(cx, x + w0 + 8.0 + w1 + 8.0, ym, t(idi, "pomodoro.parar", &[]), None, false, Gesto::PomoParar, a, textos);
            }
        }
        // Chips (cápsulas do .btn, §7.6): no cartão normal sobem junto dos botões (sem vão); no Personalizado ficam no pé.
        let rotulos = [
            t(idi, "pomodoro.predef", &[("f", "25"), ("p", "5")]),
            t(idi, "pomodoro.predef", &[("f", "50"), ("p", "10")]),
            t(idi, "pomodoro.personalizado", &[]),
            t(idi, "pomodoro.auto", &[]),
        ];
        let (_, hb) = self.tamanho_botao(cx, &rotulos[0], None);
        // Chips no pé do cartão, como antes (o vazio do meio fica para as funções que vêm depois).
        let y_chips = cy0 + ch - 12.0 - hb;
        let ativos = [c.foco_min == 25 && c.pausa_min == 5, c.foco_min == 50 && c.pausa_min == 10, self.pomo_personalizado, c.auto];
        let gestos = [Gesto::PomoPreset(0), Gesto::PomoPreset(1), Gesto::PomoPersonalizado, Gesto::PomoAuto];
        let mut xc = x;
        for ((rotulo, ativo), g) in rotulos.into_iter().zip(ativos).zip(gestos) {
            let w = self.botao(cx, xc, y_chips, rotulo, None, ativo, g, a, textos);
            xc += w + 8.0;
        }
        // "Hoje: 1h 40m focado" no meio do cartão, centrado entre os botões e os chips (no Personalizado, os ajustes ficam ali).
        if !self.pomo_personalizado && !confirmando {
            let txt = texto_foco_hoje(idi, self.estado.pomodoro_foco_hoje_ms);
            let (tw, th) = medir(cx, &self.link, &txt);
            let meio = (ym + hb + y_chips) / 2.0;
            textos.push((Fonte::Link, x + (larg - tw) / 2.0, meio - th / 2.0, hex(DIM_2), a, txt));
        }
    }

    /// Prateleira vazia = zona de soltar do Coucou (upload.ts:31-53, style.css:1604-1675, refs telas/06):
    /// cartão --card-flat sem borda, moldura tracejada que anda e respira, título e etiquetas a partir de x 196.
    /// shortcut: o "arrastando por cima" (verde) e a prateleira com arquivos esperam o backend.
    #[allow(clippy::too_many_arguments)]
    fn cartao_soltar(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let idi = self.idioma;
        let (x, y, w, h) = (ix + 10.0, iy + 42.0, iw - 20.0, (ih - 52.0).max(0.0));
        self.dv.rounded_rect(x, y, w, h, 20.0);
        preencher(&mut self.dv, solida(hex(0x0e0f11), a)); // --card-flat
        // Com arquivos: moldura parada e a fileira de ladrilhos (§7.7, ORIGINAL DO EAVELY).
        let com_itens = !self.prateleira.itens.is_empty();
        // dash-march: −11 em 1,1 s linear; dash-breathe: .11 ↔ .15 em 7 s ease-in-out (style.css:1621,1634-1641).
        let reduzir = self.forma.as_ref().is_some_and(|f| f.reduzir_movimento) || com_itens;
        let s = if reduzir { 0.0 } else { self.agora as f32 / 1000.0 };
        let alfa = 0.11 + 0.04 * (0.5 - 0.5 * (s * std::f32::consts::TAU / 7.0).cos());
        for p in icones::moldura_tracejada(x, y, w, h, s / 1.1 * 11.0) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            tracar(&mut self.dv, [1.0; 3], alfa * a, 1.5);
        }
        if com_itens {
            return self.ladrilhos(cx, (x, y, w, h), a, textos);
        }
        // .drop-body: coluna centrada, gap 8, padding-left 196
        let titulo = t(idi, "soltar.titulo", &[]);
        let etiquetas: Vec<String> = ["soltar.pdf", "soltar.imagens", "soltar.codigo", "soltar.docs"].iter().map(|k| t(idi, k, &[])).collect();
        let (_, ht) = medir(cx, &self.btn, &titulo);
        let (_, he) = medir(cx, &self.link, &etiquetas[0]);
        let he = he + 6.0; // padding 3 8
        let bx = x + 196.0;
        let mut by = y + (h - (ht + 8.0 + he)) / 2.0;
        textos.push((Fonte::Soltar, bx, by, hex(0xd5d7db), a, titulo.clone()));
        by += ht + 8.0;
        let mut ex = bx;
        for e in &etiquetas {
            let (ew, eh) = medir(cx, &self.link, e);
            self.dv.rounded_rect(ex, by, ew + 16.0, he, he / 2.0);
            preencher(&mut self.dv, solida([1.0; 3], 0.07 * a));
            textos.push((Fonte::Etiqueta, ex + 8.0, by + (he - eh) / 2.0, hex(0xb9bdc4), a, e.clone()));
            ex += ew + 16.0 + 6.0;
        }
        self.alvos.push((format!("{titulo}: {}", etiquetas.join(", ")), a11y_tree::Role::StaticText, [bx, y, w - 196.0, h], None));
    }

    /// Prateleira com arquivos (ORIGINAL DO EAVELY): a partir de x 116, gap 8, até 5 ladrilhos
    /// 64 × 64 raio 12 `rgba(255,255,255,.07)`; tipo no meio, nome 10px --dim-2 embaixo; "+N"; ✕ 16 ao passar o mouse.
    /// shortcut: o tipo vem em texto (extensão ou "Pasta") no lugar do ícone de 22 px.
    fn ladrilhos(&mut self, cx: &mut Cx2d, (x, y, w, h): (f32, f32, f32, f32), a: f32, textos: &mut Vec<Texto>) {
        const LADO: f32 = LADO_LADRILHO;
        let itens = self.prateleira.itens.clone();
        let (_, hn) = medir(cx, &self.mini, "Ag");
        let (ini, mostrar, linhas) = ladrilhos_layout(itens.len(), self.prateleira_expandida, self.prateleira_rolagem);
        self.prateleira_rect = Some([x, y, w, h]); // a roda rola a prateleira só sobre o cartão
        let cap = ((AREA_LADRILHOS + GAP_LADRILHOS) / (LADO + GAP_LADRILHOS)).floor() as usize;
        let bloco = LADO + 4.0 + hn + (linhas as f32 - 1.0) * PASSO_LINHA;
        let topo0 = y + (h - bloco) / 2.0;
        // Lugar k: coluna k % cap a partir de x 116 da ilha (= 106 do cartão), linha k / cap.
        let lugar = |k: usize| (x + 106.0 + (k % cap) as f32 * (LADO + GAP_LADRILHOS), topo0 + (k / cap) as f32 * PASSO_LINHA);
        // Pontos de página: coluna entre o Eavy e a 1ª coluna, centrada na altura da grade. A página atual (valor da
        // mola) clareia e estica em pílula; o efeito passa de um ponto ao outro conforme a mola anda.
        let (paginas, atual) = paginas_prateleira(itens.len(), self.prateleira_expandida, self.prateleira_rolagem);
        if paginas > 1 {
            const D: f32 = 4.0;
            const ESTICA: f32 = 10.0;
            const GAP: f32 = 6.0;
            let v = self.pontos.valor;
            let peso = |k: usize| (1.0 - (k as f32 - v).abs()).clamp(0.0, 1.0);
            let alt: f32 = (0..paginas).map(|k| D + ESTICA * peso(k)).sum::<f32>() + GAP * (paginas - 1) as f32;
            let (px, mut py) = (x + 106.0 - 12.0 - D / 2.0, topo0 + bloco / 2.0 - alt / 2.0);
            for k in 0..paginas {
                let hk = D + ESTICA * peso(k);
                self.dv.rounded_rect(px, py, D, hk, D / 2.0);
                preencher(&mut self.dv, solida([1.0; 3], (0.22 + 0.68 * peso(k)) * a));
                py += hk + GAP;
            }
            let rotulo = t(self.idioma, "shelf.pagina", &[("i", &(atual + 1).to_string()), ("n", &paginas.to_string())]);
            self.alvos.push((rotulo, a11y_tree::Role::StaticText, [px - 4.0, topo0 + bloco / 2.0 - alt / 2.0, D + 8.0, alt], None));
        }
        // Lixeira "Limpar tudo": .icon-btn do Coucou (style.css:483, 16 px redondo, rgba(255,255,255,.07)), com o ícone
        // em --dim-4 (#5f646d, style.css:20). Recuada 8 px do topo e da direita do cartão, como o #content (style.css:302).
        let idi = self.idioma;
        let lixo = [x + w - 8.0 - 16.0, y + 8.0, 16.0, 16.0];
        self.alvos.push((t(idi, "shelf.limpar", &[]), a11y_tree::Role::Button, lixo, Some(Gesto::LimparTudo)));
        self.dv.circle(lixo[0] + 8.0, lixo[1] + 8.0, 8.0);
        preencher(&mut self.dv, solida([1.0; 3], 0.07 * a));
        for p in icones::icone(icones::LIXEIRA, 10.0, lixo[0] + 8.0, lixo[1] + 8.0) {
            poly(&mut self.dv, &p, 0.0, 0.0);
            tracar(&mut self.dv, hex(0xf4505e), a, 1.6); // --red (style.css:26): o vermelho de perigo do Coucou
        }
        for (k, item) in itens.iter().skip(ini).take(mostrar).enumerate() {
            let g = ini + k; // índice global do arquivo (os gestos o usam; `k` é o lugar na página)
            let tipo = if item.pasta {
                t(self.idioma, "shelf.pasta", &[])
            } else {
                std::path::Path::new(&item.nome).extension().map_or("…".into(), |e| e.to_string_lossy().to_uppercase())
            };
            let (lx, topo) = lugar(k);
            let i_x = self.alvos.len();
            // ✕ primeiro (o alvo de cima ganha no clique)
            let fechar = [lx + LADO - 18.0, topo + 2.0, 16.0, 16.0];
            let sobre = self.hover == Some(i_x) || self.hover == Some(i_x + 1);
            self.alvos.push((t(self.idioma, "shelf.remover", &[("nome", &item.nome)]), a11y_tree::Role::Button, fechar, Some(Gesto::Remover(g))));
            // Item excluído (o original sumiu): fundo mais leve, texto apagado, lixeira pequena no canto, sem arrastar.
            self.dv.rounded_rect(lx, topo, LADO, LADO, 12.0);
            preencher(&mut self.dv, solida([1.0; 3], if item.excluido { 0.03 } else { 0.07 } * a));
            if item.excluido {
                for p in icones::icone(icones::LIXEIRA, 9.0, lx + LADO - 9.0, topo + 9.0) {
                    poly(&mut self.dv, &p, 0.0, 0.0);
                    tracar(&mut self.dv, hex(0x5f646d), a, 1.4);
                }
            }
            // Com ícone real: o ícone de 32 px no centro do ladrilho; sem ele, o tipo em texto (genérico).
            let icone_ok = match self.prateleira.icones.get(&item.id).cloned() {
                Some(ic) => self.icone_textura(cx, item.id, &ic).is_some(),
                None => false,
            };
            if icone_ok {
                self.icones_ret.push(([lx + (LADO - 32.0) / 2.0, topo + 16.0, 32.0, 32.0], item.id));
            } else {
                let (tw, th) = medir(cx, &self.etiqueta, &tipo);
                textos.push((Fonte::Etiqueta, lx + (LADO - tw) / 2.0, topo + (LADO - th) / 2.0, hex(0xb9bdc4), a, tipo));
            }
            // Nome do arquivo mais legível: fonte de etiqueta e texto mais claro (contraste maior que --dim-2).
            let nome = self.cortar(cx, Fonte::Etiqueta, &item.nome, LADO);
            let (nw, _) = medir(cx, &self.etiqueta, &nome);
            let cor_nome = if item.excluido { hex(DIM_3) } else { hex(0xc5c8cd) };
            textos.push((Fonte::Etiqueta, lx + (LADO - nw) / 2.0, topo + LADO + 4.0, cor_nome, a, nome));
            if sobre {
                // ✕ como o ⌃ (style.css:483-493): 16 redondo, rgba(255,255,255,.07)
                self.dv.circle(fechar[0] + 8.0, fechar[1] + 8.0, 8.0);
                preencher(&mut self.dv, solida([1.0; 3], 0.12 * a));
                for p in icones::icone(icones::XMARK, 10.0, fechar[0] + 8.0, fechar[1] + 8.0) {
                    poly(&mut self.dv, &p, 0.0, 0.0);
                    preencher(&mut self.dv, solida(hex(DIM_2), a));
                }
            }
            self.alvos.push((item.nome.clone(), a11y_tree::Role::Button, [lx, topo, LADO, LADO], Some(Gesto::Ladrilho(g))));
        }
        // Lugar depois do último: "+N" (recolhida) ou "menos" (expandida), clicável. Shortcut: acima do teto de linhas o "+N" só mostra o resto.
        // Recolhida: o "+N" conta o que ficou de fora. Estendida: sem "+N" (a roda rola); o lugar é o "menos".
        let resto = if self.prateleira_expandida { 0 } else { itens.len() - mostrar };
        if resto > 0 || self.prateleira_expandida {
            let (lx, topo) = lugar(mostrar);
            let rotulo = if resto > 0 { t(idi, "tarefas.mais", &[("n", &resto.to_string())]) } else { t(idi, "shelf.menos", &[]) };
            let (tw, th) = medir(cx, &self.link, &rotulo);
            textos.push((Fonte::Link, lx + (LADO - tw) / 2.0, topo + (LADO - th) / 2.0, hex(DIM_3), a, rotulo.clone()));
            self.alvos.push((rotulo, a11y_tree::Role::Button, [lx, topo, LADO, LADO], Some(Gesto::Expandir)));
        }
        // Nome completo (com extensão) do arquivo sob o mouse, embaixo da fileira: texto apagado, só leitura, centralizado.
        let sob = self.hover.and_then(|i| self.alvos.get(i)).and_then(|a| match a.3 {
            Some(Gesto::Ladrilho(g)) => self.prateleira.itens.get(g).map(|it| (it.nome.clone(), it.excluido)),
            _ => None,
        });
        if let Some((nome, excluido)) = sob {
            // Excluído: o aviso no lugar do nome (o original não está mais no caminho do shelf).
            let nome = if excluido { t(idi, "shelf.excluido", &[]) } else { nome };
            let nome = self.cortar(cx, Fonte::Etiqueta, &nome, w - 40.0);
            let (nw, _) = medir(cx, &self.etiqueta, &nome);
            textos.push((Fonte::Etiqueta, x + (w - nw) / 2.0, y + h - 18.0, hex(0xc5c8cd), a, nome));
        }
        if let Some(erro) = &self.prateleira.erro {
            textos.push((Fonte::Mini, x + 106.0, y + h - 14.0, hex(0xff8d97), a, erro.clone())); // --red-text
        }
    }

    /// Vista tonto (views.ts:761-768): lavagem pink, título e sub; sem ⌃.
    #[allow(clippy::too_many_arguments)]
    fn cartao_tonto(&mut self, cx: &mut Cx2d, ix: f32, iy: f32, iw: f32, ih: f32, a: f32, textos: &mut Vec<Texto>) {
        let (cx0, cy0, cw, ch) = self.cartao(ix, iy, iw, ih, (hex(0xf472b6), 0.55), a);
        let (t1, t2) = (t(self.idioma, "tonto.titulo", &[]), t(self.idioma, "tonto.sub", &[]));
        // .stack padding 0 18 0 128, gap 5, centrado
        let (x, larg) = (cx0 + 128.0, cw - 146.0);
        let (_, h1) = medir(cx, &self.tit, &t1);
        let (_, h2) = medir(cx, &self.sub, &t2);
        let y = cy0 + (ch - (h1 + 5.0 + h2)) / 2.0;
        textos.push((Fonte::Tit, x, y, hex(INK), a, t1.clone()));
        textos.push((Fonte::Sub, x, y + h1 + 5.0, hex(DIM), a, t2.clone()));
        self.alvos.push((format!("{t1} {t2}"), a11y_tree::Role::StaticText, [x, y, larg, h1 + 5.0 + h2], None));
    }
}

/// Corta com "…" para caber em `max` (versão solta, para fontes fora do `Fonte`).
fn medida_cortada(cx: &mut Cx2d, t: &DrawText, s: &str, max: f32) -> String {
    if medir(cx, t, s).0 <= max {
        return s.to_string();
    }
    let mut c = s.to_string();
    while c.pop().is_some() {
        let r = format!("{}…", c.trim_end());
        if medir(cx, t, &r).0 <= max {
            return r;
        }
    }
    "…".into()
}

pub(crate) fn medir(cx: &mut Cx2d, t: &DrawText, s: &str) -> (f32, f32) {
    let l = t.layout(cx, 0.0, 0.0, None, false, Align::default(), s);
    (l.size_in_lpxs.width, l.size_in_lpxs.height.max(linha_css(t)))
}

/// Altura da caixa de linha do CSS (`line-height: normal` do Segoe UI Variable no WebView2 ≈ 1,30 × tamanho em px).
/// 1,30 medido comparando o tonto com a referência (1,27: 0,875; 1,30: 0,879; 1,33: 0,878; 1,36: 0,871).
fn linha_css(t: &DrawText) -> f32 {
    t.text_style.font_size * 96.0 / 72.0 * 1.30
}

/// Meia entrelinha do CSS: o texto fica no meio da caixa de linha, não no topo.
fn meia_entrelinha(cx: &mut Cx2d, t: &DrawText, s: &str) -> f32 {
    let l = t.layout(cx, 0.0, 0.0, None, false, Align::default(), s);
    ((linha_css(t) - l.size_in_lpxs.height) / 2.0).max(0.0)
}

impl Widget for IlhaUi {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        // Arrasto só depois de 4 px com o botão apertado num ladrilho.
        if let Event::MouseMove(e) = event
            && let Some((x0, y0, i)) = self.pressione
        {
            let (x, y) = (e.abs.x as f32, e.abs.y as f32);
            if (x - x0).hypot(y - y0) >= 4.0 {
                self.pressione = None;
                self.arrastar_item(i);
            }
        }
        if let Event::MouseUp(_) = event {
            self.pressione = None;
            // Soltou o slider: o último valor que a limitação de envio segurou sai agora.
            if self.vol_arrastando {
                self.vol_arrastando = false;
                if let Some(p) = self.vol_pendente.take() {
                    self.nucleo(cx, Acao::Midia(ComandoMidia::Volume(p)));
                }
            }
            // Soltou a barra (clique ou arrasto): um único `Posicao` com a posição final.
            if self.prog_arrastando || self.prog_pendente.is_some() {
                self.prog_arrastando = false;
                if let Some(ms) = self.prog_pendente.take() {
                    self.nucleo(cx, Acao::Midia(ComandoMidia::Posicao(ms)));
                }
            }
        }
        match event {
            Event::Startup => {
                cx.new_next_frame();
                // 30 Hz para o olhar seguir o cursor fora da ilha (sem quadro contínuo: ver `olhar_pelo_cursor`).
                self.olhar_timer = cx.start_interval(1.0 / 30.0);
                // Clique fora da ilha: a casca manda () (vigia.rs); a ilha recolhe em 400 ms (no tique de 30 Hz).
                let (tx, rx) = std::sync::mpsc::channel();
                eavely_shell::vigia::ouvir_cliques_fora(tx);
                self.cliques_fora = Some(rx);
                // Arrastar um arquivo sobre a ilha: a casca manda () por arquivo (vigia/soltar).
                let (tx2, rx2) = std::sync::mpsc::channel();
                eavely_shell::soltar::ouvir_arrastar_sobre(tx2);
                self.arrastar_rx = Some(rx2);
                let (tx3, rx3) = std::sync::mpsc::channel();
                eavely_shell::soltar::ouvir_arrastar_saiu(tx3);
                self.arrastar_saiu_rx = Some(rx3);
            }
            Event::Timer(te) if self.olhar_timer.is_event(event).is_some() => {
                // O tique roda com a UI sem quadros: o hover de fora (olhar_pelo_cursor → mouse_entrou) e o clique
                // fora (escape) também precisam do relógio da forma em dia (revisão do 323a012).
                if let Some(t) = te.time {
                    self.acordar_forma(t);
                }
                self.cliques_fora(cx);
                self.pedido_da_bandeja(cx);
                self.arrastar_sobre(cx);
                self.arrastar_saiu(cx);
                self.aviso_pomodoro(cx);
                self.olhar_pelo_cursor(cx);
            }
            Event::Signal if self.sinal.check_and_clear() => {
                cx.new_next_frame();
            }
            Event::Timer(_) if self.despertador.is_event(event).is_some() => {
                cx.new_next_frame();
            }
            // Roda do mouse sobre a vista estendida da prateleira: rola uma linha por giro.
            Event::Scroll(e) if !self.congelada && self.prateleira_rola() && self.prateleira_rect.is_some_and(|r| dentro_de(r, e.abs.x as f32, e.abs.y as f32)) => {
                let d = if roda_avanca(e.scroll.y) { 1 } else { -1 };
                self.rolar_prateleira(cx, d);
            }
            // Roda do mouse sobre o tempo do Pomodoro: ±1 min na duração da fase atual (edição livre vem com o teclado).
            Event::Scroll(e) if !self.congelada && self.hover.and_then(|i| self.alvos.get(i)).is_some_and(|a| a.3 == Some(Gesto::EditarTempo)) => {
                let d = if e.scroll.y < 0.0 { 1 } else { -1 };
                self.ajustar_duracao(cx, d);
            }
            // Roda sobre o notch aberto, fora das áreas com rolagem própria: troca de página. Giro lateral (y = 0) não conta.
            Event::Scroll(e) if !self.congelada && e.scroll.y != 0.0 => {
                self.roda_de_pagina(cx, e.abs.x as f32, e.abs.y as f32, roda_avanca(e.scroll.y));
            }
            Event::MouseMove(e) if !self.congelada => {
                self.acordar_forma(e.time);
                self.entrada_viva(cx, Entrada::Mover(e.abs.x as f32, e.abs.y as f32))
            }
            Event::MouseDown(e) if !self.congelada => {
                self.acordar_forma(e.time);
                let (x, y) = (e.abs.x as f32, e.abs.y as f32);
                // Duplo clique num ladrilho (mesmo ladrilho, até 500 ms): abre o arquivo ou a pasta, sem arrastar.
                let tile = match self.alvo_em(x, y) {
                    Some(Gesto::Ladrilho(i)) => Some(i),
                    _ => None,
                };
                let duplo = matches!((tile, self.ultimo_ladrilho), (Some(i), Some((t0, i0))) if i == i0 && e.time - t0 < 0.5);
                self.ultimo_ladrilho = tile.map(|i| (e.time, i));
                if let (true, Some(i)) = (duplo, tile) {
                    self.ultimo_ladrilho = None;
                    self.pressione = None;
                    self.abrir_item(i);
                } else {
                    self.entrada_viva(cx, Entrada::Clique(x, y));
                }
            }
            Event::KeyDown(k) if !self.congelada => {
                self.acordar_forma(k.time);
                self.tecla(cx, k)
            }
            // Clique fora da ilha (a janela perde o foco): descarta a digitação, como o Esc.
            Event::WindowLostFocus(_) => self.descartar_edicao(cx),
            Event::NextFrame(ne) => {
                // No --quadro/--lote o instante vem do alvo atual (o lote avança sem reiniciar o processo).
                let agora = if self.congelada { QUADRO_ALVO.load(Ordering::Relaxed) } else { self.relogio.agora(ne.time) };
                self.agora = agora;
                // Prazo do núcleo (relógio dele) → relógio da tela, para o sono.
                let desvio = self.agora_nucleo() as i64 - agora as i64;
                let (Some(f), Some(eavy)) = (self.forma.as_mut(), self.eavy.as_mut()) else { return };
                // Acordou de um sono: o relógio da forma chega a agora antes de qualquer mudança deste quadro.
                f.acordar(agora);
                // Pedido da casca (troca de plano, geometria::troca), já com o relógio em dia.
                match self.pedido_forma.take() {
                    Some(PedidoForma::AbrirDoTraco) => f.abrir_do_traco(),
                    Some(PedidoForma::Fechar) => f.fechar_para_trocar(),
                    Some(PedidoForma::Reabrir(m)) => f.reabrir(m),
                    Some(PedidoForma::TrocarMonitor) => f.trocar_de_monitor(),
                    None => {}
                }
                // Quanto a casca espera para recolher a ilha revelada: 4 s se foi aberta por clique, 1 s no resto.
                eavely_shell::vigia::atraso_recolher(if f.aberta_por_clique() { geometria::ATRASO_CLIQUE_MS } else { geometria::ATRASO_RECOLHER_MS });
                eavy.prateleira_cheia = !self.prateleira.itens.is_empty();
                // Mídia (island.ts:1388-1424): o overview com o cartão de mídia tem 160; o Eavy dança enquanto toca
                // (sempre na compacta; na aberta, só com o cartão da música) e fica verde chapado com o cartão.
                f.set_midia(self.midia.is_some());
                // "Reduzir movimento" (Configurações): vale para a ilha e para o Eavy (§5).
                f.reduzir_movimento = self.ajustes_reduzir;
                f.traco = TRACO_ATIVO.load(Ordering::Relaxed);
                // Abrir com o mouse por cima (500 ms, `HOVER_OPEN_MS`): o que está em Configurações (ligado de fábrica).
                f.abrir_no_hover = self.ajustes_hover;
                let (_, _, linhas) = ladrilhos_layout(self.prateleira.itens.len(), self.prateleira_expandida, self.prateleira_rolagem);
                f.set_linhas(linhas as u32);
                let tocando = self.midia.as_ref().is_some_and(|m| m.tocando);
                let cartao_musica = f.modo() == Modo::Aberta && f.vista() == Vista::Tarefas && self.midia.is_some();
                eavy.engine.dancando = tocando && (f.modo() == Modo::Compacta || cartao_musica);
                // Música tocando: o Eavy fica verde (o mesmo sombreado do Mochi) e vai ao cabeçalho na vista de música.
                // A vista de música inteira só vale se não há alerta preso (pergunta ou aprovação mostram o layout atual).
                // Vista de música: fica também com a música pausada (só pergunta ou aprovação a troca, e volta depois).
                // O Eavy fica verde sempre que houver mídia, tocando ou pausada, com pergunta ou não.
                self.musica_inteira = cartao_musica && !f.presa();
                eavy.musica_cheia = self.musica_inteira;
                // Verde só com a música tocando (pausada, branco). Pergunta ou aprovação têm prioridade (cor da tarefa).
                // Aberta: só na vista de início/música (Tarefas); Pomodoro e File shelf ficam na cor normal. Recolhida: sempre verde.
                eavy.engine.cor_corpo = (tocando && !f.presa() && (f.modo() != Modo::Aberta || f.vista() == Vista::Tarefas)).then(|| hex(0x1ed760));
                eavy.com_midia = self.midia.is_some();
                let mut mudou = self.leitura.mudou(&self.estado);
                if mudou {
                    f.ler(&self.estado);
                }
                let mut acoes = Vec::new();
                while self.roteiro.first().is_some_and(|(t, _)| *t <= agora) {
                    let (t, e) = self.roteiro.remove(0);
                    eavy.passo(t, f);
                    if let Entrada::Apertar(Gesto::Decidir(escolha)) = e {
                        // Roteiro: a trava conta da chegada do pedido no núcleo (o --quadro anda tudo num quadro só).
                        if let Some(p) = self.estado.pendentes.first().filter(|p| t >= p.chegou + aprovacao::TRAVA_MS) {
                            acoes.push(Acao::Decidir { id: p.id.clone(), escolha });
                        }
                        continue;
                    }
                    if let Entrada::Apertar(g @ (Gesto::Opcao(_) | Gesto::Pronto | Gesto::PerguntaNoTerminal)) = e {
                        acoes.extend(gesto_pergunta(&self.estado, &mut self.progresso, g));
                        continue;
                    }
                    if let Entrada::Apertar(g @ (Gesto::PomoPrincipal | Gesto::PomoPular | Gesto::PomoParar)) = e {
                        self.estado.passo(EntradaNucleo::Acao(Acao::Pomodoro(acao_pomodoro(g))), t);
                        continue;
                    }
                    if let Entrada::Apertar(g @ (Gesto::Tarefa(i) | Gesto::Aceitar(i))) = e {
                        // Roteiro (só fake): a lista local faz o papel do banco.
                        let (linhas, _) = tarefas::linhas(&self.lista);
                        if let Some(a) = linhas.get(i).and_then(|l| tarefas::acao(l, matches!(g, Gesto::Aceitar(_)))) {
                            println!("efeito: {a:?}");
                            aplicar_tarefa_fake(&mut self.lista, a);
                        }
                        continue;
                    }
                    acoes.extend(aplicar(e, f, eavy, &mut self.mouse_dentro));
                }
                if let Some((p, caixas)) = LIGACAO.get() {
                    // App de verdade: só lê. O roteiro é do --quadro, então `acoes` fica vazio aqui.
                    let e = p.estado();
                    if e.versao != self.estado.versao {
                        self.estado = (*e).clone();
                    }
                    let aj = caixas.ajustes.ler();
                    self.ajustes_reduzir = aj.reduzir_movimento;
                    self.ajustes_hover = aj.abrir_no_hover;
                    (f.hud_volume, f.hud_bateria) = (aj.hud_volume, aj.hud_bateria);
                    f.recolher_ms = aj.recolher_s as u64 * 1000;
                    if self.sem_relogio_parado == aj.relogio_parada {
                        self.sem_relogio_parado = !aj.relogio_parada;
                        mudou = true;
                    }
                    // Tela cheia / escondida: sem quadros nem animação; ao voltar, redesenha uma vez.
                    let escondida = matches!(caixas.plano.ler(), Some(Plano::Escondida | Plano::Destruida(_))) || self.estado.tela_cheia;
                    if escondida {
                        self.escondida = true;
                        return; // nada agenda o próximo quadro: só acorda com o sinal da ponte (plano novo)
                    }
                    if std::mem::take(&mut self.escondida) {
                        mudou = true;
                    }
                    if (aj.atualizacao != self.atualizacao) || (self.dev != (aj.canal == "dev")) {
                        (self.atualizacao, self.dev) = (aj.atualizacao.clone(), aj.canal == "dev");
                        f.oferecer(oferta(&self.atualizacao));
                        mudou = true;
                    }
                    let m = caixas.midia.ler().filter(|m| !m.titulo.is_empty());
                    if m != self.midia {
                        // Troca de faixa (título ou artista, não pause/play): giro da capa e crossfade do texto, só com a
                        // capa na tela (vista de música ou compacta tocando), sem reduzir movimento e sem repetir em 640 ms.
                        let faixa = |x: &Option<Midia>| x.as_ref().map(|x| (x.titulo.clone(), x.artista.clone()));
                        let capa_na_tela = self.musica_inteira || (f.modo() == Modo::Compacta && tocando);
                        let travado = self.giro.as_ref().is_some_and(|g| agora < g.inicio + GIRO_TRAVA_MS);
                        if self.midia.is_some() && faixa(&m) != faixa(&self.midia) && capa_na_tela && !f.reduzir_movimento && !travado {
                            self.giro = Some(Giro { inicio: agora, capa: self.capa_tex.as_ref().map(|t| t.1.clone()), texto: faixa(&self.midia) });
                        }
                        self.musica = m.as_ref().map(|m| (m.titulo.clone(), m.artista.clone()));
                        self.midia = m;
                        self.midia_em = agora;
                        mudou = true;
                    }
                    let l = caixas.tarefas.ler();
                    if l != self.lista {
                        self.lista = l;
                        mudou = true;
                    }
                    let s = caixas.shelf.ler();
                    if s != self.prateleira {
                        self.prateleira = s;
                        mudou = true;
                    }
                }
                for a in acoes {
                    for ef in self.estado.passo(EntradaNucleo::Acao(a), agora) {
                        println!("efeito: {ef:?}");
                    }
                }
                if self.ponte.is_none() && self.estado.proximo_prazo().is_some_and(|p| p <= agora) {
                    for ef in self.estado.passo(EntradaNucleo::Evento(Evento::Tick), agora) {
                        println!("efeito: {ef:?}");
                    }
                }
                if self.leitura.mudou(&self.estado) {
                    f.ler(&self.estado);
                    mudou = true;
                }
                // Atalho global de acessibilidade: na subida do foco_teclado, o anel vai para o 1º alvo.
                if self.estado.foco_teclado && !self.foco_teclado_antes {
                    self.focar_primeiro = true;
                    mudou = true;
                }
                self.foco_teclado_antes = self.estado.foco_teclado;
                // Trava de 600 ms: reinicia só com pedido novo; dobrar e reabrir não (views.ts:577-581).
                self.trava.ver(self.estado.pendentes.first().map(|p| p.id.as_str()), agora);
                let antes = f.retangulo();
                eavy.passo(agora, f);
                // Pontos de página da shelf: a mola curta leva a pílula até a página atual; reduzir movimento pula direto.
                let (paginas, atual) = paginas_prateleira(self.prateleira.itens.len(), self.prateleira_expandida, self.prateleira_rolagem);
                let dt = (agora.saturating_sub(self.pontos_t).min(50) as f32) / 1000.0;
                self.pontos_t = agora;
                if self.pontos.alvo != atual as f32 {
                    self.pontos.alvo = atual as f32;
                    self.pontos.sentido(true);
                }
                if f.reduzir_movimento || paginas <= 1 {
                    (self.pontos.valor, self.pontos.vel) = (self.pontos.alvo, 0.0);
                } else {
                    self.pontos.passo(dt);
                }
                let pontos_andando = !self.pontos.assentou();
                // Pomodoro (no núcleo): redesenha a cada segundo enquanto roda. O núcleo vence a fase e avisa.
                // e a barra da mídia anda a cada segundo enquanto toca com o cartão aberto.
                // Mídia tocando na recolhida: o ticker do título anda a cada 250 ms (só enquanto toca; parado dorme).
                let barra = cartao_musica && tocando;
                let ticker = tocando && f.modo() == Modo::Compacta && self.midia.is_some();
                // Barra de progresso suave na vista de música (10 Hz, só tocando); a volume e a troca de faixa
                // animam até assentar. Parado, nada disso pede quadro.
                // Giro da capa: quadro a quadro até reabrir; depois da trava, solta a capa velha.
                let girando = self.giro.as_ref().is_some_and(|g| agora < g.inicio + GIRO_FECHA_MS + GIRO_ABRE_MS);
                if self.giro.as_ref().is_some_and(|g| agora >= g.inicio + GIRO_TRAVA_MS) {
                    self.giro = None;
                }
                // HUD: o fim do prazo (1,5 s) é um prazo de despertar e pede um redesenho. Alerta preso tem
                // prioridade; HUD desligado nas Configurações não aparece.
                let nuc = (agora as i64 + desvio).max(0) as u64;
                let hud_fim = self.estado.hud.ultimo_aviso_ms.map(|u| u + eavely_core::HUD_MS).filter(|fim| *fim > nuc);
                let ligado = if f.hud_e_volume { f.hud_volume } else { f.hud_bateria };
                let hud_on = hud_fim.is_some() && ligado && !f.presa();
                let hud_mudou = hud_on != self.hud_on;
                self.hud_on = hud_on;
                let h = &self.estado.hud;
                let nivel = if h.mudo { 0.0 } else { h.volume_pct.unwrap_or(0).min(100) as f32 / 100.0 };
                f.hud_ir(hud_on, f.hud_e_volume, nivel);
                let hud_andou = self.hud_desenhado != (f.progresso_hud(), f.nivel_hud());
                let hud_prazo = hud_fim.map(|fim| (fim as i64 - desvio).max(0) as u64);
                let vol_anima = self.midia.as_ref().and_then(|m| m.volume_pct).is_some_and(|p| (self.vol_exibido - p as f32).abs() > 0.5);
                let suave = self.musica_inteira && tocando;
                // Barra do Pomodoro contínua: 30 Hz só com o cartão na tela e o timer rodando; pausado ou fora da vista, nada.
                let pomo_suave = f.modo() == Modo::Aberta && f.vista() == Vista::Pomodoro && self.estado.pomodoro.rodando();
                let passo = if pomo_suave { 33 } else if suave { 100 } else if ticker { 250 } else { 1000 };
                let segundo = (self.estado.pomodoro.prazo().is_some() || barra || ticker || suave || vol_anima).then(|| agora + passo - agora % passo);
                // A moldura da zona de soltar anda sem parar enquanto está na tela (style.css:1621).
                let moldura = f.modo() == Modo::Aberta && f.vista() == Vista::Upload && !f.reduzir_movimento;
                let animando = f.animando() || eavy.animando() || moldura || pontos_andando || girando;
                let trava = self.trava.prazo().filter(|p| *p > agora);
                let prazo = f.proximo_prazo().into_iter().chain([eavy.proximo_prazo()]).chain(trava).chain(hud_prazo).chain(self.estado.proximo_prazo().map(|p| (p as i64 - desvio).max(0) as u64)).chain(segundo);
                if mudou || animando || hud_mudou || hud_andou || f.retangulo() != antes || self.congelada || segundo.is_some() {
                    self.redraw(cx);
                }
                // Hora na tela: acorda quando o minuto vira.
                let com_hora = self.mostrar_relogio || !matches!(self.estilo, EstiloFechada::Vazia | EstiloFechada::Escondida);
                let minuto = (com_hora && self.hora_fixa.is_none()).then(|| agora + hora_local().1);
                if minuto.is_some() && mudou_minuto(&mut self.ultima_hora) {
                    self.redraw(cx);
                }
                match idle_for(animando || self.congelada, prazo.chain(minuto), agora) {
                    Sono::Quadro => {
                        let _ = cx.new_next_frame();
                    }
                    Sono::Ate(ms) => {
                        cx.stop_timer(self.despertador);
                        self.despertador = cx.start_timeout(ms as f64 / 1000.0);
                    }
                    Sono::Sempre => {}
                }
            }
            _ => {}
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        if !self.peso_ok && sem("pesos") {
            self.peso_ok = true;
        }
        if !self.peso_ok {
            // #island-closed: font-weight 600 (style.css:246). SegUIVar é variável: eixo wght.
            let wght = u32::from_be_bytes(*b"wght");
            self.fechado.text_style.font_family = self.fechado.text_style.font_family.with_axes(&[(wght, 600.0)]);
            // .who-row .n 600, .title 600, .btn 500 (style.css:839-841,869-872,431-445)
            self.nome.text_style.font_family = self.nome.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.tit.text_style.font_family = self.tit.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.btn.text_style.font_family = self.btn.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.link.text_style.font_family = self.link.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.soltar.text_style.font_family = self.soltar.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.tempo.text_style.font_family = self.tempo.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.peso_ok = true;
        }
        let rect = cx.walk_turtle(walk);
        let (ox, oy) = (rect.pos.x as f32, rect.pos.y as f32);
        self.origem = (ox, oy);
        // Traço no topo (app maximizado, .old layout.rs:17 e island.rs:509-513): mini notch preto opaco de 56 x 5,
        // cantos de baixo r 2,5 e flares côncavos de 4 px nas laterais de cima, centrado na janela. Sem ilha nem alvos.
        if TRACO_ATIVO.load(Ordering::Relaxed) {
            // A janela do traço tem 64 x 5 DIP (corpo de 56 + flares de 4 dos lados; região exata na casca): o corpo
            // começa em x = 4, sem depender do tamanho que o Makepad reporta no turtle.
            let x0 = ox + 4.0;
            self.dv.begin();
            ilha_path(&mut self.dv, x0, oy, 56.0, 5.0, 2.5);
            preencher(&mut self.dv, solida(hex(0x000000), 1.0));
            for (xe, lado) in [(x0, -1.0f32), (x0 + 56.0, 1.0)] {
                self.dv.move_to(xe + lado * 4.0, oy);
                self.dv.line_to(xe, oy);
                self.dv.line_to(xe, oy + 4.0);
                self.dv.bezier_to(xe, oy + 1.0, xe + lado * 2.0, oy, xe + lado * 4.0, oy);
                self.dv.close();
                preencher(&mut self.dv, solida(hex(0x000000), 1.0));
            }
            self.dv.end(cx);
            self.alvos.clear();
            return DrawStep::done();
        }
        if self.forma.is_none() {
            return DrawStep::done();
        }
        let agora = self.hora_fixa.unwrap_or_else(|| hora_local().0);

        // Linha da ilha fechada (closed.ts:59-90): mede, corta com "…" e dá a largura à forma.
        let musica = self.musica.as_ref().map(|(t, a)| (t.as_str(), a.as_str()));
        let linha = conteudo_fechada(self.estilo, agora, musica, self.idioma);
        let extras = match &linha {
            Some(c) if c.nota => medir(cx, &self.nota, NOTA).0 + 6.0, // ::before + gap 6 (style.css:243,274-279)
            _ => 0.0,
        };
        if let Some(c) = &linha
            && self.medida.as_ref().is_none_or(|m| m.0 != c.texto)
        {
            let max = 280.0 - 2.0 * 16.0 - extras;
            let mut cortado = c.texto.clone();
            let mut tw = medir(cx, &self.fechado, &cortado).0;
            while tw > max && cortado.pop().is_some() {
                tw = medir(cx, &self.fechado, &format!("{}…", cortado.trim_end())).0;
            }
            if cortado != c.texto {
                cortado = format!("{}…", cortado.trim_end());
            }
            self.medida = Some((c.texto.clone(), cortado, tw));
        }
        // Ilha parada: só o Eavy de fábrica e nada acontecendo. Mídia tocando, Pomodoro, aviso na compacta
        // ou pedido esperando têm prioridade (o HUD também, mas por opacidade, abaixo). O "terminou" discreto não conta: ele não escreve nada na ilha.
        let parada = self.estilo == EstiloFechada::Eavy
            && !self.mostrar_relogio
            && !self.sem_relogio_parado
            && !self.midia.as_ref().is_some_and(|m| m.tocando)
            && !self.estado.pomodoro.ativo()
            && self.estado.pomodoro_aviso.is_none()
            && !self.estado.avisos.iter().any(|a| matches!(a.tipo, TipoAviso::Tarefa { .. }))
            && !self.forma.as_ref().is_some_and(|f| f.presa());
        let largura = match (&linha, self.estilo) {
            (_, EstiloFechada::Escondida) => None,
            _ if parada => Some(LARGURA_PARADA),
            (Some(_), _) => Some(largura_fechada(self.medida.as_ref().map_or(0.0, |m| m.2), extras)),
            (None, _) => Some(largura_fechada(0.0, 0.0)),
        };
        let f = self.forma.as_mut().unwrap();
        // Mais um quadro quando muda: o Eavy lê o lugar novo no passo seguinte.
        if std::mem::replace(&mut f.parada, parada) != parada {
            cx.new_next_frame();
        }
        f.set_fechada(largura, self.medido);
        if !self.medido {
            self.medido = true;
        } else if f.animando() {
            cx.new_next_frame();
        }
        let (i, a_fechada, a_relogio) = (f.retangulo(), f.opacidade_texto_fechada(), f.opacidade_relogio());
        // HUD por cima da linha: o que estava sai (1ª metade) antes de ele entrar (2ª), e o contrário na volta.
        let progresso = f.progresso_hud();
        self.hud_desenhado = (progresso, f.nivel_hud());
        let (a_hud, a_base) = ((2.0 * progresso - 1.0).max(0.0), (1.0 - 2.0 * progresso).max(0.0));
        let (ix, iy) = (ox + i.x, oy + i.y);
        // Retângulo da ilha aberta em DIP da janela, para a vigia da casca; None = fechada.
        *RETANGULO_ILHA.lock().unwrap_or_else(|e| e.into_inner()) = (f.modo() == Modo::Aberta).then_some([ix, iy, ix + i.w, iy + i.h]);

        self.dv.begin();
        ilha_path(&mut self.dv, ix, iy, i.w, i.h, i.raio);
        self.dv.cur_gradient_row_v = -1.0;
        self.dv.set_paint(VectorPaint::solid(0.0, 0.0, 0.0, 1.0)); // #island: #000 (style.css:77)
        self.dv.fill();
        self.dv.path.clear();

        // Alvos do teclado e do Narrador. A ilha é um botão: abre; aberta, dobra.
        let estado = match f.modo() {
            Modo::Fechada => "a11y.fechada",
            Modo::Compacta => "a11y.compacta",
            Modo::Aberta => "a11y.aberta",
        };
        let idi = self.idioma;
        self.alvos.clear();
        self.vol_rect = None; // o slider de volume se põe de novo quando a vista de música desenha
        self.prog_rect = None; // idem a barra de progresso
        self.prateleira_rect = None; // e o cartão da prateleira, quando a vista de arquivos desenha
        let nome_ilha = format!("{}, {}", t(idi, "a11y.ilha", &[]), t(idi, estado, &[]));
        self.alvos.push((nome_ilha, a11y_tree::Role::Button, [ix, iy, i.w, i.h], Some(Gesto::Ilha)));
        if let (Some(c), true) = (&linha, a_fechada > 0.5) {
            let nome = if c.nota { t(idi, "a11y.musica", &[("texto", &c.texto)]) } else { c.texto.clone() };
            self.alvos.push((nome, a11y_tree::Role::StaticText, [ix, iy, i.w, i.h], None));
        }
        // Ilha aberta: cabeçalho, cartão da vista e seus alvos.
        let mut textos = Vec::new();
        if let Some(f) = self.forma.as_ref() {
            let (a_cab, a_cont, vista, presa) = (f.opacidade_cabecalho(), f.opacidade_conteudo(), f.vista(), f.presa());
            let ativa = match vista {
                Vista::Tarefas => Some(0),
                Vista::Upload => Some(2),
                Vista::Pomodoro => Some(3),
                _ => None,
            };
            if !sem("cabecalho") {
                self.cabecalho(ix, iy, i.w, a_cab, !presa, ativa);
                // Canal Dev: tag laranja ao lado da engrenagem.
                if self.dev && a_cab > 0.001 {
                    let (tw, th) = medir(cx, &self.link, "DEV");
                    let (x, y) = (ix + icones::x_engrenagem(i.w, !presa) - 10.0 - 8.0 - tw - 12.0, iy + 25.0 - 8.0);
                    self.dv.rounded_rect(x, y, tw + 12.0, 16.0, 8.0);
                    preencher(&mut self.dv, solida(hex(0xf97316), a_cab));
                    textos.push((Fonte::Link, x + 6.0, y + (16.0 - th) / 2.0, hex(0x0b0c0e), a_cab, "DEV".into()));
                }
            }
            if a_cont > 0.001 && !sem("cartao") {
                match vista {
                    Vista::Aprovacao => self.cartao_aprovacao(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Tonto => self.cartao_tonto(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Pergunta { .. } => self.cartao_pergunta(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Terminou => self.cartao_terminou(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Atualizacao => self.cartao_atualizacao(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Tarefas => self.cartao_tarefas(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Upload => self.cartao_soltar(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Pomodoro => self.cartao_pomodoro(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    Vista::Configuracoes => self.cartao_configuracoes(cx, ix, iy, i.w, i.h, a_cont, &mut textos),
                    _ => {}
                }
            }
        }
        // Atalho global: foco no 1º alvo do conteúdo (botão do cartão), senão na ilha. A ilha ainda pode estar
        // abrindo: tenta a cada desenho até o cartão ter alvos ou a animação acabar.
        if self.focar_primeiro {
            let conteudo = self.alvos.iter().position(|a| matches!(a.3, Some(g) if !matches!(g, Gesto::Ilha | Gesto::Aba(_) | Gesto::Fechar)));
            let assentou = !self.forma.as_ref().is_some_and(|f| f.animando());
            if conteudo.is_some() || assentou {
                self.foco = conteudo.or(Some(0));
                self.focar_primeiro = false;
            }
        }
        // Anel de foco: o Coucou não desenha um; precisa para o teclado. Azul próprio.
        let azul = [0x3b as f32 / 255.0, 0x9e as f32 / 255.0, 1.0];
        if let Some(k) = self.foco
            && let Some((_, _, [x, y, w, h], g)) = self.alvos.get(k)
            && *h > 2.0
        {
            if *g == Some(Gesto::Ilha) {
                ilha_path(&mut self.dv, x + 1.0, *y, w - 2.0, h - 1.0, (i.raio - 1.0).max(0.0));
            } else {
                self.dv.rounded_rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, (h + 4.0) / 2.0);
            }
            tracar(&mut self.dv, azul, 1.0, 2.0);
        }
        self.dv.end(cx);
        // Pílula de mídia na recolhida (Coucou: a pílula do np, ao lado do Eavy). Sem aviso de tarefa ou de fim de fase.
        // Antes da capa e dos textos: a pílula põe a capa em `capa_ret` e os textos em `textos`.
        // Só com a música tocando: pausada, a recolhida não mostra capa nem título.
        let pilula_midia_ativa = self.midia.as_ref().is_some_and(|m| m.tocando)
            && a_base > 0.001
            && a_relogio > 0.001
            && self.estado.pomodoro_aviso.is_none()
            && !self.estado.avisos.iter().any(|a| matches!(a.tipo, TipoAviso::Tarefa { .. }));
        if pilula_midia_ativa {
            self.pilula_midia(cx, ix, iy, i.w, i.h, a_relogio * a_base, &mut textos);
        }
        // Ícones reais da prateleira: um por ladrilho, desenhados como a capa (depois das formas).
        for (r, id) in std::mem::take(&mut self.icones_ret) {
            if let Some(tex) = self.icones_tex.get(&id).cloned() {
                self.capa.draw_vars.set_texture(0, &tex);
                self.capa.draw_abs(cx, Rect { pos: dvec2(r[0] as f64, r[1] as f64), size: dvec2(r[2] as f64, r[3] as f64) });
            }
        }
        if let Some([x, y, w, h]) = self.capa_ret.take() {
            // Giro da troca de faixa: largura encolhe até ~2 px com a capa velha e reabre com a nova.
            let (s, nova) = self.giro_escala(w);
            let tex = if nova { self.capa_tex.as_ref().map(|t| t.1.clone()) } else { self.giro.as_ref().and_then(|g| g.capa.clone()) };
            if let Some(tex) = tex {
                self.capa.draw_vars.set_texture(0, &tex);
                self.capa.draw_abs(cx, Rect { pos: dvec2((x + w * (1.0 - s) / 2.0) as f64, y as f64), size: dvec2((w * s) as f64, h as f64) });
            }
        }
        for (fonte, x, y, cor, a, s) in textos {
            if sem("texto") {
                break;
            }
            let t = self.fonte(fonte);
            let y = y + meia_entrelinha(cx, t, &s);
            t.color = vec4(cor[0], cor[1], cor[2], a);
            t.draw_abs(cx, dvec2(x as f64, y as f64), &s);
        }

        // #island-closed (style.css:237-279): linha centrada, cor rgba(245,246,248,.92).
        // shortcut: sem letter-spacing .01em (0,12 px); entra se o compare acusar.
        if let (Some(c), Some(m)) = (&linha, &self.medida)
            && a_fechada > 0.001
        {
            let (_, th) = medir(cx, &self.fechado, &m.1);
            let x0 = ix + (i.w - (extras + m.2)) / 2.0;
            let y = iy + (i.h - th) / 2.0;
            if c.nota {
                let (_, nh) = medir(cx, &self.nota, NOTA);
                self.nota.color = vec4(0x1e as f32 / 255.0, 0xd7 as f32 / 255.0, 0x60 as f32 / 255.0, a_fechada); // #1ed760
                self.nota.draw_abs(cx, dvec2(x0 as f64, (iy + (i.h - nh) / 2.0) as f64), NOTA);
            }
            self.fechado.color = vec4(245.0 / 255.0, 246.0 / 255.0, 248.0 / 255.0, 0.92 * a_fechada);
            let texto = m.1.clone();
            self.fechado.draw_abs(cx, dvec2((x0 + extras) as f64, y as f64), &texto);
        }

        // #island-clock (style.css:220-235): entre x=50 e a direita −56, centrado, rgba(255,255,255,.85).
        // No lugar do relógio, em ordem: aviso de tarefa (ponto --indigo + "Tarefa proposta: X" /
        // "Já existe: X"), Pomodoro ativo (tempo + ponto da fase, §7.6), relógio (se ligado).
        let p = self.estado.pomodoro;
        let aviso_tarefa = self.estado.avisos.iter().rev().find_map(|a| match a.tipo {
            TipoAviso::Tarefa { duplicada } => Some(tarefas::linha_aviso(a.texto.as_deref().unwrap_or_default(), duplicada, self.idioma)),
            _ => None,
        });
        let cor_pomo = if p.fase == Fase::Foco { hex(0xf4505e) } else { hex(0x34d399) };
        // HUD de volume/bateria (desenho nosso): ocupa a linha por 1,5 s e depois sai sozinho.
        let hud = &self.estado.hud;
        let hud_linha: Option<(String, Option<[f32; 3]>)> = if a_hud <= 0.0 {
            None
        } else if self.forma.as_ref().is_some_and(|f| f.hud_e_volume) {
            let pct = hud.volume_pct.unwrap_or(0).to_string();
            Some((t(self.idioma, if hud.mudo { "hud.mudo" } else { "hud.volume" }, &[("pct", &pct)]), None))
        } else {
            hud.bateria.map(|b| {
                let pct = b.pct.to_string();
                let (chave, cor) = if b.na_tomada { ("hud.tomada", hex(0x34d399)) } else { ("hud.bateria", if b.pct <= 20 { hex(0xf4505e) } else { hex(0xffffff) }) };
                (t(self.idioma, chave, &[("pct", &pct)]), Some(cor))
            })
        };
        let hud_nome = hud_linha.as_ref().map(|h| h.0.clone());
        let linha: Option<(String, Option<[f32; 3]>)> = hud_linha.or(match (aviso_tarefa, self.estado.pomodoro_aviso, p.ativo()) {
            (Some(tx), _, _) => Some((tx, Some(hex(0x6366f1)))),
            // Troca de fase: o nome da fase nova no lugar do tempo, até o aviso ser visto (a ilha abre e dispensa).
            (None, Some(_), _) => Some((t(self.idioma, chave_fase(p.fase), &[]), Some(cor_pomo))),
            (None, None, true) => Some((pomodoro::mmss(p.restante(self.agora_nucleo())), Some(cor_pomo))),
            (None, None, false) => self.mostrar_relogio.then(|| (relogio_compacta(agora, self.idioma), None)),
        });
        let a_linha = a_relogio * if hud_nome.is_some() { a_hud } else { a_base };
        // Com a pílula de mídia na recolhida (desenhada antes dos textos), a linha de texto não aparece.
        // Volume: barra no lugar do texto, o desenho do Eavely antigo sem o número.
        let hud_volume = hud_nome.is_some() && self.forma.as_ref().is_some_and(|f| f.hud_e_volume);
        if !pilula_midia_ativa
            && let Some((texto, ponto)) = linha
            && a_linha > 0.001
        {
            // HUD na compacta vai ao Narrador (na fechada, a linha 3939 já põe o nó). Só leitura: sem ícone nem barra.
            if let (Some(nome), true) = (&hud_nome, a_fechada <= 0.5) {
                self.alvos.push((nome.clone(), a11y_tree::Role::StaticText, [ix, iy, i.w, i.h], None));
            }
            if hud_volume {
                let pct = self.estado.hud.volume_pct.unwrap_or(0);
                let mudo = self.estado.hud.mudo;
                self.barra_volume(cx, [ix + 60.0, iy, i.w - 89.0, i.h], pct, mudo, a_linha);
            } else {
            let max = i.w - 106.0 - (if ponto.is_some() { 12.0 } else { 0.0 });
            let texto = medida_cortada(cx, &self.relogio_txt, &texto, max);
            let (tw, th) = medir(cx, &self.relogio_txt, &texto);
            let x = ix + 50.0 + ((i.w - 106.0) - tw) / 2.0;
            if let Some(cor) = ponto {
                self.dv2.begin();
                self.dv2.circle(x - 9.0, iy + i.h / 2.0, 3.0);
                preencher(&mut self.dv2, solida(cor, a_linha));
                self.dv2.end(cx);
            }
            self.relogio_txt.color = vec4(1.0, 1.0, 1.0, 0.85 * a_linha);
            self.relogio_txt.draw_abs(cx, dvec2(x as f64, (iy + (i.h - th) / 2.0) as f64), &texto);
            }
        }

        // Ilha parada: hora e data na ponta direita (margem 29 = a do Eavy à esquerda), na fechada e na compacta.
        let a_parada = a_fechada.max(a_relogio) * a_base;
        if parada && a_parada > 0.001 {
            let texto = agora.parada_txt(self.idioma);
            let (tw, th) = medir(cx, &self.fechado, &texto);
            self.fechado.color = vec4(245.0 / 255.0, 246.0 / 255.0, 248.0 / 255.0, 0.92 * a_parada);
            self.fechado.draw_abs(cx, dvec2((ix + i.w - 29.0 - tw) as f64, (iy + (i.h - th) / 2.0) as f64), &texto);
        }

        // Brilho e Eavy por cima de tudo (2ª camada).
        self.dv2.begin();
        if let (Some(f), Some(e)) = (self.forma.as_ref(), self.eavy.as_ref())
            && let Some(g) = e.geom(f)
        {
            if let Some(b) = g.glow {
                brilho(&mut self.dv2, (b.0 + ox, b.1 + oy, b.2, b.3, b.4));
            }
            desenhar_eavy(&mut self.dv2, &g, ox, oy);
        }
        self.dv2.end(cx);
        DESENHOS.fetch_add(1, Ordering::Relaxed);
        QUADRO_DESENHADO.store(self.agora, Ordering::Relaxed);
        DrawStep::done()
    }

    /// Árvore do Narrador (UI Automation via Makepad): um nó por alvo.
    fn semantics_parts(&self, _cx: &Cx, out: &mut Vec<(u64, Option<u64>, a11y_tree::Node)>) {
        for (i, (nome, papel, r, gesto)) in self.alvos.iter().enumerate() {
            let mut n = a11y_tree::Node {
                role: *papel,
                name: nome.clone(),
                bounds: a11y_tree::Rect { x: r[0], y: r[1], w: r[2], h: r[3] },
                ..Default::default()
            };
            if gesto.is_some() {
                n.actions = a11y_tree::Actions::PRESS | a11y_tree::Actions::FOCUS;
                n.states = a11y_tree::States::FOCUSABLE;
                if self.foco == Some(i) {
                    n.states.insert(a11y_tree::States::FOCUSED);
                }
            }
            out.push((i as u64 + 1, None, n));
        }
    }

    fn handle_action(&mut self, cx: &mut Cx, action: &a11y_tree::ActionRequest, _scope: &mut Scope) -> a11y_tree::ActionResult {
        let Some(chave) = cx.a11y.action_part_key(action.node) else { return a11y_tree::ActionResult::Unhandled };
        let i = chave as usize - 1;
        let Some(g) = self.alvos.get(i).and_then(|a| a.3) else { return a11y_tree::ActionResult::Unhandled };
        if action.action == a11y_tree::Actions::FOCUS {
            self.foco = Some(i);
            self.redraw(cx);
        } else if action.action == a11y_tree::Actions::PRESS {
            self.entrada_viva(cx, Entrada::Apertar(g));
        } else {
            return a11y_tree::ActionResult::Unhandled;
        }
        a11y_tree::ActionResult::Handled
    }
}

/// Experimento de memória (`--quadro ... --sem-texto|--sem-cabecalho|--sem-cartao`): desliga uma parte.
/// shortcut: só para medir; sai depois que o corte for decidido.
fn sem(parte: &str) -> bool {
    static ARGS: OnceLock<Vec<String>> = OnceLock::new();
    ARGS.get_or_init(|| std::env::args().collect()).iter().any(|a| a.strip_prefix("--sem-") == Some(parte))
}

/// PROCESS_MEMORY_COUNTERS_EX (psapi.h).
#[repr(C)]
#[derive(Default)]
struct ContadoresMemoria {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> isize;
    fn K32GetProcessMemoryInfo(processo: isize, contadores: *mut ContadoresMemoria, cb: u32) -> i32;
}

/// Memória do próprio processo (MB): privada e working set. Para investigar memória no `--quadro --memoria`.
fn memoria_mb() -> (f64, f64) {
    let mut c = ContadoresMemoria { cb: std::mem::size_of::<ContadoresMemoria>() as u32, ..Default::default() };
    // SAFETY: só escreve na struct que passamos, do tamanho que dissemos.
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0;
    let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
    if ok { (mb(c.private_usage), mb(c.working_set_size)) } else { (0.0, 0.0) }
}

/// PNG → RGBA 8 bits. None se não der para ler.
fn ler_png_rgba(p: &std::path::Path) -> Option<(Vec<u8>, u32, u32)> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).ok()?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..info.buffer_size()].to_vec(),
        png::ColorType::Rgb => buf[..info.buffer_size()].as_chunks::<3>().0.iter().flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        _ => return None,
    };
    Some((rgba, info.width, info.height))
}

/// `src` (RGBA, alfa normal) por cima de `fundo` (RGBA opaco): o quadro como ficaria sobre a mesma tela.
fn compor(src: &[u8], fundo: &[u8]) -> Vec<u8> {
    src.as_chunks::<4>()
        .0
        .iter()
        .zip(fundo.as_chunks::<4>().0)
        .flat_map(|(s, f)| {
            let a = s[3] as f32 / 255.0;
            let c = |i: usize| (s[i] as f32 * a + f[i] as f32 * (1.0 - a)).round() as u8;
            [c(0), c(1), c(2), 255]
        })
        .collect()
}

/// Pega o primeiro quadro apresentado depois do desenho e sai.
fn capturar(q: Quadro) {
    let (w, h) = (PANEL_W as u32, PANEL_H as u32);
    use makepad_widgets::makepad_platform::screen_capture::{add_screen_capture, ScreenCaptureOptions};
    static LOTE_I: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    add_screen_capture(ScreenCaptureOptions::default(), move |f| {
        if DESENHOS.load(Ordering::Relaxed) == 0 {
            return;
        }
        // Só o quadro já desenhado no instante pedido (no lote, o alvo anda depois de cada gravação).
        if QUADRO_DESENHADO.load(Ordering::Relaxed) != QUADRO_ALVO.load(Ordering::Relaxed) {
            return;
        }
        let i = LOTE_I.load(Ordering::Relaxed);
        let (ms, saida) = q.lote.get(i).cloned().unwrap_or((q.ms, q.saida.clone()));
        if f.width != w || f.height != h {
            if ERRADOS.fetch_add(1, Ordering::Relaxed) > 120 {
                eprintln!("erro: quadro {}x{}, esperado {w}x{h}", f.width, f.height);
                std::process::exit(2)
            }
            return;
        }
        // RGBA pré-multiplicado (janela transparente) → PNG RGBA normal.
        let mut px = Vec::with_capacity(f.rgba.len());
        for p in f.rgba.as_chunks::<4>().0 {
            let a = p[3] as f32 / 255.0;
            let un = |c: u8| if a > 0.0 { (c as f32 / a).round().min(255.0) as u8 } else { 0 };
            px.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), p[3]]);
        }
        let (px, w, h) = match q.recorte {
            Some([x, y, rw, rh]) => {
                assert!(x + rw <= w && y + rh <= h, "--recorte fora do quadro {w}x{h}");
                let mut c = Vec::with_capacity((rw * rh * 4) as usize);
                for row in y..y + rh {
                    let i = ((row * w + x) * 4) as usize;
                    c.extend_from_slice(&px[i..i + (rw * 4) as usize]);
                }
                (c, rw, rh)
            }
            None => (px, w, h),
        };
        // `--sobre-ref` (só no --lote): compõe sobre a referência do mesmo instante. O print tem o papel de
        // parede atrás da ilha; sem isso o compare mede o fundo transparente, não a ilha.
        let px = match (std::env::args().any(|a| a == "--sobre-ref"), &q.ref_dir) {
            (true, Some(dir)) => {
                let nome = std::path::Path::new(&saida).file_name().map(|n| std::path::Path::new(dir).join(n));
                match nome.and_then(|p| ler_png_rgba(&p)) {
                    // `--diff`: mapa |print − nosso| (×4, cinza) para achar onde o compare perde.
                    Some((fundo, fw, fh)) if (fw, fh) == (w, h) && sem("diff-mapa") => {
                        let c = compor(&px, &fundo);
                        c.as_chunks::<4>()
                            .0
                            .iter()
                            .zip(fundo.as_chunks::<4>().0)
                            .flat_map(|(a, b)| {
                                let d = (0..3).map(|i| (a[i] as i32 - b[i] as i32).unsigned_abs()).max().unwrap_or(0);
                                let v = (d * 4).min(255) as u8;
                                [v, v, v, 255]
                            })
                            .collect()
                    }
                    Some((fundo, fw, fh)) if (fw, fh) == (w, h) => compor(&px, &fundo),
                    _ => px,
                }
            }
            _ => px,
        };
        let r = std::fs::File::create(&saida).map_err(|e| e.to_string()).and_then(|file| {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).map_err(|e| e.to_string())
        });
        match r {
            Ok(()) if i + 1 < q.lote.len() => {
                // Próximo instante do lote: a interface desenha nele e a captura volta aqui.
                LOTE_I.store(i + 1, Ordering::Relaxed);
                QUADRO_ALVO.store(q.lote[i + 1].0, Ordering::Relaxed);
            }
            Ok(()) => {
                if q.lote.is_empty() {
                    println!("{saida} ({w}x{h}, {} @ {ms} ms)", q.tela);
                } else {
                    println!("lote: {} quadros de {} em {}", q.lote.len(), q.tela, saida.rsplit_once('/').map_or("", |s| s.0));
                }
                if std::env::args().any(|a| a == "--memoria") {
                    let (privada, ws) = memoria_mb();
                    println!("memoria: privada {privada:.1} MB, working set {ws:.1} MB");
                }
                std::process::exit(0)
            }
            Err(e) => {
                eprintln!("erro: {e}");
                std::process::exit(1)
            }
        }
    });
}

/// Só o tema e o que a Window e a Root nomeiam (798a4ef: 73 MB).
/// Cada widget novo do Makepad usado pela ilha entra aqui; senão a tela abre vazia.
/// shortcut: sem desktop_style::keep_stock (é pub(crate)); serve com WindowChrome.None.
fn widgets_minimos(vm: &mut ScriptVm) {
    theme_mod(vm);
    vm.expand_all_lazy();
    script_eval!(vm, {
        mod.prelude.widgets_internal = {
            ..mod.prelude.widgets_header,
            theme: mod.theme,
        }
    });
    vm.heap_mut().new_module(id!(widgets));
    scroll_bar::script_mod(vm);
    scroll_bars::script_mod(vm);
    view::script_mod(vm);
    view_ui::script_mod(vm);
    label::script_mod(vm);
    button::script_mod(vm);
    icon::script_mod(vm);
    desktop_button::script_mod(vm);
    keyboard_view::script_mod(vm);
    // A Window nomeia VoiceWave, Tweaker e AiChatSlot: vista vazia escondida (lib.rs:767-804 do Makepad).
    script_eval!(vm, {
        use mod.widgets.View
        mod.widgets.VoiceWave = mod.widgets.View { visible: false }
        mod.widgets.Tweaker = mod.widgets.View { visible: false }
        mod.widgets.AiChatSlot = mod.widgets.View { visible: false }
    });
    window_menu::script_mod(vm);
    nav_control::script_mod(vm);
    screen_cap::script_mod(vm);
    app_icon::script_mod(vm);
    cursor::script_mod(vm);
    window::script_mod(vm);
    cached_widget::script_mod(vm);
    root::script_mod(vm);
    let widgets = vm.module(id!(widgets));
    for k in [id!(SAFE_INSET_PAD_TOP), id!(SAFE_INSET_PAD_BOTTOM), id!(SAFE_INSET_PAD_LEFT), id!(SAFE_INSET_PAD_RIGHT)] {
        vm.set_value(widgets, k, 0.0);
    }
    script_eval!(vm, {
        mod.prelude.widgets = {
            ..mod.prelude.widgets_header,
            theme: mod.theme,
            ..mod.widgets,
        }
    });
    desktop_style::apply_widgets(vm);
}

impl AppMain for App {
    fn script_mod(vm: &mut ScriptVm) -> ScriptValue {
        widgets_minimos(vm);
        if CONFIG.load(Ordering::Relaxed) {
            return crate::config::script_mod(vm);
        }
        self::script_mod(vm)
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event) {
        // A janela de Configurações não tem a ilha: nada do que vem abaixo vale para ela.
        if CONFIG.load(Ordering::Relaxed) {
            if let (Event::Startup, Some((_, titulo))) = (event, crate::config::ALVO.get()) {
                self.ui.window(cx, ids!(main_window)).set_title(cx, titulo);
            }
            self.ui.handle_event(cx, event, &mut Scope::empty());
            if let Event::Draw(_) = event {
                crate::config::marcar_desenho();
            }
            return;
        }
        self.match_event(cx, event);
        self.ui.handle_event(cx, event, &mut Scope::empty());
        if let Some((_, caixas)) = LIGACAO.get() {
            if matches!(event, Event::Startup) {
                self.casca.janela = self.ui.window(cx, ids!(main_window)).window_id();
            }
            let w = self.ui.widget(cx, ids!(ilha));
            let mut ilha = w.borrow_mut::<IlhaUi>();
            self.casca.quadro(cx, event, caixas.plano.ler(), ilha.as_deref_mut());
        }
    }
}

#[cfg(test)]
mod testes_versao {
    use super::*;

    /// Regressão: sem resposta e com versão achada, o cartão dizia "Saiu" em vez de perguntar.
    #[test]
    fn sem_resposta_pergunta_mesmo_com_versao_nova() {
        let a = Atualizacao { checar: None, ..atualizacao_simulada("nova") };
        assert!(perguntar(&a));
        assert_eq!(oferta(&a).as_deref(), Some("?"));
        let b = Atualizacao { checar: None, ..atualizacao_simulada("baixando") };
        assert!(!perguntar(&b));
        assert_eq!(oferta(&b).as_deref(), Some("0.2.0"));
    }

    #[test]
    fn oferta_so_com_motivo() {
        assert_eq!(oferta(&Atualizacao::default()), None, "antes de o núcleo publicar");
        assert_eq!(oferta(&atualizacao_simulada("pergunta")).as_deref(), Some("?"));
        let nova = atualizacao_simulada("nova");
        assert_eq!(oferta(&nova).as_deref(), Some("0.2.0"));
        assert_eq!(oferta(&Atualizacao { adiada: true, ..nova.clone() }), None);
        assert_eq!(oferta(&Atualizacao { checar: Some(false), ..nova }), None);
        assert_eq!(oferta(&Atualizacao { adiada: true, ..atualizacao_simulada("baixando") }).as_deref(), Some("0.2.0"));
    }
}

#[cfg(test)]
mod testes_tonto {
    use super::*;
    use makepad_widgets::makepad_draw::vector::{tessellate_path_stroke, Tessellator, VectorPath};

    /// Maior distância de um vértice do traço ao ponto mais próximo da linha, em larguras do traço.
    fn pior(pts: &[(f32, f32)], w: f32) -> f32 {
        let mut p = VectorPath::new();
        p.move_to(pts[0].0, pts[0].1);
        pts[1..].iter().for_each(|&(x, y)| p.line_to(x, y));
        let (mut v, mut i) = (Vec::new(), Vec::new());
        tessellate_path_stroke(&mut p, &mut Tessellator::default(), &mut v, &mut i, w, LineCap::Round, LineJoin::Round, 4.0, 1.0, 0.25);
        v.iter().map(|v| pts.iter().map(|&(x, y)| (v.x - x).hypot(v.y - y)).fold(f32::MAX, f32::min) / w).fold(0.0, f32::max)
    }

    /// Bug do traço gigante no tonto: os 3 tapas e os 3,3 s, passo a passo, no tesselador real.
    #[test]
    fn espiral_sem_risco() {
        let mut f = Forma::new(Modo::Aberta, Vista::Overview);
        let mut e = Eavy::new(1, &f);
        e.passo(400, &mut f);
        let g = e.geom(&f).unwrap();
        for _ in 0..3 {
            assert!(e.clique(g.cx, g.cy, &mut f));
        }
        let (mut inteiro, mut cortado) = (0.0f32, 0.0f32);
        for ms in (401..3700).step_by(4) {
            e.passo(ms, &mut f);
            for o in e.geom(&f).unwrap().eyes {
                if let Some(w) = o.stroke {
                    inteiro = inteiro.max(pior(&o.poly.pts, w));
                    cortado = pedacos(&o.poly.pts).map(|p| pior(p, w)).fold(cortado, f32::max);
                }
            }
        }
        println!("inteiro={inteiro:.1} cortado={cortado:.1} larguras");
        assert!(inteiro > 2.0, "se o Makepad corrigiu, `pedacos` pode sair");
        assert!(cortado < 2.0, "{cortado}");
    }
}
