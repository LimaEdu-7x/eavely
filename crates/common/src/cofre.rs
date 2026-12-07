//! Cofre no Gerenciador de Credenciais do Windows (CredWriteW/CredReadW), sem a crate `keyring`.
//! Alvo por canal: `Eavely:<canal>:<nome>`, para Dev e estável não lerem o segredo um do outro.

use windows::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME};
use windows::Win32::Security::Credentials::{
    CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{HSTRING, PWSTR};

use crate::Canal;

/// Limite do Windows para o blob de uma credencial genérica (5 * 512 bytes).
const MAX_SEGREDO: usize = 2560;

pub fn alvo(canal: Canal, nome: &str) -> String {
    format!("Eavely:{}:{nome}", canal.nome())
}

/// Grava ou troca o segredo. Persiste só neste PC (não vai no perfil itinerante).
pub fn gravar(canal: Canal, nome: &str, segredo: &[u8]) -> windows::core::Result<()> {
    if segredo.len() > MAX_SEGREDO {
        return Err(windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG));
    }
    let mut alvo: Vec<u16> = alvo(canal, nome).encode_utf16().chain(Some(0)).collect();
    let cred = CREDENTIALW {
        Flags: CRED_FLAGS(0),
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(alvo.as_mut_ptr()),
        CredentialBlobSize: segredo.len() as u32,
        CredentialBlob: segredo.as_ptr() as *mut u8, // CredWriteW só lê
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        LastWritten: FILETIME::default(),
        ..Default::default()
    };
    unsafe { CredWriteW(&cred, 0) }
}

/// Lê o segredo. `Ok(None)` se não existe.
pub fn ler(canal: Canal, nome: &str) -> windows::core::Result<Option<Vec<u8>>> {
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    match unsafe { CredReadW(&HSTRING::from(alvo(canal, nome)), CRED_TYPE_GENERIC, None, &mut p) } {
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
        Err(e) => Err(e),
        Ok(()) => unsafe {
            let c = &*p;
            let v = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const _);
            Ok(Some(v))
        },
    }
}

/// Apaga. Não existir conta como apagado.
pub fn apagar(canal: Canal, nome: &str) -> windows::core::Result<()> {
    match unsafe { CredDeleteW(&HSTRING::from(alvo(canal, nome)), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(()),
        r => r,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn grava_le_troca_e_apaga() {
        // Nome próprio do teste; apagado no fim (e no começo, se uma rodada anterior caiu no meio).
        let nome = format!("teste-{}", std::process::id());
        apagar(Canal::Dev, &nome).unwrap();
        assert_eq!(ler(Canal::Dev, &nome).unwrap(), None);
        gravar(Canal::Dev, &nome, b"um").unwrap();
        gravar(Canal::Dev, &nome, b"dois").unwrap();
        assert_eq!(ler(Canal::Dev, &nome).unwrap().as_deref(), Some(&b"dois"[..]));
        assert_eq!(ler(Canal::Stable, &nome).unwrap(), None, "canal não vê o outro");
        apagar(Canal::Dev, &nome).unwrap();
        assert_eq!(ler(Canal::Dev, &nome).unwrap(), None);
    }

    #[test]
    fn segredo_grande_demais_e_recusado() {
        assert!(gravar(Canal::Dev, "nunca-gravado", &[0u8; MAX_SEGREDO + 1]).is_err());
    }
}
