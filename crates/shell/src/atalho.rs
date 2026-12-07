//! Atalho global de acessibilidade: traz a ilha com o foco do teclado; Esc devolve.
//! - `RegisterHotKey` numa thread própria (o WM_HOTKEY chega na fila dela). Se outro app já usa a combinação,
//!   o registro falha na hora e o erro vai para as Configurações: o usuário escolhe outra.
//! - Padrão [`PADRAO`] = Win+Alt+E. Alternativa sugerida: Ctrl+Shift+F12. Conflitos conhecidos evitados:
//!   Win+letra (quase todas do Windows), Win+Shift+letra (PowerToys, recorte), Win+Alt+R/G/B/M/T/D/K/H e
//!   PrtScn (Game Bar e Windows), Win+Alt+Espaço (PowerToys), Ctrl+Alt+letra (é o AltGr no ABNT2:
//!   AltGr+Q = /, +W = ?, +E = °), Ctrl+Shift+Espaço (VS Code).
//! - O foco: [`tomar_foco`] lembra a janela da frente e ativa a ilha (a ilha é NOACTIVATE contra o clique, mas
//!   pode ser ativada assim; o atalho conta como entrada do nosso processo, então o Windows deixa).
//!   [`devolver_foco`] volta para a janela lembrada.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetMessageW, IsWindow, MSG, PostThreadMessageW, SetForegroundWindow, WM_HOTKEY, WM_QUIT};

pub const PADRAO: &str = "Win+Alt+E";
pub const ALTERNATIVA: &str = "Ctrl+Shift+F12";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Combo {
    pub mods: u32,
    pub vk: u32,
}

/// "Win+Alt+E", "Ctrl+Shift+F12", "Ctrl+Alt+Space"... Precisa de pelo menos um modificador.
pub fn ler(s: &str) -> Result<Combo, String> {
    let mut mods = 0u32;
    let mut vk = None;
    for parte in s.split('+').map(str::trim) {
        match parte.to_ascii_lowercase().as_str() {
            "win" => mods |= MOD_WIN.0,
            "ctrl" | "control" => mods |= MOD_CONTROL.0,
            "alt" => mods |= MOD_ALT.0,
            "shift" => mods |= MOD_SHIFT.0,
            "space" | "espaço" | "espaco" => vk = Some(VK_SPACE.0 as u32),
            t if t.len() == 1 && t.chars().all(|c| c.is_ascii_alphanumeric()) => vk = Some(t.to_ascii_uppercase().as_bytes()[0] as u32),
            t if t.starts_with('f') && (1..=24).contains(&t[1..].parse::<u32>().unwrap_or(0)) => {
                vk = Some(VK_F1.0 as u32 + t[1..].parse::<u32>().unwrap() - 1)
            }
            _ => return Err(format!("atalho \"{s}\": não entendi \"{parte}\"")),
        }
    }
    let vk = vk.ok_or_else(|| format!("atalho \"{s}\": falta a tecla"))?;
    if mods == 0 {
        return Err(format!("atalho \"{s}\": precisa de Win, Ctrl, Alt ou Shift"));
    }
    Ok(Combo { mods, vk })
}

/// Atalho registrado. Soltar = desregistrar (a thread acaba).
pub struct Atalho {
    thread: u32,
    fio: Option<JoinHandle<()>>,
}

impl Atalho {
    /// Registra e chama `ao_disparar` a cada toque (na thread do atalho: não pode bloquear).
    /// `Err` se a combinação é inválida ou já tem dono (outro app).
    pub fn iniciar(texto: &str, ao_disparar: impl Fn() + Send + 'static) -> Result<Atalho, String> {
        let c = ler(texto)?;
        let (tx, rx) = std::sync::mpsc::channel();
        let texto = texto.to_string();
        let fio = std::thread::Builder::new()
            .name("eavely-atalho".into())
            .spawn(move || unsafe {
                let ok = RegisterHotKey(None, 1, HOT_KEY_MODIFIERS(c.mods | MOD_NOREPEAT.0), c.vk);
                let registrado = ok.is_ok();
                let _ = tx.send(ok.map(|_| GetCurrentThreadId()).map_err(|e| format!("atalho {texto} em uso por outro app ({e})")));
                if !registrado {
                    return;
                }
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    if m.message == WM_HOTKEY {
                        ao_disparar();
                    }
                }
                let _ = UnregisterHotKey(None, 1);
            })
            .map_err(|e| e.to_string())?;
        let thread = rx.recv().map_err(|e| e.to_string())??;
        Ok(Atalho { thread, fio: Some(fio) })
    }
}

impl Drop for Atalho {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

/// Janela da frente antes do atalho (para devolver no Esc).
static ANTERIOR: AtomicIsize = AtomicIsize::new(0);

/// Ativa a ilha (foco do teclado) e lembra quem estava na frente. `false` se o Windows recusou.
pub fn tomar_foco() -> bool {
    let Some(ilha) = crate::janela::ilha() else { return false };
    unsafe {
        let antes = GetForegroundWindow();
        if antes != ilha {
            ANTERIOR.store(antes.0 as isize, Ordering::Relaxed);
        }
        SetForegroundWindow(ilha).as_bool()
    }
}

/// Lembra quem está na frente (para `devolver_foco`), sem ativar nada. Usado quando o foco é armado pelo mouse.
pub fn lembrar_frente() {
    let Some(ilha) = crate::janela::ilha() else { return };
    let antes = unsafe { GetForegroundWindow() };
    if antes != ilha {
        ANTERIOR.store(antes.0 as isize, Ordering::Relaxed);
    }
}

/// Devolve o foco a quem estava na frente antes do atalho (se ainda existe).
pub fn devolver_foco() {
    let h = HWND(ANTERIOR.swap(0, Ordering::Relaxed) as *mut _);
    unsafe {
        if !h.is_invalid() && IsWindow(Some(h)).as_bool() {
            let _ = SetForegroundWindow(h);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_combinacoes_e_recusa_lixo() {
        assert_eq!(ler("Win+Alt+E"), Ok(Combo { mods: MOD_WIN.0 | MOD_ALT.0, vk: b'E' as u32 }));
        assert_eq!(ler("ctrl + shift + f12"), Ok(Combo { mods: MOD_CONTROL.0 | MOD_SHIFT.0, vk: VK_F12.0 as u32 }));
        assert_eq!(ler("Ctrl+Alt+Space").unwrap().vk, VK_SPACE.0 as u32);
        assert!(ler("E").is_err(), "sem modificador");
        assert!(ler("Win+Alt").is_err(), "sem tecla");
        assert!(ler("Win+Batata").is_err());
        assert!(ler("Ctrl+F25").is_err());
    }

    /// Combinação que ninguém usa: registra; a 2ª vez (conflito) falha com erro legível; soltar libera.
    #[test]
    fn conflito_e_detectado_na_hora() {
        let raro = "Ctrl+Alt+Shift+F23";
        let a = Atalho::iniciar(raro, || {}).expect("livre");
        let e = Atalho::iniciar(raro, || {}).err().expect("em uso");
        assert!(e.contains("em uso"), "{e}");
        drop(a);
        drop(Atalho::iniciar(raro, || {}).expect("liberou ao soltar"));
    }

    /// Só informa (depende do PC e de outra ilha aberta): os dois sugeridos estão livres aqui?
    #[test]
    fn padrao_e_alternativa_neste_pc() {
        for c in [PADRAO, ALTERNATIVA] {
            println!("{c}: {}", Atalho::iniciar(c, || {}).map(|_| "livre".to_string()).unwrap_or_else(|e| e));
        }
    }
}
