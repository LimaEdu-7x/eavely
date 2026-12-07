//! Cabeçalho da ilha aberta (views.ts:122-154, style.css:308-363) e os ícones SVG do Coucou (src/views/icons.ts),
//! achatados em polígonos.
//! PENDENTE: estado ativo/hover das abas.

use crate::eavy::{cubic, Affine, Poly};
use std::f32::consts::PI;

const ICON_HOUSE: &str = "M12 3.2 2.8 10.6V21h6.6v-5.4h5.2V21h6.6V10.6L12 3.2z"; // icons.ts:6
const ICON_PLUS: &str = "M11 4h2v7h7v2h-7v7h-2v-7H4v-2h7V4z"; // icons.ts:10
pub(crate) const ICON_GEAR_LINE: &str = "M18.93 9.39 L21.41 10.09 L21.41 13.91 L18.93 14.61 L18.74 15.05 L20.00 17.30 L17.30 20.00 L15.05 18.74 L14.61 18.93 L13.91 21.41 L10.09 21.41 L9.39 18.93 L8.95 18.74 L6.70 20.00 L4.00 17.30 L5.26 15.05 L5.07 14.61 L2.59 13.91 L2.59 10.09 L5.07 9.39 L5.26 8.95 L4.00 6.70 L6.70 4.00 L8.95 5.26 L9.39 5.07 L10.09 2.59 L13.91 2.59 L14.61 5.07 L15.05 5.26 L17.30 4.00 L20.00 6.70 L18.74 8.95Z M15.2 12a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 0 1 6.4 0z"; // icons.ts:21
pub const ICON_SPEAKER_LINE: &str = "M3.8 9.4h3.4l4.6-3.9v13l-4.6-3.9H3.8zM15.4 9.1a4.2 4.2 0 0 1 0 5.8M18.3 6.4a8 8 0 0 1 0 11.2"; // icons.ts:22
const ICON_BUBBLE_ROUND: &str = "M8 4.2h8a5 5 0 0 1 5 5v3a5 5 0 0 1-5 5h-5.3l-4.4 3.2c-.5.4-1.2 0-1.1-.6l.5-2.9A5 5 0 0 1 3 12.2v-3a5 5 0 0 1 5-5z"; // icons.ts:25
/// 4ª aba: no Coucou é "Nova sessão" (terminal, icons.ts:87); no Eavely é o relógio do Pomodoro.
/// O `timer` do Coucou (icons.ts:45) é um anel por par-ímpar; aqui vira traço com a mesma geometria (anel 6,85 de
/// raio e 1,9 de espessura, ponteiro e a barra de cima), porque o preenchimento do Makepad encheria o anel.
pub(crate) const ICON_TIMER: &str = "M12 5.15a6.85 6.85 0 1 0 0 13.7a6.85 6.85 0 1 0 0-13.7zM12 8.4v4.2l2.6 1.6M9.2 2.85h5.6";

// Mídia (icons.ts:68-80): play/pause/anterior/próxima cheios; aleatório/repetir em traço 2,2; nota cheia.
pub const PLAY: &str = "M7 4.6c0-.8.9-1.3 1.6-.9l11 6.9c.6.4.6 1.4 0 1.8l-11 6.9c-.7.4-1.6-.1-1.6-.9V4.6z";
pub const PAUSE: &str = "M6 4.5h4v15H6zM14 4.5h4v15h-4z";
pub const PROXIMA: &str = "M2.5 6.2c0-.7.8-1.1 1.4-.7l7.6 5.8c.5.4.5 1 0 1.4l-7.6 5.8c-.6.4-1.4 0-1.4-.7V6.2zm10 0c0-.7.8-1.1 1.4-.7l7.6 5.8c.5.4.5 1 0 1.4l-7.6 5.8c-.6.4-1.4 0-1.4-.7V6.2z";
pub const ANTERIOR: &str = "M21.5 6.2c0-.7-.8-1.1-1.4-.7l-7.6 5.8c-.5.4-.5 1 0 1.4l7.6 5.8c.6.4 1.4 0 1.4-.7V6.2zm-10 0c0-.7-.8-1.1-1.4-.7l-7.6 5.8c-.5.4-.5 1 0 1.4l7.6 5.8c.6.4 1.4 0 1.4-.7V6.2z";
pub const ALEATORIO: &str = "M3 7h3.2c1.9 0 3.1.9 4.1 2.5l3.4 5c1 1.6 2.2 2.5 4.1 2.5H21M3 17h3.2c1.6 0 2.7-.6 3.6-1.8M14.2 8.8C15.1 7.6 16.2 7 17.8 7H21M18.6 4.6 21 7l-2.4 2.4M18.6 14.6 21 17l-2.4 2.4";
pub const REPETIR: &str = "M4 11.5V10a3 3 0 0 1 3-3h13.5M17.6 4.1 20.5 7l-2.9 2.9M20 12.5V14a3 3 0 0 1-3 3H3.5M6.4 19.9 3.5 17l2.9-2.9";
pub const NOTA: &str = "M12.2 3.6h1.7c.3 2.3 1.8 3.5 4.2 4.6l-.6 1.6c-1.4-.5-2.7-1.2-3.6-2.1v9.5a3.3 3.3 0 1 1-1.7-2.88V3.6z";

/// Ícone `d` (viewBox 24) com `tamanho` px, centrado em (cx, cy), em coordenadas absolutas.
pub fn icone(d: &str, tamanho: f32, cx: f32, cy: f32) -> Vec<Poly> {
    let k = tamanho / 24.0;
    svg_polys(d, &Affine::id().translate(cx - tamanho / 2.0, cy - tamanho / 2.0).scale(k, k))
}

/// Centro x (na ilha) da aba `i` (.tabs padding-left 14, .tab 30 de largura, gap 5; style.css:317-343).
pub fn x_aba(i: usize) -> f32 {
    14.0 + i as f32 * 35.0 + 15.0
}

/// HUD de volume: alto-falante baixo (uma onda) e mudo (X), no traço do `ICON_SPEAKER_LINE`.
pub const SPEAKER_BAIXO: &str = "M3.8 9.4h3.4l4.6-3.9v13l-4.6-3.9H3.8zM15.4 9.1a4.2 4.2 0 0 1 0 5.8";
pub const SPEAKER_MUDO: &str = "M3.8 9.4h3.4l4.6-3.9v13l-4.6-3.9H3.8zM15.5 9.5l5 5M20.5 9.5l-5 5";
pub const XMARK: &str = ICON_XMARK;
/// Lixeira em traço (Lucide trash-2, 24 px): botão "Limpar tudo" da prateleira. shortcut: não é o ícone do Coucou (ele não tem lixeira).
pub const LIXEIRA: &str = "M3 6h18M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6";
const ICON_XMARK: &str = "M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12 19 17.6 17.6 19 12 13.4 6.4 19 5 17.6 10.6 12 5 6.4 6.4 5z"; // icons.ts:43

/// Centro x (na ilha) do ✕ do cabeçalho: 17 px, encostado no padding-right 16 (views.ts:137).
pub fn x_fechar(largura_ilha: f32) -> f32 {
    largura_ilha - 16.0 - 8.5
}

/// Centro x (na ilha) da engrenagem do cabeçalho: 9 px antes do som, que fica 14 antes do ✕ (ou da borda).
pub fn x_engrenagem(largura_ilha: f32, fechar: bool) -> f32 {
    let som = if fechar { x_fechar(largura_ilha) - 8.5 - 14.0 - 9.0 } else { largura_ilha - 16.0 - 9.0 };
    som - 9.0 - 14.0 - 9.0
}

/// Ícones do cabeçalho em coordenadas da ilha (x desde a borda esquerda, y desde o topo):
/// (polígono, Some(espessura) = traço). Cor --dim-2 (#8e939c). `fechar`: o ✕ aparece (some com pedido
/// esperando, views.ts:170) e empurra a engrenagem e o som para a esquerda.
pub fn cabecalho(largura_ilha: f32, fechar: bool) -> Vec<(Poly, Option<f32>)> {
    let cy = 8.0 + 17.0; // #content padding-top 8 + metade da altura 34 do #header
    // .header-actions: padding-right 16, gap 14, ícones de 18 (engrenagem, som) e 17 (✕)
    let som = if fechar { x_fechar(largura_ilha) - 8.5 - 14.0 - 9.0 } else { largura_ilha - 16.0 - 9.0 };
    let mut icones = vec![
        (ICON_HOUSE, 17.0, None, x_aba(0)),
        (ICON_BUBBLE_ROUND, 19.0, None, x_aba(1)),
        (ICON_PLUS, 16.0, None, x_aba(2)),
        (ICON_TIMER, 17.0, Some(1.9), x_aba(3)),
        (ICON_GEAR_LINE, 18.0, Some(1.6), x_engrenagem(largura_ilha, fechar)),
        (ICON_SPEAKER_LINE, 18.0, Some(1.6), som),
    ];
    if fechar {
        icones.push((ICON_XMARK, 17.0, None, x_fechar(largura_ilha)));
    }
    let mut v = Vec::new();
    for (d, s, traco, cx) in icones {
        let k = s / 24.0; // viewBox 0 0 24 24 (dom.ts:114)
        let m = Affine::id().translate(cx - s / 2.0, cy - s / 2.0).scale(k, k);
        for p in svg_polys(d, &m) {
            v.push((p, traco.map(|w: f32| w * k)));
        }
    }
    v
}

/// Caminho SVG → subcaminhos achatados em polígonos, já passados por `m`. Cobre o que os ícones
/// usam: M L H V C A Z, absolutos e relativos, e números colados ("-.5", ".6.17").
pub fn svg_polys(d: &str, m: &Affine) -> Vec<Poly> {
    fn skip(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b',' | b'\n' | b'\t' | b'\r') {
            *i += 1;
        }
    }
    fn num(b: &[u8], i: &mut usize) -> f32 {
        skip(b, i);
        let s = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') {
            *i += 1;
        }
        let mut ponto = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !ponto)) {
            if b[*i] == b'.' {
                ponto = true;
            }
            *i += 1;
        }
        std::str::from_utf8(&b[s..*i]).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0)
    }
    fn flag(b: &[u8], i: &mut usize) -> bool {
        skip(b, i);
        let f = *i < b.len() && b[*i] == b'1';
        *i += 1;
        f
    }
    let fechar = |cur: &mut Vec<(f32, f32)>, out: &mut Vec<Poly>, closed: bool| {
        if cur.len() > 1 {
            out.push(Poly { pts: cur.iter().map(|&(px, py)| m.apply(px, py)).collect(), closed });
        }
        cur.clear();
    };
    let b = d.as_bytes();
    let (mut i, mut cmd) = (0usize, b'M');
    let (mut out, mut cur) = (Vec::new(), Vec::new());
    let (mut x, mut y, mut x0, mut y0) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    loop {
        skip(b, &mut i);
        if i >= b.len() {
            break;
        }
        if b[i].is_ascii_alphabetic() {
            cmd = b[i];
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' => {
                fechar(&mut cur, &mut out, false);
                x = ox + num(b, &mut i);
                y = oy + num(b, &mut i);
                (x0, y0) = (x, y);
                cur.push((x, y));
                cmd = if rel { b'l' } else { b'L' }; // pares seguintes ao M são lineto
            }
            b'L' => {
                x = ox + num(b, &mut i);
                y = oy + num(b, &mut i);
                cur.push((x, y));
            }
            b'H' => {
                x = ox + num(b, &mut i);
                cur.push((x, y));
            }
            b'V' => {
                y = oy + num(b, &mut i);
                cur.push((x, y));
            }
            b'C' => {
                let p1 = (ox + num(b, &mut i), oy + num(b, &mut i));
                let p2 = (ox + num(b, &mut i), oy + num(b, &mut i));
                let p3 = (ox + num(b, &mut i), oy + num(b, &mut i));
                cubic((x, y), p1, p2, p3, &mut cur);
                (x, y) = p3;
            }
            b'A' => {
                let (rx, ry, rot) = (num(b, &mut i), num(b, &mut i), num(b, &mut i));
                let (fa, fs) = (flag(b, &mut i), flag(b, &mut i));
                let p2 = (ox + num(b, &mut i), oy + num(b, &mut i));
                arco_svg((x, y), (rx, ry, rot), (fa, fs), p2, &mut cur);
                (x, y) = p2;
            }
            b'Z' => {
                fechar(&mut cur, &mut out, true);
                (x, y) = (x0, y0);
                cur.push((x, y));
            }
            _ => i += 1, // fora do conjunto: pula
        }
    }
    fechar(&mut cur, &mut out, false);
    out
}

/// Arco elíptico do SVG (notas de implementação do SVG 1.1, F.6.5), 16 segmentos, sem o ponto inicial.
fn arco_svg(p1: (f32, f32), (rx, ry, rot): (f32, f32, f32), (fa, fs): (bool, bool), p2: (f32, f32), out: &mut Vec<(f32, f32)>) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx < 1e-6 || ry < 1e-6 {
        out.push(p2);
        return;
    }
    let (s, c) = rot.to_radians().sin_cos();
    let (dx, dy) = ((p1.0 - p2.0) / 2.0, (p1.1 - p2.1) / 2.0);
    let (x1, y1) = (c * dx + s * dy, -s * dx + c * dy);
    let lam = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lam > 1.0 {
        rx *= lam.sqrt();
        ry *= lam.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut k = if den > 0.0 { (num / den).max(0.0).sqrt() } else { 0.0 };
    if fa == fs {
        k = -k;
    }
    let (cxp, cyp) = (k * rx * y1 / ry, -k * ry * x1 / rx);
    let (cx, cy) = (c * cxp - s * cyp + (p1.0 + p2.0) / 2.0, s * cxp + c * cyp + (p1.1 + p2.1) / 2.0);
    let ang = |ux: f32, uy: f32, vx: f32, vy: f32| (ux * vy - uy * vx).atan2(ux * vx + uy * vy);
    let (ux, uy) = ((x1 - cxp) / rx, (y1 - cyp) / ry);
    let (vx, vy) = ((-x1 - cxp) / rx, (-y1 - cyp) / ry);
    let t1 = ang(1.0, 0.0, ux, uy);
    let mut dt = ang(ux, uy, vx, vy);
    if !fs && dt > 0.0 {
        dt -= 2.0 * PI
    } else if fs && dt < 0.0 {
        dt += 2.0 * PI
    }
    for n in 1..=16 {
        let t = t1 + dt * n as f32 / 16.0;
        let (px, py) = (rx * t.cos(), ry * t.sin());
        out.push((c * px - s * py + cx, s * px + c * py + cy));
    }
}

/// Moldura tracejada da zona de soltar (upload.ts:13-29: rect x/y 0,75, rx 20, traço 6 vão 5) já cortada em
/// traços, com o deslocamento do `dash-march` (`offset` em px; o CSS anda −11 em 1,1 s, style.css:1634-1636).
pub fn moldura_tracejada(x: f32, y: f32, w: f32, h: f32, offset: f32) -> Vec<Poly> {
    let p = crate::eavy::round_rect(&Affine::id(), x + 0.75, y + 0.75, w - 1.5, h - 1.5, 20.0);
    tracejar(&p.pts, 6.0, 5.0, offset)
}

/// Corta uma polilinha fechada em traços de `traco` com `vao` entre eles, começando em `offset` do padrão.
pub fn tracejar(pts: &[(f32, f32)], traco: f32, vao: f32, offset: f32) -> Vec<Poly> {
    let periodo = traco + vao;
    let mut fase = offset.rem_euclid(periodo); // posição dentro do padrão no início
    let mut out = Vec::new();
    let mut atual: Vec<(f32, f32)> = Vec::new();
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let mut s = 0.0;
        while s < len {
            let no_traco = fase < traco;
            let resta = if no_traco { traco - fase } else { periodo - fase };
            let passo = resta.min(len - s);
            let ponto = |d: f32| (a.0 + (b.0 - a.0) * d / len, a.1 + (b.1 - a.1) * d / len);
            if no_traco {
                if atual.is_empty() {
                    atual.push(ponto(s));
                }
                atual.push(ponto(s + passo));
            }
            s += passo;
            fase += passo;
            if fase >= traco && no_traco && passo == resta {
                out.push(Poly { pts: std::mem::take(&mut atual), closed: false });
            }
            if fase >= periodo {
                fase -= periodo;
            }
        }
    }
    if atual.len() > 1 {
        out.push(Poly { pts: atual, closed: false });
    }
    out
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tracejado_de_6_com_vao_5() {
        // Linha de 22 px ida e volta (polilinha fechada de 2 pontos = 44 px): 4 traços de 6.
        let t = tracejar(&[(0.0, 0.0), (22.0, 0.0)], 6.0, 5.0, 0.0);
        assert_eq!(t.len(), 4);
        assert_eq!(t[0].pts.first(), Some(&(0.0, 0.0)));
        assert_eq!(t[0].pts.last(), Some(&(6.0, 0.0)));
        assert_eq!(t[1].pts.first(), Some(&(11.0, 0.0)));
        // Deslocado de 11 (um período inteiro): o mesmo desenho.
        assert_eq!(tracejar(&[(0.0, 0.0), (22.0, 0.0)], 6.0, 5.0, 11.0)[1].pts, t[1].pts);
    }

    #[test]
    fn mais_vira_um_poligono_fechado_de_12_lados() {
        let p = svg_polys(ICON_PLUS, &Affine::id());
        assert_eq!(p.len(), 1);
        assert!(p[0].closed);
        assert_eq!(p[0].bbox(), (4.0, 4.0, 16.0, 16.0));
    }

    #[test]
    fn cabecalho_cabe_na_ilha() {
        for (p, _) in cabecalho(640.0, true) {
            let (x, y, w, h) = p.bbox();
            assert!(x >= 0.0 && x + w <= 640.0 && y >= 8.0 && y + h <= 42.0, "{:?}", p.bbox());
        }
    }
}
