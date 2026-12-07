//! Qual janela é o terminal do agente ("Responder no terminal" e "Abrir terminal" trazem ela para frente).
//! Roda no `eavely-cli`, que é filho do agente, e vai no `origin.janela` do protocolo:
//! 1. A janela do console do cli. No conhost clássico é a própria janela. No Windows Terminal (ConPTY) é uma
//!    janela escondida cujo dono é a janela do terminal: sobe pelo dono.
//! 2. Senão, sobe a árvore de processos (cli → shell → agente → ...) até o primeiro com janela visível de topo:
//!    Windows Terminal, VS Code, o próprio Maestri (dentro dele, o Maestri vem para frente; focar o terminal certo
//!    espera o Maestri ter um comando para isso).

use std::collections::HashMap;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Console::GetConsoleWindow;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GA_ROOTOWNER, GW_OWNER, GetAncestor, GetWindow, GetWindowThreadProcessId, IsWindowVisible};
use windows::core::BOOL;

/// Até onde subir na árvore de processos.
const MAX_SUBIDA: usize = 12;

/// HWND (como número) da janela do terminal deste processo, se achar.
pub fn janela_do_terminal() -> Option<isize> {
    pelo_console().or_else(pela_arvore).map(|h| h.0 as isize)
}

fn pelo_console() -> Option<HWND> {
    unsafe {
        let c = GetConsoleWindow();
        if c.is_invalid() {
            return None;
        }
        if IsWindowVisible(c).as_bool() {
            return Some(c); // conhost clássico
        }
        // ConPTY: a janela escondida tem como dono a janela do terminal.
        let dono = GetWindow(c, GW_OWNER).ok()?;
        let raiz = GetAncestor(dono, GA_ROOTOWNER);
        let h = if raiz.is_invalid() { dono } else { raiz };
        IsWindowVisible(h).as_bool().then_some(h)
    }
}

fn pela_arvore() -> Option<HWND> {
    let pais = pais()?;
    let mut pid = unsafe { GetCurrentProcessId() };
    for _ in 0..MAX_SUBIDA {
        pid = *pais.get(&pid)?;
        if pid == 0 {
            return None;
        }
        if let Some(h) = janela_visivel_de(pid) {
            return Some(h);
        }
    }
    None
}

/// pid → pid do pai, de todos os processos.
fn pais() -> Option<HashMap<u32, u32>> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut m = HashMap::new();
        let mut mais = Process32FirstW(snap, &mut e).is_ok();
        while mais {
            m.insert(e.th32ProcessID, e.th32ParentProcessID);
            mais = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        Some(m)
    }
}

/// Primeira janela de topo, visível e sem dono, do processo `pid`.
fn janela_visivel_de(pid: u32) -> Option<HWND> {
    struct Busca {
        pid: u32,
        achou: Option<HWND>,
    }
    unsafe extern "system" fn cada(h: HWND, l: LPARAM) -> BOOL {
        let b = unsafe { &mut *(l.0 as *mut Busca) };
        let mut p = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
        let sem_dono = unsafe { GetWindow(h, GW_OWNER) }.is_err();
        if p == b.pid && sem_dono && unsafe { IsWindowVisible(h) }.as_bool() {
            b.achou = Some(h);
            return false.into(); // para
        }
        true.into()
    }
    let mut b = Busca { pid, achou: None };
    // SAFETY: `b` vive durante a chamada síncrona do EnumWindows.
    let _ = unsafe { EnumWindows(Some(cada), LPARAM(&mut b as *mut Busca as isize)) };
    b.achou
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn arvore_tem_o_proprio_processo_e_nao_trava() {
        let pais = pais().unwrap();
        assert!(pais.contains_key(&unsafe { GetCurrentProcessId() }));
        // Num terminal (ou no Maestri) acha alguma janela; num serviço sem janela, None. Nunca trava.
        let t = std::time::Instant::now();
        let j = janela_do_terminal();
        println!("janela do terminal: {j:?} em {:?}", t.elapsed());
        assert!(t.elapsed() < std::time::Duration::from_millis(500));
    }

    #[test]
    fn processo_sem_janela_nao_acha() {
        assert_eq!(janela_visivel_de(u32::MAX - 7), None);
    }
}
