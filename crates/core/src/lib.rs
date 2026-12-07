//! Estado, eventos, ações e regras puras. Sem Makepad e sem Windows.
//!
//! Contrato com a interface ("Contrato núcleo ↔ interface"):
//! - Serviços mandam [`Evento`], a interface manda [`Acao`]. Só [`Estado::passo`] muda o estado.
//! - O runtime publica um `Arc<Estado>` novo quando `versao` muda; a interface só lê.
//! - Relógio injetável: `agora` entra como argumento (ms monotônicos). Nada aqui lê a hora sozinho.
//! - [`Efeito`] é o que o runtime tem de fazer fora do núcleo (responder ao pipe, gravar regra etc.).

pub mod pomodoro;
pub mod ponte;
pub use pomodoro::Pomodoro;
pub use ponte::{Caixa, Ponte};

/// Milissegundos monotônicos, dados pelo relógio do runtime (ou do teste).
pub type Instante = u64;

/// Espera máxima por um clique antes de "sem decisão". Igual ao padrão do cliente.
pub const TIMEOUT_DECISAO_MS: u64 = 110_000;

/// Estado-alvo da ilha. A animação entre eles é da interface.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ilha {
    #[default]
    Fechada,
    /// Aviso discreto (terminou, aviso, pergunta).
    Compacta,
    /// Pedido de permissão na tela, ou aberta pelo usuário.
    Aberta,
}

/// De onde veio o pedido (variáveis do Maestri; vazio fora dele).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Origem {
    pub workspace: Option<String>,
    pub terminal: Option<String>,
    /// `isManager` do terminal no Maestri, preenchido pelo servidor (`eavely-agents`). `Some(false)` nunca chega
    /// aqui (teammate não aparece). `None` = fora do Maestri ou não deu para saber.
    pub maestro: Option<bool>,
    /// Nome do terminal no canvas do Maestri, preenchido pelo servidor. A interface mostra
    /// este; sem ele, a última pasta do `cwd`; sem ela, o agente.
    pub nome: Option<String>,
    /// Janela do terminal do agente (HWND como número), achada pelo `eavely-cli`. O runtime traz para frente
    /// em "Responder no terminal" e "Abrir terminal". Dentro do Maestri é a janela do Maestri.
    pub janela: Option<i64>,
}

impl Origem {
    /// Veio de um terminal do Maestri mas não deu para saber se é o Maestro:
    /// aparece, com o aviso discreto "não consegui saber se é o Maestro".
    pub fn maestro_desconhecido(&self) -> bool {
        self.terminal.is_some() && self.maestro.is_none()
    }
}

/// Pedido de permissão esperando clique. `id` é o do protocolo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub id: String,
    pub agente: String,
    pub ferramenta: Option<String>,
    /// Resumo já cortado em texto puro (nunca interpretado como markup).
    pub entrada: Option<String>,
    pub cwd: Option<String>,
    pub origem: Origem,
    /// Preenchidos pelo núcleo ao chegar.
    pub chegou: Instante,
    pub prazo: Instante,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TipoAviso {
    Terminou,
    Aviso,
    /// 1 a 4 questões (AskUserQuestion). Alguma sem opções = texto livre: a ilha só aponta para o terminal.
    Pergunta { questoes: Vec<Questao> },
    /// `task add`/MCP: "Tarefa proposta: X" ou, se já existia, "Já existe: X" (texto em `Aviso.texto`).
    /// Discreto e some sozinho em [`AVISO_TAREFA_MS`].
    Tarefa { duplicada: bool },
}

/// Quanto o aviso de tarefa fica na compacta.
pub const AVISO_TAREFA_MS: Instante = 6_000;

/// Avisos guardados no máximo.
/// Passou disso, sai o mais antigo que não seja pergunta (pergunta segura um agente esperando).
pub const MAX_AVISOS: usize = 20;

/// Uma questão de uma pergunta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questao {
    pub texto: String,
    pub opcoes: Vec<String>,
    pub multipla: bool,
    pub permite_outro: bool,
}

pub const MAX_QUESTOES: usize = 4;

/// Notificação que não espera resposta (v1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aviso {
    pub id: String,
    pub tipo: TipoAviso,
    pub agente: String,
    pub texto: Option<String>,
    pub cwd: Option<String>,
    pub origem: Origem,
}

/// Regra "Sempre": ferramenta + projeto (cwd normalizado).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegraSempre {
    pub ferramenta: String,
    pub projeto: String,
}

/// O que volta ao agente. `SemDecisao` = o terminal do agente assume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decisao {
    Permitir,
    Negar,
    Sempre,
    SemDecisao,
}

/// Escolha de um clique. "Permitir" só nasce daqui, nunca de um valor padrão.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Escolha {
    Permitir,
    Negar,
    Sempre,
    /// "Responder no terminal": devolve sem decisão e o agente pergunta lá.
    NoTerminal,
}

/// Valores de `agent` no protocolo. Compare com estas constantes, não com texto solto.
pub const CLAUDE_CODE: &str = "claude-code";
pub const ANTIGRAVITY: &str = "antigravity";

/// Agentes cuja regra "Sempre" o núcleo aceita. Os outros ainda não.
pub fn suporta_sempre(agente: &str) -> bool {
    agente == CLAUDE_CODE
}

/// Serviços → núcleo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Evento {
    /// `chegou` e `prazo` do pedido são ignorados: o núcleo usa `agora`.
    PedidoChegou(Pedido),
    AvisoChegou(Aviso),
    /// O agente respondeu no terminal ou fechou (ou a pergunta venceu): tira o pedido ou a pergunta sem responder.
    AgenteFoiEmbora { id: String },
    TelaCheia(bool),
    /// Acorda o núcleo para vencer prazos. O runtime agenda por [`Estado::proximo_prazo`].
    Tick,
    /// Regras carregadas do disco no início.
    RegrasCarregadas(Vec<RegraSempre>),
    /// `eavely-cli task add` gravou no banco de tarefas. O núcleo não guarda tarefas: o runtime relê o banco.
    TarefasMudaram,
    /// Dia local atual (yyyymmdd). Quando muda, zera `pomodoro_foco_hoje_ms` (virada à meia-noite local).
    DiaLocal(u32),
    /// Volume do Windows mudou (`eavely-hud`, callback COM). `pct` 0–100.
    VolumeMudou { pct: u8, mudo: bool },
    /// Bateria ou tomada mudou (`eavely-hud`, `WM_POWERBROADCAST`). PC sem bateria nunca manda.
    Energia(Bateria),
}

/// Bateria do PC: carga e se está na tomada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bateria {
    pub pct: u8,
    pub na_tomada: bool,
}

/// HUD de volume e bateria. A interface mostra o aviso enquanto `agora - ultimo_aviso_ms < HUD_MS` e se esconde
/// sozinha (o núcleo não agenda o fim: quem desenha pede o quadro de despertar).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hud {
    pub volume_pct: Option<u8>,
    pub mudo: bool,
    pub bateria: Option<Bateria>,
    /// Relógio do núcleo (ms) da última mudança que merece aviso. A 1ª leitura de cada serviço só preenche o valor.
    pub ultimo_aviso_ms: Option<u64>,
}

/// Quanto tempo o HUD fica à vista depois do último aviso (ms).
pub const HUD_MS: u64 = 1_500;
/// Cargas em que a bateria avisa ao descer (fora da tomada). Mudar a tomada também avisa; 1% a mais ou a menos, não.
pub const BATERIA_BAIXA: [u8; 3] = [20, 10, 5];

impl Hud {
    fn volume(&mut self, pct: u8, mudo: bool, agora: Instante) {
        let pct = pct.min(100);
        if (self.volume_pct, self.mudo) == (Some(pct), mudo) {
            return;
        }
        let primeira = self.volume_pct.is_none();
        (self.volume_pct, self.mudo) = (Some(pct), mudo);
        if !primeira {
            self.ultimo_aviso_ms = Some(agora);
        }
    }

    fn energia(&mut self, b: Bateria, agora: Instante) {
        let b = Bateria { pct: b.pct.min(100), ..b };
        let Some(antes) = self.bateria.replace(b) else { return };
        let cruzou = !b.na_tomada && BATERIA_BAIXA.iter().any(|&l| b.pct <= l && antes.pct > l);
        if antes.na_tomada != b.na_tomada || cruzou {
            self.ultimo_aviso_ms = Some(agora);
        }
    }
}

/// Interface → núcleo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Acao {
    /// Só vale para um pedido pendente com o mesmo `id`.
    Decidir { id: String, escolha: Escolha },
    AbrirIlha,
    FecharIlha,
    DispensarAvisos,
    RevogarRegra(RegraSempre),
    /// Resposta a uma pergunta: `respostas[i]` são as escolhas da questão `i`, na mesma ordem.
    /// Só vale se todas casarem com as opções do aviso.
    Responder { id: String, respostas: Vec<Vec<String>> },
    /// Mídia e tarefas: o runtime executa (mídia do Windows, banco). Não mudam o `Estado` do núcleo.
    Midia(ComandoMidia),
    Tarefa(AcaoTarefa),
    /// Configurações → sistema: o runtime executa e publica o resultado em [`Ajustes`].
    Sistema(AcaoSistema),
    /// "Abrir terminal" no cartão de terminou (Coucou views.ts:736): traz o terminal do agente do aviso `id`
    /// para frente, pela `Origem`. O núcleo ignora; o runtime tenta (hoje não há como: ver o runtime).
    AbrirTerminal { id: String },
    /// File shelf: o runtime copia/apaga as CÓPIAS e publica a `Prateleira`. Nunca toca no original.
    Shelf(AcaoShelf),
    /// O instante é o do núcleo (a interface não manda relógio).
    Pomodoro(AcaoPomodoro),
    /// Atalho global de acessibilidade (o runtime manda): a ilha abre com o foco do teclado.
    FocarIlha,
    /// Esc com o foco do teclado na ilha (a interface manda): o runtime devolve o foco a quem estava na frente.
    SoltarFoco,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcaoPomodoro {
    /// Começar / Pausar / Continuar.
    Principal,
    Pular,
    /// Reiniciar a rodada (primeiro foco, parado). A configuração fica.
    Parar,
    /// Durações, ciclos e avanço automático (validados pelo núcleo). Presets e "Personalizado" usam isto.
    Configurar(pomodoro::Config),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcaoShelf {
    /// Arquivos/pastas soltos na ilha (caminhos do Explorer).
    Adicionar(Vec<std::path::PathBuf>),
    Remover(u64),
    Limpar,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcaoSistema {
    /// Este canal vira (true) ou deixa de ser (false) o dono dos hooks do Claude Code.
    Hooks(bool),
    Autostart(bool),
    /// Monta o texto de "Copiar diagnóstico". A interface MOSTRA o texto e só copia no clique.
    PedirDiagnostico,
    ReduzirMovimento(bool),
    AbrirNoHover(bool),
    /// Chaves do HUD de volume e do de bateria (Configurações). Ligadas de fábrica.
    HudVolume(bool),
    HudBateria(bool),
    /// Troca o atalho global (ex.: "Ctrl+Shift+F12"). Em uso por outro app: erro em `Ajustes.atalho_erro`.
    Atalho(String),
    /// Troca o atalho do timer. Inválido ou em uso: fica o anterior e o erro vai a `Ajustes.atalho_timer_erro`.
    AtalhoTimer(String),
    /// Liga/desliga o atalho global / o do timer. Desligado não é registrado no Windows (a combinação fica guardada).
    AtalhoLigado(bool),
    AtalhoTimerLigado(bool),
    /// Combinações de fábrica e os dois atalhos ligados.
    RestaurarAtalhos,
    /// Atualização: consentimento da checagem a cada 6 h (a pergunta da 1ª vez).
    ChecarAtualizacoes(bool),
    /// Consulta agora; vale mesmo com a checagem automática desligada ou sem resposta.
    VerificarAtualizacao,
    /// Baixa, confere, troca e reinicia.
    AtualizarAgora,
    /// "Depois": esconde o cartão da ilha (a janela continua mostrando).
    AdiarAtualizacao,
    /// Volta à versão do backup (a tela pede o 2º clique; a ilha não pergunta).
    VoltarVersao,
    /// Relógio na ilha parada.
    RelogioParada(bool),
    /// Segundos até a ilha aberta recolher (o runtime limita a [`RECOLHER_S`]).
    RecolherEm(u32),
    /// Monitor fixo da ilha (`\\.\DISPLAYn`); vazio = automático.
    Monitor(String),
    /// Botão da ilha: abre a janela de Configurações (outro processo).
    AbrirConfig,
}

/// Limites de [`AcaoSistema::RecolherEm`].
pub const RECOLHER_S: std::ops::RangeInclusive<u32> = 5..=120;

/// Em que passo a atualização está.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FaseAtualizacao {
    #[default]
    Parada,
    Verificando,
    /// 0 a 100.
    Baixando(u8),
    Reiniciando,
}

/// Atualização do app (cartão "Nova versão" e seção Atualizações). Regras:
/// "em dia" = `nova` None + `ultima_ms` Some + `erro` None.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Atualizacao {
    /// `None` = ainda não perguntou (1ª vez); sem `Some(true)` não há checagem automática.
    pub checar: Option<bool>,
    /// Versão que está rodando.
    pub versao: String,
    /// Versão nova com manifesto conferido.
    pub nova: Option<String>,
    /// Texto puro.
    pub notas: String,
    pub adiada: bool,
    pub fase: FaseAtualizacao,
    /// Última consulta que deu certo (ms desde 1970).
    pub ultima_ms: Option<u64>,
    /// Versão guardada no backup, para "voltar".
    pub anterior: Option<String>,
    pub erro: Option<String>,
}

/// Situação do sistema para a tela de Configurações (o runtime publica numa `Caixa`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ajustes {
    /// `stable` ou `dev` (tag "DEV").
    pub canal: String,
    pub atualizacao: Atualizacao,
    /// Canal dono dos hooks (`stable`/`dev`), `None` = nenhum.
    pub hooks_dono: Option<String>,
    /// Última falha ao mexer nos hooks (ex.: settings.json inválido, que não é tocado).
    pub hooks_erro: Option<String>,
    pub autostart: bool,
    pub diagnostico: Option<String>,
    /// Da config (`config.json`), desligados de fábrica.
    pub reduzir_movimento: bool,
    pub abrir_no_hover: bool,
    /// Mostrar o aviso de volume / de bateria na ilha (`config.json`: `hud_volume`, `hud_bateria`). Ligados de fábrica.
    pub hud_volume: bool,
    pub hud_bateria: bool,
    /// Relógio na ilha parada, segundos até recolher e monitor fixo ("" = automático). Do `config.json`.
    pub relogio_parada: bool,
    pub recolher_s: u32,
    pub monitor: String,
    /// Atalho global de acessibilidade (padrão "Win+Alt+E") e o erro, se não registrou.
    pub atalho: String,
    pub atalho_erro: Option<String>,
    /// Chaves dos dois atalhos. Desligado: sem erro, e `atalho_timer` traz a combinação guardada.
    pub atalho_ligado: bool,
    pub atalho_timer_ligado: bool,
    /// Atalho do timer que ficou ativo ("" = nenhum). Se o pedido (Win+Alt+T) falhou, é o de reserva (Ctrl+Alt+P).
    pub atalho_timer: String,
    /// Por que o atalho do timer não é o pedido (ou nenhum registrou).
    pub atalho_timer_erro: Option<String>,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes {
            canal: "stable".into(),
            atualizacao: Atualizacao::default(),
            hooks_dono: None,
            hooks_erro: None,
            autostart: false,
            diagnostico: None,
            reduzir_movimento: false,
            abrir_no_hover: false,
            hud_volume: true,
            hud_bateria: true,
            relogio_parada: true,
            recolher_s: 15,
            monitor: String::new(),
            atalho: String::new(),
            atalho_erro: None,
            atalho_ligado: true,
            atalho_timer_ligado: true,
            atalho_timer: String::new(),
            atalho_timer_erro: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComandoMidia {
    TocarPausar,
    Proxima,
    Anterior,
    Aleatorio,
    Repetir,
    /// Volume SÓ do app que toca (0–100). Não é o volume do Windows.
    Volume(u8),
    /// Liga/desliga o mudo do app que toca.
    Mudo,
    /// Posição da faixa em ms (absoluto), para a barra de progresso. O app que toca decide se aceita.
    Posicao(u64),
}

/// Sobre uma tarefa do banco (`id` de `eavely_tasks::Tarefa`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcaoTarefa {
    Aceitar(i64),
    Recusar(i64),
    Concluir(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entrada {
    Evento(Evento),
    Acao(Acao),
}

/// Núcleo → runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Efeito {
    Responder { id: String, decisao: Decisao },
    ResponderPergunta { id: String, respostas: Vec<Vec<String>> },
    GravarRegra(RegraSempre),
    ApagarRegra(RegraSempre),
    DestruirInterface,
    RecriarInterface,
    /// Uma fase do Pomodoro acabou (`Foco`, `Pausa` ou `PausaLonga`): o runtime toca o som, a interface reage (Eavy).
    FimDeFase(pomodoro::Fase),
}

/// Retrato que a interface lê.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Estado {
    /// Sobe a cada mudança. A interface redesenha quando muda.
    pub versao: u64,
    pub ilha: Ilha,
    /// O usuário abriu a ilha à mão (não fecha sozinha ao esvaziar os pedidos).
    pub aberta_pelo_usuario: bool,
    /// Ordem de chegada; a interface mostra o primeiro.
    pub pendentes: Vec<Pedido>,
    pub avisos: Vec<Aviso>,
    pub regras: Vec<RegraSempre>,
    pub tela_cheia: bool,
    /// O tempo mora aqui (sobrevive à janela destruída em tela cheia).
    pub pomodoro: Pomodoro,
    /// Fase que acabou de vencer: aviso discreto (ilha compacta) até `DispensarAvisos`.
    pub pomodoro_aviso: Option<pomodoro::Fase>,
    /// Milissegundos de foco CONCLUÍDO hoje (só fases de Foco que terminaram; pausa e fase interrompida não contam).
    /// Zera quando o dia local muda (`Evento::DiaLocal`).
    pub pomodoro_foco_hoje_ms: u64,
    /// Dia local a que `pomodoro_foco_hoje_ms` se refere (yyyymmdd).
    pub pomodoro_dia: u32,
    /// Avisos que somem sozinhos: (id, quando).
    pub avisos_somem: Vec<(String, Instante)>,
    /// A ilha está com o foco do teclado (veio pelo atalho global): a interface mostra o anel e ouve as teclas.
    pub foco_teclado: bool,
    /// Volume e bateria do sistema.
    pub hud: Hud,
}

impl Estado {
    /// Aplica uma entrada no instante `agora`. Devolve os efeitos para o runtime.
    pub fn passo(&mut self, entrada: Entrada, agora: Instante) -> Vec<Efeito> {
        let antes = self.clone();
        let mut ef = Vec::new();
        match entrada {
            Entrada::Evento(e) => self.evento(e, agora, &mut ef),
            Entrada::Acao(a) => self.acao(a, agora, &mut ef),
        }
        self.vencer(agora, &mut ef);
        self.ilha = self.ilha_alvo();
        if *self != antes {
            self.versao = antes.versao + 1;
        }
        ef
    }

    /// Próximo prazo a vencer, para o runtime dormir até lá (sem polling).
    pub fn proximo_prazo(&self) -> Option<Instante> {
        let somem = self.avisos_somem.iter().map(|(_, t)| *t);
        self.pendentes.iter().map(|p| p.prazo).chain(self.pomodoro.prazo()).chain(somem).min()
    }

    fn evento(&mut self, e: Evento, agora: Instante, ef: &mut Vec<Efeito>) {
        match e {
            Evento::PedidoChegou(mut p) => {
                if self.casa_regra(&p) {
                    ef.push(Efeito::Responder { id: p.id, decisao: Decisao::Sempre });
                } else if !self.pendentes.iter().any(|x| x.id == p.id) {
                    p.chegou = agora;
                    p.prazo = agora + TIMEOUT_DECISAO_MS;
                    self.pendentes.push(p);
                }
            }
            Evento::AvisoChegou(a) => {
                if matches!(a.tipo, TipoAviso::Tarefa { .. }) {
                    self.avisos_somem.push((a.id.clone(), agora + AVISO_TAREFA_MS));
                }
                self.avisos.push(a);
                while self.avisos.len() > MAX_AVISOS {
                    let Some(i) = self.avisos.iter().position(|a| !matches!(a.tipo, TipoAviso::Pergunta { .. })) else { break };
                    self.avisos.remove(i);
                }
            }
            // Também tira a pergunta que esperava resposta (v1.1): o agente saiu ou o prazo do servidor venceu.
            Evento::AgenteFoiEmbora { id } => {
                self.pendentes.retain(|p| p.id != id);
                self.avisos.retain(|a| a.id != id);
            }
            Evento::TelaCheia(sim) if sim != self.tela_cheia => {
                self.tela_cheia = sim;
                // O serviço de HUD desliga em tela cheia; na volta a 1ª leitura de volume não avisa. A bateria fica: se cruzou um limite no meio, avisa.
                if sim {
                    self.hud.volume_pct = None;
                }
                ef.push(if sim { Efeito::DestruirInterface } else { Efeito::RecriarInterface });
            }
            Evento::DiaLocal(d) => {
                if d != self.pomodoro_dia {
                    self.pomodoro_dia = d;
                    self.pomodoro_foco_hoje_ms = 0;
                }
            }
            Evento::VolumeMudou { pct, mudo } => self.hud.volume(pct, mudo, agora),
            Evento::Energia(b) => self.hud.energia(b, agora),
            Evento::TelaCheia(_) | Evento::Tick | Evento::TarefasMudaram => {}
            Evento::RegrasCarregadas(r) => self.regras = r,
        }
    }

    fn acao(&mut self, a: Acao, agora: Instante, ef: &mut Vec<Efeito>) {
        match a {
            Acao::Decidir { id, escolha } => {
                let Some(i) = self.pendentes.iter().position(|p| p.id == id) else {
                    // "Responder no terminal" numa pergunta (Coucou views.ts:694-701): solta o hook sem resposta.
                    let pergunta = |a: &Aviso| a.id == id && matches!(a.tipo, TipoAviso::Pergunta { .. });
                    if escolha == Escolha::NoTerminal
                        && let Some(j) = self.avisos.iter().position(pergunta)
                    {
                        self.avisos.remove(j);
                        ef.push(Efeito::Responder { id, decisao: Decisao::SemDecisao });
                    }
                    return;
                };
                // Agente sem "Sempre": clique recusado, o pedido segue esperando um clique válido.
                if escolha == Escolha::Sempre && !suporta_sempre(&self.pendentes[i].agente) {
                    return;
                }
                let p = self.pendentes.remove(i);
                let decisao = match escolha {
                    Escolha::Permitir => Decisao::Permitir,
                    Escolha::Negar => Decisao::Negar,
                    Escolha::NoTerminal => Decisao::SemDecisao,
                    Escolha::Sempre => match regra_de(&p) {
                        Some(r) => {
                            if !self.regras.contains(&r) {
                                self.regras.push(r.clone());
                                ef.push(Efeito::GravarRegra(r));
                            }
                            Decisao::Sempre
                        }
                        // Sem ferramenta ou projeto não há escopo: vale só para este pedido.
                        None => Decisao::Permitir,
                    },
                };
                ef.push(Efeito::Responder { id, decisao });
            }
            Acao::AbrirIlha => self.aberta_pelo_usuario = true,
            Acao::FecharIlha => self.aberta_pelo_usuario = false,
            Acao::DispensarAvisos => {
                self.avisos.clear();
                self.avisos_somem.clear();
                self.pomodoro_aviso = None;
            }
            Acao::FocarIlha => {
                self.aberta_pelo_usuario = true;
                self.foco_teclado = true;
            }
            Acao::SoltarFoco => self.foco_teclado = false,
            Acao::Pomodoro(p) => match p {
                AcaoPomodoro::Principal => self.pomodoro.principal(agora),
                // Pular ou reiniciar um foco no meio conta o que já foi focado.
                AcaoPomodoro::Pular => {
                    self.pomodoro_foco_hoje_ms += self.pomodoro.focado(agora);
                    self.pomodoro.pular(agora);
                }
                AcaoPomodoro::Parar => {
                    self.pomodoro_foco_hoje_ms += self.pomodoro.focado(agora);
                    self.pomodoro.parar();
                }
                AcaoPomodoro::Configurar(c) => self.pomodoro.configurar(c),
            },
            Acao::RevogarRegra(r) => {
                if let Some(i) = self.regras.iter().position(|x| *x == r) {
                    self.regras.remove(i);
                    ef.push(Efeito::ApagarRegra(r));
                }
            }
            Acao::Midia(_) | Acao::Tarefa(_) | Acao::Sistema(_) | Acao::AbrirTerminal { .. } | Acao::Shelf(_) => {}
            Acao::Responder { id, respostas } => {
                let Some(i) = self.avisos.iter().position(|a| a.id == id && resposta_valida(&a.tipo, &respostas)) else { return };
                self.avisos.remove(i);
                ef.push(Efeito::ResponderPergunta { id, respostas });
            }
        }
    }

    fn vencer(&mut self, agora: Instante, ef: &mut Vec<Efeito>) {
        self.pendentes.retain(|p| {
            let vivo = agora < p.prazo;
            if !vivo {
                ef.push(Efeito::Responder { id: p.id.clone(), decisao: Decisao::SemDecisao });
            }
            vivo
        });
        let vencidos: Vec<String> = self.avisos_somem.iter().filter(|(_, t)| *t <= agora).map(|(id, _)| id.clone()).collect();
        self.avisos.retain(|a| !vencidos.contains(&a.id));
        // Também esquece prazos de avisos que já saíram por outro caminho (AgenteFoiEmbora etc.).
        let ids: Vec<&String> = self.avisos.iter().map(|a| &a.id).collect();
        self.avisos_somem.retain(|(id, t)| *t > agora && ids.contains(&id));
        // Depois de dormir (PC suspenso), alcança o tempo de uma vez; o aviso é da última fase que acabou.
        while let Some((acabou, durou)) = self.pomodoro.vencer(agora) {
            self.pomodoro_aviso = Some(acabou);
            // Foco concluído conta a duração daquela rodada, não a config atual (a pausa e o foco interrompido não entram).
            if acabou == pomodoro::Fase::Foco {
                self.pomodoro_foco_hoje_ms += durou;
            }
            ef.push(Efeito::FimDeFase(acabou));
        }
    }

    fn casa_regra(&self, p: &Pedido) -> bool {
        suporta_sempre(&p.agente) && regra_de(p).is_some_and(|r| self.regras.contains(&r))
    }

    fn ilha_alvo(&self) -> Ilha {
        // Pergunta abre e prende como a aprovação (Coucou); terminou/aviso só compactam.
        let pergunta = self.avisos.iter().any(|a| matches!(a.tipo, TipoAviso::Pergunta { .. }));
        if self.aberta_pelo_usuario || !self.pendentes.is_empty() || pergunta {
            Ilha::Aberta
        } else if !self.avisos.is_empty() || self.pomodoro_aviso.is_some() {
            Ilha::Compacta
        } else {
            Ilha::Fechada
        }
    }
}

/// Uma resposta por questão (1 a 4), e cada uma válida.
fn resposta_valida(tipo: &TipoAviso, respostas: &[Vec<String>]) -> bool {
    let TipoAviso::Pergunta { questoes } = tipo else { return false };
    (1..=MAX_QUESTOES).contains(&questoes.len())
        && respostas.len() == questoes.len()
        && questoes.iter().zip(respostas).all(|(q, r)| questao_valida(q, r))
}

/// Questão com opções: ao menos uma escolha, uma só se não for múltipla, e fora da lista só com "Outro".
fn questao_valida(q: &Questao, escolhas: &[String]) -> bool {
    !q.opcoes.is_empty()
        && !escolhas.is_empty()
        && (q.multipla || escolhas.len() == 1)
        && escolhas.iter().all(|e| q.opcoes.contains(e) || (q.permite_outro && !e.trim().is_empty()))
}

/// Escopo do "Sempre" para um pedido, se ele tem ferramenta e projeto.
pub fn regra_de(p: &Pedido) -> Option<RegraSempre> {
    Some(RegraSempre { ferramenta: p.ferramenta.clone()?, projeto: normalizar_projeto(p.cwd.as_deref()?)? })
}

/// Caminho do Windows comparável: `\`, minúsculas, sem barra no fim.
pub fn normalizar_projeto(cwd: &str) -> Option<String> {
    let s = cwd.trim().replace('/', "\\").to_lowercase();
    let s = s.trim_end_matches('\\');
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido(id: &str) -> Pedido {
        Pedido {
            id: id.into(),
            agente: "claude-code".into(),
            ferramenta: Some("Bash".into()),
            entrada: Some("git push".into()),
            cwd: Some("C:\\Proj\\".into()),
            origem: Origem::default(),
            chegou: 0,
            prazo: 0,
        }
    }
    fn ev(e: Evento) -> Entrada {
        Entrada::Evento(e)
    }
    fn decidir(id: &str, escolha: Escolha) -> Entrada {
        Entrada::Acao(Acao::Decidir { id: id.into(), escolha })
    }
    fn responder(id: &str, decisao: Decisao) -> Efeito {
        Efeito::Responder { id: id.into(), decisao }
    }

    #[test]
    fn pedido_abre_ilha_e_clique_decide() {
        let mut s = Estado::default();
        assert!(s.passo(ev(Evento::PedidoChegou(pedido("a"))), 10).is_empty());
        assert_eq!(s.ilha, Ilha::Aberta);
        assert_eq!(s.versao, 1);
        assert_eq!(s.pendentes[0].prazo, 10 + TIMEOUT_DECISAO_MS);
        assert_eq!(s.passo(decidir("a", Escolha::Negar), 20), vec![responder("a", Decisao::Negar)]);
        assert!(s.pendentes.is_empty());
        assert_eq!(s.ilha, Ilha::Fechada);
    }

    #[test]
    fn timeout_da_sem_decisao_e_clique_tardio_nao_vale() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        assert_eq!(s.proximo_prazo(), Some(TIMEOUT_DECISAO_MS));
        assert!(s.passo(ev(Evento::Tick), TIMEOUT_DECISAO_MS - 1).is_empty());
        assert_eq!(s.passo(ev(Evento::Tick), TIMEOUT_DECISAO_MS), vec![responder("a", Decisao::SemDecisao)]);
        assert!(s.passo(decidir("a", Escolha::Permitir), TIMEOUT_DECISAO_MS + 1).is_empty());
    }

    #[test]
    fn id_errado_nao_decide_nada() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        let v = s.versao;
        assert!(s.passo(decidir("b", Escolha::Permitir), 1).is_empty());
        assert_eq!(s.pendentes.len(), 1);
        assert_eq!(s.versao, v, "nada mudou, versão parada");
    }

    #[test]
    fn agente_foi_embora_tira_sem_responder() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        assert!(s.passo(ev(Evento::AgenteFoiEmbora { id: "a".into() }), 1).is_empty());
        assert!(s.pendentes.is_empty());
    }

    #[test]
    fn sempre_grava_regra_responde_sozinho_e_revogar_volta_a_perguntar() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        let regra = RegraSempre { ferramenta: "Bash".into(), projeto: "c:\\proj".into() };
        assert_eq!(
            s.passo(decidir("a", Escolha::Sempre), 1),
            vec![Efeito::GravarRegra(regra.clone()), responder("a", Decisao::Sempre)]
        );
        let mut b = pedido("b");
        b.cwd = Some("c:/PROJ".into());
        assert_eq!(s.passo(ev(Evento::PedidoChegou(b)), 2), vec![responder("b", Decisao::Sempre)]);
        assert_eq!(s.ilha, Ilha::Fechada, "regra casada não mostra nada");
        assert_eq!(s.passo(Entrada::Acao(Acao::RevogarRegra(regra.clone())), 3), vec![Efeito::ApagarRegra(regra)]);
        assert!(s.passo(ev(Evento::PedidoChegou(pedido("c"))), 4).is_empty());
        assert_eq!(s.pendentes.len(), 1);
    }

    #[test]
    fn acoes_do_shelf_nao_mudam_o_nucleo() {
        // O runtime (app/eavely) executa o shelf antes do passo; o núcleo só não pode reagir nem mudar o estado.
        let mut s = Estado::default();
        let v = s.versao;
        assert!(s.passo(Entrada::Acao(Acao::Shelf(AcaoShelf::Limpar)), 0).is_empty());
        assert!(s.passo(Entrada::Acao(Acao::Shelf(AcaoShelf::Remover(7))), 1).is_empty());
        assert_eq!(s.versao, v, "ação de shelf não muda o Estado");
    }

    #[test]
    fn foco_concluido_conta_pausa_e_pulado_nao_e_zera_na_virada() {
        let mut s = Estado::default();
        s.passo(ev(Evento::DiaLocal(20261130)), 0);
        // Foco concluído: conta a duração inteira.
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Principal)), 0);
        s.passo(ev(Evento::Tick), pomodoro::FOCO_MS);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS);
        // Pausa concluída: não entra.
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Principal)), pomodoro::FOCO_MS);
        s.passo(ev(Evento::Tick), pomodoro::FOCO_MS + pomodoro::PAUSA_MS);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS);
        // Pular um foco que nem começou e depois a pausa: nada a somar.
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Pular)), 1_000_000);
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Pular)), 1_010_000);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS, "foco parado e pausa pulados não contam");
        // Mesmo dia não zera; dia novo zera.
        s.passo(ev(Evento::DiaLocal(20261130)), 2_000_000);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS);
        s.passo(ev(Evento::DiaLocal(20261201)), 2_000_001);
        assert_eq!(s.pomodoro_foco_hoje_ms, 0, "meia-noite local zera");
    }

    #[test]
    fn pular_ou_reiniciar_foco_no_meio_soma_o_decorrido_sem_a_pausa() {
        let pomo = |a| Entrada::Acao(Acao::Pomodoro(a));
        const MIN: u64 = 60_000;
        // Pular aos 10 de 25: soma 10.
        let mut s = Estado::default();
        s.passo(pomo(AcaoPomodoro::Principal), 0);
        s.passo(pomo(AcaoPomodoro::Pular), 10 * MIN);
        assert_eq!(s.pomodoro_foco_hoje_ms, 10 * MIN);
        // Pular a pausa (curta) não soma.
        s.passo(pomo(AcaoPomodoro::Pular), 12 * MIN);
        assert_eq!(s.pomodoro_foco_hoje_ms, 10 * MIN, "pausa pulada não conta");
        // O foco seguinte já roda desde os 12 (pular deixa rodando): 4 min, pausa de 5, mais 3, reiniciar = 7.
        s.passo(pomo(AcaoPomodoro::Principal), 16 * MIN); // pausa aos 4
        s.passo(pomo(AcaoPomodoro::Principal), 21 * MIN); // continua depois de 5 parado
        s.passo(pomo(AcaoPomodoro::Parar), 24 * MIN);
        assert_eq!(s.pomodoro_foco_hoje_ms, 17 * MIN, "reiniciar soma 7, sem os 5 pausados");
        // Reiniciar pausado também soma o decorrido; reiniciar parado não soma nada.
        s.passo(pomo(AcaoPomodoro::Principal), 30 * MIN);
        s.passo(pomo(AcaoPomodoro::Principal), 32 * MIN);
        s.passo(pomo(AcaoPomodoro::Parar), 50 * MIN);
        s.passo(pomo(AcaoPomodoro::Parar), 51 * MIN);
        assert_eq!(s.pomodoro_foco_hoje_ms, 19 * MIN);
    }

    #[test]
    fn trocar_duracao_no_meio_do_foco_soma_a_da_rodada() {
        // Repro: foco de 25 min, aos 10 troca para 50, ao vencer somava 50.
        let mut s = Estado::default();
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Principal)), 0);
        let cinquenta = pomodoro::Config { foco_min: 50, ..pomodoro::Config::default() };
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Configurar(cinquenta))), 10 * 60_000);
        s.passo(ev(Evento::Tick), pomodoro::FOCO_MS);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS, "soma os 25 da rodada, não os 50 novos");
        // A rodada seguinte já começa com 50.
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Pular)), pomodoro::FOCO_MS);
        s.passo(ev(Evento::Tick), pomodoro::FOCO_MS + 50 * 60_000);
        assert_eq!(s.pomodoro_foco_hoje_ms, pomodoro::FOCO_MS + 50 * 60_000);
    }

    #[test]
    fn foco_restaurado_so_vale_no_mesmo_dia() {
        // O runtime põe o que estava em config.json e manda o dia de hoje: dia igual mantém, dia velho zera.
        let reabrir = |dia_salvo, hoje| {
            let mut s = Estado { pomodoro_dia: dia_salvo, pomodoro_foco_hoje_ms: 3_000_000, ..Estado::default() };
            s.passo(ev(Evento::DiaLocal(hoje)), 0);
            s.pomodoro_foco_hoje_ms
        };
        assert_eq!(reabrir(20261130, 20261130), 3_000_000);
        assert_eq!(reabrir(20261129, 20261130), 0);
    }

    #[test]
    fn fim_de_fase_emite_efeito_e_para_sem_auto() {
        let mut s = Estado::default();
        s.passo(Entrada::Acao(Acao::Pomodoro(AcaoPomodoro::Principal)), 0);
        let ef = s.passo(Entrada::Evento(Evento::Tick), pomodoro::FOCO_MS);
        assert_eq!(ef, vec![Efeito::FimDeFase(pomodoro::Fase::Foco)]);
        assert_eq!(s.pomodoro.fase, pomodoro::Fase::Pausa);
        assert!(!s.pomodoro.rodando(), "sem auto, espera Continuar");
    }

    #[test]
    fn sempre_sem_escopo_vira_permitir_uma_vez() {
        let mut s = Estado::default();
        let mut p = pedido("a");
        p.cwd = None;
        s.passo(ev(Evento::PedidoChegou(p)), 0);
        assert_eq!(s.passo(decidir("a", Escolha::Sempre), 1), vec![responder("a", Decisao::Permitir)]);
        assert!(s.regras.is_empty());
    }

    #[test]
    fn no_terminal_da_sem_decisao() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        assert_eq!(s.passo(decidir("a", Escolha::NoTerminal), 1), vec![responder("a", Decisao::SemDecisao)]);
        assert!(s.pendentes.is_empty());
    }

    #[test]
    fn sempre_de_agente_sem_suporte_nao_grava_regra() {
        let mut s = Estado::default();
        let mut p = pedido("a");
        p.agente = "codex".into();
        s.passo(ev(Evento::PedidoChegou(p)), 0);
        assert!(s.passo(decidir("a", Escolha::Sempre), 1).is_empty(), "clique recusado");
        assert!(s.regras.is_empty());
        assert_eq!(s.pendentes.len(), 1, "segue esperando");
    }

    fn questao(opcoes: &[&str], multipla: bool, permite_outro: bool) -> Questao {
        Questao { texto: "Ambiente?".into(), opcoes: opcoes.iter().map(|o| o.to_string()).collect(), multipla, permite_outro }
    }
    fn pergunta(questoes: Vec<Questao>) -> Entrada {
        let tipo = TipoAviso::Pergunta { questoes };
        ev(Evento::AvisoChegou(Aviso { id: "q".into(), tipo, agente: "claude-code".into(), texto: None, cwd: None, origem: Origem::default() }))
    }
    fn resp(r: &[&[&str]]) -> Vec<Vec<String>> {
        r.iter().map(|q| q.iter().map(|e| e.to_string()).collect()).collect()
    }
    fn responder_q(r: &[&[&str]]) -> Entrada {
        Entrada::Acao(Acao::Responder { id: "q".into(), respostas: resp(r) })
    }

    #[test]
    fn pergunta_com_opcoes_valida_a_resposta() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["Dev", "Prod"], false, false)]), 0);
        assert!(s.passo(responder_q(&[&[]]), 1).is_empty(), "vazia");
        assert!(s.passo(responder_q(&[]), 1).is_empty(), "sem resposta para a questão");
        assert!(s.passo(responder_q(&[&["Dev", "Prod"]]), 1).is_empty(), "duas sem múltipla");
        assert!(s.passo(responder_q(&[&["Outra"]]), 1).is_empty(), "fora da lista sem Outro");
        assert!(s.passo(Entrada::Acao(Acao::Responder { id: "x".into(), respostas: resp(&[&["Dev"]]) }), 1).is_empty(), "id errado");
        assert_eq!(s.passo(responder_q(&[&["Prod"]]), 2), vec![Efeito::ResponderPergunta { id: "q".into(), respostas: resp(&[&["Prod"]]) }]);
        assert!(s.avisos.is_empty());
    }

    #[test]
    fn varias_questoes_respondidas_juntas() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["Dev", "Prod"], false, false), questao(&["A", "B"], true, true)]), 0);
        assert!(s.passo(responder_q(&[&["Dev"]]), 1).is_empty(), "faltou a 2ª");
        assert!(s.passo(responder_q(&[&["Dev"], &["A"], &["B"]]), 1).is_empty(), "sobrou uma");
        assert_eq!(s.passo(responder_q(&[&["Dev"], &["A", "Minha"]]), 2).len(), 1, "múltipla com Outro");
    }

    #[test]
    fn pergunta_some_quando_o_agente_vai_embora() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["A"], false, false)]), 0);
        assert_eq!(s.ilha, Ilha::Aberta, "pergunta abre como a aprovação");
        assert!(s.passo(ev(Evento::AgenteFoiEmbora { id: "q".into() }), 1).is_empty());
        assert!(s.avisos.is_empty());
        assert!(s.passo(responder_q(&[&["A"]]), 2).is_empty(), "resposta tardia não vale");
    }

    #[test]
    fn atalho_abre_com_foco_e_esc_solta() {
        let mut s = Estado::default();
        s.passo(Entrada::Acao(Acao::FocarIlha), 0);
        assert!(s.foco_teclado && s.aberta_pelo_usuario);
        assert_eq!(s.ilha, Ilha::Aberta);
        s.passo(Entrada::Acao(Acao::SoltarFoco), 1);
        assert!(!s.foco_teclado);
    }

    #[test]
    fn avisos_tem_teto_e_pergunta_nunca_sai() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["A"], false, false)]), 0);
        for i in 0..200 {
            let a = Aviso { id: format!("t{i}"), tipo: TipoAviso::Terminou, agente: "claude-code".into(), texto: None, cwd: None, origem: Origem::default() };
            s.passo(ev(Evento::AvisoChegou(a)), i);
        }
        assert_eq!(s.avisos.len(), MAX_AVISOS);
        assert!(matches!(s.avisos[0].tipo, TipoAviso::Pergunta { .. }), "a pergunta ficou");
        assert_eq!(s.avisos.last().unwrap().id, "t199", "os mais novos ficam");
    }

    #[test]
    fn aviso_de_tarefa_e_discreto_e_some_em_6_s() {
        let mut s = Estado::default();
        let tarefa = |id: &str, duplicada| {
            ev(Evento::AvisoChegou(Aviso {
                id: id.into(),
                tipo: TipoAviso::Tarefa { duplicada },
                agente: "eavely-cli".into(),
                texto: Some("Revisar o README".into()),
                cwd: None,
                origem: Origem::default(),
            }))
        };
        s.passo(tarefa("k1", false), 1_000);
        assert_eq!(s.ilha, Ilha::Compacta);
        assert_eq!(s.proximo_prazo(), Some(1_000 + AVISO_TAREFA_MS));
        s.passo(tarefa("k2", true), 2_000);
        s.passo(ev(Evento::Tick), 1_000 + AVISO_TAREFA_MS);
        assert_eq!(s.avisos.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(), ["k2"], "o primeiro saiu, o segundo fica");
        s.passo(ev(Evento::Tick), 2_000 + AVISO_TAREFA_MS);
        assert!(s.avisos.is_empty() && s.avisos_somem.is_empty());
        assert_eq!((s.ilha, s.proximo_prazo()), (Ilha::Fechada, None));
        // Dispensar antes do prazo também limpa o prazo.
        s.passo(tarefa("k3", false), 10_000);
        s.passo(Entrada::Acao(Acao::DispensarAvisos), 10_001);
        assert_eq!(s.proximo_prazo(), None);
    }

    #[test]
    fn pomodoro_mora_no_nucleo_vence_no_prazo_e_avisa() {
        use pomodoro::{FOCO_MS, Fase, PAUSA_MS};
        let mut s = Estado::default();
        let pom = |a| Entrada::Acao(Acao::Pomodoro(a));
        // Este teste cobre o avanço automático: liga-o (padrão é desligado).
        s.passo(pom(AcaoPomodoro::Configurar(pomodoro::Config { auto: true, ..pomodoro::Config::default() })), 0);
        s.passo(pom(AcaoPomodoro::Principal), 1_000);
        assert_eq!(s.proximo_prazo(), Some(1_000 + FOCO_MS), "o runtime acorda no fim do foco");
        assert_eq!(s.ilha, Ilha::Fechada, "rodar não abre a ilha");
        s.passo(ev(Evento::Tick), 1_000 + FOCO_MS);
        assert_eq!((s.pomodoro.fase, s.pomodoro_aviso), (Fase::Pausa, Some(Fase::Foco)));
        assert_eq!(s.ilha, Ilha::Compacta, "aviso discreto");
        s.passo(Entrada::Acao(Acao::DispensarAvisos), 1_000 + FOCO_MS + 1);
        assert_eq!((s.pomodoro_aviso, s.ilha), (None, Ilha::Fechada));
        // PC dormiu 2 h: alcança de uma vez, sem um aviso por fase.
        s.passo(ev(Evento::Tick), 1_000 + FOCO_MS + 2 * 60 * 60_000);
        assert!(s.pomodoro_aviso.is_some());
        assert!(s.proximo_prazo().unwrap() > 1_000 + FOCO_MS + 2 * 60 * 60_000, "prazo no futuro");
        // Pausar congela; parar zera.
        let t = s.proximo_prazo().unwrap() - PAUSA_MS / 2;
        s.passo(pom(AcaoPomodoro::Principal), t);
        assert_eq!(s.proximo_prazo(), None, "pausado não tem prazo");
        s.passo(pom(AcaoPomodoro::Parar), t + 1);
        assert_eq!((s.pomodoro.fase, s.pomodoro.ativo()), (Fase::Foco, false), "parar zera a rodada; a configuração fica");
    }

    #[test]
    fn pergunta_respondida_no_terminal_solta_sem_resposta() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["A"], false, false)]), 0);
        let decidir = |escolha| Entrada::Acao(Acao::Decidir { id: "q".into(), escolha });
        // Permitir/Negar numa pergunta não valem: ela segue na tela.
        assert!(s.passo(decidir(Escolha::Permitir), 1).is_empty());
        assert_eq!(s.avisos.len(), 1);
        assert_eq!(s.passo(decidir(Escolha::NoTerminal), 2), vec![Efeito::Responder { id: "q".into(), decisao: Decisao::SemDecisao }]);
        assert!(s.avisos.is_empty());
        assert_eq!(s.ilha, Ilha::Fechada);
        assert!(s.passo(decidir(Escolha::NoTerminal), 3).is_empty(), "segunda vez: nada");
    }

    #[test]
    fn mais_de_4_questoes_ou_texto_livre_nao_responde_na_ilha() {
        let mut s = Estado::default();
        s.passo(pergunta(vec![questao(&["x"], false, false); 5]), 0);
        assert!(s.passo(responder_q(&[&["x"] as &[&str]; 5]), 1).is_empty(), "5 questões");
        s.passo(Entrada::Acao(Acao::DispensarAvisos), 2);
        s.passo(pergunta(vec![questao(&[], false, true)]), 3);
        assert!(s.passo(responder_q(&[&["oi"]]), 4).is_empty(), "texto livre");
    }

    #[test]
    fn avisos_compactam_e_abrir_vence() {
        let mut s = Estado::default();
        let a = Aviso { id: "t".into(), tipo: TipoAviso::Terminou, agente: "claude-code".into(), texto: None, cwd: None, origem: Origem::default() };
        s.passo(ev(Evento::AvisoChegou(a)), 0);
        assert_eq!(s.ilha, Ilha::Compacta);
        s.passo(Entrada::Acao(Acao::AbrirIlha), 1);
        assert_eq!(s.ilha, Ilha::Aberta);
        s.passo(Entrada::Acao(Acao::FecharIlha), 2);
        s.passo(Entrada::Acao(Acao::DispensarAvisos), 3);
        assert_eq!(s.ilha, Ilha::Fechada);
    }

    #[test]
    fn tela_cheia_destroi_e_recria_uma_vez() {
        let mut s = Estado::default();
        assert_eq!(s.passo(ev(Evento::TelaCheia(true)), 0), vec![Efeito::DestruirInterface]);
        assert!(s.passo(ev(Evento::TelaCheia(true)), 1).is_empty());
        assert_eq!(s.passo(ev(Evento::TelaCheia(false)), 2), vec![Efeito::RecriarInterface]);
    }

    fn volume(pct: u8, mudo: bool) -> Entrada {
        ev(Evento::VolumeMudou { pct, mudo })
    }
    fn energia(pct: u8, na_tomada: bool) -> Entrada {
        ev(Evento::Energia(Bateria { pct, na_tomada }))
    }

    #[test]
    fn hud_depois_da_tela_cheia_volume_nao_avisa_e_bateria_baixa_avisa() {
        let mut s = Estado::default();
        s.passo(ev(Evento::VolumeMudou { pct: 40, mudo: false }), 0);
        s.passo(energia(30, false), 0);
        s.passo(ev(Evento::TelaCheia(true)), 10);
        s.passo(ev(Evento::TelaCheia(false)), 20);
        s.passo(ev(Evento::VolumeMudou { pct: 70, mudo: false }), 30);
        assert_eq!((s.hud.volume_pct, s.hud.ultimo_aviso_ms), (Some(70), None), "releitura da volta: só preenche");
        s.passo(energia(18, false), 40);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(40), "cruzou 20% durante a tela cheia");
    }

    #[test]
    fn hud_volume_primeira_leitura_nao_avisa_e_repetido_tambem_nao() {
        let mut s = Estado::default();
        s.passo(volume(40, false), 100);
        assert_eq!((s.hud.volume_pct, s.hud.ultimo_aviso_ms), (Some(40), None), "leitura inicial: só preenche");
        let v = s.versao;
        s.passo(volume(40, false), 200);
        assert_eq!((s.versao, s.hud.ultimo_aviso_ms), (v, None), "mesmo valor: nada muda");
        s.passo(volume(45, false), 300);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(300));
        s.passo(volume(45, true), 900);
        assert_eq!((s.hud.mudo, s.hud.ultimo_aviso_ms), (true, Some(900)), "mudo também avisa");
        s.passo(volume(250, true), 1_000);
        assert_eq!(s.hud.volume_pct, Some(100), "limita a 100");
    }

    #[test]
    fn hud_bateria_avisa_na_tomada_e_nos_limites_mas_nao_a_cada_1_por_cento() {
        let mut s = Estado::default();
        s.passo(energia(80, false), 0);
        assert_eq!(s.hud.ultimo_aviso_ms, None, "leitura inicial");
        s.passo(energia(79, false), 10);
        assert_eq!(s.hud.ultimo_aviso_ms, None, "1% a menos: sem aviso");
        s.passo(energia(79, true), 20);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(20), "ligou na tomada");
        s.passo(energia(20, false), 30);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(30), "desligou da tomada");
        s.passo(energia(19, false), 40);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(30), "já estava em 20: não cruza de novo");
        s.passo(energia(10, false), 50);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(50), "cruzou 10%");
        s.passo(energia(11, true), 60);
        s.passo(energia(9, true), 70);
        assert_eq!(s.hud.ultimo_aviso_ms, Some(60), "na tomada o limite não avisa");
    }

    #[test]
    fn pedido_repetido_nao_duplica() {
        let mut s = Estado::default();
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 0);
        s.passo(ev(Evento::PedidoChegou(pedido("a"))), 5);
        assert_eq!(s.pendentes.len(), 1);
        assert_eq!(s.pendentes[0].chegou, 0);
    }
}
