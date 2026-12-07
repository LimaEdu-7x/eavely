//! HUD de volume e bateria. Zero CPU parado: nada de laço de consulta.
//! - Volume do Windows: `IAudioEndpointVolumeCallback` no aparelho padrão de saída; o Windows chama o callback só quando
//!   o volume ou o mudo mudam. `IMMNotificationClient` avisa a troca do aparelho padrão (fone) e religa.
//! - Energia: `RegisterPowerSettingNotification` (carga e tomada) chega como `WM_POWERBROADCAST` na janela oculta
//!   desta thread. PC sem bateria não registra nada.
//!
//! Uma thread (`eavely-hud`, COM multithread) que só dorme em `GetMessageW`. Cada leitura vira um [`Evento`] para o
//! núcleo, que decide o que merece aviso (`eavely_core::Hud`). A primeira leitura de cada coisa sai logo no início.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;

use eavely_core::{Bateria, Evento};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, PROPERTYKEY, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, SYSTEM_POWER_STATUS, UnregisterPowerSettingNotification,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_BATTERY_PERCENTAGE_REMAINING};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, PCWSTR, Result as WinResult, implement, w};

type Saida = Arc<dyn Fn(Evento) + Send + Sync>;

/// Troca do aparelho padrão (o callback de COM posta; a thread religa).
const WM_RELIGAR: u32 = WM_APP + 1;
const PBT_POWERSETTINGCHANGE: usize = 0x8013;

pub struct Servico {
    tid: u32,
    fio: Option<JoinHandle<()>>,
}

impl Servico {
    /// Liga os dois serviços. `saida` roda em threads do Windows: não pode bloquear (o runtime só põe num canal).
    pub fn iniciar(saida: impl Fn(Evento) + Send + Sync + 'static) -> Result<Servico, String> {
        let saida: Saida = Arc::new(saida);
        let (pronto, espera) = sync_channel(1);
        let fio = std::thread::Builder::new().name("eavely-hud".into()).spawn(move || laco(saida, pronto)).map_err(|e| e.to_string())?;
        let tid = espera.recv().map_err(|_| "hud não subiu".to_string())??;
        Ok(Servico { tid, fio: Some(fio) })
    }
}

impl Drop for Servico {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Partes puras (testadas sem Windows)

/// 0,0–1,0 do Windows → 0–100 inteiro.
fn pct_de(nivel: f32) -> u8 {
    (nivel.clamp(0.0, 1.0) * 100.0).round() as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Medida {
    Pct(u8),
    Tomada(bool),
}

/// Lê o dado (um DWORD) de uma notificação de energia.
fn medida_de(guid: &GUID, dados: &[u8]) -> Option<Medida> {
    let v = u32::from_le_bytes(dados.get(..4)?.try_into().ok()?);
    if *guid == GUID_BATTERY_PERCENTAGE_REMAINING {
        u8::try_from(v).ok().filter(|p| *p <= 100).map(Medida::Pct)
    } else if *guid == GUID_ACDC_POWER_SOURCE {
        // 0 = tomada, 1 = bateria, 2 = bateria do nobreak.
        match v {
            0 => Some(Medida::Tomada(true)),
            1 | 2 => Some(Medida::Tomada(false)),
            _ => None,
        }
    } else {
        None
    }
}

/// Junta carga e tomada (chegam separadas): só fala quando sabe as duas.
#[derive(Default)]
struct Energia {
    pct: Option<u8>,
    tomada: Option<bool>,
}

impl Energia {
    fn aplicar(&mut self, m: Medida) -> Option<Bateria> {
        match m {
            Medida::Pct(p) => self.pct = Some(p),
            Medida::Tomada(t) => self.tomada = Some(t),
        }
        Some(Bateria { pct: self.pct?, na_tomada: self.tomada? })
    }
}

/// Leitura única do início (não é consulta periódica). `None` = PC sem bateria.
fn energia_inicial() -> Option<[Option<Medida>; 2]> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()? };
    if s.BatteryFlag & 128 != 0 {
        return None; // 128 = sem bateria
    }
    let pct = (s.BatteryLifePercent <= 100).then_some(Medida::Pct(s.BatteryLifePercent));
    let tomada = match s.ACLineStatus {
        0 => Some(Medida::Tomada(false)),
        1 => Some(Medida::Tomada(true)),
        _ => None,
    };
    Some([pct, tomada])
}

// ---------------------------------------------------------------------------------------------------------------
// Thread

struct Estado {
    saida: Saida,
    energia: Energia,
    volume: Option<Volume>,
    registros: Vec<HPOWERNOTIFY>,
    enumerador: Option<IMMDeviceEnumerator>,
    avisador: Option<IMMNotificationClient>,
}

thread_local! {
    static ESTADO: RefCell<Option<Estado>> = const { RefCell::new(None) };
}

fn laco(saida: Saida, pronto: std::sync::mpsc::SyncSender<Result<u32, String>>) {
    // SAFETY: COM multithread nesta thread; erro = já iniciado, segue.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let hwnd = match criar_janela() {
        Ok(h) => h,
        Err(e) => {
            let _ = pronto.send(Err(e));
            return;
        }
    };
    ESTADO.with(|e| {
        *e.borrow_mut() = Some(Estado { saida: saida.clone(), energia: Energia::default(), volume: None, registros: Vec::new(), enumerador: None, avisador: None });
    });
    ligar_volume(hwnd);
    ligar_energia(hwnd);
    let _ = pronto.send(Ok(unsafe { GetCurrentThreadId() }));
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    // Solta tudo nesta thread (os objetos de COM morrem onde nasceram).
    let estado = ESTADO.with(|e| e.borrow_mut().take());
    if let Some(mut e) = estado {
        unsafe {
            if let (Some(en), Some(av)) = (&e.enumerador, &e.avisador) {
                let _ = en.UnregisterEndpointNotificationCallback(av);
            }
            for r in e.registros.drain(..) {
                let _ = UnregisterPowerSettingNotification(r);
            }
        }
        e.volume = None;
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
        if com {
            CoUninitialize();
        }
    }
}

fn criar_janela() -> Result<HWND, String> {
    unsafe {
        let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_hud), hInstance: inst.into(), lpszClassName: w!("EavelyHud"), ..Default::default() };
        RegisterClassW(&wc); // 0 se já existe: serve a mesma classe
        // Top-level oculta (nunca mostrada), como a do vigia.
        CreateWindowExW(WS_EX_TOOLWINDOW, w!("EavelyHud"), w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(inst.into()), None).map_err(|e| e.to_string())
    }
}

fn emitir(e: Evento) {
    let saida = ESTADO.with(|s| s.borrow().as_ref().map(|s| s.saida.clone()));
    if let Some(f) = saida {
        f(e);
    }
}

fn ligar_energia(hwnd: HWND) {
    let Some(inicial) = energia_inicial() else {
        tracing::info!("hud: PC sem bateria, energia desligada");
        return;
    };
    let regs: Vec<HPOWERNOTIFY> = unsafe {
        [GUID_BATTERY_PERCENTAGE_REMAINING, GUID_ACDC_POWER_SOURCE]
            .iter()
            .filter_map(|g| RegisterPowerSettingNotification(HANDLE(hwnd.0), g, DEVICE_NOTIFY_WINDOW_HANDLE).ok())
            .collect()
    };
    let bateria = ESTADO.with(|s| {
        let mut s = s.borrow_mut();
        let s = s.as_mut()?;
        s.registros = regs;
        inicial.into_iter().flatten().filter_map(|m| s.energia.aplicar(m)).last()
    });
    if let Some(b) = bateria {
        emitir(Evento::Energia(b));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Volume

/// Aparelho padrão com o callback registrado; ao cair, tira o registro.
struct Volume {
    ep: IAudioEndpointVolume,
    cb: IAudioEndpointVolumeCallback,
}

impl Drop for Volume {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ep.UnregisterControlChangeNotify(&self.cb);
        }
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct Chamada {
    saida: Saida,
}

impl IAudioEndpointVolumeCallback_Impl for Chamada_Impl {
    fn OnNotify(&self, dados: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> WinResult<()> {
        // SAFETY: o Windows passa um ponteiro válido durante a chamada.
        if let Some(d) = unsafe { dados.as_ref() } {
            (self.saida)(Evento::VolumeMudou { pct: pct_de(d.fMasterVolume), mudo: d.bMuted.as_bool() });
        }
        Ok(())
    }
}

/// Avisos de troca de aparelho: só posta para a thread religar (COM chama em outra thread).
#[implement(IMMNotificationClient)]
struct Aparelhos {
    janela: isize,
}

impl IMMNotificationClient_Impl for Aparelhos_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> WinResult<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, fluxo: EDataFlow, funcao: ERole, _: &PCWSTR) -> WinResult<()> {
        if fluxo == eRender && funcao == eConsole {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.janela as *mut _)), WM_RELIGAR, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> WinResult<()> {
        Ok(())
    }
}

/// Primeira vez: registra o aviso de troca de aparelho. Sempre: liga o callback no aparelho padrão atual e manda a
/// leitura de agora (o núcleo não mostra a primeira; depois de uma troca, o volume novo aparece).
fn ligar_volume(hwnd: HWND) {
    let saida = ESTADO.with(|s| s.borrow().as_ref().map(|s| s.saida.clone()));
    let Some(saida) = saida else { return };
    let Some((enumerador, volume, pct, mudo)) = (unsafe { abrir_volume(&saida) }) else {
        tracing::warn!("hud: sem aparelho de saída padrão, volume desligado até trocar");
        // Mesmo assim vigia a troca de aparelho (ligar um fone depois).
        registrar_aparelhos(hwnd);
        return;
    };
    ESTADO.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.volume = Some(volume);
            s.enumerador.get_or_insert(enumerador);
        }
    });
    registrar_aparelhos(hwnd);
    emitir(Evento::VolumeMudou { pct, mudo });
}

fn registrar_aparelhos(hwnd: HWND) {
    ESTADO.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return };
        if s.avisador.is_some() {
            return;
        }
        let en = match &s.enumerador {
            Some(e) => e.clone(),
            None => match unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
                Ok(e) => e,
                Err(_) => return,
            },
        };
        let av: IMMNotificationClient = Aparelhos { janela: hwnd.0 as isize }.into();
        if unsafe { en.RegisterEndpointNotificationCallback(&av) }.is_ok() {
            s.enumerador = Some(en);
            s.avisador = Some(av);
        }
    });
}

unsafe fn abrir_volume(saida: &Saida) -> Option<(IMMDeviceEnumerator, Volume, u8, bool)> {
    unsafe {
        let enumerador: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let aparelho = enumerador.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let ep: IAudioEndpointVolume = aparelho.Activate(CLSCTX_ALL, None).ok()?;
        let cb: IAudioEndpointVolumeCallback = Chamada { saida: saida.clone() }.into();
        ep.RegisterControlChangeNotify(&cb).ok()?;
        let pct = pct_de(ep.GetMasterVolumeLevelScalar().ok()?);
        let mudo = ep.GetMute().ok()?.as_bool();
        Some((enumerador, Volume { ep, cb }, pct, mudo))
    }
}

// ---------------------------------------------------------------------------------------------------------------

unsafe extern "system" fn proc_hud(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_POWERBROADCAST if wp.0 == PBT_POWERSETTINGCHANGE => {
            // SAFETY: nesta notificação, lParam aponta um POWERBROADCAST_SETTING válido durante a chamada.
            let (guid, dados) = unsafe {
                let s = &*(lp.0 as *const POWERBROADCAST_SETTING);
                (s.PowerSetting, std::slice::from_raw_parts(s.Data.as_ptr(), s.DataLength as usize).to_vec())
            };
            let bateria = medida_de(&guid, &dados).and_then(|m| ESTADO.with(|s| s.borrow_mut().as_mut().and_then(|s| s.energia.aplicar(m))));
            if let Some(b) = bateria {
                emitir(Evento::Energia(b));
            }
            LRESULT(1)
        }
        WM_RELIGAR => {
            // Solta o callback do aparelho velho antes de ligar o novo.
            ESTADO.with(|s| {
                if let Some(s) = s.borrow_mut().as_mut() {
                    s.volume = None;
                }
            });
            ligar_volume(h);
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    #[test]
    fn nivel_vira_percentual_inteiro() {
        assert_eq!(pct_de(0.0), 0);
        assert_eq!(pct_de(0.495), 50);
        assert_eq!(pct_de(1.0), 100);
        assert_eq!(pct_de(1.7), 100, "limita");
        assert_eq!(pct_de(-0.2), 0);
    }

    #[test]
    fn le_carga_e_tomada_do_dword() {
        assert_eq!(medida_de(&GUID_BATTERY_PERCENTAGE_REMAINING, &73u32.to_le_bytes()), Some(Medida::Pct(73)));
        assert_eq!(medida_de(&GUID_BATTERY_PERCENTAGE_REMAINING, &255u32.to_le_bytes()), None, "fora de 0–100");
        assert_eq!(medida_de(&GUID_ACDC_POWER_SOURCE, &0u32.to_le_bytes()), Some(Medida::Tomada(true)));
        assert_eq!(medida_de(&GUID_ACDC_POWER_SOURCE, &1u32.to_le_bytes()), Some(Medida::Tomada(false)));
        assert_eq!(medida_de(&GUID_ACDC_POWER_SOURCE, &2u32.to_le_bytes()), Some(Medida::Tomada(false)), "nobreak");
        assert_eq!(medida_de(&GUID_ACDC_POWER_SOURCE, &[1, 0]), None, "dado curto");
        assert_eq!(medida_de(&GUID::from_u128(7), &1u32.to_le_bytes()), None, "outra configuração");
    }

    #[test]
    fn energia_so_fala_quando_sabe_carga_e_tomada() {
        let mut e = Energia::default();
        assert_eq!(e.aplicar(Medida::Pct(50)), None);
        assert_eq!(e.aplicar(Medida::Tomada(true)), Some(Bateria { pct: 50, na_tomada: true }));
        assert_eq!(e.aplicar(Medida::Pct(49)), Some(Bateria { pct: 49, na_tomada: true }));
    }

    /// Liga de verdade, confere a leitura inicial (se o PC tem aparelho) e que soltar volta (join da thread).
    #[test]
    fn liga_manda_a_leitura_inicial_e_desliga_limpo() {
        let vistos = Arc::new(Mutex::new(Vec::new()));
        let v = vistos.clone();
        let s = Servico::iniciar(move |e| v.lock().unwrap().push(e)).expect("hud sobe");
        std::thread::sleep(Duration::from_millis(300));
        for e in vistos.lock().unwrap().iter() {
            match e {
                Evento::VolumeMudou { pct, .. } => assert!(*pct <= 100),
                Evento::Energia(b) => assert!(b.pct <= 100),
                outro => panic!("evento inesperado: {outro:?}"),
            }
        }
        drop(s); // tem que voltar
    }
}
