//! Thread que vigia o Windows e decide onde a ilha mora.
//! - Eventos, não consulta: `SetWinEventHook` (primeiro plano, minimizar, mostrar/esconder, mover/maximizar);
//!   rajadas viram uma reavaliação por vez.
//! - Monitor com janela maximizada: a ilha vai para outro; todos ocupados = escondida, e o gancho de mouse
//!   (ligado só nesse caso) revela pela faixa de 240x6 DIP; recolhe 0,6 s depois de sair (com histerese).
//! - Tela cheia (`SHQueryUserNotificationState` ou janela cobrindo o monitor): `Plano::Destruida`.
//!
//! Publica cada [`Plano`] novo pelo canal. Quem move a janela é a thread da interface ([`crate::janela`]).

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Sender, sync_channel};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::MONITORINFOEXW;
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, EnumDisplayMonitors, GetMonitorInfoW, GetStockObject, HBRUSH, HDC, HMONITOR, MONITOR_DEFAULTTONULL,
    MONITORINFO, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, w};

use crate::geometria::{self, ATRASO_RECOLHER_MS, FAIXA, HISTERESE, Monitor, Plano, Rect};

const WM_REAVALIAR: u32 = WM_APP + 1;
const WM_REVELAR: u32 = WM_APP + 2;
const WM_RECOLHER: u32 = WM_APP + 3;
const WM_ILHA: u32 = WM_APP + 4;
const ID_RECOLHER: usize = 2;
/// Botão esquerdo pressionado (1) ou solto (0), enviado pelo gancho de clique.
const WM_ARRASTO: u32 = WM_APP + 5;
const WM_REVELAR_TRACO: u32 = WM_APP + 6;
const ID_ARRASTO: usize = 3;
/// Zona do arrasto: 240 x 60 DIP no topo do monitor da ilha (a imagem do arrasto chegando perto do notch).
const ZONA_ARRASTO: (i32, i32) = (240, 60);

// Ilha aberta: retângulo em px físicos da tela (None = fechada). O gancho de clique só existe com ele.
static ILHA: Mutex<Option<Rect>> = Mutex::new(None);
static CLIQUES: Mutex<Option<Sender<()>>> = Mutex::new(None);
/// Quanto esperar depois de o mouse sair da ilha revelada antes de recolher (ms). A interface põe
/// `ATRASO_CLIQUE_MS` com a ilha aberta por clique e `ATRASO_RECOLHER_MS` no resto.
static ATRASO_MS: AtomicU32 = AtomicU32::new(ATRASO_RECOLHER_MS);

/// Monitor escolhido nas Configurações (nome do dispositivo; vazio = automático) e a janela de controle,
/// para reavaliar quando ele muda.
static FIXO: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static CONTROLE_FIXO: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Fixa a ilha num monitor ([`listar_monitores`]); vazio = automático. Vale antes ou depois de a vigia subir.
pub fn fixar_monitor(nome: &str) {
    *FIXO.lock().unwrap_or_else(|e| e.into_inner()) = nome.to_string();
    let h = CONTROLE_FIXO.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(h as *mut _)), WM_REAVALIAR, WPARAM(0), LPARAM(0));
        }
    }
}

/// Um monitor para a tela de Configurações. `nome` é o que vai em `AcaoSistema::Monitor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InfoMonitor {
    pub nome: String,
    pub primario: bool,
    pub largura: i32,
    pub altura: i32,
}

/// Monitores ligados agora, o principal primeiro.
pub fn listar_monitores() -> Vec<InfoMonitor> {
    monitores()
        .into_iter()
        .map(|m| InfoMonitor { nome: nome_do_monitor(m.id), primario: m.primario, largura: m.r.r - m.r.l, altura: m.r.b - m.r.t })
        .collect()
}

fn nome_do_monitor(id: isize) -> String {
    let mut mi = MONITORINFOEXW::default();
    mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if !unsafe { GetMonitorInfoW(HMONITOR(id as *mut _), &mut mi.monitorInfo) }.as_bool() {
        return String::new();
    }
    let n = mi.szDevice.iter().position(|c| *c == 0).unwrap_or(mi.szDevice.len());
    String::from_utf16_lossy(&mi.szDevice[..n])
}

/// Os monitores que a ilha considera.
fn monitores_da_ilha() -> Vec<Monitor> {
    let todos = monitores();
    let fixo = FIXO.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let id = todos.iter().find(|m| !fixo.is_empty() && nome_do_monitor(m.id) == fixo).map(|m| m.id);
    geometria::so_o_fixo(todos, id)
}

/// A interface diz quanto o vigia espera para recolher a ilha revelada (ver `geometria::ATRASO_*`).
pub fn atraso_recolher(ms: u32) {
    ATRASO_MS.store(ms, Ordering::Relaxed);
}

struct Estado {
    /// Traços de dica (janelas próprias) nos monitores com app maximizado, com o monitor em que cada um está.
    dicas: Vec<(HWND, Option<Monitor>)>,
    tx: Sender<Plano>,
    pilula: (i32, i32),
    plano: Option<Plano>,
    ocupados: Vec<Monitor>,
    revelada: Option<Monitor>,
    gancho_mouse: Option<HHOOK>,
    gancho_clique: Option<HHOOK>,
    /// A ilha está visível (Em ou Traço): o gancho de clique fica ligado para ver o arrasto.
    visivel: bool,
}

thread_local! {
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
    static CONTROLE: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    // Último evento que pediu reavaliação: (nome, GetTickCount do evento), para o atraso no log.
    static ULTIMO: Cell<(&'static str, u32)> = const { Cell::new(("início", 0)) };
    static PENDENTE: Cell<bool> = const { Cell::new(false) };
    static FORA: Cell<bool> = const { Cell::new(false) };
    // Arrasto de arquivo: a imagem do arrasto (SysDragImage) está dentro da zona do notch.
    static ARRASTO_DENTRO: Cell<bool> = const { Cell::new(false) };
}

fn com<R>(f: impl FnOnce(&mut Estado) -> R) -> R {
    ESTADO.with(|e| f(e.borrow_mut().as_mut().expect("estado do vigia")))
}

pub struct Vigia {
    tid: u32,
    controle: usize,
    thread: Option<JoinHandle<()>>,
}

impl Vigia {
    /// Liga a thread. `pilula`: tamanho (DIP) da ilha revelada, para a área de hover. O 1º plano sai logo.
    pub fn iniciar(pilula: (i32, i32), tx: Sender<Plano>) -> Result<Vigia, String> {
        let (pronto_tx, pronto_rx) = sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("eavely-vigia".into())
            .spawn(move || rodar(pilula, tx, pronto_tx))
            .map_err(|e| e.to_string())?;
        let (tid, controle) = pronto_rx.recv().map_err(|_| "vigia não subiu".to_string())??;
        Ok(Vigia { tid, controle, thread: Some(thread) })
    }

    /// Força reavaliar (ex.: a janela da interface recebeu WM_DPICHANGED).
    pub fn reavaliar(&self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.controle as *mut _)), WM_DISPLAYCHANGE, WPARAM(0), LPARAM(0));
        }
    }

    /// Pedido de abrir sem o mouse (bandeja): com a ilha no traço, revela como a faixa. Senão, nada.
    pub fn revelar(&self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.controle as *mut _)), WM_REVELAR_TRACO, WPARAM(0), LPARAM(0));
        }
    }

    /// A ilha abriu (`Some(retângulo em px físicos da tela)`) ou fechou (`None`). Só com ela aberta há gancho de clique.
    pub fn ilha_aberta(&self, retangulo: Option<Rect>) {
        *ILHA.lock().unwrap_or_else(|e| e.into_inner()) = retangulo;
        unsafe {
            let _ = PostMessageW(Some(HWND(self.controle as *mut _)), WM_ILHA, WPARAM(retangulo.is_some() as usize), LPARAM(0));
        }
    }
}

/// Canal que recebe `()` a cada clique do mouse FORA do retângulo da ilha aberta (ver [`Vigia::ilha_aberta`]).
/// Chamar uma vez, antes de abrir a ilha. Só vale para cliques: o movimento continua com [`Vigia`] e a interface.
pub fn ouvir_cliques_fora(tx: Sender<()>) {
    *CLIQUES.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
}

impl Drop for Vigia {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

type Pronto = Result<(u32, usize), String>;

fn rodar(pilula: (i32, i32), tx: Sender<Plano>, pronto: std::sync::mpsc::SyncSender<Pronto>) {
    let controle = match criar_controle() {
        Ok(h) => h,
        Err(e) => {
            let _ = pronto.send(Err(e));
            return;
        }
    };
    CONTROLE.set(controle);
    CONTROLE_FIXO.store(controle.0 as isize, Ordering::Relaxed);
    ESTADO.with(|e| *e.borrow_mut() = Some(Estado { dicas: Vec::new(), tx, pilula, plano: None, ocupados: Vec::new(), revelada: None, gancho_mouse: None, gancho_clique: None, visivel: false }));
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    let ganchos = unsafe {
        Ganchos([
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(evento_janela), 0, 0, flags),
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(evento_janela), 0, 0, flags),
            SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, None, Some(evento_janela), 0, 0, flags),
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(evento_janela), 0, 0, flags),
        ])
    };
    let _ = pronto.send(Ok((unsafe { GetCurrentThreadId() }, controle.0 as usize)));
    aplicar();
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(ganchos);
    unsafe {
        for (h, _) in com(|e| std::mem::take(&mut e.dicas)) {
            let _ = DestroyWindow(h);
        }
        let _ = DestroyWindow(controle);
    }
}

unsafe extern "system" fn proc_dica(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Janela do traço de dica: preta, sem clique (camada + transparente: o clique passa para o app embaixo), sem foco.
fn criar_dica() -> Result<HWND, String> {
    unsafe {
        let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let fundo = HBRUSH(GetStockObject(BLACK_BRUSH).0);
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_dica), hInstance: inst.into(), lpszClassName: w!("EavelyDica"), hbrBackground: fundo, ..Default::default() };
        RegisterClassW(&wc); // 0 se já existe: serve a mesma classe
        let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        let h = CreateWindowExW(ex, w!("EavelyDica"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None).map_err(|e| e.to_string())?;
        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).map_err(|e| e.to_string())?;
        Ok(h)
    }
}

/// Com a ilha parada no monitor livre (nada revelado), mostra o traço no topo de cada monitor com app maximizado:
/// é onde chegar o mouse. Tela cheia, traço da própria ilha (todos ocupados) e ilha revelada: nenhum.
fn sincronizar_dicas(novo: Plano, revelada: Option<isize>) {
    let alvos: Vec<Monitor> = match novo {
        Plano::Em(m) if revelada.is_none() => com(|e| e.ocupados.iter().filter(|o| o.id != m.id).copied().collect()),
        _ => Vec::new(),
    };
    com(|e| {
        while e.dicas.len() < alvos.len() {
            match criar_dica() {
                Ok(h) => e.dicas.push((h, None)),
                Err(erro) => {
                    tracing::warn!("traço de dica não subiu: {erro}");
                    break;
                }
            }
        }
        for (i, (h, onde)) in e.dicas.iter_mut().enumerate() {
            let alvo = alvos.get(i).copied();
            if *onde == alvo {
                continue;
            }
            *onde = alvo;
            match alvo {
                Some(m) => crate::janela::dica_traco(*h, &m),
                None => unsafe {
                    let _ = ShowWindow(*h, SW_HIDE);
                },
            }
        }
    });
}

fn criar_controle() -> Result<HWND, String> {
    unsafe {
        let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_controle), hInstance: inst.into(), lpszClassName: w!("EavelyVigia"), ..Default::default() };
        RegisterClassW(&wc); // 0 se já existe (2º vigia no mesmo processo): serve a mesma classe
        // Top-level oculta (nunca mostrada), não "message-only": só top-level recebe WM_DISPLAYCHANGE.
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("EavelyVigia"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
            .map_err(|e| e.to_string())
    }
}

fn monitores() -> Vec<Monitor> {
    unsafe extern "system" fn cada(h: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<Monitor>);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(h, &mut mi).as_bool() {
                let (mut dx, mut dy) = (96, 96);
                let _ = GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
                let r = mi.rcMonitor;
                v.push(Monitor { id: h.0 as isize, r: Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }, primario: mi.dwFlags & MONITORINFOF_PRIMARY != 0, dpi: dx });
            }
        }
        true.into()
    }
    let mut v: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(cada), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|m| !m.primario);
    v
}

/// Janela visível, não minimizada, não "cloaked" (outra área de trabalho) e de OUTRO processo.
fn janela_conta(h: HWND) -> bool {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == GetCurrentProcessId() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        cloaked == 0
    }
}

fn monitores_ocupados() -> Vec<isize> {
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let v = &mut *(l.0 as *mut Vec<isize>);
            if janela_conta(h) && IsZoomed(h).as_bool() {
                let m = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
                if !m.is_invalid() && !v.contains(&(m.0 as isize)) {
                    v.push(m.0 as isize);
                }
            }
        }
        true.into()
    }
    let mut v = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(cada), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Tela cheia = a janela em PRIMEIRO PLANO cobre um monitor. O QUNS (D3D, apresentação, BUSY) só dá o motivo
/// quando essa janela já cobre: um jogo em segundo plano ou minimizado acende o BUSY e não pode esconder a ilha.
fn tela_cheia(mons: &[Monitor]) -> Option<&'static str> {
    let (d3d, apresentacao, ocupado) = unsafe {
        match SHQueryUserNotificationState() {
            Ok(QUNS_RUNNING_D3D_FULL_SCREEN) => (true, false, false),
            Ok(QUNS_PRESENTATION_MODE) => (false, true, false),
            Ok(QUNS_BUSY) => (false, false, true),
            _ => (false, false, false),
        }
    };
    motivo_tela_cheia(primeiro_plano_cobre(mons), d3d, apresentacao, ocupado)
}

/// Pura: sem a janela de primeiro plano cobrindo um monitor, nunca é tela cheia.
fn motivo_tela_cheia(cobre: bool, d3d: bool, apresentacao: bool, ocupado: bool) -> Option<&'static str> {
    if !cobre {
        return None;
    }
    if d3d {
        Some("D3D em tela cheia")
    } else if apresentacao {
        Some("modo apresentação")
    } else if ocupado {
        Some("app em tela cheia (QUNS_BUSY)")
    } else {
        Some("janela cobre o monitor (sem borda)")
    }
}

/// A janela de primeiro plano (não a área de trabalho, não a própria ilha) cobre algum monitor inteiro.
/// Maximizada com a barra visível não cobre: o retângulo dela é menor que o do monitor.
fn primeiro_plano_cobre(mons: &[Monitor]) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == GetShellWindow() || !janela_conta(fg) {
            return false;
        }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(fg, &mut cls) as usize;
        if matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "Progman" | "WorkerW") {
            return false; // área de trabalho
        }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() {
            return false;
        }
        geometria::cobre_monitor(&Rect { l: r.left, t: r.top, r: r.right, b: r.bottom }, mons)
    }
}

fn aplicar() {
    let mons = monitores_da_ilha();
    let ocupados = monitores_ocupados();
    let revelada = com(|e| {
        // Revelada num monitor que saiu da lista (mudou a escolha): esquece, senão trava a faixa.
        if e.revelada.is_some_and(|r| !mons.iter().any(|m| m.id == r.id)) {
            e.revelada = None;
        }
        e.ocupados = mons.iter().filter(|m| ocupados.contains(&m.id)).copied().collect();
        e.revelada.map(|r| r.id)
    });
    let novo = geometria::decidir(&mons, &ocupados, tela_cheia(&mons), revelada);
    let (evento, quando) = ULTIMO.get();
    let atraso = if quando == 0 { 0 } else { unsafe { GetTickCount() }.wrapping_sub(quando) };
    let mudou = com(|e| {
        e.visivel = matches!(novo, Plano::Em(_) | Plano::Traco(_));
        let mudou = e.plano != Some(novo);
        if mudou {
            e.plano = Some(novo);
            let _ = e.tx.send(novo);
        }
        mudou
    });
    if mudou {
        tracing::info!(?novo, evento, atraso_ms = atraso, "plano da ilha");
    }
    sincronizar_dicas(novo, revelada);
    atualizar_gancho_mouse();
    sincronizar_gancho_clique();
}

/// O gancho de clique (botão esquerdo/direito) fica ligado enquanto a ilha está visível (Em ou Traço) ou aberta
/// (ilha com retângulo). Escondida ou em tela cheia, desliga: sem custo.
fn sincronizar_gancho_clique() {
    let aberta = ILHA.lock().unwrap_or_else(|e| e.into_inner()).is_some();
    let (quer, tem) = com(|e| (e.visivel || aberta, e.gancho_clique.is_some()));
    unsafe {
        if quer && !tem {
            let g = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho_clique), None, 0).ok();
            com(|e| e.gancho_clique = g);
        } else if !quer && tem
            && let Some(g) = com(|e| e.gancho_clique.take())
        {
            let _ = UnhookWindowsHookEx(g);
        }
    }
}

/// Dispara a checagem do arrasto enquanto o botão esquerdo está pressionado (timer só nesse intervalo).
fn arrasto_botao(pressionado: bool) {
    let h = CONTROLE.get();
    unsafe {
        let _ = PostMessageW(Some(h), WM_ARRASTO, WPARAM(pressionado as usize), LPARAM(0));
    }
}

/// Com o botão pressionado: se a imagem do arrasto do Windows (SysDragImage) está na zona do notch, avisa a
/// UI (abre no File shelf); ao sair da zona, avisa de novo. Sem arrasto de shell, não faz nada.
fn verificar_arrasto() {
    let Some(Plano::Em(m) | Plano::Traco(m)) = com(|e| e.plano) else { return };
    let imagem = unsafe { FindWindowW(w!("SysDragImage"), None) }.is_ok_and(|h| !h.is_invalid());
    if !imagem {
        return;
    }
    let mut p = POINT::default();
    if unsafe { GetCursorPos(&mut p) }.is_err() {
        return;
    }
    let dentro = geometria::no_topo(p.x, p.y, &m, ZONA_ARRASTO);
    if dentro != ARRASTO_DENTRO.get() {
        ARRASTO_DENTRO.set(dentro);
        crate::soltar::avisar_arrasto(dentro);
    }
}

/// O gancho de mouse só existe enquanto há monitor ocupado: é o único jeito de ver a faixa sem uma
/// janela que roube os cliques no topo das janelas maximizadas (abas do navegador).
fn atualizar_gancho_mouse() {
    let (precisa, tem) = com(|e| (!e.ocupados.is_empty(), e.gancho_mouse.is_some()));
    unsafe {
        if precisa && !tem {
            let g = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho_mouse), None, 0).ok();
            com(|e| e.gancho_mouse = g);
        } else if !precisa
            && tem
            && let Some(g) = com(|e| e.gancho_mouse.take())
        {
            let _ = UnhookWindowsHookEx(g);
        }
    }
}

unsafe extern "system" fn gancho_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Rápido: só compara números e posta mensagem, e só nas transições.
    if code >= 0 && wp.0 as u32 == WM_MOUSEMOVE {
        let ms = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        let _ = ESTADO.try_with(|e| {
            let Ok(e) = e.try_borrow() else { return };
            let Some(e) = e.as_ref() else { return };
            // shortcut: enumera os monitores a cada movimento, mas só enquanto há monitor ocupado (o gancho
            // só existe aí). Se pesar no medir.ps1, guardar a lista no Estado e renovar em WM_DISPLAYCHANGE.
            let (x, y) = geometria::prender_ponto(ms.pt.x, ms.pt.y, &monitores());
            let c = Some(CONTROLE.get());
            if let Some(r) = e.revelada {
                let estava_fora = FORA.get();
                let margem = if estava_fora { 0 } else { HISTERESE };
                // Dentro = a faixa/pílula do hover OU o retângulo real da ilha aberta (ela é maior que a pílula).
                let na_ilha = dentro_da_ilha(ILHA.try_lock().ok().and_then(|g| *g), x, y, margem);
                let fora = !na_ilha && !geometria::na_area(x, y, &r, e.pilula, margem);
                if FORA.replace(fora) != fora {
                    unsafe {
                        let _ = PostMessageW(c, WM_RECOLHER, WPARAM(fora as usize), LPARAM(0));
                    }
                }
            } else if let Some(m) = e.ocupados.iter().find(|m| geometria::no_topo(x, y, m, FAIXA)) {
                unsafe {
                    let _ = PostMessageW(c, WM_REVELAR, WPARAM(m.id as usize), LPARAM(0));
                }
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

/// Fora do retângulo (bordas: esquerda/topo dentro, direita/base fora, como `RECT`).
fn fora_do_retangulo(r: &Rect, x: i32, y: i32) -> bool {
    x < r.l || x >= r.r || y < r.t || y >= r.b
}

/// Dentro do retângulo real da ilha aberta, com a margem de histerese. Sem ilha aberta: não.
fn dentro_da_ilha(ilha: Option<Rect>, x: i32, y: i32, margem: i32) -> bool {
    ilha.is_some_and(|q| !fora_do_retangulo(&Rect { l: q.l - margem, t: q.t - margem, r: q.r + margem, b: q.b + margem }, x, y))
}

unsafe extern "system" fn gancho_clique(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Rápido: compara e manda pelo canal, sem bloquear (try_lock). Sempre passa o clique adiante.
    if code >= 0 && (wp.0 as u32 == WM_LBUTTONDOWN || wp.0 as u32 == WM_LBUTTONUP) {
        arrasto_botao(wp.0 as u32 == WM_LBUTTONDOWN);
    }
    if code >= 0 && (wp.0 as u32 == WM_LBUTTONDOWN || wp.0 as u32 == WM_RBUTTONDOWN) {
        let ms = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        let fora = ILHA.try_lock().ok().and_then(|g| *g).is_some_and(|r| fora_do_retangulo(&r, ms.pt.x, ms.pt.y));
        if fora && let Ok(g) = CLIQUES.try_lock() && let Some(tx) = g.as_ref() {
            let _ = tx.send(());
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

unsafe extern "system" fn evento_janela(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, filho: i32, _: u32, quando: u32) {
    if obj != OBJID_WINDOW.0 || filho != CHILDID_SELF as i32 || h.is_invalid() || unsafe { GetAncestor(h, GA_ROOT) } != h {
        return;
    }
    let nome = match ev {
        EVENT_SYSTEM_FOREGROUND => "primeiro plano",
        EVENT_SYSTEM_MINIMIZESTART => "minimizou",
        EVENT_SYSTEM_MINIMIZEEND => "restaurou",
        EVENT_OBJECT_SHOW => "mostrou",
        EVENT_OBJECT_HIDE => "escondeu",
        EVENT_OBJECT_DESTROY => "fechou",
        EVENT_OBJECT_LOCATIONCHANGE => "moveu/maximizou",
        _ => return,
    };
    if !PENDENTE.replace(true) {
        ULTIMO.set((nome, quando));
        unsafe {
            let _ = PostMessageW(Some(CONTROLE.get()), WM_REAVALIAR, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn proc_controle(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_REAVALIAR => {
            PENDENTE.set(false);
            aplicar();
        }
        WM_REVELAR_TRACO => {
            if let Some(Plano::Traco(m)) = com(|e| e.plano) {
                unsafe {
                    let _ = PostMessageW(Some(h), WM_REVELAR, WPARAM(m.id as usize), LPARAM(0));
                }
            }
        }
        WM_REVELAR => {
            if let Some(m) = monitores().into_iter().find(|m| m.id == wp.0 as isize) {
                com(|e| e.revelada = Some(m));
                FORA.set(false);
                unsafe {
                    let _ = KillTimer(Some(h), ID_RECOLHER);
                }
                ULTIMO.set(("mouse na faixa", unsafe { GetTickCount() }));
                aplicar();
            }
        }
        // wp = 1: saiu da área → recolhe depois de `ATRASO_MS` (1 s; 4 s se foi aberta por clique); 0: voltou → cancela.
        WM_RECOLHER => unsafe {
            if wp.0 == 1 {
                SetTimer(Some(h), ID_RECOLHER, ATRASO_MS.load(Ordering::Relaxed), None);
            } else {
                let _ = KillTimer(Some(h), ID_RECOLHER);
            }
        },
        WM_TIMER if wp.0 == ID_RECOLHER => {
            unsafe {
                let _ = KillTimer(Some(h), ID_RECOLHER);
            }
            if com(|e| e.revelada.take()).is_some() {
                ULTIMO.set(("0,6 s fora da ilha revelada", unsafe { GetTickCount() }));
                aplicar();
            }
        }
        // A ilha abriu/fechou (ILHA já está atualizada): o gancho de clique segue visível ou aberta.
        WM_ILHA => sincronizar_gancho_clique(),
        WM_ARRASTO => unsafe {
            if wp.0 == 1 {
                SetTimer(Some(h), ID_ARRASTO, 80, None);
            } else {
                // Soltou o botão: para de checar; quem recebe o soltar é o OLE (Drop).
                let _ = KillTimer(Some(h), ID_ARRASTO);
                ARRASTO_DENTRO.set(false);
            }
        },
        WM_TIMER if wp.0 == ID_ARRASTO => verificar_arrasto(),
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            ULTIMO.set(("monitores/DPI mudaram", unsafe { GetTickCount() }));
            com(|e| e.plano = None); // força publicar de novo com o DPI novo
            aplicar();
        }
        _ => return unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
    LRESULT(0)
}

/// Os 4 WinEvents e o gancho de mouse: nada fica solto ao sair, nem em pânico.
struct Ganchos([HWINEVENTHOOK; 4]);

impl Drop for Ganchos {
    fn drop(&mut self) {
        unsafe {
            for g in self.0 {
                if !g.is_invalid() {
                    let _ = UnhookWinEvent(g);
                }
            }
        }
        let hooks = ESTADO.try_with(|e| e.try_borrow_mut().ok().and_then(|mut e| e.as_mut().map(|e| (e.gancho_mouse.take(), e.gancho_clique.take()))));
        if let Ok(Some((mouse, clique))) = hooks {
            for g in [mouse, clique].into_iter().flatten() {
                unsafe {
                    let _ = UnhookWindowsHookEx(g);
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Duration;

    #[test]
    fn clique_dentro_da_ilha_nao_conta_e_fora_conta() {
        let r = Rect { l: 10, t: 10, r: 20, b: 20 };
        assert!(!fora_do_retangulo(&r, 10, 10), "canto de cima-esquerda é dentro");
        assert!(!fora_do_retangulo(&r, 19, 19), "último pixel dentro");
        assert!(fora_do_retangulo(&r, 20, 10), "direita é fora (RECT)");
        assert!(fora_do_retangulo(&r, 20, 20), "base é fora (RECT)");
        assert!(fora_do_retangulo(&r, 9, 15), "esquerda fora");
        assert!(fora_do_retangulo(&r, 15, 9), "acima fora");
    }

    /// Jogo em segundo plano (BUSY/D3D ligados, mas a primeira não cobre): não é tela cheia.
    #[test]
    fn busy_sem_primeiro_plano_cobrindo_nao_e_tela_cheia() {
        assert_eq!(motivo_tela_cheia(false, false, false, true), None, "BUSY sozinho (jogo em 2º plano)");
        assert_eq!(motivo_tela_cheia(false, true, false, true), None, "D3D sem cobrir");
        assert_eq!(motivo_tela_cheia(false, false, true, false), None, "apresentação sem cobrir");
        assert_eq!(motivo_tela_cheia(false, false, false, false), None);
    }

    #[test]
    fn primeiro_plano_que_cobre_e_tela_cheia_com_o_motivo() {
        assert_eq!(motivo_tela_cheia(true, true, false, true), Some("D3D em tela cheia"));
        assert_eq!(motivo_tela_cheia(true, false, true, false), Some("modo apresentação"));
        assert_eq!(motivo_tela_cheia(true, false, false, true), Some("app em tela cheia (QUNS_BUSY)"));
        assert_eq!(motivo_tela_cheia(true, false, false, false), Some("janela cobre o monitor (sem borda)"));
    }

    #[test]
    fn monitor_fixo_pelo_nome() {
        let lista = listar_monitores();
        let Some(m) = lista.last() else { return }; // sem tela: nada a conferir
        assert!(m.nome.contains("DISPLAY") && m.largura > 0, "{m:?}");
        fixar_monitor(&m.nome);
        let so = monitores_da_ilha();
        assert_eq!((so.len(), nome_do_monitor(so[0].id)), (1, m.nome.clone()));
        fixar_monitor("nao-existe");
        assert_eq!(monitores_da_ilha().len(), lista.len(), "desligado = automático");
        fixar_monitor("");
    }

    #[test]
    fn dentro_da_ilha_aberta_conta_como_dentro() {
        let r = Rect { l: 100, t: 0, r: 700, b: 300 };
        assert!(dentro_da_ilha(Some(r), 400, 200, 0), "no meio da ilha aberta");
        assert!(!dentro_da_ilha(Some(r), 800, 200, 0), "fora da ilha");
        assert!(dentro_da_ilha(Some(r), 702, 200, 4), "a margem de histerese segura a saída");
        assert!(!dentro_da_ilha(None, 400, 200, 0), "sem ilha aberta, nada é dentro");
    }

    #[test]
    fn publica_o_primeiro_plano_e_desliga_limpo() {
        let (tx, rx) = std::sync::mpsc::channel();
        let v = Vigia::iniciar((288, 32), tx).unwrap();
        let p = rx.recv_timeout(Duration::from_secs(2)).expect("1º plano");
        // Depende da tela do PC; só não pode ficar mudo.
        assert!(matches!(p, Plano::Em(_) | Plano::Traco(_) | Plano::Escondida | Plano::Destruida(_)));
        v.reavaliar();
        let p2 = rx.recv_timeout(Duration::from_secs(2)).expect("reavaliar publica de novo");
        assert_eq!(std::mem::discriminant(&p), std::mem::discriminant(&p2));
        drop(v); // tem que voltar: join da thread
    }
}
