//! A janela de Configurações vista de fora (ela é outro processo: `eavely.exe --config`): título por canal,
//! abrir, trazer a existente para frente e fechar. A instância única é o mutex de `eavely_common::win`.

use std::path::Path;
use std::time::{Duration, Instant};

use eavely_common::Canal;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
use windows::core::{HSTRING, PCWSTR};

/// Título da janela (e da barra dela). É por ele que se acha a janela: não pode ser "Eavely" (a casca da ilha).
pub fn titulo(canal: Canal) -> &'static str {
    match canal {
        Canal::Stable => "Eavely — Configurações",
        Canal::Dev => "Eavely — Configurações (dev)",
    }
}

/// Inicia o processo da janela. Se já há uma aberta, o processo novo só a traz para frente e sai.
pub fn abrir(exe: &Path, canal: Canal) {
    match std::process::Command::new(exe).args(["--config", "--canal", canal.nome()]).spawn() {
        // O clique foi em nós: passa ao filho o direito de ir para frente. Falha = o Windows só pisca a barra.
        Ok(filho) => unsafe {
            let _ = AllowSetForegroundWindow(filho.id());
        },
        Err(e) => tracing::error!("configurações: não abriu: {e}"),
    }
}

fn achar(titulo: &str) -> Option<HWND> {
    unsafe { FindWindowW(PCWSTR::null(), &HSTRING::from(titulo)) }.ok().filter(|h| !h.is_invalid())
}

/// Segunda chamada: restaura e ativa a janela existente. Espera até `espera` (a 1ª pode ainda estar subindo).
pub fn trazer_existente(titulo: &str, espera: Duration) -> bool {
    let inicio = Instant::now();
    loop {
        if let Some(h) = achar(titulo) {
            return crate::janela::trazer_para_frente(h.0 as i64);
        }
        if inicio.elapsed() >= espera {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Fecha a janela, se houver ("Sair" da bandeja). Só pede: o processo dela encerra sozinho.
/// Devolve o PID dele, para quem precisar esperar (reinício da atualização).
pub fn fechar(titulo: &str) -> Option<u32> {
    let h = achar(titulo)?;
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    (pid != 0).then_some(pid)
}

#[cfg(test)]
mod testes {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    #[test]
    fn titulo_por_canal() {
        assert_ne!(titulo(Canal::Stable), titulo(Canal::Dev));
        assert!(titulo(Canal::Dev).ends_with("(dev)"));
        assert_ne!(titulo(Canal::Stable), "Eavely");
    }

    /// Janela de verdade (nunca mostrada), com título próprio do teste: acha, fecha, e sem ela desiste.
    #[test]
    fn acha_e_fecha_pelo_titulo() {
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> windows::Win32::Foundation::LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        let nome = format!("Eavely teste config {}", std::process::id());
        assert!(!trazer_existente(&nome, Duration::ZERO), "não há janela");
        unsafe {
            let inst = GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst.into(), lpszClassName: w!("EavelyConfigTeste"), ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, w!("EavelyConfigTeste"), &HSTRING::from(nome.as_str()), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None).unwrap();
            assert_eq!(achar(&nome), Some(h));
            fechar(&nome);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, Some(h), 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&m);
            }
            assert!(!IsWindow(Some(h)).as_bool(), "WM_CLOSE fechou");
        }
    }
}
