//! Mídia do Windows: o que toca em qualquer app que fala com o Windows (Spotify, YouTube no
//! navegador...), pela GSMTC (GlobalSystemMediaTransportControls). Sem consulta periódica:
//! - Os eventos do Windows (sessão atual, metadados, play/pause, linha do tempo) só avisam "mudou".
//! - Uma thread relê o estado, publica `Option<Midia>` quando ele muda (None = nada tocando) e executa os
//!   comandos. Parada, ela dorme no canal: CPU zero.
//! - Ilha oculta (tela cheia): solte o [`Servico`]. Ele tira os handlers e a thread acaba.
//!   Ao voltar, crie outro (o primeiro estado sai na hora).
//! - A barra de progresso anda na interface: `posicao_ms` vale no instante em que a `Midia` chegou.

pub mod volume;

use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;

use windows::Foundation::TypedEventHandler;
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Sessao, GlobalSystemMediaTransportControlsSessionManager as Gerente,
    GlobalSystemMediaTransportControlsSessionMediaProperties as Propriedades,
    GlobalSystemMediaTransportControlsSessionPlaybackInfo as Info,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::DataReader;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::{IUnknown, Interface, RuntimeType};

/// Capa maior que isso é ignorada (o Windows dá miniaturas de dezenas de KB).
pub const MAX_CAPA: u32 = 2 * 1024 * 1024;

/// Novas leituras (ms) quando a faixa chega sem capa: a miniatura do Windows às vezes sai depois do evento.
/// Limitadas: depois disso, a capa só volta com o próximo evento (sem relógio parado).
const ATRASOS_CAPA_MS: [u64; 3] = [400, 1000, 2500];
/// Releituras (ms) depois de um comando: o app pode aplicar aleatório/repetir sem avisar pelo evento.
const ATRASOS_COMANDO_MS: [u64; 2] = [300, 1200];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Midia {
    /// AUMID do app tocando (ex.: `Spotify.exe`, `Chrome`). A interface tira daqui o nome e a cor.
    pub app: String,
    pub titulo: String,
    pub artista: String,
    pub tocando: bool,
    /// Bytes da imagem (PNG ou JPEG, como o app entregou).
    pub capa: Option<Arc<[u8]>>,
    pub posicao_ms: Option<u64>,
    pub duracao_ms: Option<u64>,
    /// `None` = o app não informa (botão desligado na interface).
    pub aleatorio: Option<bool>,
    pub repetir: Option<Repetir>,
    /// Volume SÓ do app (0–100), pela sessão de áudio dele. `None` = sem sessão casada (botão apagado).
    pub volume_pct: Option<u8>,
    pub mudo: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repetir {
    Nao,
    Lista,
    Faixa,
}

impl Repetir {
    /// Ordem do botão do Spotify: não → lista → faixa → não.
    pub fn proximo(self) -> Repetir {
        match self {
            Repetir::Nao => Repetir::Lista,
            Repetir::Lista => Repetir::Faixa,
            Repetir::Faixa => Repetir::Nao,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Comando {
    TocarPausar,
    Proxima,
    Anterior,
    /// Liga/desliga o aleatório.
    Aleatorio,
    /// Passa para o próximo modo de [`Repetir::proximo`].
    Repetir,
    /// Volume do app, 0–100 (sessão de áudio dele; não é o volume do Windows).
    Volume(u8),
    /// Liga/desliga o mudo do app.
    Mudo,
    /// Posição da faixa em ms (absoluto): vai ao GSMTC em unidades de 100 ns.
    Posicao(u64),
}

enum Msg {
    Mudou,
    Comando(Comando),
    Parar,
}

/// Serviço vivo. Soltar = parar (tira os handlers e espera a thread).
pub struct Servico {
    tx: mpsc::Sender<Msg>,
    fio: Option<JoinHandle<()>>,
}

impl Servico {
    /// Começa a publicar em `saida`. O primeiro estado sai logo (None se nada toca ou sem GSMTC).
    pub fn iniciar(saida: mpsc::Sender<Option<Midia>>) -> Servico {
        let (tx, rx) = mpsc::channel();
        let avisos = tx.clone();
        let fio = std::thread::Builder::new().name("eavely-midia".into()).spawn(move || laco(&rx, &avisos, &saida)).ok();
        Servico { tx, fio }
    }

    /// Não bloqueia. Sem sessão, não faz nada.
    pub fn comando(&self, c: Comando) {
        let _ = self.tx.send(Msg::Comando(c));
    }
}

impl Drop for Servico {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Parar);
        if let Some(f) = self.fio.take() {
            let _ = f.join();
        }
    }
}

/// Sessão atual com os tokens dos seus handlers.
struct Vigiada {
    sessao: Sessao,
    tokens: [i64; 3],
}

impl Vigiada {
    fn nova(sessao: Sessao, tx: &mpsc::Sender<Msg>) -> Option<Vigiada> {
        let tokens = [
            sessao.MediaPropertiesChanged(&avisa(tx)).ok()?,
            sessao.PlaybackInfoChanged(&avisa(tx)).ok()?,
            sessao.TimelinePropertiesChanged(&avisa(tx)).ok()?,
        ];
        Some(Vigiada { sessao, tokens })
    }
}

impl Drop for Vigiada {
    fn drop(&mut self) {
        let _ = self.sessao.RemoveMediaPropertiesChanged(self.tokens[0]);
        let _ = self.sessao.RemovePlaybackInfoChanged(self.tokens[1]);
        let _ = self.sessao.RemoveTimelinePropertiesChanged(self.tokens[2]);
    }
}

fn avisa<T: RuntimeType + 'static, A: RuntimeType + 'static>(tx: &mpsc::Sender<Msg>) -> TypedEventHandler<T, A> {
    let tx = tx.clone();
    TypedEventHandler::new(move |_, _| {
        let _ = tx.send(Msg::Mudou);
        Ok(())
    })
}

/// Manda uma releitura (`Mudou`) daqui a `ms`. Thread curta que sai sozinha; sem relógio parado.
fn agendar(tx: &mpsc::Sender<Msg>, ms: u64) {
    let tx = tx.clone();
    let _ = std::thread::Builder::new().name("eavely-midia-releitura".into()).spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(ms));
        let _ = tx.send(Msg::Mudou);
    });
}

fn laco(rx: &mpsc::Receiver<Msg>, tx: &mpsc::Sender<Msg>, saida: &mpsc::Sender<Option<Midia>>) {
    // SAFETY: inicia o WinRT nesta thread (MTA); erro = já iniciado, segue.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let Some(gerente) = Gerente::RequestAsync().and_then(|op| op.join()).ok() else {
        tracing::warn!("mídia: GSMTC indisponível");
        let _ = saida.send(None);
        while !matches!(rx.recv(), Ok(Msg::Parar) | Err(_)) {}
        return;
    };
    let token = gerente.CurrentSessionChanged(&avisa(tx)).ok();
    let mut vigiada: Option<Vigiada> = None;
    let mut ultima: Option<Option<Midia>> = None;
    let mut capa = Capa::default();
    let mut tentativas_capa: usize = 0;
    let mut mudou = true;
    let mut vol = volume::Cache::default();
    'laco: loop {
        if mudou {
            let atual = gerente.GetCurrentSession().ok();
            if identidade(atual.as_ref()) != identidade(vigiada.as_ref().map(|v| &v.sessao)) {
                vigiada = atual.and_then(|s| Vigiada::nova(s, tx));
            }
            let m = vigiada.as_ref().and_then(|v| ler(&v.sessao, &mut capa, &mut vol));
            if ultima.as_ref() != Some(&m) {
                // Faixa nova: zera as tentativas de capa. Sem capa, agenda uma releitura curta.
                let trocou = ultima.as_ref().and_then(|u| u.as_ref()).map(|x| &x.titulo) != m.as_ref().map(|x| &x.titulo);
                if trocou {
                    tentativas_capa = 0;
                }
                if m.as_ref().is_some_and(|x| x.capa.is_none()) && tentativas_capa < ATRASOS_CAPA_MS.len() {
                    agendar(tx, ATRASOS_CAPA_MS[tentativas_capa]);
                    tentativas_capa += 1;
                }
                if saida.send(m.clone()).is_err() {
                    break; // ninguém ouve mais
                }
                ultima = Some(m);
            }
        }
        let lote = drenar(rx);
        if lote.parar {
            break 'laco;
        }
        mudou = lote.mudou;
        for c in lote.comandos {
            if let Some(v) = &vigiada {
                executar(&v.sessao, c, &mut vol);
            }
            for ms in ATRASOS_COMANDO_MS {
                agendar(tx, ms);
            }
        }
        // Volume: só o último da rajada, pela sessão em cache, sem releitura agendada (o GSMTC não muda).
        // Publica o valor aplicado direto, para a tela não voltar ao antigo depois de soltar.
        if let (Some(p), Some(v)) = (lote.volume, &vigiada)
            && vol.definir(&app_de(&v.sessao), Some(p), None)
            && let Some(Some(m)) = ultima.as_mut()
            && m.volume_pct != Some(p)
        {
            m.volume_pct = Some(p);
            if saida.send(Some(m.clone())).is_err() {
                break;
            }
        }
    }
    drop(vigiada);
    if let Some(t) = token {
        let _ = gerente.RemoveCurrentSessionChanged(t);
    }
}

/// O que chegou numa rajada do canal: rajadas de eventos viram uma releitura só, e do volume fica só o último.
#[derive(Debug, Default, PartialEq)]
struct Lote {
    mudou: bool,
    comandos: Vec<Comando>,
    volume: Option<u8>,
    parar: bool,
}

/// Espera a próxima mensagem e junta tudo o que já está na fila.
fn drenar(rx: &mpsc::Receiver<Msg>) -> Lote {
    let mut lote = Lote::default();
    let mut proxima = rx.recv();
    loop {
        match proxima {
            Ok(Msg::Mudou) => lote.mudou = true,
            Ok(Msg::Comando(Comando::Volume(p))) => lote.volume = Some(p),
            Ok(Msg::Comando(c)) => lote.comandos.push(c),
            Ok(Msg::Parar) | Err(_) => {
                lote.parar = true;
                return lote;
            }
        }
        match rx.try_recv() {
            Ok(m) => proxima = Ok(m),
            Err(_) => return lote,
        }
    }
}

fn app_de(s: &Sessao) -> String {
    s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default()
}

/// Identidade COM (o mesmo objeto dá o mesmo IUnknown).
fn identidade(s: Option<&Sessao>) -> Option<*mut std::ffi::c_void> {
    s.and_then(|s| s.cast::<IUnknown>().ok()).map(|u| u.as_raw())
}

/// Última capa lida, por (app, título, artista): play/pause e linha do tempo não releem a imagem.
#[derive(Default)]
struct Capa {
    chave: Option<(String, String, String)>,
    bytes: Option<Arc<[u8]>>,
}

fn ler(s: &Sessao, capa: &mut Capa, vol: &mut volume::Cache) -> Option<Midia> {
    let props = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let titulo = props.Title().ok()?.to_string();
    if titulo.trim().is_empty() {
        return None; // sessão sem nada para mostrar (ex.: aba do navegador parada)
    }
    let artista = props.Artist().map(|a| a.to_string()).unwrap_or_default();
    let app = s.SourceAppUserModelId().map(|a| a.to_string()).unwrap_or_default();
    let info = s.GetPlaybackInfo().ok();
    let tocando = info.as_ref().and_then(|i| i.PlaybackStatus().ok()) == Some(Status::Playing);
    let (aleatorio, repetir) = info.as_ref().map(modos).unwrap_or_default();
    let tl = s.GetTimelineProperties().ok();
    // TimeSpan = unidades de 100 ns.
    let ms = |t: windows::core::Result<windows::Foundation::TimeSpan>| t.ok().map(|t| (t.Duration.max(0) / 10_000) as u64);
    let posicao_ms = tl.as_ref().and_then(|t| ms(t.Position()));
    let duracao_ms = tl.as_ref().and_then(|t| ms(t.EndTime())).filter(|d| *d > 0);
    let chave = (app.clone(), titulo.clone(), artista.clone());
    // Sem capa em cache: relê (a miniatura pode chegar depois do evento de troca de faixa).
    if capa.chave.as_ref() != Some(&chave) || capa.bytes.is_none() {
        capa.bytes = ler_capa(&props);
        capa.chave = Some(chave);
    }
    // Volume: só lido com a mídia (evento de sessão ou depois de comando), nunca em laço.
    let vol = vol.ler(&app);
    Some(Midia { app, titulo, artista, tocando, capa: capa.bytes.clone(), posicao_ms, duracao_ms, aleatorio, repetir, volume_pct: vol.map(|v| v.pct), mudo: vol.map(|v| v.mudo) })
}

/// Aleatório e repetir, se o app informa (IReference nulo = não informa).
fn modos(i: &Info) -> (Option<bool>, Option<Repetir>) {
    let aleatorio = i.IsShuffleActive().and_then(|r| r.Value()).ok();
    let repetir = i.AutoRepeatMode().and_then(|r| r.Value()).ok().map(repetir_de);
    (aleatorio, repetir)
}

/// GSMTC → modo do Eavy. Usada na leitura e nos testes: o mesmo par de conversões dos dois lados.
fn repetir_de(m: MediaPlaybackAutoRepeatMode) -> Repetir {
    match m {
        MediaPlaybackAutoRepeatMode::Track => Repetir::Faixa,
        MediaPlaybackAutoRepeatMode::List => Repetir::Lista,
        _ => Repetir::Nao,
    }
}

/// Modo do Eavy → GSMTC (o que o comando manda ao app).
fn modo_de(r: Repetir) -> MediaPlaybackAutoRepeatMode {
    match r {
        Repetir::Nao => MediaPlaybackAutoRepeatMode::None,
        Repetir::Lista => MediaPlaybackAutoRepeatMode::List,
        Repetir::Faixa => MediaPlaybackAutoRepeatMode::Track,
    }
}

fn ler_capa(props: &Propriedades) -> Option<Arc<[u8]>> {
    let fluxo = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let n = u32::try_from(fluxo.Size().ok()?).ok().filter(|n| (1..=MAX_CAPA).contains(n))?;
    let leitor = DataReader::CreateDataReader(&fluxo).ok()?;
    let lidos = leitor.LoadAsync(n).ok()?.join().ok()?;
    let mut buf = vec![0u8; lidos as usize];
    leitor.ReadBytes(&mut buf).ok()?;
    Some(buf.into())
}

fn executar(s: &Sessao, c: Comando, vol: &mut volume::Cache) {
    // Volume e mudo vão pela sessão de áudio do app (não pelo GSMTC).
    if matches!(c, Comando::Volume(_) | Comando::Mudo) {
        let app = app_de(s);
        match c {
            Comando::Volume(p) => vol.definir(&app, Some(p), None),
            _ => {
                let atual = vol.ler(&app).is_some_and(|v| v.mudo);
                vol.definir(&app, None, Some(!atual))
            }
        };
        return;
    }
    let r = match c {
        Comando::TocarPausar => s.TryTogglePlayPauseAsync(),
        Comando::Proxima => s.TrySkipNextAsync(),
        Comando::Anterior => s.TrySkipPreviousAsync(),
        // ms → 100 ns (TimeSpan), com teto para não estourar i64.
        Comando::Posicao(ms) => s.TryChangePlaybackPositionAsync((ms.min(i64::MAX as u64 / 10_000) as i64) * 10_000),
        // Alternar precisa do estado de agora; app que não informa = nada a fazer.
        Comando::Aleatorio | Comando::Repetir => {
            let Some((aleatorio, repetir)) = s.GetPlaybackInfo().ok().as_ref().map(modos) else { return };
            match (c, aleatorio, repetir) {
                (Comando::Aleatorio, Some(a), _) => s.TryChangeShuffleActiveAsync(!a),
                (Comando::Repetir, _, Some(r)) => s.TryChangeAutoRepeatModeAsync(modo_de(r.proximo())),
                _ => return,
            }
        }
        // Já tratados acima (pela sessão de áudio).
        Comando::Volume(_) | Comando::Mudo => return,
    };
    if !r.and_then(|op| op.join()).unwrap_or(false) {
        tracing::debug!("mídia: {c:?} recusado pelo app");
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::{Duration, Instant};

    /// Sem depender do que toca no PC: o primeiro estado chega, comando sem sessão não quebra e soltar para rápido.
    #[test]
    fn publica_o_estado_inicial_e_para_limpo() {
        let (tx, rx) = mpsc::channel();
        let s = Servico::iniciar(tx);
        let primeiro = rx.recv_timeout(Duration::from_secs(5)).expect("estado inicial");
        println!("tocando agora: {:?}", primeiro.as_ref().map(|m| (&m.app, &m.titulo, m.tocando, m.capa.as_ref().map(|c| c.len()))));
        let t = Instant::now();
        drop(s);
        assert!(t.elapsed() < Duration::from_secs(2), "parar levou {:?}", t.elapsed());
        // Thread acabou: o canal de saída fechou.
        while rx.recv_timeout(Duration::from_millis(100)).is_ok() {}
        assert!(matches!(rx.recv_timeout(Duration::from_millis(100)), Err(mpsc::RecvTimeoutError::Disconnected)));
    }

    /// Rajada do arrasto: do volume fica só o último; os outros comandos seguem em ordem.
    #[test]
    fn rajada_de_volume_aplica_so_o_ultimo() {
        let (tx, rx) = mpsc::channel();
        for p in 0..40 {
            tx.send(Msg::Comando(Comando::Volume(p))).unwrap();
        }
        tx.send(Msg::Comando(Comando::TocarPausar)).unwrap();
        tx.send(Msg::Mudou).unwrap();
        tx.send(Msg::Comando(Comando::Volume(73))).unwrap();
        assert_eq!(drenar(&rx), Lote { mudou: true, comandos: vec![Comando::TocarPausar], volume: Some(73), parar: false });
        tx.send(Msg::Parar).unwrap();
        assert!(drenar(&rx).parar);
    }

    #[test]
    fn releituras_sao_curtas_e_limitadas() {
        assert!(ATRASOS_CAPA_MS.windows(2).all(|w| w[0] < w[1]), "crescente");
        assert!(ATRASOS_CAPA_MS.iter().chain(ATRASOS_COMANDO_MS.iter()).all(|&m| m <= 3000));
    }

    #[test]
    fn agendar_manda_releitura_depois_do_atraso() {
        let (tx, rx) = mpsc::channel();
        let t = Instant::now();
        agendar(&tx, 30);
        assert!(matches!(rx.recv_timeout(Duration::from_secs(2)), Ok(Msg::Mudou)));
        assert!(t.elapsed() >= Duration::from_millis(30), "não veio antes do atraso");
    }

    #[test]
    fn repetir_segue_a_ordem_do_spotify() {
        let ciclo: Vec<_> = std::iter::successors(Some(Repetir::Nao), |r| Some(r.proximo())).take(4).collect();
        assert_eq!(ciclo, [Repetir::Nao, Repetir::Lista, Repetir::Faixa, Repetir::Nao]);
    }

    /// O comando manda ao GSMTC a sequência desligado → playlist (List) → música (Track) → desligado.
    #[test]
    fn repetir_cicla_nos_tres_modos_do_gsmtc() {
        let mut r = Repetir::Nao;
        let mut enviados = vec![modo_de(r)];
        for _ in 0..3 {
            r = r.proximo();
            enviados.push(modo_de(r));
        }
        assert_eq!(enviados, [MediaPlaybackAutoRepeatMode::None, MediaPlaybackAutoRepeatMode::List, MediaPlaybackAutoRepeatMode::Track, MediaPlaybackAutoRepeatMode::None]);
    }

    /// Estado e comando usam o mesmo par: o que o app reporta volta igual para o botão.
    #[test]
    fn estado_e_comando_usam_o_mesmo_par() {
        for r in [Repetir::Nao, Repetir::Lista, Repetir::Faixa] {
            assert_eq!(repetir_de(modo_de(r)), r);
        }
    }

    #[test]
    fn quem_para_de_ouvir_derruba_a_thread() {
        let (tx, rx) = mpsc::channel();
        let s = Servico::iniciar(tx);
        drop(rx);
        // O próximo envio falha e a thread sai; o Drop não pode travar.
        s.comando(Comando::TocarPausar);
        drop(s);
    }
}
