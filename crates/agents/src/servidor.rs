//! Servidor do pipe da ilha (tokio).
//! - Sempre uma instância livre: assim que um cliente conecta, outra é criada (o cliente quase nunca vê
//!   ERROR_PIPE_BUSY; se vir, insiste até 120 ms).
//! - Só o usuário atual (DACL), FILE_FLAG_FIRST_PIPE_INSTANCE (2º dono falha), sem clientes remotos.
//! - Uma linha por conexão. Quem espera resposta fica até o núcleo mandar o efeito, o cliente sair
//!   ([`Evento::AgenteFoiEmbora`]) ou o prazo vencer ("none"). Nunca "allow" por conta própria.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eavely_common::pipe::{DaclUsuario, cliente_confiavel};
use eavely_common::protocolo::{MAX_LINHA, linha_resposta};
use eavely_core::{Efeito, Evento, TIMEOUT_DECISAO_MS};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeServer, PipeMode, ServerOptions};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::ajustes::{self, Situacao};
use crate::maestri::Maestri;
use crate::traduzir::{self, Espera, Traducao};

#[derive(Clone, Copy, Debug)]
pub struct Prazos {
    /// Ler a linha do cliente.
    pub leitura: Duration,
    /// Pergunta v1.1 sem resposta. O pedido vence no núcleo; aqui só uma rede de segurança.
    pub pergunta: Duration,
    pub pedido: Duration,
}

impl Default for Prazos {
    fn default() -> Self {
        let d = Duration::from_millis(TIMEOUT_DECISAO_MS);
        Prazos { leitura: Duration::from_secs(2), pergunta: d, pedido: d + Duration::from_secs(5) }
    }
}

struct Pendente {
    tx: oneshot::Sender<String>,
    espera: Espera,
}

type Pendentes = Arc<Mutex<HashMap<String, Pendente>>>;

/// Mensagem `config` aceita: quem atende (o runtime) aplica `acao` e manda o estado por `tx`.
pub struct PedidoConfig {
    pub acao: Option<ajustes::AcaoConfig>,
    pub tx: oneshot::Sender<Situacao>,
}

type Config = mpsc::UnboundedSender<PedidoConfig>;

/// O servidor rodando. Cair = parar de aceitar (as conversas em curso terminam sozinhas).
pub struct Servidor {
    pendentes: Pendentes,
    tarefa: JoinHandle<()>,
}

impl Servidor {
    /// Cria o pipe e começa a aceitar. Precisa de um runtime tokio. Falha se o nome já tem dono.
    pub fn iniciar(caminho: &str, eventos: mpsc::UnboundedSender<Evento>, prazos: Prazos) -> std::io::Result<Servidor> {
        Servidor::iniciar_com(caminho, eventos, prazos, None)
    }

    /// Com `maestri`, o que vem de um teammate não chega ao núcleo: pedido e pergunta recebem "none" na hora
    /// (o agente pergunta no próprio terminal) e aviso é descartado. Ver [`Maestri::marcar`]. O que aparece chega com `origem.maestro` preenchido.
    pub fn iniciar_com(caminho: &str, eventos: mpsc::UnboundedSender<Evento>, prazos: Prazos, maestri: Option<Arc<Maestri>>) -> std::io::Result<Servidor> {
        Servidor::iniciar_completo(caminho, eventos, prazos, maestri, None)
    }

    /// Com `config`, atende também a janela de Configurações; sem ele, a mensagem `config` é recusada.
    pub fn iniciar_completo(
        caminho: &str,
        eventos: mpsc::UnboundedSender<Evento>,
        prazos: Prazos,
        maestri: Option<Arc<Maestri>>,
        config: Option<Config>,
    ) -> std::io::Result<Servidor> {
        let dacl = Arc::new(DaclUsuario::nova().map_err(std::io::Error::other)?);
        let primeira = criar(caminho, &dacl, true)?;
        let pendentes: Pendentes = Arc::default();
        let (c, p) = (caminho.to_string(), pendentes.clone());
        let tarefa = tokio::spawn(async move {
            let mut livre = primeira;
            loop {
                if let Err(e) = livre.connect().await {
                    // Instância estragada (ex.: o cliente abriu e fechou antes): troca por outra.
                    tracing::warn!("pipe: connect falhou: {e}");
                    match criar(&c, &dacl, false) {
                        Ok(nova) => livre = nova,
                        Err(e) => {
                            tracing::error!("pipe: não criou instância nova: {e}");
                            return;
                        }
                    }
                    continue;
                }
                // Outra instância livre antes de atender.
                let atual = match criar(&c, &dacl, false) {
                    Ok(nova) => std::mem::replace(&mut livre, nova),
                    Err(e) => {
                        tracing::error!("pipe: não criou instância nova: {e}");
                        return;
                    }
                };
                tokio::spawn(atender(atual, eventos.clone(), p.clone(), prazos, maestri.clone(), config.clone()));
            }
        });
        Ok(Servidor { pendentes, tarefa })
    }

    /// Entrega um efeito do núcleo ao cliente que espera. `false` se ninguém espera esse id.
    pub fn responder(&self, efeito: &Efeito) -> bool {
        let Some(id) = traduzir::id_do_efeito(efeito) else { return false };
        let Some(p) = self.pendentes.lock().unwrap().remove(id) else { return false };
        match traduzir::resposta(efeito, &p.espera) {
            Some(linha) => p.tx.send(linha).is_ok(),
            None => false,
        }
    }

    /// Quantos clientes esperam resposta agora.
    pub fn esperando(&self) -> usize {
        self.pendentes.lock().unwrap().len()
    }
}

impl Drop for Servidor {
    fn drop(&mut self) {
        self.tarefa.abort();
    }
}

fn criar(caminho: &str, dacl: &DaclUsuario, primeira: bool) -> std::io::Result<NamedPipeServer> {
    let mut o = ServerOptions::new();
    o.first_pipe_instance(primeira).reject_remote_clients(true).pipe_mode(PipeMode::Byte).in_buffer_size(MAX_LINHA as u32).out_buffer_size(MAX_LINHA as u32);
    // SAFETY: os atributos apontam para o descritor do `dacl`, vivo enquanto o servidor existir.
    unsafe { o.create_with_security_attributes_raw(caminho, dacl.atributos()) }
}

async fn atender(mut pipe: NamedPipeServer, eventos: mpsc::UnboundedSender<Evento>, pendentes: Pendentes, prazos: Prazos, maestri: Option<Arc<Maestri>>, config: Option<Config>) {
    let Ok(Some(linha)) = tokio::time::timeout(prazos.leitura, ler_linha(&mut pipe)).await else { return };
    // Antes do relay: `config` nunca toca em pendentes nem vira evento do núcleo.
    if let Some(pedido) = ajustes::de_linha(&linha) {
        atender_config(&mut pipe, pedido, config).await;
        return;
    }
    let Some((id, mut t)) = traduzir::de_linha(&linha) else {
        tracing::debug!("pipe: mensagem fora do protocolo");
        return;
    };
    // Só o Maestro avisa. A consulta lê no máximo um arquivo de ~25 KB (0,3 ms), e só quando ele mudou.
    let teammate = match (&mut t, &maestri) {
        (Traducao::Aviso(e) | Traducao::Esperar(e, _), Some(m)) => m.marcar(e),
        _ => false,
    };
    let (evento, espera) = match t {
        _ if teammate => {
            tracing::debug!("pipe: {id} é de um teammate, não aparece");
            if matches!(t, Traducao::Esperar(..)) {
                let _ = pipe.write_all(linha_resposta(&id, None).as_bytes()).await;
            }
            return;
        }
        Traducao::Aviso(e) => {
            let _ = eventos.send(e);
            return;
        }
        Traducao::SemDecisao => {
            let _ = pipe.write_all(linha_resposta(&id, None).as_bytes()).await;
            return;
        }
        Traducao::Esperar(e, espera) => (e, espera),
    };
    let (tx, rx) = oneshot::channel();
    let prazo = if matches!(espera, Espera::Pedido) { prazos.pedido } else { prazos.pergunta };
    {
        let mut p = pendentes.lock().unwrap();
        if p.contains_key(&id) {
            return; // id repetido: o primeiro manda
        }
        p.insert(id.clone(), Pendente { tx, espera });
    }
    let _ = eventos.send(evento);

    let mut resto = [0u8; 1];
    let resposta = tokio::select! {
        r = rx => r.ok(),
        // O cliente não manda mais nada: ler termina quando ele fecha (respondido no terminal, morto).
        _ = pipe.read(&mut resto) => None,
        _ = tokio::time::sleep(prazo) => Some(linha_resposta(&id, None)),
    };
    let ainda_pendente = pendentes.lock().unwrap().remove(&id).is_some();
    match resposta {
        Some(l) => {
            let _ = pipe.write_all(l.as_bytes()).await;
            if ainda_pendente {
                // Venceu o prazo aqui: o núcleo tira o pedido/pergunta da tela.
                let _ = eventos.send(Evento::AgenteFoiEmbora { id });
            }
        }
        None => {
            let _ = eventos.send(Evento::AgenteFoiEmbora { id });
        }
    }
    // Cair fecha o handle: o que foi escrito continua legível pelo cliente.
}

async fn atender_config(pipe: &mut NamedPipeServer, pedido: Result<ajustes::Pedido, String>, config: Option<Config>) {
    use std::os::windows::io::AsRawHandle;
    let (id, situacao) = match pedido {
        Err(id) => (id, None),
        Ok(p) => {
            let (tx, rx) = oneshot::channel();
            let aceito = cliente_confiavel(pipe.as_raw_handle()) && config.is_some_and(|c| c.send(PedidoConfig { acao: p.acao, tx }).is_ok());
            let s = match aceito {
                true => tokio::time::timeout(Duration::from_secs(5), rx).await.ok().and_then(Result::ok),
                false => None,
            };
            (p.id, s)
        }
    };
    let _ = pipe.write_all(ajustes::resposta(&id, situacao.as_ref()).as_bytes()).await;
}

/// Até o primeiro `\n`, no máximo 64 KiB. `None` se fechou antes ou passou do limite.
async fn ler_linha(pipe: &mut NamedPipeServer) -> Option<String> {
    let mut buf = Vec::new();
    let mut pedaco = [0u8; 4096];
    loop {
        if let Some(fim) = buf.iter().position(|b| *b == b'\n') {
            return Some(String::from_utf8_lossy(&buf[..fim]).into_owned());
        }
        let n = pipe.read(&mut pedaco).await.ok()?;
        if n == 0 || buf.len() + n > MAX_LINHA {
            return None;
        }
        buf.extend_from_slice(&pedaco[..n]);
    }
}
