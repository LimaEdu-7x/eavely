//! Win32 do common: SID do usuário e trava de instância única.
//!
//! `sid_do_token` adaptado de coucou-hook (MIT, Copyright (c) 2026 Louis Raillé,
//! github.com/Louis-CFM/coucou, windows/hook/src/win.rs do commit 202082ee),

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR};

use crate::Canal;

/// SID do usuário deste processo (`S-1-5-21-…`).
pub fn sid_atual() -> Option<String> {
    unsafe { sid_do_token(GetCurrentProcess()) }
}

/// SID por trás de um handle de processo (emprestado, não é fechado).
pub(crate) unsafe fn sid_do_token(processo: HANDLE) -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(processo, TOKEN_QUERY, &mut token).ok()?;
        let mut tam = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut tam);
        let mut buf = vec![0u8; tam as usize];
        let ok = tam > 0 && GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), tam, &mut tam).is_ok();
        let _ = CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut texto = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut texto).ok()?;
        let sid = texto.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(texto.0.cast())));
        sid
    }
}

/// Trava de instância única. Solta ao cair (o Windows também solta se o processo morrer).
#[derive(Debug)]
pub struct Trava(HANDLE);

impl Drop for Trava {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ErroTrava {
    /// Já existe uma ilha aberta neste canal.
    JaAberta,
    Sistema(String),
}

/// Pega a trava do canal para o usuário atual. A 2ª instância do mesmo canal recebe `JaAberta`.
pub fn travar(canal: Canal) -> Result<Trava, ErroTrava> {
    let sid = sid_atual().ok_or(ErroTrava::Sistema("sem SID".into()))?;
    travar_nome(&canal.nome_trava(&sid))
}

/// Instância única da janela de Configurações: um mutex por canal, separado do da ilha.
pub fn travar_config(canal: Canal) -> Result<Trava, ErroTrava> {
    let sid = sid_atual().ok_or(ErroTrava::Sistema("sem SID".into()))?;
    travar_nome(&format!("{}-config", canal.nome_trava(&sid)))
}

/// Espera o processo `pid` sair, até `prazo`. Se já saiu (ou não dá para abrir), volta na hora.
pub fn esperar_processo(pid: u32, prazo: std::time::Duration) {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(h, prazo.as_millis().try_into().unwrap_or(u32::MAX - 1));
            let _ = CloseHandle(h);
        }
    }
}

fn travar_nome(nome: &str) -> Result<Trava, ErroTrava> {
    unsafe {
        let h = CreateMutexW(None, false, &HSTRING::from(nome)).map_err(|e| ErroTrava::Sistema(e.to_string()))?;
        // Lido logo depois do CreateMutexW: o mutex já existia = outra instância.
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return Err(ErroTrava::JaAberta);
        }
        Ok(Trava(h))
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn espera_o_processo_sair() {
        let mut filho = std::process::Command::new("cmd").args(["/c", "ping -n 2 127.0.0.1 >nul"]).spawn().unwrap();
        esperar_processo(filho.id(), std::time::Duration::from_secs(20));
        assert!(filho.try_wait().unwrap().is_some());
    }

    #[test]
    fn sid_do_usuario() {
        assert!(sid_atual().is_some_and(|s| s.starts_with("S-1-")));
    }

    #[test]
    fn segunda_instancia_recusada_e_volta_ao_soltar() {
        // Nome próprio do teste: não briga com uma ilha de verdade aberta.
        let nome = format!(r"Local\eavely-teste-{}", std::process::id());
        let t = travar_nome(&nome).expect("1ª pega");
        assert_eq!(travar_nome(&nome).unwrap_err(), ErroTrava::JaAberta);
        drop(t);
        assert!(travar_nome(&nome).is_ok(), "solta ao cair");
    }

    #[test]
    fn canais_nao_se_travam() {
        let sid = format!("teste-{}", std::process::id());
        let _a = travar_nome(&Canal::Stable.nome_trava(&sid)).unwrap();
        assert!(travar_nome(&Canal::Dev.nome_trava(&sid)).is_ok());
    }
}
