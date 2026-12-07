//! Runtime da ilha: liga o núcleo aos serviços. Uma thread tokio roda o laço do núcleo:
//! - entram eventos do pipe (agents), ações da interface (Ponte), planos da casca (shell) e prazos do núcleo;
//! - saem respostas ao pipe, regras "Sempre" no disco, o `Estado` publicado e as caixas de mídia e tarefas.
//!
//! Ciclo de tela cheia: plano `Destruida` → `Evento::TelaCheia(true)` → `estado.tela_cheia` (a interface
//! destrói a janela) a mídia e o HUD param. Ilha escondida também para a mídia. Ao voltar, tudo religa.

use std::path::PathBuf;
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::Duration;

use eavely_agents::ajustes::{AcaoConfig, Situacao};
use eavely_agents::maestri::Maestri;
use eavely_agents::{PedidoConfig, Prazos, Servidor, hooks, regras};
use eavely_common::config::{self, Config};
use eavely_common::Canal;
use eavely_core::pomodoro::Config as CfgPomodoro;
use eavely_core::{Atualizacao, FaseAtualizacao, Acao, AcaoPomodoro, AcaoShelf, AcaoSistema, AcaoTarefa, Ajustes, Caixa, ComandoMidia, Efeito, Entrada, Escolha, Estado, Evento, Ponte, RECOLHER_S, TipoAviso};

use eavely_shelf::{Prateleira, Shelf};
use eavely_shell::atalho::Atalho;

use crate::autostart;

/// Entre uma checagem automática e a próxima.
const ENTRE_CHECAGENS: Duration = Duration::from_secs(6 * 3600);
const REABRA: &str = "feche e abra o Eavely para usar a outra versão";
/// O "Depois" vale por um dia.
const ADIAR_POR: Duration = Duration::from_secs(24 * 3600);

/// De onde vêm as versões novas. O app usa a chave e o `baixar` do `eavely-update`; os testes trocam tudo.
pub struct Fonte {
    /// `None` = atualização desligada (nada é baixado).
    pub chave: Option<[u8; 32]>,
    pub baixar: Arc<eavely_update::Baixar>,
    /// Fecha a ilha para o `main` abrir de novo. `false` = não deu para fechar.
    pub reiniciar: Arc<dyn Fn() -> bool + Send + Sync>,
    /// Espera até a 1ª checagem automática.
    pub primeira: Duration,
}

/// O que o trabalho de atualização (fora do laço) devolve.
enum Update {
    Consultado(Result<Option<eavely_update::Release>, String>),
    Baixando(u8),
    Instalado(Result<(), String>),
}

/// Atalho global: na thread dele, logo depois do WM_HOTKEY (o Windows deixa a ilha ir para frente), dá o foco
/// do teclado à ilha e avisa o núcleo.
fn iniciar_atalho(ponte: Arc<Ponte>, texto: &str) -> Result<Atalho, String> {
    Atalho::iniciar(texto, move || {
        if !eavely_shell::atalho::tomar_foco() {
            tracing::info!("atalho: o Windows não deu o foco à ilha");
        }
        ponte.acao(Acao::FocarIlha);
    })
}

/// Atalho do timer: começar/pausar (o mesmo gesto do botão principal). Só avisa o núcleo; sem foco à ilha.
fn iniciar_atalho_timer(ponte: Arc<Ponte>, texto: &str) -> Result<Atalho, String> {
    Atalho::iniciar(texto, move || ponte.acao(Acao::Pomodoro(AcaoPomodoro::Principal)))
}

/// Prateleira pronta para a UI: os itens e o ícone real de cada um (cache na casca; sem ícone = genérico).
fn prateleira(itens: Vec<eavely_shelf::Item>, erro: Option<String>) -> Prateleira {
    let icones = itens.iter().filter_map(|i| eavely_shell::icones::de(&i.caminho, i.pasta).map(|ic| (i.id, ic))).collect();
    Prateleira { itens, erro, icones }
}

fn agora_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
use eavely_media::{Comando, Midia};
use eavely_shell::geometria::Plano;
use eavely_tasks::{Banco, Lista};
use tokio::sync::mpsc;

/// O que a interface lê além do `Estado` (a Ponte).
#[derive(Clone)]
pub struct Caixas {
    /// `None` até a casca dizer onde a ilha fica.
    pub plano: Arc<Caixa<Option<Plano>>>,
    pub midia: Arc<Caixa<Option<Midia>>>,
    pub tarefas: Arc<Caixa<Lista>>,
    pub ajustes: Arc<Caixa<Ajustes>>,
    pub shelf: Arc<Caixa<Prateleira>>,
}

/// O que as ações de sistema tocam. Os testes apontam tudo para pastas e chaves descartáveis.
pub struct Sistema {
    pub canal: Canal,
    /// `eavely-cli.exe` deste canal (ao lado do `eavely.exe`).
    pub cli: PathBuf,
    pub exe: PathBuf,
    /// `settings.json` do Claude Code; `None` = não achou o perfil.
    pub settings_claude: Option<PathBuf>,
    /// Chave Run (`autostart::RUN` no app de verdade).
    pub chave_run: String,
    pub atualizacao: Fonte,
}

pub struct Opcoes {
    /// Pasta de dados do canal (regras.json, tarefas.db).
    pub pasta: PathBuf,
    /// Nome do pipe (`Canal::nome_pipe`).
    pub pipe: String,
    pub maestri: Option<Maestri>,
    /// Liga a mídia do Windows (os testes desligam: dependem do que toca no PC).
    pub midia: bool,
    /// Registra o atalho global (os testes desligam: brigaria com uma ilha aberta no PC).
    pub atalho: bool,
    pub sistema: Sistema,
}

pub struct Runtime {
    pub ponte: Arc<Ponte>,
    pub caixas: Caixas,
    planos: std_mpsc::Sender<Plano>,
    // Por último: cair para o laço e os serviços (o servidor do pipe para de aceitar).
    _tokio: tokio::runtime::Runtime,
}

impl Runtime {
    /// Sobe tudo. Falha se o pipe já tem dono (outra ilha no mesmo canal).
    pub fn iniciar(o: Opcoes) -> std::io::Result<Runtime> {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("eavely-runtime").enable_all().build()?;
        let (tx_eventos, rx_eventos) = mpsc::unbounded_channel();
        let (tx_acoes, rx_acoes) = mpsc::unbounded_channel();
        let ponte = Arc::new(Ponte::nova(move |a| {
            let _ = tx_acoes.send(a);
        }));
        let caixas = Caixas { plano: Arc::new(Caixa::nova(None)), midia: Arc::new(Caixa::nova(None)), tarefas: Arc::new(Caixa::nova(Lista::default())),
            ajustes: Arc::new(Caixa::nova(Ajustes::default())),
            shelf: Arc::new(Caixa::nova(Prateleira::default())),
        };
        let maestri_ok = o.maestri.is_some();
        let (tx_config, rx_config) = mpsc::unbounded_channel();
        let srv = {
            let _g = rt.enter();
            Servidor::iniciar_completo(&o.pipe, tx_eventos.clone(), Prazos::default(), o.maestri.map(Arc::new), Some(tx_config))?
        };

        // Casca → laço. A vigia usa canal std; uma thread repassa para o tokio.
        let (planos, rx_std) = std_mpsc::channel::<Plano>();
        let (tx_planos, rx_planos) = mpsc::unbounded_channel();
        std::thread::Builder::new().name("eavely-planos".into()).spawn(move || {
            for p in rx_std {
                if tx_planos.send(p).is_err() {
                    break;
                }
            }
        })?;

        // Mídia → caixa direto (não passa pelo núcleo).
        let (tx_midia, rx_midia) = std_mpsc::channel::<Option<Midia>>();
        let cx_midia = caixas.midia.clone();
        std::thread::Builder::new().name("eavely-midia-caixa".into()).spawn(move || {
            for m in rx_midia {
                cx_midia.publicar(m);
            }
        })?;

        let (tx_update, rx_update) = mpsc::unbounded_channel();
        let shelf = Shelf::nova(o.pasta.join("shelf"));
        let laco = Laco {
            estado: Estado::default(),
            pasta: o.pasta,
            srv,
            ponte: ponte.clone(),
            caixas: caixas.clone(),
            banco: None,
            midia_ligada: o.midia,
            registra_atalhos: o.atalho,
            at: Atualizacao::default(),
            trocado: false,
            release: None,
            proxima_checagem: None,
            reaparece: None,
            tx_update,
            atalho: None,
            atalho_erro: None,
            atalho_timer: None,
            atalho_timer_ativo: String::new(),
            atalho_timer_erro: None,
            dia_aplicado: 0,
            midia: None,
            tx_midia,
            hud: None,
            tx_eventos,
            sistema: o.sistema,
            pipe: o.pipe,
            maestri_ok,
            hooks_erro: None,
            config: Config::default(),
            gravar_foco: false,
            shelf,
        };
        rt.spawn(laco.rodar(rx_eventos, rx_acoes, rx_planos, rx_config, rx_update));
        Ok(Runtime { ponte, caixas, planos, _tokio: rt })
    }

    /// Para a vigia da casca (`Vigia::iniciar(.., runtime.planos())`).
    pub fn planos(&self) -> std_mpsc::Sender<Plano> {
        self.planos.clone()
    }
}

struct Laco {
    estado: Estado,
    pasta: PathBuf,
    srv: Servidor,
    ponte: Arc<Ponte>,
    caixas: Caixas,
    banco: Option<Banco>,
    midia_ligada: bool,
    registra_atalhos: bool,
    /// O que a tela mostra (`checar`, `versao` e `anterior` entram na hora de publicar).
    at: Atualizacao,
    /// Os exes já foram trocados, mas a ilha não reiniciou.
    trocado: bool,
    /// Release conferido, esperando o "Atualizar agora".
    release: Option<eavely_update::Release>,
    proxima_checagem: Option<tokio::time::Instant>,
    /// Quando o "Depois" vence.
    reaparece: Option<tokio::time::Instant>,
    tx_update: mpsc::UnboundedSender<Update>,
    atalho: Option<Atalho>,
    atalho_erro: Option<String>,
    atalho_timer: Option<Atalho>,
    atalho_timer_ativo: String,
    atalho_timer_erro: Option<String>,
    /// Último dia local (yyyymmdd) mandado ao núcleo (`Evento::DiaLocal`).
    dia_aplicado: u32,
    midia: Option<eavely_media::Servico>,
    tx_midia: std_mpsc::Sender<Option<Midia>>,
    /// HUD de volume e bateria: por evento, direto ao núcleo. Ligado junto com a mídia (os testes desligam).
    hud: Option<eavely_hud::Servico>,
    tx_eventos: mpsc::UnboundedSender<Evento>,
    sistema: Sistema,
    pipe: String,
    maestri_ok: bool,
    hooks_erro: Option<String>,
    config: Config,
    /// Grava o tempo focado de hoje sozinho (falso se o config.json é de versão mais nova).
    gravar_foco: bool,
    shelf: Shelf,
}

impl Laco {
    /// O relógio da Ponte: o mesmo que a interface lê com `ponte.agora()`.
    fn agora(&self) -> u64 {
        self.ponte.agora()
    }

    async fn rodar(
        mut self,
        mut eventos: mpsc::UnboundedReceiver<Evento>,
        mut acoes: mpsc::UnboundedReceiver<Acao>,
        mut planos: mpsc::UnboundedReceiver<Plano>,
        mut pedidos: mpsc::UnboundedReceiver<PedidoConfig>,
        mut updates: mpsc::UnboundedReceiver<Update>,
    ) {
        self.banco = match Banco::abrir(&self.pasta.join("tarefas.db")) {
            Ok(b) => Some(b),
            Err(e) => {
                tracing::error!("tarefas: banco não abriu: {e}");
                None
            }
        };
        let (c, origem) = config::carregar(&self.pasta);
        tracing::info!("config: {origem:?}");
        // Tempo focado de hoje volta do arquivo; o primeiro `DiaLocal` do laço zera se o dia salvo não for hoje.
        self.estado.pomodoro_foco_hoje_ms = c.pomodoro_foco_hoje_ms;
        self.estado.pomodoro_dia = c.pomodoro_dia;
        // Arquivo de versão mais nova: não sobrescrever sozinho (só ação do usuário grava, como antes).
        self.gravar_foco = !matches!(origem, config::Origem::VersaoNova { .. });
        self.config = c;
        eavely_shell::vigia::fixar_monitor(&self.config.monitor);
        self.reativar_atalhos();
        self.agendar_checagem();
        // Pomodoro: a configuração guardada entra no núcleo antes de qualquer tela.
        let cfg = self.pomodoro_da_config();
        self.aplicar(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Configurar(cfg))));
        self.recarregar_tarefas();
        self.publicar_ajustes(None);
        // Limpeza da shelf ao abrir (a interface avisa antes, por `expira_ms`).
        let apagados = self.shelf.limpar_vencidos(agora_ms());
        if apagados > 0 {
            tracing::info!("shelf: {apagados} itens vencidos apagados");
        }
        self.caixas.shelf.publicar(prateleira(self.shelf.listar(), None));
        self.ligar_midia(true);
        self.ligar_hud(true);
        let regras = regras::carregar(&self.pasta);
        self.aplicar(Entrada::Evento(Evento::RegrasCarregadas(regras)));
        loop {
            // Dia local (Pomodoro: o foco de hoje zera à meia-noite). Confere antes de dormir.
            let (dia, ate_meia_noite) = eavely_shell::hora::agora_local();
            if dia != self.dia_aplicado {
                self.dia_aplicado = dia;
                self.aplicar(Entrada::Evento(Evento::DiaLocal(dia)));
            }
            // Dorme até o próximo prazo do núcleo ou a meia-noite local, o que vier antes (sem polling).
            let prazo = self.estado.proximo_prazo().map_or(ate_meia_noite, |p| p.saturating_sub(self.agora()).min(ate_meia_noite));
            // Atualização: o mesmo laço dorme até a checagem ou o fim do "Depois"; sem nenhum, não há prazo.
            let prazo_update = [self.proxima_checagem, self.reaparece].into_iter().flatten().min();
            let entrada = tokio::select! {
                Some(e) = eventos.recv() => Entrada::Evento(e),
                Some(a) = acoes.recv() => Entrada::Acao(a),
                Some(p) = planos.recv() => self.plano(p),
                _ = tokio::time::sleep(Duration::from_millis(prazo)) => Entrada::Evento(Evento::Tick),
                Some(p) = pedidos.recv() => {
                    self.pedido_config(p);
                    continue;
                }
                Some(u) = updates.recv() => {
                    self.resultado_update(u);
                    continue;
                }
                _ = tokio::time::sleep_until(prazo_update.unwrap_or_else(tokio::time::Instant::now)), if prazo_update.is_some() => {
                    self.venceu_update();
                    continue;
                }
                else => break,
            };
            self.aplicar(entrada);
        }
    }

    /// Janela de Configurações: aplica pelo mesmo caminho da interface e devolve o estado novo.
    fn pedido_config(&mut self, p: PedidoConfig) {
        match p.acao {
            // Autostart e hooks podem ter mudado por fora: relê.
            None => self.publicar_ajustes(None),
            Some(AcaoConfig::Sistema(s)) => self.aplicar(Entrada::Acao(Acao::Sistema(s))),
            Some(AcaoConfig::Pomodoro(c)) => self.aplicar(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Configurar(c)))),
        }
        let situacao = Situacao { ajustes: self.caixas.ajustes.ler(), pomodoro: self.estado.pomodoro.cfg };
        let _ = p.tx.send(situacao);
    }

    /// Serviços de fora do núcleo, depois o passo e os efeitos.
    fn aplicar(&mut self, entrada: Entrada) {
        match &entrada {
            Entrada::Evento(Evento::TarefasMudaram) => self.recarregar_tarefas(),
            Entrada::Evento(Evento::AvisoChegou(a)) if matches!(a.tipo, TipoAviso::Tarefa { .. }) => self.recarregar_tarefas(),
            Entrada::Acao(Acao::Midia(c)) => self.comando_midia(*c),
            Entrada::Acao(Acao::Tarefa(t)) => self.tarefa(*t),
            Entrada::Acao(Acao::Sistema(s)) => self.sistema(s.clone()),
            Entrada::Acao(Acao::Shelf(s)) => self.acao_shelf(s.clone()),
            Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Configurar(c))) => self.guardar_pomodoro(*c),
            Entrada::Acao(Acao::SoltarFoco) => eavely_shell::atalho::devolver_foco(),
            // "Responder no terminal" (pedido ou pergunta) e "Abrir terminal" trazem o terminal para frente.
            Entrada::Acao(Acao::AbrirTerminal { id } | Acao::Decidir { id, escolha: Escolha::NoTerminal }) => self.trazer_terminal(id),
            _ => {}
        }
        let agora = self.agora();
        for ef in self.estado.passo(entrada, agora) {
            match &ef {
                Efeito::Responder { .. } | Efeito::ResponderPergunta { .. } => {
                    // false = o agente já foi embora (respondeu no terminal): nada a fazer.
                    self.srv.responder(&ef);
                }
                Efeito::GravarRegra(_) | Efeito::ApagarRegra(_) => {
                    if let Err(e) = regras::aplicar(&self.pasta, &ef) {
                        tracing::error!("regras: não gravou: {e}");
                    }
                }
                // A interface lê `estado.tela_cheia`.
                Efeito::DestruirInterface | Efeito::RecriarInterface => {}
                // A interface lê `estado.pomodoro_aviso` (reação do Eavy). O som é o aviso do Windows (discreto).
                Efeito::FimDeFase(f) => {
                    tracing::info!(fase = ?f, "pomodoro: fim de fase");
                    eavely_shell::som::fim_de_fase();
                }
            }
        }
        // Grava só quando muda (foco concluído ou virada do dia).
        let foco = (self.estado.pomodoro_foco_hoje_ms, self.estado.pomodoro_dia);
        if foco != (self.config.pomodoro_foco_hoje_ms, self.config.pomodoro_dia) {
            (self.config.pomodoro_foco_hoje_ms, self.config.pomodoro_dia) = foco;
            if self.gravar_foco {
                self.salvar_config();
            }
        }
        if self.ponte.estado().versao != self.estado.versao {
            self.ponte.estado.publicar(Arc::new(self.estado.clone()));
        }
    }

    fn plano(&mut self, p: Plano) -> Entrada {
        self.caixas.plano.publicar(Some(p));
        // Mídia só com a ilha à vista.
        self.ligar_midia(matches!(p, Plano::Em(_)));
        // HUD só para em tela cheia (no traço e escondida o aviso ainda pode aparecer).
        self.ligar_hud(!matches!(p, Plano::Destruida(_)));
        Entrada::Evento(Evento::TelaCheia(matches!(p, Plano::Destruida(_))))
    }

    fn ligar_midia(&mut self, sim: bool) {
        let sim = sim && self.midia_ligada;
        if sim && self.midia.is_none() {
            self.midia = Some(eavely_media::Servico::iniciar(self.tx_midia.clone()));
        } else if !sim && self.midia.is_some() {
            // shortcut: soltar espera a thread da mídia (< 2 s, testado) dentro do laço; mova para spawn_blocking se travar.
            self.midia = None;
            self.caixas.midia.publicar(None);
        }
    }

    fn ligar_hud(&mut self, sim: bool) {
        if !sim {
            self.hud = None;
        } else if self.midia_ligada && self.hud.is_none() {
            let tx = self.tx_eventos.clone();
            self.hud = eavely_hud::Servico::iniciar(move |e| {
                let _ = tx.send(e);
            })
            .map_err(|e| tracing::error!("hud: {e}"))
            .ok();
        }
    }

    fn comando_midia(&self, c: ComandoMidia) {
        let c = match c {
            ComandoMidia::TocarPausar => Comando::TocarPausar,
            ComandoMidia::Proxima => Comando::Proxima,
            ComandoMidia::Anterior => Comando::Anterior,
            ComandoMidia::Aleatorio => Comando::Aleatorio,
            ComandoMidia::Repetir => Comando::Repetir,
            ComandoMidia::Volume(p) => Comando::Volume(p),
            ComandoMidia::Mudo => Comando::Mudo,
            ComandoMidia::Posicao(ms) => Comando::Posicao(ms),
        };
        if let Some(m) = &self.midia {
            m.comando(c);
        }
    }

    fn tarefa(&mut self, t: AcaoTarefa) {
        let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let Some(b) = self.banco.as_mut() else { return };
        let r = match t {
            AcaoTarefa::Aceitar(id) => b.aceitar(id, agora),
            AcaoTarefa::Recusar(id) => b.recusar(id, agora),
            AcaoTarefa::Concluir(id) => b.concluir(id, agora),
        };
        if let Err(e) = r {
            tracing::error!("tarefas: {t:?} falhou: {e}");
        }
        self.recarregar_tarefas();
    }

    fn sistema(&mut self, s: AcaoSistema) {
        let sis = &self.sistema;
        let mut diagnostico = None;
        match s {
            AcaoSistema::Hooks(ligar) => {
                let r = match (&sis.settings_claude, ligar) {
                    (None, _) => Err("perfil do Claude Code não encontrado".to_string()),
                    (Some(arq), true) => hooks::instalar(arq, &sis.cli, sis.canal).map(|_| ()).map_err(|e| e.to_string()),
                    // Desligar só tira se o dono é ESTE canal (não derruba o outro canal).
                    (Some(arq), false) => match hooks::dono(arq) {
                        Ok(Some(c)) if c == sis.canal => hooks::desinstalar(arq).map(|_| ()).map_err(|e| e.to_string()),
                        Ok(_) => Ok(()),
                        Err(e) => Err(e.to_string()),
                    },
                };
                if let Err(e) = &r {
                    tracing::error!("hooks: {e}");
                }
                self.hooks_erro = r.err();
            }
            AcaoSistema::Autostart(ligar) => {
                let r = if ligar { autostart::ligar(&sis.chave_run, sis.canal, &sis.exe) } else { autostart::desligar(&sis.chave_run, sis.canal) };
                if let Err(e) = r {
                    tracing::error!("{e}");
                }
            }
            AcaoSistema::PedirDiagnostico => diagnostico = Some(self.diagnostico()),
            AcaoSistema::ReduzirMovimento(v) => {
                self.config.reduzir_movimento = v;
                self.salvar_config();
            }
            AcaoSistema::Atalho(texto) => {
                // Desligado: só confere a escrita e guarda; "em uso" aparece quando ligar.
                let ok = if self.config.atalho_ligado {
                    self.registrar_atalho(&texto)
                } else {
                    self.atalho_erro = eavely_shell::atalho::ler(&texto).err();
                    self.atalho_erro.is_none()
                };
                if ok {
                    self.config.atalho = texto;
                    self.salvar_config();
                }
            }
            AcaoSistema::AtalhoLigado(v) => {
                self.config.atalho_ligado = v;
                self.salvar_config();
                self.reativar_atalhos();
            }
            AcaoSistema::AtalhoTimerLigado(v) => {
                self.config.atalho_timer_ligado = v;
                self.salvar_config();
                self.reativar_atalhos();
            }
            AcaoSistema::RestaurarAtalhos => {
                let f = config::Config::default();
                (self.config.atalho, self.config.atalho_timer) = (f.atalho, f.atalho_timer);
                (self.config.atalho_ligado, self.config.atalho_timer_ligado) = (true, true);
                self.salvar_config();
                self.reativar_atalhos();
            }
            AcaoSistema::AbrirNoHover(v) => {
                self.config.abrir_no_hover = v;
                self.salvar_config();
            }
            AcaoSistema::HudVolume(v) => {
                self.config.hud_volume = v;
                self.salvar_config();
            }
            AcaoSistema::HudBateria(v) => {
                self.config.hud_bateria = v;
                self.salvar_config();
            }
            AcaoSistema::ChecarAtualizacoes(v) => {
                self.config.checar_atualizacao = Some(v);
                self.salvar_config();
                self.agendar_checagem();
            }
            AcaoSistema::VerificarAtualizacao => self.verificar(),
            AcaoSistema::AtualizarAgora => self.atualizar(),
            AcaoSistema::AdiarAtualizacao => {
                self.at.adiada = true;
                self.reaparece = Some(tokio::time::Instant::now() + ADIAR_POR);
            }
            AcaoSistema::VoltarVersao => self.voltar(),
            AcaoSistema::RelogioParada(v) => {
                self.config.relogio_parada = v;
                self.salvar_config();
            }
            AcaoSistema::RecolherEm(s) => {
                self.config.recolher_s = s.clamp(*RECOLHER_S.start(), *RECOLHER_S.end());
                self.salvar_config();
            }
            AcaoSistema::Monitor(nome) => {
                eavely_shell::vigia::fixar_monitor(&nome);
                self.config.monitor = nome;
                self.salvar_config();
            }
            AcaoSistema::AtalhoTimer(texto) => self.trocar_atalho_timer(texto),
            AcaoSistema::AbrirConfig => eavely_shell::config::abrir(&sis.exe, sis.canal),
        }
        self.publicar_ajustes(diagnostico);
    }

    fn pasta_do_exe(&self) -> PathBuf {
        self.sistema.exe.parent().map(PathBuf::from).unwrap_or_default()
    }

    /// Marca a próxima checagem automática (só com o "sim" do usuário e com chave).
    fn agendar_checagem(&mut self) {
        let fonte = &self.sistema.atualizacao;
        let sim = self.config.checar_atualizacao == Some(true) && fonte.chave.is_some();
        self.proxima_checagem = sim.then(|| tokio::time::Instant::now() + fonte.primeira);
    }

    fn venceu_update(&mut self) {
        let agora = tokio::time::Instant::now();
        if self.reaparece.is_some_and(|t| t <= agora) {
            (self.reaparece, self.at.adiada) = (None, false);
        }
        if self.proxima_checagem.is_some_and(|t| t <= agora) {
            self.proxima_checagem = Some(agora + ENTRE_CHECAGENS);
            self.verificar();
        }
        self.publicar_ajustes(None);
    }

    /// Consulta fora do laço (rede lenta não trava a ilha). Uma operação por vez.
    fn verificar(&mut self) {
        if self.at.fase != FaseAtualizacao::Parada {
            return;
        }
        if self.trocado {
            self.at.erro = Some(REABRA.into());
            return;
        }
        let Some(chave) = self.sistema.atualizacao.chave else {
            self.at.erro = Some("atualização ainda não configurada".into());
            return;
        };
        (self.at.fase, self.at.erro) = (FaseAtualizacao::Verificando, None);
        let (baixar, tx, canal) = (self.sistema.atualizacao.baixar.clone(), self.tx_update.clone(), self.sistema.canal);
        tokio::task::spawn_blocking(move || {
            let r = eavely_update::consultar(&*baixar, &chave, canal.nome(), env!("CARGO_PKG_VERSION"));
            let _ = tx.send(Update::Consultado(r));
        });
    }

    fn atualizar(&mut self) {
        if self.at.fase != FaseAtualizacao::Parada {
            return;
        }
        let Some(release) = self.release.clone() else {
            self.at.erro = Some("nenhuma versão nova para instalar".into());
            return;
        };
        (self.at.fase, self.at.erro) = (FaseAtualizacao::Baixando(0), None);
        let (baixar, tx, pasta) = (self.sistema.atualizacao.baixar.clone(), self.tx_update.clone(), self.pasta_do_exe());
        tokio::task::spawn_blocking(move || {
            let r = eavely_update::atualizar(&*baixar, &pasta, env!("CARGO_PKG_VERSION"), &release, &mut |p| {
                let _ = tx.send(Update::Baixando(p));
            });
            let _ = tx.send(Update::Instalado(r));
        });
    }

    fn voltar(&mut self) {
        if self.at.fase != FaseAtualizacao::Parada {
            return;
        }
        self.at.erro = None;
        match eavely_update::voltar(&self.pasta_do_exe()) {
            Ok(()) => self.reiniciar(),
            Err(e) => self.at.erro = Some(e.to_string()),
        }
    }

    fn reiniciar(&mut self) {
        self.at.fase = FaseAtualizacao::Reiniciando;
        self.publicar_ajustes(None);
        if !(self.sistema.atualizacao.reiniciar)() {
            (self.trocado, self.release, self.at.nova) = (true, None, None);
            self.at.notas.clear();
            self.at.fase = FaseAtualizacao::Parada;
            self.at.erro = Some(REABRA.into());
        }
    }

    fn resultado_update(&mut self, u: Update) {
        match u {
            Update::Consultado(r) => {
                self.at.fase = FaseAtualizacao::Parada;
                match r {
                    Ok(release) => {
                        self.at.ultima_ms = u64::try_from(agora_ms()).ok();
                        let nova = release.as_ref().map(|r| r.versao.clone());
                        // Saiu outra versão: o "Depois" da anterior não vale.
                        if nova != self.at.nova {
                            (self.reaparece, self.at.adiada) = (None, false);
                        }
                        self.at.notas = release.as_ref().map(|r| r.notas.clone()).unwrap_or_default();
                        (self.at.nova, self.release) = (nova, release);
                    }
                    Err(e) => {
                        tracing::warn!("atualização: consulta falhou: {e}");
                        self.at.erro = Some(e);
                    }
                }
            }
            Update::Baixando(p) => self.at.fase = FaseAtualizacao::Baixando(p),
            Update::Instalado(Ok(())) => self.reiniciar(),
            Update::Instalado(Err(e)) => {
                tracing::warn!("atualização: não instalou: {e}");
                (self.at.fase, self.at.erro) = (FaseAtualizacao::Parada, Some(e));
            }
        }
        self.publicar_ajustes(None);
    }

    /// Janela do terminal de quem mandou `id` (pedido ou aviso), achada pelo `eavely-cli`. Dentro do Maestri é
    /// a janela do Maestri (focar o terminal certo espera um comando do Maestri).
    fn trazer_terminal(&self, id: &str) {
        let origem = (self.estado.pendentes.iter().find(|p| p.id == id).map(|p| &p.origem))
            .or_else(|| self.estado.avisos.iter().find(|a| a.id == id).map(|a| &a.origem));
        match origem.and_then(|o| o.janela) {
            Some(j) if eavely_shell::janela::trazer_para_frente(j) => {}
            Some(j) => tracing::info!("terminal de {id}: o Windows não trouxe a janela {j} para frente"),
            None => tracing::info!("terminal de {id}: janela desconhecida"),
        }
    }

    /// Cópia e remoção fora do laço (arquivo grande não trava a ilha). A `Shelf` serializa as cópias.
    fn acao_shelf(&self, s: AcaoShelf) {
        let (shelf, caixa) = (self.shelf.clone(), self.caixas.shelf.clone());
        tokio::task::spawn_blocking(move || {
            let erro = match s {
                AcaoShelf::Adicionar(caminhos) => shelf.adicionar(&caminhos, agora_ms()).err(),
                AcaoShelf::Remover(id) => (!shelf.remover(id)).then(|| "item não encontrado".to_string()),
                AcaoShelf::Limpar => {
                    shelf.limpar();
                    None
                }
            };
            if let Some(e) = &erro {
                tracing::warn!("shelf: {e}");
            }
            caixa.publicar(prateleira(shelf.listar(), erro));
        });
    }

    /// Solta os dois atalhos e registra só os que estão ligados (início, chaves e "Restaurar padrões").
    fn reativar_atalhos(&mut self) {
        (self.atalho, self.atalho_erro) = (None, None);
        (self.atalho_timer, self.atalho_timer_erro) = (None, None);
        self.atalho_timer_ativo.clear();
        if !self.registra_atalhos {
            return;
        }
        if self.config.atalho_ligado {
            let texto = self.config.atalho.clone();
            self.registrar_atalho(&texto);
        }
        if self.config.atalho_timer_ligado {
            let texto = self.config.atalho_timer.clone();
            self.registrar_atalho_timer(&texto);
        }
    }

    /// Troca o atalho global. Solta o antigo antes (a mesma combinação brigaria consigo mesma); se o novo não
    /// registra (em uso por outro app, ou inválido), volta ao antigo e o erro vai para os Ajustes.
    fn registrar_atalho(&mut self, texto: &str) -> bool {
        drop(self.atalho.take());
        match iniciar_atalho(self.ponte.clone(), texto) {
            Ok(a) => {
                self.atalho = Some(a);
                self.atalho_erro = None;
                true
            }
            Err(e) => {
                tracing::warn!("{e}");
                self.atalho_erro = Some(e);
                self.atalho = iniciar_atalho(self.ponte.clone(), &self.config.atalho).ok();
                false
            }
        }
    }

    /// Escolha do usuário: só vale se registrar a combinação pedida; senão volta a anterior, com o motivo.
    fn trocar_atalho_timer(&mut self, texto: String) {
        if let Err(e) = eavely_shell::atalho::ler(&texto) {
            self.atalho_timer_erro = Some(e);
            return;
        }
        if !self.config.atalho_timer_ligado {
            (self.config.atalho_timer, self.atalho_timer_erro) = (texto, None);
            self.salvar_config();
            return;
        }
        self.registrar_atalho_timer(&texto);
        if self.atalho_timer_ativo == texto {
            self.config.atalho_timer = texto;
            self.salvar_config();
        } else {
            let anterior = self.config.atalho_timer.clone();
            self.registrar_atalho_timer(&anterior);
            self.atalho_timer_erro = Some(format!("{texto} já está em uso por outro app"));
        }
    }

    /// Config do Pomodoro guardada → núcleo.
    fn pomodoro_da_config(&self) -> CfgPomodoro {
        let c = &self.config;
        CfgPomodoro { foco_min: c.pomodoro_foco_min, pausa_min: c.pomodoro_pausa_min, pausa_longa_min: c.pomodoro_pausa_longa_min, ciclos: c.pomodoro_ciclos, auto: c.pomodoro_auto }
    }

    /// Configuração do Pomodoro escolhida na interface: valida (como o núcleo), guarda e grava em `config.json`.
    fn guardar_pomodoro(&mut self, c: CfgPomodoro) {
        let c = c.validada();
        self.config.pomodoro_foco_min = c.foco_min;
        self.config.pomodoro_pausa_min = c.pausa_min;
        self.config.pomodoro_pausa_longa_min = c.pausa_longa_min;
        self.config.pomodoro_ciclos = c.ciclos;
        self.config.pomodoro_auto = c.auto;
        self.salvar_config();
    }

    /// Registra o atalho do timer: o pedido; se outro app já usa, a reserva (Ctrl+Alt+P). Quem ficou ativo e o
    /// motivo (se não for o pedido) vão para `Ajustes`, para a tela de configurações mostrar.
    fn registrar_atalho_timer(&mut self, texto: &str) {
        drop(self.atalho_timer.take());
        self.atalho_timer_ativo.clear();
        self.atalho_timer_erro = None;
        let mut ultimo = String::new();
        for t in [texto, "Ctrl+Alt+P"] {
            match iniciar_atalho_timer(self.ponte.clone(), t) {
                Ok(a) => {
                    self.atalho_timer = Some(a);
                    self.atalho_timer_ativo = t.to_string();
                    self.atalho_timer_erro = (t != texto).then(|| format!("{texto} já está em uso; usando {t}"));
                    return;
                }
                Err(e) => {
                    tracing::warn!("atalho do timer ({t}) não registrou: {e}");
                    ultimo = e;
                }
            }
        }
        self.atalho_timer_erro = Some(format!("nenhum atalho do timer registrou: {ultimo}"));
    }

    fn salvar_config(&self) {
        if let Err(e) = config::salvar(&self.pasta, &self.config) {
            tracing::error!("config: não gravou: {e}");
        }
    }

    fn hooks_dono(&self) -> Option<Canal> {
        self.sistema.settings_claude.as_deref().and_then(|a| hooks::dono(a).ok().flatten())
    }

    fn publicar_ajustes(&self, diagnostico: Option<String>) {
        let s = &self.sistema;
        self.caixas.ajustes.publicar(Ajustes {
            canal: s.canal.nome().to_string(),
            atualizacao: Atualizacao {
                checar: self.config.checar_atualizacao,
                versao: env!("CARGO_PKG_VERSION").to_string(),
                anterior: eavely_update::anterior(&self.pasta_do_exe()),
                ..self.at.clone()
            },
            hooks_dono: self.hooks_dono().map(|c| c.nome().to_string()),
            hooks_erro: self.hooks_erro.clone(),
            autostart: autostart::ligado(&s.chave_run, s.canal, &s.exe),
            diagnostico,
            reduzir_movimento: self.config.reduzir_movimento,
            abrir_no_hover: self.config.abrir_no_hover,
            hud_volume: self.config.hud_volume,
            hud_bateria: self.config.hud_bateria,
            relogio_parada: self.config.relogio_parada,
            recolher_s: self.config.recolher_s,
            monitor: self.config.monitor.clone(),
            atalho: self.config.atalho.clone(),
            atalho_erro: self.atalho_erro.clone(),
            atalho_ligado: self.config.atalho_ligado,
            atalho_timer_ligado: self.config.atalho_timer_ligado,
            atalho_timer: if self.config.atalho_timer_ligado { self.atalho_timer_ativo.clone() } else { self.config.atalho_timer.clone() },
            atalho_timer_erro: self.atalho_timer_erro.clone(),
        });
    }

    /// Texto de "Copiar diagnóstico". Sem conteúdo de pedidos nem nomes de usuário: caminhos do perfil
    /// viram %USERPROFILE%, o SID sai do nome do pipe. A interface mostra antes de copiar.
    fn diagnostico(&self) -> String {
        let s = &self.sistema;
        let e = &self.estado;
        let t = self.caixas.tarefas.ler();
        let sim = |b: bool| if b { "sim" } else { "não" };
        let texto = format!(
            "Eavely {} ({})\nWindows: {} {}\nHooks do Claude Code: dono = {}{}\nAutostart: {}\nMaestri: {}\nPipe: {}\n\
             Mídia ligada: {}\nPedidos na tela: {} | avisos: {} | regras Sempre: {}\nTarefas: {} abertas, {} propostas\nPasta de dados: {}\n",
            env!("CARGO_PKG_VERSION"),
            s.canal.nome(),
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.hooks_dono().map_or("nenhum", |c| c.nome()),
            self.hooks_erro.as_ref().map(|e| format!(" (erro: {e})")).unwrap_or_default(),
            sim(autostart::ligado(&s.chave_run, s.canal, &s.exe)),
            if self.maestri_ok { "pasta encontrada" } else { "não encontrado" },
            // O SID (S-1-5-21-…) tem hífens: corta no começo dele.
            self.pipe.split("-S-1-").next().unwrap_or_default().to_string() + "-<SID>",
            sim(self.midia.is_some()),
            e.pendentes.len(),
            e.avisos.len(),
            e.regras.len(),
            t.abertas.len(),
            t.propostas.len(),
            self.pasta.display(),
        );
        match std::env::var("USERPROFILE") {
            Ok(perfil) if !perfil.is_empty() => texto.replace(&perfil, "%USERPROFILE%"),
            _ => texto,
        }
    }

    fn recarregar_tarefas(&mut self) {
        let agora = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
        let Some(b) = self.banco.as_mut() else { return };
        let _ = b.limpar(agora);
        match (b.abertas(), b.propostas(agora)) {
            (Ok(abertas), Ok(propostas)) => self.caixas.tarefas.publicar(Lista { abertas, propostas }),
            (Err(e), _) | (_, Err(e)) => tracing::error!("tarefas: leitura falhou: {e}"),
        }
    }
}
