//! File shelf na casca (tarefa da shelf): soltar arquivos do Explorer na ilha e arrastar a cópia para fora.
//! - Soltar: `WM_DROPFILES` (`DragAcceptFiles`), tratado no wndproc da casca ([`crate::janela::aplicar`]).
//!   Roda sempre na thread dona da janela e não precisa de COM, o que importa no Makepad: medimos que os
//!   eventos dele rodam noutra thread, e o OLE (`RegisterDragDrop`) exige STA com laço de mensagens.
//!   shortcut: sem `IDropTarget` não há "arrastando por cima" (verde); trocar quando um teste na
//!   janela do Makepad mostrar em que thread/apartamento o OLE funciona.
//! - Arrastar para fora: `SHDoDragDrop` com o objeto de dados do próprio Shell e uma fonte que lê o botão real.
//!   Modal; roda no wndproc da casca (thread dona da janela). O arrasto em si NÃO é testado (soltaria onde
//!   estiver o cursor); o teste da casca confere só que o pedido chega no wndproc.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::core::BOOL;
use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, HWND, LPARAM, POINTL, S_OK, WPARAM};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, IDropSource, IDropSource_Impl, IDropTarget, IDropTarget_Impl, OleInitialize, OleUninitialize,
    RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::core::{HRESULT, Ref, implement};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{BHID_DataObject, DragFinish, DragQueryFileW, HDROP, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, GetWindowThreadProcessId, PostMessageW, RegisterWindowMessageW, SM_SWAPBUTTON, SW_SHOWNORMAL};
use windows::core::HSTRING;

type AoSoltar = Box<dyn Fn(Vec<PathBuf>) + Send + Sync>;
static AO_SOLTAR: Mutex<Option<AoSoltar>> = Mutex::new(None);

/// Quem recebe os caminhos soltos na ilha (a interface repassa como `Acao::Shelf(Adicionar)`).
/// Roda na thread da janela: não pode bloquear.
pub fn ao_soltar(f: impl Fn(Vec<PathBuf>) + Send + Sync + 'static) {
    *AO_SOLTAR.lock().unwrap() = Some(Box::new(f));
}

/// Chamado pelo wndproc da casca em `WM_DROPFILES`. Libera o HDROP.
pub(crate) fn tratar(hdrop: HDROP) {
    let caminhos = caminhos_de(hdrop);
    unsafe {
        DragFinish(hdrop);
    }
    entregar(caminhos);
}

/// Lê os caminhos de um HDROP (não libera: quem chama libera, como o Explorer manda).
fn caminhos_de(hdrop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let n = DragQueryFileW(hdrop, u32::MAX, None);
        let mut v = Vec::with_capacity(n as usize);
        for i in 0..n {
            let tam = DragQueryFileW(hdrop, i, None) as usize;
            let mut buf = vec![0u16; tam + 1];
            let lidos = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
            v.push(PathBuf::from(String::from_utf16_lossy(&buf[..lidos])));
        }
        v
    }
}

fn entregar(caminhos: Vec<PathBuf>) {
    if caminhos.is_empty() {
        return;
    }
    match AO_SOLTAR.lock().unwrap().as_ref() {
        Some(f) => f(caminhos),
        None => tracing::debug!("soltar: ninguém ouvindo"),
    }
}

/// Quem ouve "arquivo entrou sobre a ilha" (o `DragEnter` do alvo): a UI abre a ilha na vista do File shelf.
/// Chamado na thread da janela: não pode bloquear (`send` de canal ilimitado).
static ARRASTAR_SOBRE: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

pub fn ouvir_arrastar_sobre(tx: std::sync::mpsc::Sender<()>) {
    *ARRASTAR_SOBRE.lock().unwrap() = Some(tx);
}

/// Quem ouve "o arrasto saiu da zona da ilha sem soltar": a UI volta à página anterior.
static ARRASTAR_SAIU: Mutex<Option<std::sync::mpsc::Sender<()>>> = Mutex::new(None);

pub fn ouvir_arrastar_saiu(tx: std::sync::mpsc::Sender<()>) {
    *ARRASTAR_SAIU.lock().unwrap() = Some(tx);
}

/// Chamado pela casca (vigia) enquanto o botão esquerdo está pressionado e há imagem de arrasto do Windows:
/// `entrou` = a imagem chegou na zona do notch; senão, saiu. Sem o alvo OLE: o método é o mesmo do antigo.
pub(crate) fn avisar_arrasto(entrou: bool) {
    let canal = if entrou { &ARRASTAR_SOBRE } else { &ARRASTAR_SAIU };
    if let Some(tx) = canal.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        let _ = tx.send(());
    }
}

const CF_HDROP: u16 = 15;

fn formato_arquivos() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

/// Alvo OLE da ilha: sem ele o Explorer só manda o `WM_DROPFILES` no soltar, sem o "arrastando por cima".
#[implement(IDropTarget)]
struct Alvo;

impl IDropTarget_Impl for Alvo_Impl {
    fn DragEnter(&self, pdataobj: Ref<IDataObject>, _teclas: MODIFIERKEYS_FLAGS, _ponto: &POINTL, efeito: *mut DROPEFFECT) -> windows::core::Result<()> {
        // Diagnóstico do arrastar sobre a ilha (log "soltar: ..."): se não aparece nada, o OLE não recebe o arrasto.
        tracing::info!("soltar: DragEnter");
        if let Ok(d) = pdataobj.ok() {
            let fmt = formato_arquivos();
            let arquivos = unsafe { d.QueryGetData(&fmt).is_ok() };
            tracing::info!(arquivos, "soltar: DragEnter com dados");
            if arquivos && let Some(tx) = ARRASTAR_SOBRE.lock().unwrap().as_ref() {
                let _ = tx.send(());
            }
        }
        unsafe {
            if !efeito.is_null() {
                *efeito = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }

    fn DragOver(&self, _teclas: MODIFIERKEYS_FLAGS, _ponto: &POINTL, efeito: *mut DROPEFFECT) -> windows::core::Result<()> {
        unsafe {
            if !efeito.is_null() {
                *efeito = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn Drop(&self, pdataobj: Ref<IDataObject>, _teclas: MODIFIERKEYS_FLAGS, _ponto: &POINTL, efeito: *mut DROPEFFECT) -> windows::core::Result<()> {
        if let Ok(d) = pdataobj.ok() {
            let fmt = formato_arquivos();
            // O objeto de dados do Explorer entrega o HDROP num STGMEDIUM: liberamos com ReleaseStgMedium.
            if let Ok(mut meio) = unsafe { d.GetData(&fmt) } {
                let hdrop = HDROP(unsafe { meio.u.hGlobal.0 });
                let caminhos = caminhos_de(hdrop);
                unsafe {
                    ReleaseStgMedium(&mut meio);
                }
                entregar(caminhos);
            }
        }
        unsafe {
            if !efeito.is_null() {
                *efeito = DROPEFFECT_COPY;
            }
        }
        Ok(())
    }
}

/// Registra o alvo OLE na janela da casca (na thread da janela, com OLE em STA).
pub(crate) fn registrar_alvo(hwnd: HWND) -> Result<(), String> {
    let r = unsafe {
        OleInitialize(None).map_err(|e| format!("OLE nesta thread: {e}"))?;
        let alvo: IDropTarget = Alvo.into();
        RegisterDragDrop(hwnd, &alvo).map_err(|e| e.to_string())
    };
    // Diagnóstico: E_ALREADY/RPC_E_WRONG_THREAD aqui = o Makepad já tem alvo, ou a thread não é a da janela.
    match &r {
        Ok(()) => tracing::info!("soltar: alvo OLE registrado"),
        Err(e) => tracing::warn!("soltar: alvo OLE não registrou: {e}"),
    }
    r
}

pub(crate) fn revogar_alvo(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}

/// Abre `caminho` com o verbo "open" (arquivo no programa padrão; pasta no Explorer). Não bloqueia: ShellExecuteW
/// só dispara o processo. Retorna erro se o Shell recusar (valor <= 32).
pub fn abrir(caminho: &Path) -> Result<(), String> {
    let r = unsafe { ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(caminho.as_os_str()), None, None, SW_SHOWNORMAL) };
    if (r.0 as usize) > 32 { Ok(()) } else { Err(format!("ShellExecuteW recusou ({})", r.0 as usize)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrasto {
    Copiado,
    /// O destino pediu mover: a NOSSA cópia não é apagada (o Explorer copia dela).
    Movido,
    Cancelado,
}

/// Objeto de dados do Shell para `caminho` (arquivo OU pasta): é o que o Explorer lê no arrasto.
fn dados_de(caminho: &Path) -> windows::core::Result<IDataObject> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(caminho.as_os_str()), None)?;
        item.BindToHandler(None, &BHID_DataObject)
    }
}

fn apertada(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}

/// Botão principal do mouse pelo estado físico (vale em qualquer thread; respeita mouse de canhoto).
fn botao_principal() -> bool {
    let swap = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    apertada(if swap { VK_RBUTTON.0 } else { VK_LBUTTON.0 } as i32)
}

/// Esc cancela; botão solto solta; senão segue arrastando.
fn decidir(esc: bool, botao: bool) -> HRESULT {
    if esc {
        DRAGDROP_S_CANCEL
    } else if !botao {
        DRAGDROP_S_DROP
    } else {
        S_OK
    }
}

/// Fonte do arrasto: decide pelo estado REAL do botão (GetAsyncKeyState), não pelo estado de entrada da thread.
/// Rede de segurança: o laço do OLE nunca fica preso esperando um "soltar" que a thread não vê.
#[implement(IDropSource)]
struct Fonte;

impl IDropSource_Impl for Fonte_Impl {
    fn QueryContinueDrag(&self, esc: BOOL, _teclas: MODIFIERKEYS_FLAGS) -> HRESULT {
        decidir(esc.as_bool() || apertada(VK_ESCAPE.0 as i32), botao_principal())
    }

    fn GiveFeedback(&self, _efeito: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Arrasta `caminho` (a cópia na shelf) para fora da ilha. Modal até soltar ou cancelar.
/// Sem o botão pressionado não entra no laço modal (um clique solto ficava preso no SHDoDragDrop).
/// Chamar SÓ na thread dona de `hwnd` (o wndproc da casca): ver [`arrastar_fora`].
pub fn arrastar(hwnd: HWND, caminho: &Path) -> Result<Arrasto, String> {
    if !botao_principal() {
        return Ok(Arrasto::Cancelado);
    }
    unsafe {
        // Já iniciado é ok (S_FALSE também conta e é desfeito abaixo); MTA nesta thread dá erro.
        OleInitialize(None).map_err(|e| format!("OLE nesta thread: {e}"))?;
    }
    let r = dados_de(caminho).and_then(|dados| unsafe {
        // A ilha pode ter o mouse preso desde o MouseDown; o laço do OLE precisa dele.
        let _ = ReleaseCapture();
        let fonte: IDropSource = Fonte.into();
        SHDoDragDrop(Some(hwnd), &dados, &fonte, DROPEFFECT_COPY)
    });
    unsafe { OleUninitialize() };
    let efeito = r.map_err(|e| format!("SHDoDragDrop: {e} (HRESULT {:#010x})", e.code().0))?;
    tracing::info!(efeito = efeito.0, "soltar: SHDoDragDrop voltou");
    Ok(if efeito.contains(DROPEFFECT_MOVE) {
        Arrasto::Movido
    } else if efeito.contains(DROPEFFECT_COPY) {
        Arrasto::Copiado
    } else {
        Arrasto::Cancelado
    })
}

/// Caminho esperando o wndproc da casca pegar.
static PENDENTE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Mensagem própria da casca para "arraste o pendente" (registrada: não colide com as do Makepad).
pub(crate) fn msg_arrastar() -> u32 {
    static M: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *M.get_or_init(|| unsafe { RegisterWindowMessageW(windows::core::w!("Eavely.ArrastarFora")) })
}

/// Pede o arrasto de saída. O `handle_event` do Makepad roda FORA da thread dona da janela, e o laço do
/// OLE numa thread sem a janela nunca vê o botão soltar: ficava preso e segurava o arrasto do Windows inteiro.
/// Então posta para a janela e o wndproc da casca (thread dona, com OLE em STA) faz o arrasto.
/// `hwnd` vai como inteiro (HWND não é `Send`). A cópia é sempre COPY: o original nunca é movido.
pub fn arrastar_fora(hwnd: isize, caminho: PathBuf) {
    *PENDENTE.lock().unwrap_or_else(|e| e.into_inner()) = Some(caminho);
    if let Err(e) = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), msg_arrastar(), WPARAM(0), LPARAM(0)) } {
        tracing::warn!("soltar: não postou o arrasto: {e}");
    }
}

#[cfg(test)]
pub(crate) fn tem_pendente() -> bool {
    PENDENTE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Chamado pelo wndproc da casca na mensagem [`msg_arrastar`] (thread dona da janela).
pub(crate) fn tratar_arrasto(hwnd: HWND) {
    let Some(caminho) = PENDENTE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    let (eu, dona) = unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(hwnd, None)) };
    tracing::info!(caminho = %caminho.display(), eu, dona, "soltar: arrasto de saída começou");
    match arrastar(hwnd, &caminho) {
        Ok(a) => tracing::info!(?a, "soltar: arrasto de saída terminou"),
        Err(e) => tracing::warn!("soltar: arrasto de saída falhou: {e}"),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::time::Duration;

    /// A fonte nunca segura o laço: botão solto = soltar, Esc = cancelar (Esc vence).
    #[test]
    fn fonte_decide_pelo_botao_real() {
        assert_eq!(decidir(false, true), S_OK);
        assert_eq!(decidir(false, false), DRAGDROP_S_DROP);
        assert_eq!(decidir(true, true), DRAGDROP_S_CANCEL);
        assert_eq!(decidir(true, false), DRAGDROP_S_CANCEL);
    }

    /// Pasta de verdade: a montagem do objeto de dados (o passo que travava) tem de voltar com CF_HDROP.
    /// Não arrasta nada: só monta o objeto e consulta o formato (um teste soltaria onde estiver o cursor).
    #[test]
    fn dados_de_pasta_trazem_cf_hdrop_sem_travar() {
        let pasta = std::env::temp_dir().join(format!("eavely-soltar-pasta-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let p = pasta.clone();
        std::thread::spawn(move || {
            let r = unsafe { OleInitialize(None) }
                .map_err(|e| e.to_string())
                .and_then(|_| dados_de(&p).map_err(|e| e.to_string()))
                .map(|d| unsafe { d.QueryGetData(&formato_arquivos()) }.is_ok());
            let _ = tx.send(r);
        });
        let r = rx.recv_timeout(Duration::from_secs(10)).expect("montar os dados da pasta não travou");
        let _ = std::fs::remove_dir_all(&pasta);
        assert_eq!(r, Ok(true), "pasta tem de oferecer CF_HDROP");
    }
}
