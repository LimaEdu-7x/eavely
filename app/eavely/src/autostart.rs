//! Iniciar com o Windows, por canal: um valor na chave Run do usuário (HKCU, sem admin).
//! `Eavely` (estável) e `Eavely Dev`: os dois canais instalados juntos não se pisam.
//! O valor guarda o caminho do exe + `--autostart`. `ligado` só diz sim se aponta para ESTE exe.

use std::path::Path;

use eavely_common::Canal;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW};
use windows::core::HSTRING;

/// Chave do Windows. Os testes usam outra, descartável.
pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn nome(canal: Canal) -> &'static str {
    match canal {
        Canal::Stable => "Eavely",
        Canal::Dev => "Eavely Dev",
    }
}

/// Com o canal: sem ele o Dev instalado abriria como estável no login.
fn comando(canal: Canal, exe: &Path) -> String {
    format!("\"{}\" --autostart --canal {}", exe.display(), canal.nome())
}

pub fn ligar(chave: &str, canal: Canal, exe: &Path) -> Result<(), String> {
    let valor: Vec<u16> = comando(canal, exe).encode_utf16().chain([0]).collect();
    // SAFETY: strings terminadas em zero e buffer com o tamanho em bytes, vivos durante a chamada.
    let r = unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(chave), &HSTRING::from(nome(canal)), REG_SZ.0, Some(valor.as_ptr().cast()), (valor.len() * 2) as u32)
    };
    if r == ERROR_SUCCESS { Ok(()) } else { Err(format!("autostart: não gravou ({r:?})")) }
}

pub fn desligar(chave: &str, canal: Canal) -> Result<(), String> {
    // SAFETY: strings vivas durante a chamada.
    let r = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(chave), &HSTRING::from(nome(canal))) };
    // Já desligado também é sucesso.
    if r == ERROR_SUCCESS || r.0 == 2 { Ok(()) } else { Err(format!("autostart: não apagou ({r:?})")) }
}

/// Ligado e apontando para `exe`.
pub fn ligado(chave: &str, canal: Canal, exe: &Path) -> bool {
    let mut buf = [0u16; 1024];
    let mut tam = (buf.len() * 2) as u32;
    // SAFETY: buffer e tamanho em bytes coerentes; RRF_RT_REG_SZ garante terminação em zero.
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(chave),
            &HSTRING::from(nome(canal)),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut tam),
        )
    };
    if r != ERROR_SUCCESS {
        return false;
    }
    let n = (tam as usize / 2).saturating_sub(1);
    String::from_utf16_lossy(&buf[..n]).eq_ignore_ascii_case(&comando(canal, exe))
}

#[cfg(test)]
mod testes {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn comando_leva_o_canal() {
        let exe = Path::new(r"C:\x\eavely.exe");
        assert_eq!(comando(Canal::Dev, exe), r#""C:\x\eavely.exe" --autostart --canal dev"#);
    }

    #[test]
    fn liga_confere_e_desliga_por_canal() {
        // Chave descartável, nunca a Run de verdade.
        let chave = format!(r"Software\EavelyTeste-{}", std::process::id());
        let exe = Path::new(r"C:\Program Files\Eavely\eavely.exe");
        assert!(!ligado(&chave, Canal::Stable, exe));
        ligar(&chave, Canal::Stable, exe).unwrap();
        assert!(ligado(&chave, Canal::Stable, exe));
        assert!(!ligado(&chave, Canal::Dev, exe), "um canal não liga o outro");
        assert!(!ligado(&chave, Canal::Stable, Path::new(r"C:\outro\eavely.exe")), "aponta para outro exe");
        desligar(&chave, Canal::Stable).unwrap();
        desligar(&chave, Canal::Stable).unwrap(); // de novo: sem erro
        assert!(!ligado(&chave, Canal::Stable, exe));
        // SAFETY: apaga só a chave que o teste criou.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(chave.as_str())) };
    }
}
