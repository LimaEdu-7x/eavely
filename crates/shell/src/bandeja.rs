//! Ícone na área de notificação: clique esquerdo abre a ilha; o direito mostra Abrir, Configurações e Sair.
//! Não forçamos ficar visível (o Windows 11 põe ícones novos nos ocultos).
//! Thread própria com uma janela escondida de topo: o `TaskbarCreated` (Explorer reiniciou) é um broadcast,
//! que janela só de mensagens (`HWND_MESSAGE`) não recebe.

use std::cell::RefCell;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    Abrir,
    Configuracoes,
    Sair,
}

/// Mensagem que o Shell manda para a nossa janela com o evento do mouse no ícone (`lParam`).
const WM_ICONE: u32 = WM_APP + 1;
const ID: u32 = 1;
const MENU: [Comando; 3] = [Comando::Abrir, Comando::Configuracoes, Comando::Sair];

struct Estado {
    icone: HICON,
    dica: String,
    rotulos: [Vec<u16>; 3],
    /// `RegisterWindowMessageW("TaskbarCreated")`.
    recriar: u32,
    ao: Box<dyn Fn(Comando)>,
}

thread_local! {
    static ESTADO: RefCell<Option<std::rc::Rc<Estado>>> = const { RefCell::new(None) };
}

/// Ícone vivo. Soltar = tirar da bandeja e encerrar a thread.
pub struct Bandeja {
    janela: isize,
    fio: Option<JoinHandle<()>>,
}

impl Bandeja {
    /// `rotulos` na ordem Abrir, Configurações, Sair. `ao` roda na thread da bandeja: não pode bloquear.
    pub fn iniciar(dica: String, rotulos: [String; 3], ao: impl Fn(Comando) + Send + 'static) -> Result<Bandeja, String> {
        let (tx, rx) = sync_channel(1);
        let fio = std::thread::Builder::new()
            .name("eavely-bandeja".into())
            .spawn(move || unsafe {
                let janela = match criar_janela() {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let estado = std::rc::Rc::new(Estado {
                    icone: icone(GetSystemMetrics(SM_CXSMICON).max(16)),
                    dica,
                    rotulos: rotulos.map(|r| r.encode_utf16().chain([0]).collect()),
                    recriar: RegisterWindowMessageW(w!("TaskbarCreated")),
                    ao: Box::new(ao),
                });
                ESTADO.set(Some(estado.clone()));
                // Falha aqui (Explorer ainda subindo no autostart) se resolve no TaskbarCreated.
                if !por(janela, &estado) {
                    tracing::warn!("bandeja: o Shell recusou o ícone; espera o TaskbarCreated");
                }
                let _ = tx.send(Ok(janela.0 as isize));
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    DispatchMessageW(&m);
                }
                let _ = DestroyIcon(estado.icone);
            })
            .map_err(|e| e.to_string())?;
        let janela = rx.recv().map_err(|e| e.to_string())??;
        Ok(Bandeja { janela, fio: Some(fio) })
    }
}

impl Drop for Bandeja {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.janela as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

unsafe fn criar_janela() -> Result<HWND, String> {
    unsafe {
        let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("EavelyBandeja"), ..Default::default() };
        RegisterClassW(&wc); // 0 se já existe: serve a mesma classe
        // Título vazio: a interface acha a janela dela pelo título "Eavely".
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("EavelyBandeja"), PCWSTR::null(), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None)
            .map_err(|e| e.to_string())
    }
}

fn dados(janela: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: janela, uID: ID, ..Default::default() }
}

fn por(janela: HWND, e: &Estado) -> bool {
    let mut d = dados(janela);
    d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    d.uCallbackMessage = WM_ICONE;
    d.hIcon = e.icone;
    for (destino, c) in d.szTip.iter_mut().take(127).zip(e.dica.encode_utf16()) {
        *destino = c;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &d).as_bool() }
}

unsafe fn menu(janela: HWND, e: &Estado) -> Option<Comando> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        for (i, rotulo) in e.rotulos.iter().enumerate() {
            let _ = AppendMenuW(m, MF_STRING, i + 1, PCWSTR(rotulo.as_ptr()));
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sem o SetForegroundWindow + WM_NULL o menu não fecha ao clicar fora (KB135788).
        let _ = SetForegroundWindow(janela);
        let escolha = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, None, janela, None).0;
        let _ = PostMessageW(Some(janela), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        MENU.get((escolha as usize).checked_sub(1)?).copied()
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // `Rc` clonado antes de agir: o menu tem laço próprio e reentra neste proc.
    let estado = ESTADO.with(|e| e.borrow().clone());
    match (msg, estado) {
        (WM_ICONE, Some(e)) => {
            let comando = match lp.0 as u32 {
                WM_LBUTTONUP => Some(Comando::Abrir),
                WM_RBUTTONUP => unsafe { menu(h, &e) },
                _ => None,
            };
            if let Some(c) = comando {
                (e.ao)(c);
            }
            LRESULT(0)
        }
        (m, Some(e)) if m == e.recriar => {
            por(h, &e);
            LRESULT(0)
        }
        (WM_CLOSE, _) => {
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &dados(h));
                let _ = DestroyWindow(h);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// Logo simplificada para a bandeja (arte do autor do Eavely, todos os direitos reservados: NOTICE).
const ICONE: &[u8] = include_bytes!("../../../assets/eavely-tray.ico");

/// Imagem do `.ico` do tamanho pedido: a menor que seja ao menos `n` (senão a maior), em PNG ou BMP.
fn imagem(ico: &[u8], n: i32) -> Option<&[u8]> {
    let quantas = u16::from_le_bytes(ico.get(4..6)?.try_into().ok()?) as usize;
    let entradas: Vec<(i32, &[u8])> = (0..quantas)
        .filter_map(|i| {
            let e = ico.get(6 + 16 * i..22 + 16 * i)?;
            let lado = if e[0] == 0 { 256 } else { e[0] as i32 };
            let tam = u32::from_le_bytes(e[8..12].try_into().ok()?) as usize;
            let pos = u32::from_le_bytes(e[12..16].try_into().ok()?) as usize;
            Some((lado, ico.get(pos..pos.checked_add(tam)?)?))
        })
        .collect();
    let serve = entradas.iter().filter(|(l, _)| *l >= n).min_by_key(|(l, _)| *l);
    serve.or_else(|| entradas.iter().max_by_key(|(l, _)| *l)).map(|(_, b)| *b)
}

fn icone(n: i32) -> HICON {
    // 0x00030000: versão do formato de ícone que a API pede.
    imagem(ICONE, n).and_then(|b| unsafe { CreateIconFromResourceEx(b, true, 0x0003_0000, n, n, LR_DEFAULTCOLOR) }.ok()).unwrap_or_default()
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Janela e proc de verdade, sem mexer em ícone de ninguém além do deste processo de teste.
    #[test]
    fn clique_chama_abrir_e_soltar_encerra() {
        let (tx, rx) = std::sync::mpsc::channel();
        let b = Bandeja::iniciar("Eavely (teste)".into(), ["a".into(), "c".into(), "s".into()], move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        let h = HWND(b.janela as *mut _);
        unsafe {
            SendMessageW(h, WM_ICONE, Some(WPARAM(ID as usize)), Some(LPARAM(WM_MOUSEMOVE as isize)));
            SendMessageW(h, WM_ICONE, Some(WPARAM(ID as usize)), Some(LPARAM(WM_LBUTTONUP as isize)));
        }
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(2)), Ok(Comando::Abrir));
        assert!(rx.try_recv().is_err(), "mover o mouse não abre nada");
        drop(b);
        assert!(!unsafe { IsWindow(Some(h)) }.as_bool());
    }

    #[test]
    fn icone_sai_do_ico_nos_tamanhos_da_bandeja() {
        // 100 %, 125 %, 150 %, 200 % e um acima do maior que o arquivo tem.
        for n in [16, 20, 24, 32, 48] {
            let b = imagem(ICONE, n).unwrap();
            assert_eq!(&b[1..4], b"PNG");
            let lado = u32::from_be_bytes(b[16..20].try_into().unwrap()) as i32;
            assert_eq!(lado, n.min(32), "pedido {n}");
            assert!(!icone(n).is_invalid(), "pedido {n}");
        }
        assert!(imagem(&ICONE[..40], 16).is_none(), "arquivo cortado não estoura");
    }
}
