//! Casca aplicada num HWND que já existe (o da interface Makepad). Medido:
//! - NOACTIVATE (estilo + `MA_NOACTIVATE`): o clique na ilha não rouba o foco;
//! - `WM_NCHITTEST` sempre cliente: sem cursor de redimensionar nem arrasto pelo "título";
//! - posição presa em `WM_WINDOWPOSCHANGING` e estilo sem moldura em `WM_STYLECHANGING`;
//! - região só na forma da ilha, e **segue a forma** a cada mudança ([`regiao`]): o clique expande a
//!   ilha, e a região fixa cortava o conteúdo aberto. O clique passa fora dela;
//! - o Makepad ativa a janela ao criar: [`devolver_foco`] é a rede de segurança.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::*;
use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, CreateRoundRectRgn, SetWindowRgn};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::geometria::{Monitor, centro_topo};

/// Posição presa. Uma ilha por processo.
static PRESA: AtomicBool = AtomicBool::new(false);
static PRESA_X: AtomicI32 = AtomicI32::new(0);
static PRESA_Y: AtomicI32 = AtomicI32::new(0);

const SEM_MOLDURA: u32 = WS_THICKFRAME.0 | WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;

/// Forma da ilha em DIP, relativa à janela: retângulo com os cantos de baixo arredondados e o topo reto.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forma {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub raio: f32,
}

/// HWND da ilha (para o atalho dar o foco do teclado a ela).
static ILHA: AtomicIsize = AtomicIsize::new(0);

pub fn ilha() -> Option<HWND> {
    let h = ILHA.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

/// Estilo de ilha + subclass. Chamar uma vez, logo que o HWND existir.
pub fn aplicar(hwnd: HWND) {
    ILHA.store(hwnd.0 as isize, Ordering::Relaxed);
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        // GWLP_WNDPROC, não SetWindowSubclass: o subclass só vale na thread dona da janela, e no
        // Makepad quem chama pode ser outra (senão o hit-test não muda).
        if PROC_ANTIGO.load(Ordering::Relaxed) == 0 {
            PROC_ANTIGO.store(SetWindowLongPtrW(hwnd, GWLP_WNDPROC, proc_ilha as *const () as isize), Ordering::Relaxed);
        }
        let canto = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &canto as *const _ as *const _, 4);
        let borda = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &borda as *const _ as *const _, 4);
        // Shelf: arquivos soltos do Explorer chegam como WM_DROPFILES (depois do exstyle, que ela mexe).
        windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
        // Alvo OLE: o "arrastando por cima" (abre a ilha no File shelf) e o soltar do Explorer.
        if let Err(e) = crate::soltar::registrar_alvo(hwnd) {
            tracing::warn!("soltar: alvo OLE não registrou: {e}");
        }
        // WS_EX_TOPMOST não entra pelo SetWindowLongPtr; só pelo z-order.
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Makepad transparente estende o quadro do DWM sobre o cliente, e numa WS_POPUP o DWM o pinta de
/// cinza atrás do alfa. Margens 0 desfazem. Chamar depois de o Makepad aplicar o visual.
pub fn tirar_quadro_dwm(hwnd: HWND) {
    unsafe {
        let _ = DwmExtendFrameIntoClientArea(hwnd, &MARGINS::default());
    }
}

/// Põe a janela (`janela` DIP) centrada no topo do monitor, presa ali, com a região na `forma`.
pub fn posicionar(hwnd: HWND, m: &Monitor, janela: (f32, f32), forma: Forma) {
    mover(hwnd, m, janela);
    regiao(hwnd, m.dpi, forma);
}

/// Traço (app maximizado): janela de `geometria::TRACO` centrada no topo, com a região no desenho exato do mini
/// notch (corpo 56 x 5 com cantos de baixo r 2,5, a 4 DIP da borda, e os flares côncavos de 4 dos lados). Fora
/// dele nada aparece, nem o fundo da janela.
pub fn posicionar_traco(hwnd: HWND, m: &Monitor) {
    let (w, h) = crate::geometria::TRACO;
    mover(hwnd, m, (w as f32, h as f32));
    regiao_traco(hwnd, m.dpi);
}

/// Dica do topo (`vigia`): o mesmo traço numa janela PRÓPRIA (preta, sem clique) no topo de um monitor com app
/// maximizado, enquanto a ilha mora em outro. Não mexe na posição presa nem no tamanho esperado da ilha.
pub fn dica_traco(hwnd: HWND, m: &Monitor) {
    let (w, h) = (escala_f(crate::geometria::TRACO.0 as f32, m.dpi), escala_f(crate::geometria::TRACO.1 as f32, m.dpi));
    let (x, y) = centro_topo(m, w);
    unsafe {
        let _ = SetWindowRgn(hwnd, Some(CreateRectRgn(0, 0, 0, 0)), false); // sem região velha ao redimensionar
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    regiao_traco(hwnd, m.dpi);
}

/// Corpo + flares, como o desenho do traço na UI (`draw_walk`): flare de `(xe ± 4, 0)` a `(xe, 0)`, desce a
/// `(xe, 4)` e volta pela curva de controles `(xe, 1)`, `(xe ± 2, 0)`.
fn regiao_traco(hwnd: HWND, dpi: u32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{CombineRgn, CreatePolygonRgn, DeleteObject, RGN_OR, WINDING};
    const FL: f32 = 4.0;
    let (corpo_w, corpo_h) = (crate::geometria::TRACO.0 as f32 - 2.0 * FL, crate::geometria::TRACO.1 as f32);
    let px = |v: f32| escala_f(v, dpi);
    let d = px(2.5 * 2.0).max(1);
    unsafe {
        let rgn = CreateRoundRectRgn(px(FL), -d, px(FL + corpo_w) + 1, px(corpo_h) + 1, d, d);
        for (xe, lado) in [(FL, -1.0f32), (FL + corpo_w, 1.0)] {
            let mut pts = vec![(xe + lado * FL, 0.0), (xe, 0.0), (xe, 4.0)];
            // Bézier cúbica (xe,4) → (xe+lado*4, 0), em 8 pedaços.
            let (p0, p1, p2, p3) = ((xe, 4.0), (xe, 1.0), (xe + lado * 2.0, 0.0), (xe + lado * FL, 0.0));
            for i in 1..8 {
                let t = i as f32 / 8.0;
                let u = 1.0 - t;
                let b = |a: f32, b: f32, c: f32, e: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * e;
                pts.push((b(p0.0, p1.0, p2.0, p3.0), b(p0.1, p1.1, p2.1, p3.1)));
            }
            let pts: Vec<POINT> = pts.iter().map(|&(x, y)| POINT { x: px(x), y: px(y) }).collect();
            let flare = CreatePolygonRgn(&pts, WINDING);
            CombineRgn(Some(rgn), Some(rgn), Some(flare), RGN_OR);
            let _ = DeleteObject(flare.into());
        }
        let _ = SetWindowRgn(hwnd, Some(rgn), true);
    }
}

/// Muda posição e tamanho (`janela` DIP) da janela, centrada no topo de `m`. A região vem logo depois.
fn mover(hwnd: HWND, m: &Monitor, janela: (f32, f32)) {
    let px = |v: f32| escala_f(v, m.dpi);
    let (w, h) = (px(janela.0), px(janela.1));
    let (x, y) = centro_topo(m, w);
    PRESA_X.store(x, Ordering::Relaxed);
    PRESA_Y.store(y, Ordering::Relaxed);
    PRESA.store(true, Ordering::Relaxed);
    let antes = retangulo(hwnd);
    let muda_tamanho = (antes.right - antes.left, antes.bottom - antes.top) != (w, h);
    ESPERADO.store(((w as i64) << 32 | h as u32 as i64) as isize, Ordering::Relaxed);
    unsafe {
        // Traço (64 x 5) ↔ painel: a região velha está em coordenadas da janela velha. Entre o redimensionar e a
        // região nova, ela aparecia fora do contorno (no canto da janela grande, ou cortando a pequena). Região
        // vazia durante a troca: no pior caso a ilha some por um quadro, nunca um pixel fora da forma.
        if muda_tamanho {
            let _ = SetWindowRgn(hwnd, Some(CreateRectRgn(0, 0, 0, 0)), false);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    let r = retangulo(hwnd);
    let dpi_janela = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd) };
    tracing::info!(
        monitor = ?(m.r.l, m.r.t, m.r.r, m.r.b), dpi_monitor = m.dpi, dpi_janela, pedido = ?(x, y, w, h),
        janela = ?(r.left, r.top, r.right - r.left, r.bottom - r.top), muda_tamanho, "casca: posicionar"
    );
}

/// Tamanho (px) que `posicionar` pediu, `w << 32 | h`: outro tamanho em WM_SIZE vai para o log (diagnóstico do
/// monitor secundário: alguém redimensionando a janela por fora da casca).
static ESPERADO: AtomicIsize = AtomicIsize::new(0);

/// Troca só a região (a forma mudou com a animação). Barato: sem mover a janela.
pub fn regiao(hwnd: HWND, dpi: u32, f: Forma) {
    let px = |v: f32| escala_f(v, dpi);
    let d = px(f.raio * 2.0).max(1);
    let (x, y, w, h) = (px(f.x), px(f.y), px(f.w), px(f.h));
    unsafe {
        // Topo reto: o arco de cima fica acima da janela, só os cantos de baixo arredondam.
        let rgn = CreateRoundRectRgn(x, y - d, x + w + 1, y + h + 1, d, d);
        let _ = SetWindowRgn(hwnd, Some(rgn), true); // a região passa a ser do sistema
    }
}

pub fn esconder(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Devolve o primeiro plano a `anterior` se a ilha o roubou (o Makepad ativa ao criar).
pub fn devolver_foco(hwnd: HWND, anterior: HWND) {
    unsafe {
        if GetForegroundWindow() == hwnd && !anterior.is_invalid() && anterior != hwnd {
            let _ = SetForegroundWindow(anterior);
        }
    }
}

/// Traz `janela` (HWND como número, vindo do `origin.janela`) para frente: restaura se minimizada e ativa.
/// O Windows só deixa um processo ativar outra janela se ele recebeu a última entrada; o clique na ilha
/// conta, mas se recusar, entra na fila de entrada do primeiro plano (AttachThreadInput) e tenta de novo.
/// `false` = janela sumiu ou o Windows recusou.
pub fn trazer_para_frente(janela: i64) -> bool {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    let h = HWND(janela as isize as *mut _);
    unsafe {
        if !IsWindow(Some(h)).as_bool() {
            return false;
        }
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if SetForegroundWindow(h).as_bool() {
            return true;
        }
        let fg = GetForegroundWindow();
        let (t_fg, t_eu) = (GetWindowThreadProcessId(fg, None), GetCurrentThreadId());
        let ligado = t_fg != 0 && t_fg != t_eu && AttachThreadInput(t_eu, t_fg, true).as_bool();
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        if ligado {
            let _ = AttachThreadInput(t_eu, t_fg, false);
        }
        ok
    }
}

pub fn primeiro_plano() -> HWND {
    unsafe { GetForegroundWindow() }
}

fn escala_f(v: f32, dpi: u32) -> i32 {
    (v * dpi as f32 / 96.0).round() as i32
}

/// Wndproc da interface antes da casca. Uma ilha por processo: recriar a janela (tela cheia) chama
/// [`soltar`] antes de destruir.
static PROC_ANTIGO: AtomicIsize = AtomicIsize::new(0);

/// O wndproc da casca continua na frente do da interface?
pub fn casca_ativa(hwnd: HWND) -> bool {
    unsafe { GetWindowLongPtrW(hwnd, GWLP_WNDPROC) == proc_ilha as *const () as isize }
}

/// Devolve o wndproc antigo e solta a posição presa. Chamar antes de destruir a janela.
pub fn soltar(hwnd: HWND) {
    crate::soltar::revogar_alvo(hwnd);
    ILHA.store(0, Ordering::Relaxed);
    let antigo = PROC_ANTIGO.swap(0, Ordering::Relaxed);
    if antigo != 0 {
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, antigo);
        }
    }
    PRESA.store(false, Ordering::Relaxed);
}

/// Com o teclado ligado (campo de texto com foco), a janela aceita ativação no clique. Desligado (padrão), o clique
/// não a ativa: a ilha nunca rouba o foco.
static FOCO_TECLADO: AtomicBool = AtomicBool::new(false);

/// Arma (`ligar`) ou desarma o foco de teclado da janela da casca (a ilha ou o exemplo que chamou `aplicar`).
/// Armar: guarda quem está na frente e tira `WS_EX_NOACTIVATE`. NÃO chama `SetForegroundWindow`: o Windows recusa
/// para processo em segundo plano. O próprio clique do usuário é que ativa, porque com o modo ligado o
/// `WM_MOUSEACTIVATE` devolve `MA_ACTIVATE`. Desarmar: volta a não ativar e devolve o foco a quem estava na frente.
/// Chamar ao entrar no campo (hover) e ao clicar/Esc fora. `false` se não há janela da casca.
pub fn foco_de_teclado(ligar: bool) -> bool {
    let Some(h) = ilha() else { return false };
    FOCO_TECLADO.store(ligar, Ordering::Relaxed);
    if ligar {
        crate::atalho::lembrar_frente();
    }
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let ex = if ligar { ex & !WS_EX_NOACTIVATE.0 } else { ex | WS_EX_NOACTIVATE.0 };
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
        // Mudança de estilo estendido só vale com SWP_FRAMECHANGED.
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
    if !ligar {
        crate::atalho::devolver_foco();
    }
    true
}

/// Acha uma janela de topo pelo título (a interface acha a sua assim, porque o Makepad não expõe o HWND).
pub fn achar_janela(titulo: &str) -> Option<HWND> {
    let t: Vec<u16> = titulo.encode_utf16().chain(Some(0)).collect();
    unsafe { FindWindowW(PCWSTR::null(), PCWSTR(t.as_ptr())) }.ok().filter(|h| !h.is_invalid())
}

unsafe extern "system" fn proc_ilha(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE if !FOCO_TECLADO.load(Ordering::Relaxed) => return LRESULT(MA_NOACTIVATE as isize),
        WM_DROPFILES => {
            crate::soltar::tratar(windows::Win32::UI::Shell::HDROP(wp.0 as _));
            return LRESULT(0);
        }
        m if m != 0 && m == crate::soltar::msg_arrastar() => {
            crate::soltar::tratar_arrasto(hwnd);
            return LRESULT(0);
        }
        WM_NCHITTEST => return LRESULT(HTCLIENT as isize),
        // Diagnóstico (ilha sem animação no monitor secundário): DPI e tamanho que não vieram da casca.
        WM_DPICHANGED => tracing::info!(dpi = wp.0 & 0xffff, "casca: WM_DPICHANGED"),
        WM_SIZE => {
            let (w, h) = ((lp.0 & 0xffff) as i64, ((lp.0 >> 16) & 0xffff) as i64);
            let esperado = ESPERADO.load(Ordering::Relaxed) as i64;
            if esperado != 0 && (w << 32 | h) != esperado {
                tracing::warn!(tamanho = ?(w, h), esperado = ?(esperado >> 32, esperado & 0xffff_ffff), "casca: janela redimensionada por fora");
            }
        }
        WM_WINDOWPOSCHANGING if PRESA.load(Ordering::Relaxed) => {
            let p = unsafe { &mut *(lp.0 as *mut WINDOWPOS) };
            if p.flags & SWP_NOMOVE != SWP_NOMOVE {
                p.x = PRESA_X.load(Ordering::Relaxed);
                p.y = PRESA_Y.load(Ordering::Relaxed);
            }
        }
        WM_STYLECHANGING if wp.0 as i32 == GWL_STYLE.0 => {
            let s = unsafe { &mut *(lp.0 as *mut STYLESTRUCT) };
            s.styleNew = (s.styleNew & !SEM_MOLDURA) | WS_POPUP.0;
        }
        _ => {}
    }
    // SAFETY: o valor veio do GWLP_WNDPROC desta janela antes da troca (0 = nenhum: DefWindowProc).
    let antigo: WNDPROC = unsafe { std::mem::transmute(PROC_ANTIGO.load(Ordering::Relaxed)) };
    unsafe { CallWindowProcW(antigo, hwnd, msg, wp, lp) }
}

/// Retângulo da janela em px físicos (para testes e log).
pub fn retangulo(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut r);
    }
    r
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::geometria::Rect;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::core::w;

    /// HDROP como o Explorer manda: DROPFILES + caminhos UTF-16 terminados em zero + zero final.
    unsafe fn hdrop(caminhos: &[&str]) -> windows::Win32::Foundation::HGLOBAL {
        use windows::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock};
        use windows::Win32::UI::Shell::DROPFILES;
        let mut nomes: Vec<u16> = caminhos.iter().flat_map(|c| c.encode_utf16().chain([0])).collect();
        nomes.push(0);
        let cab = std::mem::size_of::<DROPFILES>();
        unsafe {
            let g = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, cab + nomes.len() * 2).unwrap();
            let p = GlobalLock(g) as *mut u8;
            *(p as *mut DROPFILES) = DROPFILES { pFiles: cab as u32, fWide: true.into(), ..Default::default() };
            std::ptr::copy_nonoverlapping(nomes.as_ptr() as *const u8, p.add(cab), nomes.len() * 2);
            let _ = GlobalUnlock(g);
            g // o DragFinish do wndproc libera
        }
    }

    /// Janela de verdade, sem Makepad: confere hit-test, posição presa e estilo sem moldura.
    /// Fica fora da tela (monitor de mentira em x = -30000): não aparece nem clica em nada.
    #[test]
    fn casca_numa_janela_real() {
        unsafe {
            let inst = GetModuleHandleW(None).unwrap();
            // Redimensionar com uma região visível = a região velha aparece na janela de tamanho novo (fora do contorno).
            static REGIAO_NO_RESIZE: AtomicBool = AtomicBool::new(false);
            unsafe extern "system" fn padrao(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
                if m == WM_SIZE {
                    let mut caixa = RECT::default();
                    let tipo = unsafe { windows::Win32::Graphics::Gdi::GetWindowRgnBox(h, &mut caixa) };
                    if matches!(tipo, windows::Win32::Graphics::Gdi::SIMPLEREGION | windows::Win32::Graphics::Gdi::COMPLEXREGION) {
                        REGIAO_NO_RESIZE.store(true, Ordering::Relaxed);
                    }
                }
                unsafe { DefWindowProcW(h, m, w, l) }
            }
            let wc = WNDCLASSW { lpfnWndProc: Some(padrao), hInstance: inst.into(), lpszClassName: w!("EavelyShellTeste"), ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EavelyShellTeste"),
                w!("teste"),
                WS_OVERLAPPEDWINDOW, // com moldura, como o Makepad cria
                -30000,
                -30000,
                400,
                100,
                None,
                None,
                Some(inst.into()),
                None,
            )
            .unwrap();
            aplicar(h);
            let m = Monitor { id: 1, r: Rect { l: -30000, t: -30000, r: -28080, b: -28920 }, primario: true, dpi: 96 };
            posicionar(h, &m, (720.0, 320.0), Forma { x: 216.0, y: 0.0, w: 288.0, h: 32.0, raio: 14.0 });

            let r = retangulo(h);
            assert_eq!((r.left, r.top, r.right - r.left), (-30000 + (1920 - 720) / 2, -30000, 720));
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            assert!(ex & WS_EX_NOACTIVATE.0 != 0, "NOACTIVATE {ex:#x}");
            assert!(ex & WS_EX_TOOLWINDOW.0 != 0, "TOOLWINDOW {ex:#x}");
            // TOPMOST fica de fora: no terminal dos agentes nem uma janela sem casca vira topmost
            // (testado: exstyle 0x100).

            // Alguém tenta devolver a moldura: não entra.
            SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
            assert_eq!(GetWindowLongPtrW(h, GWL_STYLE) as u32 & (WS_THICKFRAME.0 | WS_CAPTION.0), 0);

            // Borda de cima e meio: cliente, nunca borda ou título.
            let ht = |x: i32, y: i32| SendMessageW(h, WM_NCHITTEST, None, Some(LPARAM(((y as u16 as isize) << 16) | x as u16 as isize))).0 as u32;
            assert_eq!(ht(r.left + 360, r.top), HTCLIENT);
            assert_eq!(ht(r.left + 360, r.top + 16), HTCLIENT);

            // Tentar mover: fica presa.
            let _ = SetWindowPos(h, None, r.left, r.top + 100, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            assert_eq!(retangulo(h).top, r.top);

            // Painel → traço → painel (app maximizado e a ilha revelada): nenhum redimensionar com região visível.
            posicionar_traco(h, &m);
            assert_eq!(retangulo(h).right - retangulo(h).left, 64);
            // Região do traço = o desenho: corpo e flares dentro; fundo da janela fora (a barrinha branca).
            {
                use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion};
                let rgn = CreateRectRgn(0, 0, 0, 0);
                GetWindowRgn(h, rgn);
                let dentro = |x: i32, y: i32| PtInRegion(rgn, x, y).as_bool();
                assert!(dentro(30, 4) && dentro(4, 1) && dentro(59, 1), "corpo 4..60 (cantos de baixo arredondados)");
                assert!(!dentro(3, 4) && !dentro(60, 4), "fora do corpo, embaixo");
                assert!(dentro(2, 0) && dentro(61, 0) && dentro(3, 0) && dentro(60, 0), "flares, no topo");
                assert!(!dentro(0, 4) && !dentro(63, 4) && !dentro(1, 3), "embaixo da curva do flare: fora");
                assert!(!dentro(4, 6) && !dentro(30, 5), "nada abaixo do traço");
                let _ = DeleteObject(rgn.into());
            }
            posicionar(h, &m, (720.0, 320.0), Forma { x: 216.0, y: 0.0, w: 288.0, h: 32.0, raio: 14.0 });
            assert!(!REGIAO_NO_RESIZE.load(Ordering::Relaxed), "região velha visível durante o redimensionar");
            let mut caixa = RECT::default();
            windows::Win32::Graphics::Gdi::GetWindowRgnBox(h, &mut caixa);
            // O arco de cima fica acima da janela (topo reto): a caixa começa em -2 x raio.
            assert_eq!((caixa.left, caixa.top, caixa.right, caixa.bottom), (216, -28, 504, 32), "região nova é a forma");

            // Shelf: arquivos soltos do Explorer chegam ao ouvinte (HDROP montado como o Explorer monta).
            let (tx, rx) = std::sync::mpsc::channel();
            let tx = std::sync::Mutex::new(tx);
            crate::soltar::ao_soltar(move |v| {
                let _ = tx.lock().unwrap().send(v);
            });
            assert!(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_ACCEPTFILES.0 != 0, "aceita arquivos");
            SendMessageW(h, WM_DROPFILES, Some(WPARAM(hdrop(&[r"C:\pasta\a.txt", r"C:\pasta com espaço\b é.png"]).0 as usize)), None);
            assert_eq!(
                rx.try_recv().unwrap(),
                vec![std::path::PathBuf::from(r"C:\pasta\a.txt"), std::path::PathBuf::from(r"C:\pasta com espaço\b é.png")]
            );

            // Arrasto de saída: o pedido vai pela fila da janela e o wndproc da casca o consome (sem botão
            // apertado, `arrastar` volta na hora sem entrar no laço do OLE).
            crate::soltar::arrastar_fora(h.0 as isize, std::env::temp_dir());
            assert!(crate::soltar::tem_pendente(), "pedido guardado antes do wndproc");
            let mut m = MSG::default();
            while PeekMessageW(&mut m, Some(h), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            assert!(!crate::soltar::tem_pendente(), "wndproc da casca pegou o arrasto");

            // Janela que não existe: não faz nada (o HWND vem do pipe).
            assert!(!trazer_para_frente(0x7fff_fff0));

            assert!(casca_ativa(h));
            soltar(h);
            assert!(!casca_ativa(h));
            let _ = DestroyWindow(h);
        }
    }
}
