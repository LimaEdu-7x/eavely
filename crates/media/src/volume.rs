//! Volume SÓ do app que toca (Spotify, navegador), pela sessão de áudio dele no endpoint padrão de saída.
//! Não mexe no volume geral do Windows. Sem consulta periódica: o volume é lido quando a mídia muda (evento
//! da sessão) e depois de um comando.
//!
//! Ligação app → sessão: o GSMTC dá o AUMID (ex.: `Spotify.exe`, `Chrome`); a sessão de áudio dá o PID. Casa-se
//! pelo nome do processo: o nome do executável (sem `.exe`, minúsculo) tem que aparecer no AUMID. Apps
//! empacotados (AUMID tipo `Pacote!App`) podem não casar; aí o volume fica `None` (botão apagado).
//!
//! Escala: percentual inteiro (0–100), não `f32`, para o `Midia` continuar `Eq` (o comando também).

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, IAudioSessionControl, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::core::{Interface, PWSTR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    /// 0 a 100.
    pub pct: u8,
    pub mudo: bool,
}

/// Sessão do app guardada (uma por thread de mídia): arrastar o volume não reenumera as sessões a cada passo.
#[derive(Default)]
pub struct Cache {
    app: String,
    sv: Option<ISimpleAudioVolume>,
}

impl Cache {
    fn sessao(&mut self, aumid: &str, renovar: bool) -> Option<&ISimpleAudioVolume> {
        if renovar || self.app != aumid || self.sv.is_none() {
            self.app = aumid.to_string();
            self.sv = sessao_do_app(aumid);
        }
        self.sv.as_ref()
    }

    /// Lê o volume da sessão do app `aumid`, procurando a sessão de novo (é a hora de achar app reiniciado ou
    /// trocado: só roda em evento de mídia). `None` se o app não tem sessão de áudio ativa.
    pub fn ler(&mut self, aumid: &str) -> Option<Volume> {
        let sv = self.sessao(aumid, true)?;
        unsafe {
            let nivel = sv.GetMasterVolume().ok()?;
            let mudo = sv.GetMute().ok()?.as_bool();
            Some(Volume { pct: (nivel.clamp(0.0, 1.0) * 100.0).round() as u8, mudo })
        }
    }

    /// Ajusta o volume e/ou o mudo pela sessão em cache; se o Windows recusar (sessão morreu), procura uma vez.
    /// `true` se a sessão foi encontrada e o Windows aceitou.
    pub fn definir(&mut self, aumid: &str, pct: Option<u8>, mudo: Option<bool>) -> bool {
        self.sessao(aumid, false).is_some_and(|sv| aplicar(sv, pct, mudo)) || self.sessao(aumid, true).is_some_and(|sv| aplicar(sv, pct, mudo))
    }
}

fn aplicar(sv: &ISimpleAudioVolume, pct: Option<u8>, mudo: Option<bool>) -> bool {
    unsafe {
        let mut ok = true;
        if let Some(p) = pct {
            ok &= sv.SetMasterVolume(p.min(100) as f32 / 100.0, std::ptr::null()).is_ok();
        }
        if let Some(m) = mudo {
            ok &= sv.SetMute(m, std::ptr::null()).is_ok();
        }
        ok
    }
}

/// Sessão de áudio ativa cujo processo casa com o AUMID.
fn sessao_do_app(aumid: &str) -> Option<ISimpleAudioVolume> {
    let alvo = aumid.to_lowercase();
    unsafe {
        let enumerador: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let aparelho = enumerador.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let gerente: IAudioSessionManager2 = aparelho.Activate(CLSCTX_ALL, None).ok()?;
        let lista = gerente.GetSessionEnumerator().ok()?;
        for i in 0..lista.GetCount().ok()? {
            let Ok(controle) = lista.GetSession(i) else { continue };
            let Some(pid) = pid_da_sessao(&controle) else { continue };
            if controle.GetState().ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let Some(nome) = nome_do_processo(pid) else { continue };
            if !nome.is_empty() && alvo.contains(&nome) {
                return controle.cast::<ISimpleAudioVolume>().ok();
            }
        }
    }
    None
}

/// PID da sessão (0 = sistema, sem app).
fn pid_da_sessao(controle: &IAudioSessionControl) -> Option<u32> {
    let c2: IAudioSessionControl2 = controle.cast().ok()?;
    let pid = unsafe { c2.GetProcessId().ok()? };
    (pid != 0).then_some(pid)
}

/// Nome do executável sem `.exe`, minúsculo (ex.: `spotify`).
fn nome_do_processo(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let caminho = String::from_utf16_lossy(&buf[..n as usize]);
        let arquivo = caminho.rsplit(['\\', '/']).next()?.to_lowercase();
        Some(arquivo.strip_suffix(".exe").unwrap_or(&arquivo).to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Depende do PC (pode não ter sessão): só não pode quebrar, e o AUMID sem app não acha nada.
    #[test]
    fn app_inexistente_nao_acha_sessao() {
        let mut c = Cache::default();
        assert_eq!(c.ler("eavely-nao-existe-xyz"), None);
        assert!(!c.definir("eavely-nao-existe-xyz", Some(50), None));
    }

    #[test]
    fn casa_nome_do_processo_com_aumid() {
        // A regra de casamento (nome do exe sem .exe dentro do AUMID, minúsculo).
        let casa = |aumid: &str, exe: &str| aumid.to_lowercase().contains(exe);
        assert!(casa("Spotify.exe", "spotify"));
        assert!(casa("Chrome", "chrome"));
        assert!(!casa("Spotify.exe", "chrome"));
    }
}
