//! Hora local do Windows para a virada do dia (Pomodoro: foco de hoje zera à meia-noite local).
//! Só `GetLocalTime`: sem fuso à mão nem dependência de data.

use windows::Win32::System::SystemInformation::GetLocalTime;

const DIA_MS: u64 = 24 * 60 * 60 * 1000;

/// (dia local em yyyymmdd, ms até a próxima meia-noite local).
pub fn agora_local() -> (u32, u64) {
    let t = unsafe { GetLocalTime() };
    let dia = t.wYear as u32 * 10_000 + t.wMonth as u32 * 100 + t.wDay as u32;
    let do_dia = ((t.wHour as u64 * 60 + t.wMinute as u64) * 60 + t.wSecond as u64) * 1000 + t.wMilliseconds as u64;
    (dia, DIA_MS - do_dia)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dia_e_meia_noite_em_ms() {
        let (dia, ate) = agora_local();
        assert!(dia >= 20_000_000 && dia % 100 >= 1 && (dia / 100) % 100 >= 1, "yyyymmdd: {dia}");
        assert!(ate > 0 && ate <= DIA_MS, "ms até a meia-noite: {ate}");
    }
}
