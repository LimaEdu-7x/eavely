//! Som de aviso do Windows (fim de fase do Pomodoro): o som de sistema "SystemAsterisk" (alias, sem arquivo),
//! assíncrono. Discreto de propósito: o Windows já traz o volume e o timbre que o usuário escolheu.

use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
use windows::core::w;

/// Toca o aviso do sistema. Não bloqueia; se o som estiver desligado no Windows, não faz nada.
pub fn fim_de_fase() {
    unsafe {
        let _ = PlaySoundW(w!("SystemAsterisk"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
    }
}
