//! Pipe do relay (Win32). Adaptado de coucou-hook (MIT, Copyright (c) 2026 Louis Raillé,
//! github.com/Louis-CFM/coucou, windows/hook/src/win.rs do commit 202082ee).
//!
//! Pipes vivem num espaço de nomes da máquina inteira. Defesas:
//! - servidor: DACL só com o SID do usuário, FILE_FLAG_FIRST_PIPE_INSTANCE, rejeita clientes remotos;
//! - cliente: SID no nome, confere que o servidor é do mesmo usuário e mora na mesma pasta que o
//!   eavely-cli, e conecta com nível de identificação (o servidor não pode se passar pelo cliente).

use std::fs::File;
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{HSTRING, PWSTR};

use crate::protocolo::MAX_LINHA;
use crate::win::{sid_atual, sid_do_token};

/// Só se insiste quando todas as instâncias estão ocupadas (a ilha existe). Abaixo dos 200 ms da meta,
/// com folga para o custo de abrir o processo (~20-35 ms).
pub const ESPERA_OCUPADO: Duration = Duration::from_millis(120);
const ERROR_PIPE_BUSY: i32 = 231;
const ERROR_PIPE_CONNECTED: u32 = 535;

/// Caminho do executável de um processo (handle emprestado).
unsafe fn caminho_do_processo(processo: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let mut tam = buf.len() as u32;
    unsafe { QueryFullProcessImageNameW(processo, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut tam).ok()? };
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..tam as usize])))
}

/// Confere quem atende o pipe: mesmo usuário e executável na mesma pasta que este processo.
/// Falha ao conferir = não confiável (perder um evento custa menos que entregar comandos a outro).
pub fn servidor_confiavel(pipe: &File) -> bool {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid) }.is_err() {
        return false;
    }
    processo_confiavel(pid)
}

/// Lado do servidor: quem conectou é um programa nosso (mesmo usuário, mesma pasta)? Exigido pela mensagem
/// `config`, para um script qualquer do usuário não mudar hooks, autostart ou atalhos pelo pipe.
pub fn cliente_confiavel(pipe: std::os::windows::io::RawHandle) -> bool {
    let mut pid = 0u32;
    if unsafe { GetNamedPipeClientProcessId(HANDLE(pipe), &mut pid) }.is_err() {
        return false;
    }
    processo_confiavel(pid)
}

fn processo_confiavel(pid: u32) -> bool {
    let Some(meu_sid) = sid_atual() else { return false };
    let Some(minha_pasta) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) else {
        return false;
    };
    if pid == 0 {
        return false;
    }
    unsafe {
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let sid = sid_do_token(proc);
        let caminho = caminho_do_processo(proc);
        let _ = CloseHandle(proc);
        let mesma_pasta = caminho
            .and_then(|c| c.parent().map(PathBuf::from))
            .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case(minha_pasta.as_os_str()));
        sid.as_deref() == Some(meu_sid.as_str()) && mesma_pasta
    }
}

/// Abre o pipe. Insiste só em ERROR_PIPE_BUSY, até [`ESPERA_OCUPADO`]; qualquer outro erro = sem ilha.
pub fn conectar(caminho: &str) -> Option<File> {
    let fim = Instant::now() + ESPERA_OCUPADO;
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0)
            .open(caminho)
        {
            Ok(f) => return servidor_confiavel(&f).then_some(f),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && Instant::now() < fim => {
                std::thread::sleep(Duration::from_millis(10))
            }
            Err(_) => return None,
        }
    }
}

/// Lê até o primeiro `\n` (sem ele), no máximo 64 KiB. None se o outro lado fechou sem nada.
pub fn ler_linha(f: &mut File) -> Option<String> {
    let mut buf = Vec::new();
    let mut pedaco = [0u8; 4096];
    loop {
        if let Some(fim) = buf.iter().position(|b| *b == b'\n') {
            return Some(String::from_utf8_lossy(&buf[..fim]).into_owned());
        }
        match f.read(&mut pedaco) {
            Ok(0) | Err(_) => return (!buf.is_empty()).then(|| String::from_utf8_lossy(&buf).into_owned()),
            Ok(n) if buf.len() + n <= MAX_LINHA => buf.extend_from_slice(&pedaco[..n]),
            Ok(_) => return None,
        }
    }
}

/// Descritor de segurança "só o usuário atual" para criar instâncias do pipe.
/// `D:P` = DACL protegida (sem herança); `GA` = acesso total só para este SID.
pub struct DaclUsuario {
    sd: PSECURITY_DESCRIPTOR,
    sa: SECURITY_ATTRIBUTES,
}

// SAFETY: o descritor é memória do LocalAlloc, só lida pelo Windows; ninguém a muda depois de criada.
unsafe impl Send for DaclUsuario {}
unsafe impl Sync for DaclUsuario {}

impl DaclUsuario {
    pub fn nova() -> Result<DaclUsuario, String> {
        let sid = sid_atual().ok_or("sem SID")?;
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})"));
        let mut sd = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&sddl, SDDL_REVISION_1, &mut sd, None) }.map_err(|e| format!("SDDL: {e}"))?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd.0, bInheritHandle: false.into() };
        Ok(DaclUsuario { sd, sa })
    }

    /// `SECURITY_ATTRIBUTES*` para CreateNamedPipeW (ou o `create_with_security_attributes_raw` do tokio).
    pub fn atributos(&self) -> *mut std::ffi::c_void {
        &self.sa as *const SECURITY_ATTRIBUTES as *mut std::ffi::c_void
    }
}

impl Drop for DaclUsuario {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(Some(HLOCAL(self.sd.0)));
        }
    }
}

/// Servidor bloqueante de uma instância (servidor de teste e bench). A ilha usa o servidor tokio do `agents`.
pub struct Servidor {
    pipe: File,
}

impl Servidor {
    /// Cria o pipe só para o usuário atual. Falha se outro processo já tem esse nome.
    pub fn criar(caminho: &str, instancias: u32) -> Result<Servidor, String> {
        let dacl = DaclUsuario::nova()?;
        unsafe {
            let h = CreateNamedPipeW(
                &HSTRING::from(caminho),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                instancias,
                MAX_LINHA as u32,
                MAX_LINHA as u32,
                0,
                Some(&dacl.sa),
            );
            if h == INVALID_HANDLE_VALUE {
                return Err(format!("CreateNamedPipeW: {}", std::io::Error::last_os_error()));
            }
            Ok(Servidor { pipe: File::from_raw_handle(h.0) })
        }
    }

    /// Espera o próximo cliente.
    pub fn aceitar(&mut self) -> Result<&mut File, String> {
        let h = HANDLE(self.pipe.as_raw_handle());
        match unsafe { ConnectNamedPipe(h, None) } {
            Ok(()) => Ok(&mut self.pipe),
            Err(e) if e.code().0 as u32 == (0x8007_0000 | ERROR_PIPE_CONNECTED) => Ok(&mut self.pipe),
            Err(e) => Err(format!("ConnectNamedPipe: {e}")),
        }
    }

    /// Termina a conversa atual (entrega o que foi escrito) e libera para o próximo.
    pub fn desligar(&mut self) {
        let h = HANDLE(self.pipe.as_raw_handle());
        unsafe {
            let _ = FlushFileBuffers(h);
            let _ = DisconnectNamedPipe(h);
        }
    }
}

/// O processo que chamou o relay (o agente), aberto para ver quando ele termina
/// mesmo se o Windows reusar o número.
pub struct Pai(HANDLE);

impl Pai {
    pub fn saiu(&self) -> bool {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::WaitForSingleObject;
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for Pai {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

pub fn pai() -> Option<Pai> {
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{GetCurrentProcessId, PROCESS_SYNCHRONIZE};
    unsafe {
        let eu = GetCurrentProcessId();
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ppid = None;
        let mut mais = Process32FirstW(snap, &mut e).is_ok();
        while mais {
            if e.th32ProcessID == eu {
                ppid = Some(e.th32ParentProcessID);
                break;
            }
            mais = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        OpenProcess(PROCESS_SYNCHRONIZE, false, ppid?).ok().map(Pai)
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::Canal;
    use std::io::Write;

    /// Pipe de verdade, servidor e cliente no mesmo processo (mesmo exe = mesma pasta, servidor confiável).
    #[test]
    fn ida_e_volta_e_segundo_dono_recusado() {
        let caminho = format!(r"\\.\pipe\eavely-teste-{}-{}", std::process::id(), sid_atual().unwrap());
        let mut srv = Servidor::criar(&caminho, 1).unwrap();
        assert!(Servidor::criar(&caminho, 2).is_err(), "FIRST_PIPE_INSTANCE barra o 2º dono");
        let c = caminho.clone();
        let cliente = std::thread::spawn(move || {
            let mut f = conectar(&c).expect("conecta e confia");
            f.write_all(b"{\"oi\":1}\n").unwrap();
            ler_linha(&mut f)
        });
        let p = srv.aceitar().unwrap();
        assert_eq!(ler_linha(p).as_deref(), Some("{\"oi\":1}"));
        p.write_all(b"volta\n").unwrap();
        srv.desligar();
        assert_eq!(cliente.join().unwrap().as_deref(), Some("volta"));
    }

    #[test]
    fn so_processo_da_mesma_pasta_e_confiavel() {
        assert!(processo_confiavel(std::process::id()));
        let mut outro = std::process::Command::new("cmd").args(["/c", "pause"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        assert!(!processo_confiavel(outro.id()), "cmd.exe mora em outra pasta");
        let _ = outro.kill();
        let _ = outro.wait();
        assert!(!processo_confiavel(0));
    }

    #[test]
    fn sem_servidor_desiste_na_hora() {
        let t = Instant::now();
        assert!(conectar(&Canal::Dev.nome_pipe("ninguem-escuta")).is_none());
        assert!(t.elapsed() < Duration::from_millis(50));
    }
}
