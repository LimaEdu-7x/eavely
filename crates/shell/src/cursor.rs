//! Posição do cursor na janela da ilha, em DIP (pixels lógicos, como o `e.abs` do Makepad), para os olhos do Eavy.
//! Lê na hora (GetCursorPos): a interface chama a cada quadro enquanto o mouse está fora da ilha. Sem hook, sem thread.

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowRect};

use crate::geometria::Rect;

/// Retângulo `[l, t, r, b]` em DIP da janela `hwnd` → px físicos da tela (para o vigia). `None` se a janela não existir.
pub fn retangulo_px(hwnd: HWND, dip: [f32; 4]) -> Option<Rect> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let dpi = match GetDpiForWindow(hwnd) {
            0 => 96,
            d => d,
        };
        let k = dpi as f32 / 96.0;
        let px = |v: f32| (v * k).round() as i32;
        Some(Rect { l: r.left + px(dip[0]), t: r.top + px(dip[1]), r: r.left + px(dip[2]), b: r.top + px(dip[3]) })
    }
}

/// Cursor relativo ao canto da janela `hwnd`, em DIP. Pode ser negativo (fora da janela). `None` se o cursor não der para ler.
pub fn posicao_na_janela(hwnd: HWND) -> Option<(f32, f32)> {
    unsafe {
        let mut p = POINT::default();
        GetCursorPos(&mut p).ok()?;
        if !ScreenToClient(hwnd, &mut p).as_bool() {
            return None;
        }
        // 0 = janela inválida; 96 é o padrão (escala 100%).
        let dpi = match GetDpiForWindow(hwnd) {
            0 => 96,
            d => d,
        };
        let k = 96.0 / dpi as f32;
        Some((p.x as f32 * k, p.y as f32 * k))
    }
}
