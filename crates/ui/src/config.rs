//! Janela de Configurações: outro processo (`eavely.exe --config`), 1100 × 720 como a do Coucou
//! (coucou/windows/src/hub/hub.css e settings/settings.css). Só a ilha grava:
//! tudo passa pelo `Cliente` do pipe. Anima como a do Coucou (`tropa.rs`): só pede quadro com a janela à vista;
//! minimizada ou com "Reduzir movimento" fica parada (clique, hover, tecla, rolagem, foco e a chave de 180 ms).
//!
//! Páginas, opções e textos portados do Coucou (MIT, Copyright (c) 2026 Louis Raillé, github.com/Louis-CFM/coucou):
//! windows/src/hub/shell.ts, settings/main.ts, settings/updates.ts e core/shortcuts.ts.

use std::sync::OnceLock;

use eavely_agents::ajustes::{AcaoConfig, Cliente, Situacao};
use eavely_common::Canal;
use eavely_core::{AcaoSistema, RECOLHER_S};
use eavely_shell::vigia::InfoMonitor;
use makepad_widgets::makepad_draw::DrawVector;
use makepad_widgets::*;

use crate::app::{hex, medir, poly, preencher, solida, tracar, App};
use crate::eavy::{Engine, Rng};
use crate::tropa::{desenhar_andarilho, Roupa, Tropa};
use crate::icones::{icone, ICON_SPEAKER_LINE, ICON_TIMER};
use crate::textos::{t, Idioma};

script_mod! {
    use mod.prelude.widgets.*

    let ConfigBase = #(ConfigUi::register_widget(vm))
    let ConfigUi = set_type_default() do ConfigBase{
        width: Fill
        height: Fill
        // Tamanhos em pt = px do CSS × 0,75; os pesos (wght) entram no 1º desenho.
        marca +: { text_style: mod.text.TextStyle{ font_size: 13.5 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        item +: { text_style: mod.text.TextStyle{ font_size: 10.125 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        item_on +: { text_style: mod.text.TextStyle{ font_size: 10.125 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        grupo +: { text_style: mod.text.TextStyle{ font_size: 7.875 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        peq +: { text_style: mod.text.TextStyle{ font_size: 8.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        tit +: { text_style: mod.text.TextStyle{ font_size: 9.75 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        h2 +: { text_style: mod.text.TextStyle{ font_size: 9.75 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        rot +: { text_style: mod.text.TextStyle{ font_size: 9.375 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        dica +: { text_style: mod.text.TextStyle{ font_size: 9.0 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        sub +: { text_style: mod.text.TextStyle{ font_size: 10.5 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        subt +: { text_style: mod.text.TextStyle{ font_size: 8.25 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        h1 +: { text_style: mod.text.TextStyle{ font_size: 22.5 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        btn +: { text_style: mod.text.TextStyle{ font_size: 9.375 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/SegUIVar.ttf") asc: -0.1 desc: 0.0} } } }
        mono +: { text_style: mod.text.TextStyle{ font_size: 8.625 font_family: mod.text.FontFamily{ latin := mod.text.FontMember{res: crate_resource("self://resources/consolab.ttf") asc: -0.1 desc: 0.0} } } }
    }

    #(App::script_component(vm)){
        ui: Root{
            main_window := Window{
                window.title: "Eavely — Configurações"
                // 720 de conteúdo (como a do Coucou) + 29 da barra de título que o Makepad desenha dentro da área cliente.
                window.inner_size: vec2(1100, 749)
                pass.clear_color: #000
                caption_bar +: { draw_bg +: { color: #000 } }
                body +: { ajustes := ConfigUi{} }
            }
        }
    }
}

/// Canal e título da janela, postos por `rodar_config` antes do Makepad subir.
pub(crate) static ALVO: OnceLock<(Canal, String)> = OnceLock::new();
/// Modo fake (`eavely-ui --config-fake <pagina>[:busca]`, para quadros): nada de pipe. "sem_ilha" mostra o aviso.
pub(crate) static FALSO: OnceLock<String> = OnceLock::new();

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pagina {
    #[default]
    Geral,
    Huds,
    Pomodoro,
    Abas,
    Agentes,
    Chat,
    Integracoes,
    Atalhos,
    Mail,
    Regras,
    Proibidas,
    Vip,
}

/// (página, chave do nome, chave da frase do hero, nome no `--config-fake` e do tema do hero, cor do hero, ícone).
/// Ordem do shell.ts do Coucou, com Avisos e Pomodoro (só do Eavely) depois de Geral.
const PAGINAS: [(Pagina, &str, &str, &str, u32, &str); 12] = [
    (Pagina::Geral, "janela.geral", "janela.sub_geral", "geral", 0x8e939c, ICON_SOL),
    (Pagina::Huds, "janela.huds", "janela.sub_huds", "huds", 0xf5a524, ICON_SPEAKER_LINE),
    (Pagina::Pomodoro, "pomodoro.nome", "janela.sub_pomodoro", "pomodoro", 0xe07950, ICON_TIMER),
    (Pagina::Abas, "janela.abas", "janela.sub_abas", "abas", 0xf5a524, ICON_GRADE),
    (Pagina::Agentes, "janela.agentes", "janela.sub_agentes", "agentes", 0x3b9eff, ICON_TERMINAL),
    (Pagina::Chat, "janela.chat", "janela.sub_chat", "chat", 0xe07950, ICON_BALAO),
    (Pagina::Integracoes, "janela.integracoes", "janela.sub_integracoes", "integracoes", 0x7c5cff, ICON_PECA),
    (Pagina::Atalhos, "janela.atalhos", "janela.sub_atalhos", "atalhos", 0x6366f1, ICON_TECLADO),
    (Pagina::Mail, "janela.mail_geral", "janela.sub_mail", "mail", 0x2f8cff, ICON_BANDEJA),
    (Pagina::Regras, "janela.regras", "janela.sub_mail", "regras", 0x34d399, ICON_FILTRO),
    (Pagina::Proibidas, "janela.proibidas", "janela.sub_mail", "proibidas", 0xff453a, ICON_PROIBIDO),
    (Pagina::Vip, "janela.vip", "janela.sub_mail", "vip", 0xf5a524, ICON_ESTRELA),
];
/// Ícones de traço próprio (viewBox 24).
const ICON_GRADE: &str = "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z";
const ICON_TERMINAL: &str = "M3 5h18v14H3zM7 9l3 3l-3 3M12.5 15h4";
const ICON_BALAO: &str = "M4 5h16v11H10l-4 4v-4H4z";
const ICON_PECA: &str = "M5 8h4a2.5 2.5 0 1 1 5 0h4v4a2.5 2.5 0 1 1 0 5v3H5z";
const ICON_BANDEJA: &str = "M4 13l2-8h12l2 8v6H4zM4 13h5l1 2h4l1-2h5";
const ICON_FILTRO: &str = "M4 7h16M7 12h10M10 17h4";
const ICON_PROIBIDO: &str = "M12 4a8 8 0 1 0 0 16a8 8 0 1 0 0-16zM6.3 6.3l11.4 11.4";
const ICON_ESTRELA: &str = "M12 4l2.4 5l5.4.7l-4 3.7l1 5.4l-4.8-2.7l-4.8 2.7l1-5.4l-4-3.7l5.4-.7z";
/// Sol de 8 raios, o ícone de Geral (traço próprio, viewBox 24).
const ICON_SOL: &str = "M12 8.8a3.2 3.2 0 1 0 0 6.4a3.2 3.2 0 1 0 0-6.4zM12 3v2.6M12 18.4v2.6M3 12h2.6M18.4 12h2.6M5.6 5.6l1.9 1.9M16.5 16.5l1.9 1.9M5.6 18.4l1.9-1.9M16.5 7.5l1.9-1.9";
/// Teclado (traço próprio, viewBox 24).
const ICON_TECLADO: &str = "M4.5 6h15A1.5 1.5 0 0 1 21 7.5v9a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 16.5v-9A1.5 1.5 0 0 1 4.5 6zM6.5 10h1M10.5 10h1M14.5 10h1M17.5 10h.5M7.5 14h9";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QualAtalho {
    Ilha,
    Timer,
}

/// O que um clique faz.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Alvo {
    Pagina(Pagina),
    Agir(AcaoConfig),
    /// Chave: guarda o rótulo e o valor novo para a transição de 180 ms.
    Chave(String, bool, AcaoConfig),
    Gravar(QualAtalho),
    Tentar,
    Busca,
    LimparBusca,
    /// Abre ou fecha a lista de um seletor (pelo rótulo).
    Abrir(String),
    Editar(Campo, u32),
    /// Botão que mexe em coisa séria (voltar versão, hooks): o 1º clique arma, o 2º manda.
    Confirmar(AcaoConfig),
}

/// Campos numéricos (`input type=number`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Campo {
    Recolher,
    Foco,
    Pausa,
    PausaLonga,
    Ciclos,
}

/// Valor digitado → ação, já dentro dos limites.
fn aplicar(c: Campo, n: u32, pomo: eavely_core::pomodoro::Config) -> AcaoConfig {
    use eavely_core::pomodoro::Config as P;
    let pomo = match c {
        Campo::Recolher => return AcaoConfig::Sistema(AcaoSistema::RecolherEm(n.clamp(*RECOLHER_S.start(), *RECOLHER_S.end()))),
        Campo::Foco => P { foco_min: n, ..pomo },
        Campo::Pausa => P { pausa_min: n, ..pomo },
        Campo::PausaLonga => P { pausa_longa_min: n, ..pomo },
        Campo::Ciclos => P { ciclos: n.min(u8::MAX as u32) as u8, ..pomo },
    };
    AcaoConfig::Pomodoro(pomo.validada())
}

/// Uma linha da página. As ações já vêm com o valor novo.
#[derive(Debug, PartialEq, Eq)]
enum Linha {
    /// Abre um cartão (o título é opcional).
    Secao(Option<String>),
    /// `.subhead`: 600 11px, caixa alta.
    Sub(String),
    Chave { rotulo: String, ligado: bool, acao: AcaoConfig },
    /// Caixa de número com a unidade ao lado.
    Numero { rotulo: String, valor: u32, campo: Campo, unidade: String },
    /// `<select>`: (texto, ação) por opção.
    Seletor { rotulo: String, opcoes: Vec<(String, AcaoConfig)>, atual: usize },
    /// Chave liga/desliga, nome e tecla (R03).
    Atalho { rotulo: String, valor: String, qual: QualAtalho, ligado: bool },
    /// Botão "Restaurar padrões" dos atalhos.
    Restaurar(String),
    /// `.hint` numa linha própria.
    Nota(String),
    Erro(String),
    Tentar(String),
    /// O que o Coucou tem e o Eavely ainda não: apagado, sem alvo de clique, com a marca "Em breve".
    Breve(String, Controle),
    /// Tecla fixa da ilha (nome e tecla, sem chave).
    Fixa(String, String),
    /// Botões lado a lado na coluna do controle.
    Botoes(Vec<(String, AcaoConfig)>),
    /// Botão que só age no 2º clique; `confirmar` é o texto enquanto está armado.
    Confirmar { rotulo: String, confirmar: String, acao: AcaoConfig },
}

/// A cara do controle apagado de uma linha "Em breve".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Controle {
    Chave,
    Caixa,
    Botao,
    /// Nome e tecla (aba Atalhos); `true` com a chave na frente ("De qualquer lugar").
    Tecla(&'static str, bool),
    Nada,
}

/// Geral → Atualizações (settings/updates.ts): a chave, "Verificar agora", "Instalar X", o andamento e o erro.
fn atualizacoes(a: &eavely_core::Ajustes, i: Idioma) -> Vec<Linha> {
    use eavely_core::FaseAtualizacao as F;
    use AcaoSistema as S;
    let (at, tx) = (&a.atualizacao, |c: &str| t(i, c, &[]));
    let ligada = at.checar == Some(true);
    let dev = if a.canal == "dev" { " · DEV" } else { "" };
    let mut v = vec![
        Linha::Secao(Some(tx("janela.atualizacoes"))),
        Linha::Chave { rotulo: tx("versao.avisar"), ligado: ligada, acao: AcaoConfig::Sistema(S::ChecarAtualizacoes(!ligada)) },
    ];
    // Ocupada, sem botões: só o andamento.
    match at.fase {
        F::Verificando => v.push(Linha::Nota(tx("versao.verificando"))),
        F::Baixando(p) => v.push(Linha::Nota(t(i, "versao.baixando", &[("p", &p.to_string())]))),
        F::Reiniciando => v.push(Linha::Nota(tx("versao.instalando"))),
        F::Parada => {
            let mut b: Vec<_> = at.nova.iter().map(|n| (t(i, "versao.instalar", &[("v", n)]), AcaoConfig::Sistema(S::AtualizarAgora))).collect();
            b.push((tx("versao.verificar"), AcaoConfig::Sistema(S::VerificarAtualizacao)));
            v.push(Linha::Botoes(b));
        }
    }
    match &at.erro {
        Some(e) => v.push(Linha::Erro(e.clone())),
        None if at.nova.is_none() && at.ultima_ms.is_some() => v.push(Linha::Nota(tx("versao.em_dia"))),
        None => {}
    }
    v.push(Linha::Nota(format!("{}{dev}", t(i, "versao.voce_tem", &[("v", &at.versao)]))));
    if let (Some(anterior), F::Parada) = (&at.anterior, at.fase) {
        let texto = |c: &str| t(i, c, &[("v", anterior)]);
        v.push(Linha::Confirmar { rotulo: texto("versao.voltar"), confirmar: texto("versao.confirmar"), acao: AcaoConfig::Sistema(S::VoltarVersao) });
    }
    v.push(Linha::Nota(tx("versao.rodape")));
    v
}

/// Agentes → Claude Code: liga e desliga os hooks no settings.json do usuário (o núcleo grava; aqui só se pede).
/// Nossos hooks têm um dono só: o canal estável ou o Dev. Remover só o próprio; o do outro dá para trazer.
fn hooks_claude(a: &eavely_core::Ajustes, i: Idioma) -> Vec<Linha> {
    let tx = |c: &str| t(i, c, &[]);
    let meu = |d: &str| d == a.canal;
    let (estado, rotulo, confirmar, ligar) = match a.hooks_dono.as_deref() {
        None => ("hooks.nao", "janela.ganchos_instalar", "hooks.confirmar_instalar", true),
        Some(d) if meu(d) => ("hooks.sim", "janela.ganchos_remover", "hooks.confirmar_remover", false),
        Some(d) => (if d == "dev" { "hooks.outro_dev" } else { "hooks.outro_stable" }, "hooks.trazer", "hooks.confirmar_instalar", true),
    };
    let mut v = vec![
        Linha::Secao(Some("Claude Code".into())),
        Linha::Nota(tx("janela.claude_dica")),
        Linha::Nota(tx(estado)),
        Linha::Nota(tx("hooks.aviso")),
        Linha::Confirmar { rotulo: tx(rotulo), confirmar: tx(confirmar), acao: AcaoConfig::Sistema(AcaoSistema::Hooks(ligar)) },
    ];
    v.extend(a.hooks_erro.clone().map(Linha::Erro));
    v
}

/// Geral → Sobre. A permissão de Louis Raillé exige o crédito dentro do app (CREDITS.md).
fn sobre(i: Idioma) -> Vec<Linha> {
    let tx = |c: &str| t(i, c, &[]);
    vec![
        Linha::Secao(Some(tx("janela.sobre"))),
        Linha::Nota(format!("Eavely v{}", env!("CARGO_PKG_VERSION"))),
        Linha::Nota(tx("janela.sobre_credito")),
        Linha::Nota("github.com/Louis-CFM/coucou".into()),
    ]
}

fn linhas(p: Pagina, s: &Situacao, monitores: &[InfoMonitor], i: Idioma) -> Vec<Linha> {
    use AcaoSistema as S;
    let (a, pomo) = (&s.ajustes, s.pomodoro);
    let tx = |c: &str| t(i, c, &[]);
    let chave = |c: &str, ligado: bool, f: fn(bool) -> AcaoSistema| Linha::Chave { rotulo: tx(c), ligado, acao: AcaoConfig::Sistema(f(!ligado)) };
    let breve = |c: &str, k: Controle| Linha::Breve(tx(c), k);
    // Nomes próprios não se traduzem.
    let nomes = |n: &[&str], k: Controle| n.iter().map(|n| Linha::Breve(n.to_string(), k)).collect::<Vec<_>>();
    let secao = |c: &str| Linha::Secao(Some(tx(c)));
    match p {
        Pagina::Geral => {
            // "" (automático) e depois cada monitor ligado; monitor salvo que sumiu conta como automático.
            let opcao = |nome: &str, texto: String| (texto, AcaoConfig::Sistema(S::Monitor(nome.to_string())));
            let mut opcoes = vec![opcao("", tx("janela.monitor_auto"))];
            opcoes.extend(monitores.iter().enumerate().map(|(k, m)| opcao(&m.nome, t(i, "janela.monitor_n", &[("n", &(k + 1).to_string()), ("l", &m.largura.to_string()), ("a", &m.altura.to_string())]))));
            let atual = monitores.iter().position(|m| m.nome == a.monitor).map_or(0, |k| k + 1);
            vec![
                Linha::Secao(Some(tx("janela.geral"))),
                breve("janela.som", Controle::Chave),
                breve("janela.pasta_sons", Controle::Botao),
                breve("janela.recarregar_sons", Controle::Botao),
                chave("janela.hover", a.abrir_no_hover, S::AbrirNoHover),
                Linha::Nota(tx("janela.hover_dica")),
                breve("janela.alertas_todas", Controle::Chave),
                chave("cfg.reduzir", a.reduzir_movimento, S::ReduzirMovimento),
                chave("janela.relogio", a.relogio_parada, S::RelogioParada),
                Linha::Nota(tx("janela.relogio_dica")),
                breve("janela.fechada_mostra", Controle::Caixa),
                Linha::Numero { rotulo: tx("janela.recolher"), valor: a.recolher_s, campo: Campo::Recolher, unidade: tx("janela.recolher_dica") },
                Linha::Seletor { rotulo: tx("janela.monitor"), opcoes, atual },
                chave("cfg.iniciar", a.autostart, S::Autostart),
                breve("janela.recap", Controle::Chave),
                breve("janela.idioma", Controle::Caixa),
            ]
            .into_iter()
            .chain(atualizacoes(a, i))
            .chain(sobre(i))
            .collect()
        }
        Pagina::Huds => vec![
            Linha::Secao(Some(tx("janela.sec_avisos"))),
            chave("cfg.hud_volume", a.hud_volume, S::HudVolume),
            chave("cfg.hud_bateria", a.hud_bateria, S::HudBateria),
            Linha::Nota(tx("janela.huds_dica")),
        ],
        Pagina::Pomodoro => {
            let numero = |rotulo: &str, valor: u32, campo: Campo, unidade: &str| Linha::Numero { rotulo: tx(rotulo), valor, campo, unidade: tx(unidade) };
            vec![
                Linha::Secao(Some(tx("janela.sec_tempos"))),
                numero("pomodoro.foco", pomo.foco_min, Campo::Foco, "janela.minutos"),
                numero("pomodoro.pausa", pomo.pausa_min, Campo::Pausa, "janela.minutos"),
                numero("pomodoro.pausa_longa", pomo.pausa_longa_min, Campo::PausaLonga, "janela.minutos"),
                numero("pomodoro.ciclos_ate", pomo.ciclos as u32, Campo::Ciclos, "janela.ciclos"),
                Linha::Chave { rotulo: tx("pomodoro.auto"), ligado: pomo.auto, acao: AcaoConfig::Pomodoro(eavely_core::pomodoro::Config { auto: !pomo.auto, ..pomo }) },
            ]
        }
        Pagina::Abas => {
            let mut v = vec![secao("janela.abas"), Linha::Nota(tx("janela.abas_dica")), breve("janela.principal", Controle::Caixa), Linha::Sub(tx("janela.onde_programa"))];
            v.extend(nomes(&["Claude Code", "Cursor", "Antigravity", "Codex"], Controle::Chave));
            v.push(Linha::Sub(tx("janela.agentes")));
            v.extend(nomes(&["Gemini CLI", "Copilot CLI", "Muse Code", "OpenCode", "Amp", "Hermes", "Claude Desktop"], Controle::Chave));
            v.push(Linha::Sub(tx("janela.ia_do_chat")));
            v.extend(nomes(&["Anthropic", "Google AI", "OpenAI", "Ollama", "LM Studio"], Controle::Chave));
            v
        }
        Pagina::Agentes => {
            let mut v = hooks_claude(a, i);
            v.push(secao("janela.agentes"));
            v.extend(nomes(&["Codex", "GitHub Copilot CLI", "Muse Code", "Gemini CLI", "OpenCode", "Amp", "Hermes", "Antigravity"], Controle::Botao));
            v.extend([secao("janela.uso_plano"), breve("janela.uso_ilha", Controle::Chave), breve("janela.uso_fechada", Controle::Chave)]);
            v
        }
        Pagina::Chat => {
            let mut v = vec![secao("janela.assinaturas")];
            v.extend(nomes(&["Claude", "Google Gemini", "ChatGPT", "Cursor", "GitHub Copilot"], Controle::Chave));
            v.extend([Linha::Secao(Some("Claude".into())), breve("janela.chave_api", Controle::Caixa), breve("janela.modelo", Controle::Caixa), secao("janela.provedores")]);
            v.extend(nomes(&["Google AI", "OpenAI", "OpenRouter"], Controle::Caixa));
            v.push(secao("janela.locais"));
            v.extend(nomes(&["Ollama", "LM Studio"], Controle::Caixa));
            v.push(breve("janela.compativel", Controle::Caixa));
            v
        }
        Pagina::Integracoes => {
            let mut v = vec![secao("janela.integracoes")];
            v.extend(nomes(&["GitHub", "GitLab", "Gitea", "n8n", "Notion", "Todoist"], Controle::Caixa));
            v.extend([Linha::Secao(Some("Spotify".into())), Linha::Nota(tx("janela.spotify_dica"))]);
            v
        }
        Pagina::Mail | Pagina::Regras | Pagina::Proibidas | Pagina::Vip => {
            let nome = PAGINAS.iter().find(|x| x.0 == p).map_or("", |x| x.1);
            vec![Linha::Secao(Some("Gmail".into())), Linha::Nota(tx("janela.mail_dica")), breve(nome, Controle::Nada)]
        }
        Pagina::Atalhos => {
            let ou_nenhum = |v: &str| if v.is_empty() { tx("janela.nenhum") } else { v.to_string() };
            let mut v = vec![Linha::Secao(Some(tx("janela.atalhos"))), Linha::Nota(tx("janela.atalhos_dica")), Linha::Sub(tx("janela.sec_atalhos")), Linha::Atalho { rotulo: tx("janela.atalho_ilha"), valor: ou_nenhum(&a.atalho), qual: QualAtalho::Ilha, ligado: a.atalho_ligado }];
            v.extend(a.atalho_erro.clone().map(Linha::Erro));
            v.push(Linha::Atalho { rotulo: tx("cfg.atalho"), valor: ou_nenhum(&a.atalho_timer), qual: QualAtalho::Timer, ligado: a.atalho_timer_ligado });
            v.extend(a.atalho_timer_erro.clone().map(Linha::Erro));
            // O resto do `SHORTCUTS` do Coucou, com as teclas de fábrica dele (attachFrontWindow fica fora).
            for (c, teclas) in [("janela.abrir_chat", "Ctrl+Alt+Space"), ("janela.ir_alerta", "Ctrl+Alt+A"), ("janela.abrir_terminal", "Ctrl+Alt+T"), ("janela.proxima_aba", "Ctrl+Alt+Right"), ("janela.aba_anterior", "Ctrl+Alt+Left"), ("janela.mudo", "Ctrl+Alt+S"), ("janela.para_mesa", "Ctrl+Alt+D"), ("janela.guarda_roupa", "Ctrl+Alt+G")] {
                v.push(breve(c, Controle::Tecla(teclas, true)));
            }
            v.push(Linha::Restaurar(tx("janela.restaurar")));
            // "Na ilha aberta": o que a ilha já faz (Esc, Y, N) e o resto do `ISLAND_SHORTCUTS`.
            v.push(Linha::Sub(tx("janela.na_ilha")));
            for (c, tecla) in [("janela.fechar_ilha", "Esc"), ("janela.permitir", "Y"), ("janela.negar", "N")] {
                v.push(Linha::Fixa(tx(c), tecla.into()));
            }
            for (c, teclas) in [("janela.abas_lado", "Ctrl+→ / Ctrl+←"), ("janela.aba_numero", "Ctrl+1 – Ctrl+9"), ("janela.itens_lista", "Ctrl+↓ / Ctrl+↑"), ("janela.abrir_item", "Ctrl+O"), ("janela.diff", "Ctrl+E"), ("janela.enviar", "Ctrl+Enter"), ("janela.nova_conversa", "Ctrl+K"), ("janela.abrir_config", "Ctrl+,"), ("janela.fixar", "Ctrl+P")] {
                v.push(breve(c, Controle::Tecla(teclas, false)));
            }
            v
        }
    }
}

/// Altura de uma linha dentro do cartão.
fn altura_linha(l: &Linha) -> f32 {
    match l {
        Linha::Chave { .. } => 20.0,
        Linha::Numero { .. } => 28.0,
        Linha::Seletor { .. } => 30.0,
        Linha::Atalho { .. } | Linha::Fixa(..) | Linha::Breve(_, Controle::Tecla(..)) => 26.0,
        Linha::Breve(_, Controle::Caixa) => 28.0,
        Linha::Breve(_, Controle::Botao) => 30.0,
        Linha::Breve(..) => 20.0,
        Linha::Tentar(_) => 32.0,
        Linha::Restaurar(_) | Linha::Botoes(_) | Linha::Confirmar { .. } => 30.0,
        Linha::Nota(_) | Linha::Erro(_) => 16.0,
        Linha::Sub(_) => 19.0,
        Linha::Secao(_) => 0.0,
    }
}

/// Vão depois da linha `i`: 12, 8 entre atalhos (`.shortcut-list`) e 36 antes de "Restaurar padrões" (R03).
fn vao(ls: &[Linha], i: usize) -> f32 {
    match (&ls[i], ls.get(i + 1)) {
        (_, None) => 0.0,
        (_, Some(Linha::Restaurar(_))) => 36.0,
        (Linha::Atalho { .. } | Linha::Fixa(..) | Linha::Breve(_, Controle::Tecla(..)), Some(Linha::Atalho { .. } | Linha::Fixa(..) | Linha::Breve(_, Controle::Tecla(..)))) => 8.0,
        _ => 12.0,
    }
}

/// Cartão (`section`, settings.css:58-73): padding 16, título de 18 e vão 12.
fn altura_cartao(titulo: bool, ls: &[Linha]) -> f32 {
    let corpo: f32 = ls.iter().enumerate().map(|(i, l)| altura_linha(l) + vao(ls, i)).sum();
    32.0 + if titulo { 18.0 + 12.0 } else { 0.0 } + corpo
}

/// Quebra a página em cartões.
fn cartoes(ls: Vec<Linha>) -> Vec<(Option<String>, Vec<Linha>)> {
    let mut v: Vec<(Option<String>, Vec<Linha>)> = Vec::new();
    for l in ls {
        match l {
            Linha::Secao(t) => v.push((t, Vec::new())),
            outra => {
                if v.is_empty() {
                    v.push((None, Vec::new()));
                }
                v.last_mut().unwrap().1.push(outra);
            }
        }
    }
    v
}

fn rotulo_de(l: &Linha) -> Option<&str> {
    match l {
        Linha::Chave { rotulo, .. } | Linha::Numero { rotulo, .. } | Linha::Seletor { rotulo, .. } | Linha::Atalho { rotulo, .. } | Linha::Breve(rotulo, _) => Some(rotulo),
        _ => None,
    }
}

/// Busca da barra lateral: (rótulo, página) das opções cujo rótulo contém `q` (sem maiúsculas).
fn buscar(q: &str, s: &Situacao, monitores: &[InfoMonitor], i: Idioma) -> Vec<(String, Pagina)> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    PAGINAS
        .iter()
        .flat_map(|p| linhas(p.0, s, monitores, i).into_iter().filter_map(|l| rotulo_de(&l).map(|r| (r.to_string(), p.0))).collect::<Vec<_>>())
        .filter(|(r, _)| r.to_lowercase().contains(&q))
        .collect()
}

/// Combinação no formato que a casca lê (`eavely_shell::atalho::ler`): modificador obrigatório, letra, número,
/// F1–F12 ou Espaço. `tecla` é o nome do `KeyCode` do Makepad. None: ainda não vale (só modificador etc.).
fn combo(tecla: &str, win: bool, ctrl: bool, alt: bool, shift: bool) -> Option<String> {
    let nome = if let Some(c) = tecla.strip_prefix("Key") {
        c.to_string()
    } else if tecla == "Space" || (tecla.starts_with('F') && tecla[1..].parse::<u8>().is_ok()) {
        tecla.to_string()
    } else {
        return None;
    };
    let mods: Vec<&str> = [(win, "Win"), (ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift")].iter().filter(|m| m.0).map(|m| m.1).collect();
    (!mods.is_empty()).then(|| format!("{}+{nome}", mods.join("+")))
}

/// Fontes da janela (CSS entre parênteses).
#[derive(Clone, Copy)]
enum F {
    Marca,   // 700 18px
    Item,    // 500 13.5px
    ItemOn,  // 600 13.5px
    Grupo,   // 700 10.5px
    Peq,     // 400 11px
    Tit,     // 500 13px
    H2,      // 600 13px
    Rot,     // 400 12.5px
    Dica,    // 400 12px
    Sub,     // 400 14px
    H1,      // 700 30px
    Btn,     // 500 12.5px
    Mono,    // 500 11.5px
    Subt,    // 600 11px
}

type Texto = (F, f32, f32, u32, f32, String);
/// Seletor aberto: caixa, opções e a atual.
type Lista = ([f32; 4], Vec<(String, AcaoConfig)>, usize);

const DURACAO_CHAVE: f64 = 0.18;

#[derive(Script, ScriptHook, Widget)]
pub struct ConfigUi {
    #[uid]
    uid: WidgetUid,
    #[walk]
    walk: Walk,
    #[redraw]
    #[live]
    dv: DrawVector,
    #[live]
    marca: DrawText,
    #[live]
    item: DrawText,
    #[live]
    item_on: DrawText,
    #[live]
    grupo: DrawText,
    #[live]
    peq: DrawText,
    #[live]
    tit: DrawText,
    #[live]
    h2: DrawText,
    #[live]
    rot: DrawText,
    #[live]
    dica: DrawText,
    #[live]
    sub: DrawText,
    #[live]
    h1: DrawText,
    #[live]
    btn: DrawText,
    #[live]
    mono: DrawText,
    #[live]
    subt: DrawText,
    /// Lista aberta de um seletor (rótulo).
    #[rust]
    aberto: Option<String>,
    /// Campo numérico em edição e o texto digitado.
    #[rust]
    editando: Option<(Campo, String)>,
    #[rust]
    pesos: bool,
    #[rust]
    pagina: Pagina,
    /// None: ainda não leu. Err: a ilha não está aberta (ou recusou); nada é gravado.
    #[rust]
    situacao: Option<Result<Situacao, String>>,
    #[rust]
    monitores: Vec<InfoMonitor>,
    #[rust]
    gravando: Option<QualAtalho>,
    #[rust]
    alvos: Vec<([f32; 4], Alvo)>,
    /// Ação que já levou o 1º clique e espera o 2º.
    #[rust]
    armado: Option<AcaoConfig>,
    #[rust]
    sobre: Option<usize>,
    #[rust]
    busca: String,
    #[rust]
    busca_foco: bool,
    /// Rolagem do painel, em px.
    #[rust]
    desl: f32,
    #[rust]
    desl_max: f32,
    /// Chaves em transição: (rótulo, valor novo, início em segundos do relógio dos eventos).
    #[rust]
    anim: Vec<(String, bool, f64)>,
    #[rust]
    agora: f64,
    /// Faixa viva da página e a caixa dela no último desenho.
    #[rust]
    tropa: Option<Tropa>,
    #[rust]
    faixa: [f32; 4],
    /// Eavy da marca (`liveMochi`): motor, sorteio e o centro dele.
    #[rust]
    marca_eavy: Option<(Engine, Rng)>,
    #[rust]
    marca_em: [f32; 2],
    /// Relógio do último quadro da animação.
    #[rust]
    ultimo: Option<f64>,
    /// HWND da janela (para saber se está minimizada ou coberta).
    #[rust]
    hwnd: Option<isize>,
    /// Relógio que religa a animação quando a janela coberta reaparece, e quando se olhou por último.
    #[rust]
    espera: Timer,
    #[rust]
    olhou: f64,
    /// Relê a situação enquanto há verificação ou download.
    #[rust]
    releitura: Timer,
}

impl ConfigUi {
    // shortcut: pipe chamado na thread da interface (local, milissegundos; a ilha desiste em 5 s). Vai para outra
    // thread se algum ajuste ficar lento (ex.: instalar hooks).
    fn falar(&mut self, acao: Option<AcaoConfig>) {
        if let Some(falso) = FALSO.get() {
            if let (Some(acao), Some(Ok(s))) = (&acao, &mut self.situacao) {
                return falso_agir(s, acao);
            }
            // A 1ª carga (foco ou desenho, o que vier antes) abre na página pedida, com a busca ("pagina:busca").
            if self.situacao.is_none() {
                let (pg, q) = falso.split_once(':').unwrap_or((falso, ""));
                if let Some(p) = PAGINAS.iter().find(|p| p.3 == pg) {
                    self.pagina = p.0;
                }
                if !q.is_empty() {
                    (self.busca, self.busca_foco) = (q.to_string(), true);
                }
            }
            if self.situacao.is_some() {
                return; // o foco da janela não desfaz o que foi mexido no fake
            }
            let mut s = Situacao::default();
            (s.ajustes.atalho_ligado, s.ajustes.atalho_timer_ligado) = (true, true);
            s.ajustes.atualizacao.versao = env!("CARGO_PKG_VERSION").into();
            // Só para quadros: EAVELY_FAKE_ATUALIZACAO = nova | baixando | erro | anterior.
            if let Ok(qual) = std::env::var("EAVELY_FAKE_ATUALIZACAO") {
                s.ajustes.atualizacao = crate::app::atualizacao_simulada(&qual);
                s.ajustes.canal = "dev".into();
            }
            s.ajustes.atalho = "Win+Alt+E".into();
            s.ajustes.atalho_timer = "Win+Alt+T".into();
            s.ajustes.abrir_no_hover = true;
            s.ajustes.hud_volume = true;
            s.ajustes.relogio_parada = true;
            s.ajustes.recolher_s = 15;
            self.monitores = vec![InfoMonitor { nome: r"\\.\DISPLAY1".into(), primario: true, largura: 1920, altura: 1080 }];
            self.situacao = Some(if pg_fake(falso) == "sem_ilha" { Err("a ilha não está aberta".into()) } else { Ok(s) });
            return;
        }
        let canal = ALVO.get().map_or(Canal::Stable, |a| a.0);
        let r = match Cliente::do_canal(canal) {
            None => Err("sem SID".into()),
            Some(c) => match acao {
                Some(a) => c.agir(a),
                None => c.ler(),
            },
        };
        self.monitores = eavely_shell::vigia::listar_monitores();
        self.situacao = Some(r);
    }

    fn reduzido(&self) -> bool {
        self.situacao.as_ref().and_then(|s| s.as_ref().ok()).is_some_and(|s| s.ajustes.reduzir_movimento)
    }

    /// frames.ts `shouldAnimate`: janela à vista (não minimizada) e movimento não reduzido.
    fn pode_animar(&mut self) -> bool {
        if self.reduzido() {
            return false;
        }
        if self.hwnd.is_none() {
            let titulo = ALVO.get().map_or("Eavely — Configurações", |a| a.1.as_str());
            self.hwnd = eavely_shell::janela::achar_janela(titulo).map(|h| h.0 as isize);
        }
        !self.hwnd.is_some_and(|h| unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(windows::Win32::Foundation::HWND(h as _)) }.as_bool())
    }

    /// Um quadro da faixa e da marca (hero.ts `loop`, com o mesmo teto de 0,05 s).
    fn animar(&mut self, agora: f64) {
        let dt = self.ultimo.map_or(0.0, |u| (agora - u).clamp(0.0, 0.05)) as f32;
        self.ultimo = Some(agora);
        // Rolada para fora da vista, a faixa não anda (frames.ts `onScreen`).
        if self.faixa[1] + self.faixa[3] > 0.0
            && let Some(t) = &mut self.tropa
        {
            t.passo(dt);
        }
        if let Some((e, rng)) = &mut self.marca_eavy {
            e.update(dt, agora, rng);
        }
    }

    /// O ponteiro na faixa (olhos e partículas) e em qualquer lugar (o Eavy da marca o segue).
    fn ponteiro(&mut self, x: f32, y: f32) {
        let [fx, fy, fw, fh] = self.faixa;
        if let Some(t) = &mut self.tropa {
            t.ponteiro = (x >= fx && x < fx + fw && y >= fy && y < fy + fh).then_some((x - fx, y - fy));
        }
        if let Some((e, _)) = &mut self.marca_eavy {
            (e.look_x, e.look_y) = (((x - self.marca_em[0]) / 300.0).clamp(-1.0, 1.0), ((y - self.marca_em[1]) / 300.0).clamp(-1.0, 1.0));
        }
    }

    /// Toque num Eavy: tapa (e salto, na faixa).
    fn cutucar(&mut self, x: f32, y: f32) {
        if self.reduzido() {
            return;
        }
        let [fx, fy, fw, fh] = self.faixa;
        if let Some(t) = &mut self.tropa
            && x >= fx
            && x < fx + fw
            && y >= fy
            && y < fy + fh
        {
            t.clique(x - fx);
        }
        let [mx, my] = self.marca_em;
        if let Some((e, _)) = &mut self.marca_eavy
            && (x - mx).abs() < 14.0
            && (y - my).abs() < 14.0
        {
            e.slap(self.ultimo.unwrap_or(0.0));
        }
    }

    /// Grava o campo em edição (Enter ou clique fora); vazio é descartado.
    fn confirmar(&mut self) {
        let Some((c, v)) = self.editando.take() else { return };
        let pomo = self.situacao.as_ref().and_then(|s| s.as_ref().ok()).map(|s| s.pomodoro);
        if let (Ok(n), Some(pomo)) = (v.parse(), pomo) {
            self.falar(Some(aplicar(c, n, pomo)));
        }
    }

    fn campo(&mut self, f: F) -> &mut DrawText {
        match f {
            F::Marca => &mut self.marca,
            F::Item => &mut self.item,
            F::ItemOn => &mut self.item_on,
            F::Grupo => &mut self.grupo,
            F::Peq => &mut self.peq,
            F::Tit => &mut self.tit,
            F::H2 => &mut self.h2,
            F::Rot => &mut self.rot,
            F::Dica => &mut self.dica,
            F::Sub => &mut self.sub,
            F::H1 => &mut self.h1,
            F::Btn => &mut self.btn,
            F::Mono => &mut self.mono,
            F::Subt => &mut self.subt,
        }
    }

    fn largura(&mut self, cx: &mut Cx2d, f: F, s: &str) -> f32 {
        medir(cx, self.campo(f), s).0
    }

    fn pintar(&mut self, cx: &mut Cx2d, textos: Vec<Texto>) {
        for (f, x, y_meio, cor, a, s) in textos {
            let d = self.campo(f);
            let (_, h) = medir(cx, d, &s);
            let c = hex(cor);
            d.color = vec4(c[0] * a, c[1] * a, c[2] * a, a);
            d.draw_abs(cx, dvec2(x as f64, (y_meio - h / 2.0) as f64), &s);
        }
    }

    fn caixa(&mut self, [x, y, w, h]: [f32; 4], raio: f32, cor: u32, a: f32) {
        self.dv.rounded_rect(x, y, w, h, raio);
        preencher(&mut self.dv, solida(hex(cor), a));
    }

    /// Caixa com borda de 1 px por dentro (como o `border` do CSS).
    fn caixa_borda(&mut self, [x, y, w, h]: [f32; 4], raio: f32, fundo: (u32, f32), borda: (u32, f32)) {
        self.caixa([x, y, w, h], raio, fundo.0, fundo.1);
        self.dv.rounded_rect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, (raio - 0.5).max(0.0));
        tracar(&mut self.dv, hex(borda.0), borda.1, 1.0);
    }

    /// Registra o alvo e devolve se o mouse está nele (a ordem dos alvos é estável entre desenhos).
    fn alvo(&mut self, r: [f32; 4], a: Alvo) -> bool {
        let sobre = self.sobre == Some(self.alvos.len());
        self.alvos.push((r, a));
        sobre
    }

    /// Chave 36 × 20 com a transição de 180 ms, em (x, meio da linha).
    fn chave(&mut self, [x, m]: [f32; 2], rotulo: &str, ligado: bool, acao: AcaoConfig) {
        let sw = [x, m - 10.0, 36.0, 20.0];
        let p = self.anim.iter().find(|a| a.0 == rotulo).map_or(1.0, |a| ease(((self.agora - a.2) / DURACAO_CHAVE) as f32));
        // `p` leva da posição antiga à nova; sem transição vale 1 (já na nova).
        let pos = if ligado { p } else { 1.0 - p };
        self.alvo(sw, Alvo::Chave(rotulo.to_string(), !ligado, acao));
        self.caixa(sw, 10.0, 0xffffff, 0.15);
        self.caixa(sw, 10.0, 0x25c465, pos);
        self.dv.circle(sw[0] + 10.0 + 16.0 * pos, m, 8.0);
        preencher(&mut self.dv, solida([1.0; 3], 1.0));
    }

    /// Chave de uma linha "Em breve": desligada, apagada e sem alvo.
    fn chave_apagada(&mut self, [x, m]: [f32; 2]) {
        self.caixa([x, m - 10.0, 36.0, 20.0], 10.0, 0xffffff, 0.07);
        self.dv.circle(x + 10.0, m, 8.0);
        preencher(&mut self.dv, solida([1.0; 3], 0.25));
    }

    /// Tecla que não se grava (`.keycap.static`), encostada em `dir`.
    fn tecla_fixa(&mut self, cx: &mut Cx2d, textos: &mut Vec<Texto>, [dir, m]: [f32; 2], tecla: &str, cor: u32) {
        let tw = self.largura(cx, F::Mono, tecla);
        let kw = (tw + 22.0).max(118.0);
        self.caixa_borda([dir - kw, m - 13.0, kw, 26.0], 8.0, (0xffffff, 0.035), (0xffffff, 0.04));
        textos.push((F::Mono, dir - kw + (kw - tw) / 2.0, m + 2.0, cor, 1.0, tecla.to_string()));
    }

    /// O que o clique num alvo faz.
    fn acionar(&mut self, cx: &mut Cx, alvo: Option<Alvo>, tempo: f64) {
        self.agora = tempo;
        self.busca_foco = false;
        if !matches!(alvo, Some(Alvo::Editar(c, _)) if self.editando.as_ref().is_some_and(|e| e.0 == c)) {
            self.confirmar();
        }
        let aberto = self.aberto.take();
        let armado = std::mem::take(&mut self.armado);
        let Some(a) = alvo else { return self.dv.redraw(cx) };
        match a {
            Alvo::Pagina(p) => {
                (self.pagina, self.gravando, self.desl) = (p, None, 0.0);
                self.busca.clear();
            }
            Alvo::Agir(a) => self.falar(Some(a)),
            Alvo::Chave(r, novo, a) => {
                self.anim.retain(|x| x.0 != r);
                self.anim.push((r, novo, tempo));
                cx.new_next_frame();
                self.falar(Some(a));
            }
            Alvo::Gravar(q) => self.gravando = (self.gravando != Some(q)).then_some(q),
            Alvo::Tentar => self.falar(None),
            Alvo::Confirmar(acao) if armado.as_ref() == Some(&acao) => self.falar(Some(acao)),
            Alvo::Confirmar(acao) => self.armado = Some(acao),
            Alvo::Abrir(r) => self.aberto = (aberto.as_deref() != Some(r.as_str())).then_some(r),
            Alvo::Editar(c, v) => {
                self.editando.get_or_insert((c, v.to_string()));
            }
            Alvo::Busca => self.busca_foco = true,
            Alvo::LimparBusca => {
                self.busca.clear();
                self.busca_foco = true;
            }
        }
        self.dv.redraw(cx);
    }

    fn icone_linha(&mut self, d: &str, tamanho: f32, cx: f32, cy: f32, cor: u32, a: f32) {
        for p in icone(d, tamanho, cx, cy) {
            poly(&mut self.dv, &p, 0.0, 0.0);
        }
        tracar(&mut self.dv, hex(cor), a, 1.7 * tamanho / 24.0);
    }

    /// Texto com `letter-spacing`: um caractere por vez, na posição que o prefixo ocupa (mantém o kerning).
    #[allow(clippy::too_many_arguments)]
    fn espacado(&mut self, cx: &mut Cx2d, textos: &mut Vec<Texto>, f: F, [x, y]: [f32; 2], cor: u32, ls: f32, s: &str) {
        for (n, (i, c)) in s.char_indices().enumerate() {
            let px = if i == 0 { 0.0 } else { self.largura(cx, f, &s[..i]) };
            textos.push((f, x + px + n as f32 * ls, y, cor, 1.0, c.to_string()));
        }
    }

    /// Faixa do topo da página (`.hub-hero`, hub.css:347-416): 170 px, raio 18, borda na cor e a vida da `Tropa`.
    fn hero(&mut self, cx: &mut Cx2d, [x, y, w]: [f32; 3], (tema, cor): (&'static str, u32), titulo: String, frase: String, textos: &mut Vec<Texto>) {
        self.caixa([x, y, w, 170.0], 18.0, cor, 0.075);
        self.faixa = [x + 1.0, y + 1.0, w - 2.0, 168.0];
        // Outra página (ou outra largura): outra tropa, como o Coucou ao trocar de página.
        if self.tropa.as_ref().is_none_or(|t| t.tema != tema) {
            self.tropa = Some(Tropa::nova(tema, cor, w - 2.0, 168.0));
        }
        if let Some(t) = &self.tropa {
            t.desenhar_fundo(&mut self.dv, x + 1.0, y + 1.0, 17.0);
            t.desenhar(&mut self.dv, x + 1.0, y + 1.0);
        }
        self.espacado(cx, textos, F::H1, [x + 27.0, y + 45.0], 0xf5f6f8, -0.6, &titulo);
        textos.push((F::Sub, x + 27.0, y + 77.0, 0xb7bbc2, 1.0, frase));
    }
}

/// `--config-fake`: o que a ilha faria com os atalhos (o resto o fake ignora).
fn falso_agir(s: &mut Situacao, acao: &AcaoConfig) {
    use AcaoSistema as S;
    let a = &mut s.ajustes;
    match acao {
        AcaoConfig::Sistema(S::ReduzirMovimento(v)) => a.reduzir_movimento = *v,
        AcaoConfig::Sistema(S::ChecarAtualizacoes(v)) => a.atualizacao.checar = Some(*v),
        // Só na memória: o modo fake nunca toca no settings.json de verdade.
        AcaoConfig::Sistema(S::Hooks(v)) => a.hooks_dono = v.then(|| a.canal.clone()),
        AcaoConfig::Sistema(S::AtalhoLigado(v)) => a.atalho_ligado = *v,
        AcaoConfig::Sistema(S::AtalhoTimerLigado(v)) => a.atalho_timer_ligado = *v,
        AcaoConfig::Sistema(S::Atalho(t)) => a.atalho = t.clone(),
        AcaoConfig::Sistema(S::AtalhoTimer(t)) => a.atalho_timer = t.clone(),
        AcaoConfig::Sistema(S::RestaurarAtalhos) => {
            (a.atalho, a.atalho_timer) = ("Win+Alt+E".into(), "Win+Alt+T".into());
            (a.atalho_ligado, a.atalho_timer_ligado) = (true, true);
        }
        _ => {}
    }
}

/// Nenhum ponto de uma grade 5 × 4 da janela aparece na tela (outra janela por cima, ou outra área de trabalho).
// shortcut: amostra por pontos; uma fresta entre eles conta como coberta. Região exata se alguém notar.
fn coberta(hwnd: isize) -> bool {
    use ::windows::Win32::Foundation::{HWND, POINT, RECT};
    use ::windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowRect, WindowFromPoint, GA_ROOT};
    let h = HWND(hwnd as _);
    let mut r = RECT::default();
    if unsafe { GetWindowRect(h, &mut r) }.is_err() {
        return false;
    }
    // 12 px para dentro: a borda invisível do Windows 11 não é da janela na tela.
    let (x, y, w, a) = (r.left + 12, r.top + 12, r.right - r.left - 24, r.bottom - r.top - 24);
    !(0..20).any(|k| {
        let p = POINT { x: x + w * (k % 5) / 4, y: y + a * (k / 5) / 3 };
        let dono = unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) };
        dono == h
    })
}

fn pg_fake(f: &str) -> &str {
    f.split_once(':').map_or(f, |p| p.0)
}

fn ease(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

impl Widget for ConfigUi {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        let em = |alvos: &[([f32; 4], Alvo)], p: DVec2| {
            let (x, y) = (p.x as f32, p.y as f32);
            alvos.iter().rposition(|(r, _)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
        };
        match event {
            Event::MouseMove(e) => {
                self.ponteiro(e.abs.x as f32, e.abs.y as f32);
                let s = em(&self.alvos, e.abs);
                if s != self.sobre {
                    self.sobre = s;
                    self.dv.redraw(cx);
                }
            }
            Event::MouseDown(e) => {
                self.cutucar(e.abs.x as f32, e.abs.y as f32);
                let alvo = em(&self.alvos, e.abs).map(|k| self.alvos[k].1.clone());
                self.acionar(cx, alvo, e.time);
            }
            Event::Scroll(e) => {
                self.aberto = None;
                self.desl = (self.desl + e.scroll.y as f32).clamp(0.0, self.desl_max);
                self.dv.redraw(cx);
            }
            Event::TextInput(e) if self.editando.is_some() => {
                if let Some((_, v)) = &mut self.editando {
                    v.extend(e.input.chars().filter(char::is_ascii_digit));
                    v.truncate(4);
                }
                self.dv.redraw(cx);
            }
            Event::TextInput(e) if self.busca_foco => {
                self.busca.extend(e.input.chars().filter(|c| !c.is_control()));
                self.dv.redraw(cx);
            }
            Event::KeyDown(k) => {
                if let Some(q) = self.gravando {
                    let m = &k.modifiers;
                    if k.key_code == KeyCode::Escape {
                        self.gravando = None;
                    } else if let Some(c) = combo(&format!("{:?}", k.key_code), m.logo, m.control, m.alt, m.shift) {
                        self.gravando = None;
                        self.falar(Some(AcaoConfig::Sistema(match q {
                            QualAtalho::Ilha => AcaoSistema::Atalho(c),
                            QualAtalho::Timer => AcaoSistema::AtalhoTimer(c),
                        })));
                    }
                } else if let Some((_, v)) = &mut self.editando {
                    match k.key_code {
                        KeyCode::Backspace => {
                            v.pop();
                        }
                        KeyCode::ArrowUp => *v = v.parse::<u32>().unwrap_or(0).saturating_add(1).to_string(),
                        KeyCode::ArrowDown => *v = v.parse::<u32>().unwrap_or(0).saturating_sub(1).to_string(),
                        KeyCode::ReturnKey => self.confirmar(),
                        KeyCode::Escape => self.editando = None,
                        _ => {}
                    }
                } else if k.key_code == KeyCode::Escape && self.aberto.is_some() {
                    self.aberto = None;
                } else if self.busca_foco {
                    match k.key_code {
                        KeyCode::Backspace => {
                            self.busca.pop();
                        }
                        KeyCode::Escape => {
                            self.busca.clear();
                            self.busca_foco = false;
                        }
                        _ => {}
                    }
                }
                self.dv.redraw(cx);
            }
            Event::Timer(te) if self.espera.is_timer(te).is_some() => {
                if self.hwnd.is_some_and(coberta) {
                    self.espera = cx.start_timeout(0.5);
                } else {
                    self.olhou = 0.0;
                    self.dv.redraw(cx);
                }
            }
            Event::Timer(te) if self.releitura.is_timer(te).is_some() => {
                self.releitura = Timer::empty();
                self.falar(None);
                self.dv.redraw(cx);
            }
            Event::NextFrame(ne) => {
                self.agora = ne.time;
                self.anim.retain(|a| ne.time - a.2 < DURACAO_CHAVE);
                let mut viva = self.pode_animar();
                // Coberta por inteiro (conferido a cada 0,5 s): para os quadros e espera no relógio.
                if viva && ne.time - self.olhou >= 0.5 {
                    self.olhou = ne.time;
                    if self.hwnd.is_some_and(coberta) {
                        (viva, self.ultimo) = (false, None);
                        self.espera = cx.start_timeout(0.5);
                    }
                }
                if viva {
                    self.animar(ne.time);
                } else {
                    self.ultimo = None; // volta sem pular o tempo parado
                }
                if viva || !self.anim.is_empty() {
                    cx.new_next_frame();
                    self.dv.redraw(cx);
                }
            }
            // Voltou para a janela: relê (os ajustes rápidos da ilha podem ter mudado). Sem consulta periódica.
            Event::WindowGotFocus(_) => {
                self.falar(None);
                self.dv.redraw(cx);
            }
            _ => {}
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        if !self.pesos {
            let wght = u32::from_be_bytes(*b"wght");
            self.marca.text_style.font_family = self.marca.text_style.font_family.with_axes(&[(wght, 700.0)]);
            self.item.text_style.font_family = self.item.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.item_on.text_style.font_family = self.item_on.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.grupo.text_style.font_family = self.grupo.text_style.font_family.with_axes(&[(wght, 700.0)]);
            self.peq.text_style.font_family = self.peq.text_style.font_family.with_axes(&[(wght, 400.0)]);
            self.tit.text_style.font_family = self.tit.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.h2.text_style.font_family = self.h2.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.rot.text_style.font_family = self.rot.text_style.font_family.with_axes(&[(wght, 400.0)]);
            self.dica.text_style.font_family = self.dica.text_style.font_family.with_axes(&[(wght, 400.0)]);
            self.sub.text_style.font_family = self.sub.text_style.font_family.with_axes(&[(wght, 400.0)]);
            self.h1.text_style.font_family = self.h1.text_style.font_family.with_axes(&[(wght, 700.0)]);
            self.btn.text_style.font_family = self.btn.text_style.font_family.with_axes(&[(wght, 500.0)]);
            self.subt.text_style.font_family = self.subt.text_style.font_family.with_axes(&[(wght, 600.0)]);
            self.pesos = true;
        }
        if self.situacao.is_none() {
            self.falar(None);
        }
        let r = cx.walk_turtle(walk);
        let (x0, y0, w, h) = (r.pos.x as f32, r.pos.y as f32, r.size.x as f32, r.size.y as f32);
        let i = Idioma::Pt; // shortcut: PT fixo, como a ilha (o `Config::idioma` ainda não chega à interface).
        self.alvos.clear();
        let atual = self.situacao.clone();
        let indice = atual.as_ref().and_then(|s| s.as_ref().ok().cloned()).unwrap_or_default();

        // ── Barra lateral (.hub-side: 228, padding 18 12 12, gap 3) ────────────────────────────────────────
        let mut tx: Vec<Texto> = Vec::new();
        self.dv.begin();
        // Marca: o `liveMochi` de 28 × 28, chapado e vivo.
        self.marca_em = [x0 + 34.0, y0 + 36.0];
        let (e, _) = self.marca_eavy.get_or_insert_with(|| {
            let mut rng = Rng::new(11);
            (Engine::new(&mut rng, 0.0), rng)
        });
        desenhar_andarilho(&mut self.dv, e, hex(0xf5f6f8), self.marca_em, 28.0, self.ultimo.unwrap_or(0.0), Roupa::Nada);
        if indice.ajustes.canal == "dev" {
            let mx = x0 + 58.0 + self.largura(cx, F::Marca, "Eavely") + 8.0;
            self.caixa([mx, y0 + 28.0, 34.0, 16.0], 8.0, 0xf97316, 1.0);
            tx.push((F::Peq, mx + 7.0, y0 + 36.0, 0x0b0c0e, 1.0, "DEV".into()));
        }
        tx.push((F::Marca, x0 + 58.0, y0 + 36.0, 0xf5f6f8, 1.0, "Eavely".into()));
        // Busca (.hub-search, margem 0 4 10, foco roxo): 18 de altura, como o Coucou desenha (R01).
        let caixa_busca = [x0 + 16.0, y0 + 67.0, 186.0, 18.0];
        let sobre = self.alvo(caixa_busca, Alvo::Busca);
        let borda = if self.busca_foco { (0x6e56cf, 0.6) } else { (0xffffff, if sobre { 0.12 } else { 0.07 }) };
        self.caixa_borda(caixa_busca, 9.0, (0x18191c, 1.0), borda);
        let (lx, ly) = (caixa_busca[0] + 16.5, caixa_busca[1] + 9.0);
        self.dv.circle(lx - 1.0, ly - 1.0, 4.4);
        self.dv.move_to(lx + 2.2, ly + 2.2);
        self.dv.line_to(lx + 5.5, ly + 5.5);
        tracar(&mut self.dv, hex(0x6b7079), 1.0, 1.8);
        let (q, ink) = if self.busca.is_empty() { (t(i, "janela.buscar", &[]), 0x6b7079) } else { (self.busca.clone(), 0xf5f6f8) };
        tx.push((F::Rot, caixa_busca[0] + 30.0, caixa_busca[1] + 9.0, ink, 1.0, q.clone()));
        if self.busca_foco {
            let cw = if self.busca.is_empty() { 0.0 } else { self.largura(cx, F::Rot, &q) };
            self.caixa([caixa_busca[0] + 30.0 + cw + 1.0, caixa_busca[1] + 3.0, 1.0, 12.0], 0.0, 0xf5f6f8, 0.9);
        }
        if !self.busca.is_empty() {
            let bx = [caixa_busca[0] + 186.0 - 10.0 - 16.0, caixa_busca[1] + 1.0, 16.0, 16.0];
            let sobre = self.alvo(bx, Alvo::LimparBusca);
            self.caixa(bx, 8.0, 0xffffff, if sobre { 0.14 } else { 0.08 });
            let (mx, my) = (bx[0] + 8.0, bx[1] + 8.0);
            for (a, b) in [(-2.6, -2.6), (-2.6, 2.6)] {
                self.dv.move_to(mx + a, my + b);
                self.dv.line_to(mx - a, my - b);
            }
            tracar(&mut self.dv, hex(if sobre { 0xf5f6f8 } else { 0x6b7079 }), 1.0, 1.4);
        }
        let mut y = y0 + 98.0;
        if self.busca.trim().is_empty() {
            // Grupo (.hub-group: 700 10.5 caixa alta, padding 12 10 6) e itens (32, raio 9, gap 3).
            self.espacado(cx, &mut tx, F::Grupo, [x0 + 22.0, y + 12.0 + 7.5], 0x6b7079, 1.26, &t(i, "janela.grupo", &[]).to_uppercase());
            y += 33.0;
            for (p, nome, _, _, _, ic) in PAGINAS {
                if p == Pagina::Mail {
                    self.espacado(cx, &mut tx, F::Grupo, [x0 + 22.0, y + 12.0 + 7.5], 0x6b7079, 1.26, "MAIL");
                    y += 33.0;
                }
                let rb = [x0 + 12.0, y, 194.0, 32.0];
                let sel = p == self.pagina;
                let sobre = self.alvo(rb, Alvo::Pagina(p));
                if sel || sobre {
                    self.caixa(rb, 9.0, 0xffffff, if sel { 0.09 } else { 0.05 });
                }
                self.icone_linha(ic, 17.0, rb[0] + 12.0 + 8.5, rb[1] + 16.0, if sel { 0xf5f6f8 } else { 0xc7cad0 }, 0.9);
                tx.push((if sel { F::ItemOn } else { F::Item }, rb[0] + 40.0, rb[1] + 16.0, if sel { 0xf5f6f8 } else { 0xc7cad0 }, 1.0, t(i, nome, &[])));
                y += 32.0;
            }
        } else {
            // Resultados da busca no lugar dos grupos (.hub-search-row: padding 6 10, raio 9).
            let achados = buscar(&self.busca, &indice, &self.monitores, i);
            if achados.is_empty() {
                tx.push((F::Peq, x0 + 22.0, y + 14.0, 0x6b7079, 1.0, t(i, "janela.nada", &[])));
            }
            // shortcut: sem rolagem nos resultados, cabem 12; rolar se alguém precisar de mais.
            for (rotulo, p) in achados.into_iter().take(12) {
                let rb = [x0 + 12.0, y, 194.0, 44.0];
                let sobre = self.alvo(rb, Alvo::Pagina(p));
                if sobre {
                    self.caixa(rb, 9.0, 0xffffff, 0.05);
                }
                let nome = PAGINAS.iter().find(|x| x.0 == p).map_or("", |x| x.1);
                tx.push((F::Tit, rb[0] + 10.0, rb[1] + 6.0 + 9.5, 0xf5f6f8, 1.0, rotulo));
                tx.push((F::Peq, rb[0] + 10.0, rb[1] + 6.0 + 19.0 + 8.0, 0x6b7079, 1.0, t(i, nome, &[])));
                y += 47.0;
            }
        }
        tx.push((F::Peq, x0 + 24.0, y0 + h - 12.0 - 8.0, 0x6b7079, 1.0, format!("v{}", env!("CARGO_PKG_VERSION"))));

        // Painel (.hub-panel: margem 12 12 12 0, raio 22, borda de 7%).
        let (px, py, pw, ph) = (x0 + 228.0, y0 + 12.0, w - 228.0 - 12.0, h - 24.0);
        self.caixa_borda([px, py, pw, ph], 22.0, (0x0f0f0f, 1.0), (0xffffff, 0.07));
        self.dv.end(cx);
        self.pintar(cx, tx);

        // ── Página, dentro do painel e cortada por ele (.hub-scroll: padding 24 28 28, gap 18) ───────────────
        let pagina = PAGINAS.iter().find(|p| p.0 == self.pagina).copied().unwrap_or(PAGINAS[0]);
        let (ax, ay) = (px + 1.0, py + 1.0);
        let (vw, vh) = (pw - 2.0, ph - 2.0);
        cx.begin_turtle(Walk { abs_pos: Some(dvec2(ax as f64, ay as f64)), width: Size::Fixed(vw as f64), height: Size::Fixed(vh as f64), ..Walk::default() }, Layout::default());
        let mut tx: Vec<Texto> = Vec::new();
        self.dv.begin();
        // 10 px sempre reservados para a barra de rolagem (nos prints do Coucou o conteúdo acaba em x 1048).
        let (colx, colw) = (ax + 28.0, (vw - 66.0).min(1100.0));
        let mut lista: Option<Lista> = None;
        let mut y = ay + 24.0 - self.desl;
        self.hero(cx, [colx, y, colw], (pagina.3, pagina.4), t(i, pagina.1, &[]), t(i, pagina.2, &[]), &mut tx);
        y += 170.0 + 18.0;
        let ls = match &atual {
            Some(Ok(s)) => linhas(self.pagina, s, &self.monitores, i),
            Some(Err(e)) => vec![Linha::Secao(None), Linha::Erro(t(i, "janela.sem_ilha", &[])), Linha::Nota(e.clone()), Linha::Tentar(t(i, "janela.tentar", &[]))],
            None => Vec::new(),
        };
        for (titulo, ls) in cartoes(ls) {
            let alto = altura_cartao(titulo.is_some(), &ls);
            self.caixa_borda([colx, y, colw, alto], 14.0, (0x121316, 1.0), (0xffffff, 0.07));
            // Borda de 1 + padding de 18.
            let (esq, dir) = (colx + 19.0, colx + colw - 19.0);
            let mut ry = y + 16.0;
            if let Some(tt) = titulo {
                tx.push((F::H2, esq, ry + 9.0, 0xf5f6f8, 1.0, tt));
                ry += 30.0;
            }
            for (n, l) in ls.iter().enumerate() {
                let rh = altura_linha(l);
                let m = ry + rh / 2.0;
                // Controle: depois do rótulo (mínimo 132) + vão de 12, linha a linha como o `.row`.
                let cxl = match rotulo_de(l) {
                    Some(r) => esq + self.largura(cx, F::Rot, r).max(132.0) + 12.0,
                    None => esq,
                };
                match l {
                    Linha::Chave { rotulo, ligado, acao } => {
                        tx.push((F::Rot, esq, m, 0x9398a1, 1.0, rotulo.clone()));
                        self.chave([cxl, m], rotulo, *ligado, acao.clone());
                    }
                    Linha::Numero { rotulo, valor, campo, unidade } => {
                        tx.push((F::Rot, esq, m, 0x9398a1, 1.0, rotulo.clone()));
                        let rb = [cxl, m - 14.0, 72.0, 28.0];
                        self.alvo(rb, Alvo::Editar(*campo, *valor));
                        let digitado = self.editando.as_ref().filter(|e| e.0 == *campo).map(|e| e.1.clone());
                        self.caixa_borda(rb, 8.0, (0xffffff, 0.07), (0xffffff, if digitado.is_some() { 0.28 } else { 0.07 }));
                        if let Some(d) = &digitado {
                            let w = self.largura(cx, F::Rot, d);
                            self.caixa([rb[0] + 9.0 + w + 1.0, m - 7.0, 1.0, 14.0], 0.0, 0xf5f6f8, 0.9);
                        }
                        tx.push((F::Rot, rb[0] + 9.0, m, 0xf5f6f8, 1.0, digitado.unwrap_or_else(|| valor.to_string())));
                        tx.push((F::Dica, rb[0] + 84.0, m, 0x9398a1, 1.0, unidade.clone()));
                    }
                    Linha::Seletor { rotulo, opcoes, atual } => {
                        tx.push((F::Rot, esq, m, 0x9398a1, 1.0, rotulo.clone()));
                        // Largura da maior opção, como o `<select>`.
                        let mut larg = 0.0f32;
                        for (texto, _) in opcoes {
                            larg = larg.max(self.largura(cx, F::Rot, texto));
                        }
                        let rb = [cxl, m - 15.0, (larg + 44.0).round(), 30.0];
                        let mostrado = opcoes.get(*atual).map_or_else(String::new, |o| o.0.clone());
                        let sobre = self.alvo(rb, Alvo::Abrir(rotulo.clone()));
                        let aberto = self.aberto.as_ref() == Some(rotulo);
                        self.caixa_borda(rb, 8.0, (0xffffff, 0.07), (0xffffff, if aberto { 0.28 } else if sobre { 0.16 } else { 0.07 }));
                        tx.push((F::Rot, rb[0] + 12.0, m, 0xf5f6f8, 1.0, mostrado));
                        let (qx, qy) = (rb[0] + rb[2] - 12.0, m);
                        self.dv.move_to(qx - 3.5, qy - 1.5);
                        self.dv.line_to(qx, qy + 2.0);
                        self.dv.line_to(qx + 3.5, qy - 1.5);
                        tracar(&mut self.dv, hex(0xf5f6f8), 1.0, 1.6);
                        if aberto {
                            lista = Some((rb, opcoes.clone(), *atual));
                        }
                    }
                    Linha::Atalho { rotulo, valor, qual, ligado } => {
                        let novo = !ligado;
                        let acao = AcaoConfig::Sistema(match qual {
                            QualAtalho::Ilha => AcaoSistema::AtalhoLigado(novo),
                            QualAtalho::Timer => AcaoSistema::AtalhoTimerLigado(novo),
                        });
                        self.chave([esq, m], rotulo, *ligado, acao);
                        // Desligado: nome e tecla apagados; a combinação continua visível e editável.
                        tx.push((F::Rot, esq + 46.0, m, if *ligado { 0xf5f6f8 } else { 0x6b7079 }, 1.0, rotulo.clone()));
                        let gravando = self.gravando == Some(*qual);
                        let texto = if gravando { t(i, "janela.aperte", &[]) } else { valor.clone() };
                        let tw = self.largura(cx, F::Mono, &texto);
                        let kw = (tw + 22.0).max(118.0);
                        let rb = [dir - kw, m - 13.0, kw, 26.0];
                        let sobre = self.alvo(rb, Alvo::Gravar(*qual));
                        let apagada = !ligado && !gravando;
                        let (fundo, borda) = if apagada { (0x191a1d, 0x1f2023) } else { (0x232427, 0x2e2f32) };
                        let borda = if gravando { (0xffffff, 0.4) } else if sobre { (0xffffff, 0.16) } else { (borda, 1.0) };
                        self.caixa_borda(rb, 8.0, (fundo, 1.0), borda);
                        // +2: a Consolas senta alta na caixa.
                        let cor = if gravando { 0x9398a1 } else if apagada { 0x5c6068 } else { 0xf5f6f8 };
                        tx.push((F::Mono, rb[0] + (kw - tw) / 2.0, m + 2.0, cor, 1.0, texto));
                    }
                    Linha::Breve(rotulo, controle) => {
                        let (nome_x, chip_x) = match controle {
                            Controle::Tecla(teclas, com_chave) => {
                                let nx = if *com_chave { esq + 46.0 } else { esq };
                                if *com_chave {
                                    self.chave_apagada([esq, m]);
                                }
                                self.tecla_fixa(cx, &mut tx, [dir, m], teclas, 0x5c6068);
                                (nx, nx + self.largura(cx, F::Rot, rotulo) + 12.0)
                            }
                            Controle::Chave => {
                                self.chave_apagada([cxl, m]);
                                (esq, cxl + 48.0)
                            }
                            Controle::Caixa => {
                                self.caixa_borda([cxl, m - 14.0, 220.0, 28.0], 8.0, (0xffffff, 0.035), (0xffffff, 0.04));
                                (esq, cxl + 232.0)
                            }
                            Controle::Botao => {
                                self.caixa([cxl, m - 13.0, 90.0, 26.0], 13.0, 0xffffff, 0.045);
                                (esq, cxl + 102.0)
                            }
                            Controle::Nada => (esq, cxl),
                        };
                        tx.push((F::Rot, nome_x, m, 0x6b7079, 1.0, rotulo.clone()));
                        let marca = t(i, "janela.em_breve", &[]);
                        let mw = self.largura(cx, F::Peq, &marca);
                        self.caixa([chip_x, m - 9.0, mw + 14.0, 18.0], 9.0, 0xffffff, 0.07);
                        tx.push((F::Peq, chip_x + 7.0, m, 0x9398a1, 1.0, marca));
                    }
                    Linha::Fixa(rotulo, tecla) => {
                        tx.push((F::Rot, esq, m, 0x9398a1, 1.0, rotulo.clone()));
                        self.tecla_fixa(cx, &mut tx, [dir, m], tecla, 0x9398a1);
                    }
                    Linha::Botoes(botoes) => {
                        let mut bx = esq;
                        for (rotulo, acao) in botoes {
                            let bw = self.largura(cx, F::Btn, rotulo) + 28.0;
                            let sobre = self.alvo([bx, ry, bw, 30.0], Alvo::Agir(acao.clone()));
                            self.caixa([bx, ry, bw, 30.0], 15.0, 0xffffff, if sobre { 0.15 } else { 0.09 });
                            tx.push((F::Btn, bx + 14.0, ry + 15.0, 0xf5f6f8, 1.0, rotulo.clone()));
                            bx += bw + 8.0;
                        }
                    }
                    Linha::Confirmar { rotulo, confirmar, acao } => {
                        let armado = self.armado.as_ref() == Some(acao);
                        let rotulo = if armado { confirmar } else { rotulo };
                        let bw = self.largura(cx, F::Btn, rotulo) + 28.0;
                        let sobre = self.alvo([esq, ry, bw, 30.0], Alvo::Confirmar(acao.clone()));
                        let (cor, forca) = if armado { (0xf97316, 0.35) } else { (0xffffff, if sobre { 0.15 } else { 0.09 }) };
                        self.caixa([esq, ry, bw, 30.0], 15.0, cor, forca);
                        tx.push((F::Btn, esq + 14.0, ry + 15.0, 0xf5f6f8, 1.0, rotulo.clone()));
                    }
                    Linha::Restaurar(rotulo) => {
                        let bw = self.largura(cx, F::Btn, rotulo) + 28.0;
                        let rb = [esq, ry, bw, 30.0];
                        let sobre = self.alvo(rb, Alvo::Agir(AcaoConfig::Sistema(AcaoSistema::RestaurarAtalhos)));
                        self.caixa(rb, 15.0, 0xffffff, if sobre { 0.15 } else { 0.09 });
                        tx.push((F::Btn, rb[0] + 14.0, ry + 15.0, 0xf5f6f8, 1.0, rotulo.clone()));
                    }
                    Linha::Sub(d) => self.espacado(cx, &mut tx, F::Subt, [esq, m + 0.5], 0x6b7079, 0.44, &d.to_uppercase()),
                    Linha::Nota(d) => tx.push((F::Dica, esq, m, 0x9398a1, 1.0, d.clone())),
                    Linha::Erro(d) => tx.push((F::Dica, esq, m, 0xff8d97, 1.0, d.clone())),
                    Linha::Tentar(rotulo) => {
                        let bw = self.largura(cx, F::Btn, rotulo) + 28.0;
                        let rb = [esq, ry, bw, 32.0];
                        let sobre = self.alvo(rb, Alvo::Tentar);
                        self.caixa(rb, 16.0, 0xffffff, if sobre { 0.15 } else { 0.09 });
                        tx.push((F::Btn, rb[0] + 14.0, ry + 16.0, 0xf5f6f8, 1.0, rotulo.clone()));
                    }
                    Linha::Secao(_) => {}
                }
                ry += rh + vao(&ls, n);
            }
            y += alto + 18.0;
        }
        // Rolagem: o conteúdo acaba em (y − 18 + 28 de padding); o máximo é o que passa da altura do painel.
        let total = (y - 18.0 + 28.0 + self.desl) - ay;
        self.desl_max = (total - vh).max(0.0);
        self.desl = self.desl.clamp(0.0, self.desl_max);
        if self.desl_max > 0.0 {
            // Polegar fino, sem trilho nem setas (x 1080..1084 no R01).
            let alto = (vh * vh / total).max(32.0);
            let ty = ay + 4.0 + (vh - 8.0 - alto) * self.desl / self.desl_max;
            self.caixa([ax + vw - 7.0, ty, 4.0, alto], 2.0, 0xffffff, 0.12);
        }
        self.dv.end(cx);
        self.pintar(cx, tx);
        cx.end_turtle();
        // Lista do seletor por cima de tudo (R27). Os alvos entram por último e ganham o clique.
        if let Some((rb, opcoes, atual)) = lista {
            let (lx, ly, lw) = (rb[0] + 1.0, rb[1] + rb[3], rb[2]);
            let mut tx: Vec<Texto> = Vec::new();
            self.dv.begin();
            self.caixa_borda([lx, ly, lw, opcoes.len() as f32 * 25.0 + 2.0], 0.0, (0x222325, 1.0), (0x5a5b5f, 1.0));
            let primeiro = self.alvos.len();
            let em_lista = self.sobre.is_some_and(|s| s >= primeiro);
            for (k, (texto, acao)) in opcoes.into_iter().enumerate() {
                let r = [lx + 1.0, ly + 1.0 + k as f32 * 25.0, lw - 2.0, 25.0];
                let sobre = self.alvo(r, Alvo::Agir(acao));
                let marcado = sobre || (!em_lista && k == atual);
                if marcado {
                    self.caixa(r, 0.0, 0xa9a9a9, 1.0);
                }
                tx.push((F::Rot, r[0] + 11.0, r[1] + 12.5, if marcado { 0x000000 } else { 0xf5f6f8 }, 1.0, texto));
            }
            self.dv.end(cx);
            self.pintar(cx, tx);
        }
        let ocupada = self.situacao.as_ref().and_then(|s| s.as_ref().ok()).is_some_and(|s| s.ajustes.atualizacao.fase != eavely_core::FaseAtualizacao::Parada);
        if ocupada && self.releitura.is_empty() && FALSO.get().is_none() {
            self.releitura = cx.start_timeout(0.5);
        }
        // Mantém o laço vivo (e o religa quando a janela volta ou o movimento é liberado).
        if self.pode_animar() {
            cx.new_next_frame();
        }
        DrawStep::done()
    }
}

/// Medição do S0: no 1º desenho, cria o arquivo de `EAVELY_CONFIG_MARCA` (quem mede cronometra de fora).
pub(crate) fn marcar_desenho() {
    static UMA: std::sync::Once = std::sync::Once::new();
    UMA.call_once(|| {
        if let Some(p) = std::env::var_os("EAVELY_CONFIG_MARCA") {
            let _ = std::fs::write(p, "");
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Toda página tem conteúdo, e nas que ainda não existem nada se clica.
    #[test]
    fn hooks_conforme_o_dono() {
        let mut a = eavely_core::Ajustes { canal: "stable".into(), ..Default::default() };
        let botao = |a: &eavely_core::Ajustes| {
            hooks_claude(a, Idioma::Pt)
                .into_iter()
                .find_map(|l| if let Linha::Confirmar { rotulo, acao, .. } = l { Some((rotulo, acao)) } else { None })
                .unwrap()
        };
        let hooks = |v| AcaoConfig::Sistema(AcaoSistema::Hooks(v));
        assert_eq!(botao(&a), ("Instalar hooks".into(), hooks(true)));
        a.hooks_dono = Some("stable".into());
        assert_eq!(botao(&a), ("Remover hooks".into(), hooks(false)));
        a.hooks_dono = Some("dev".into());
        assert_eq!(botao(&a), ("Trazer para este canal".into(), hooks(true)), "o do outro canal não se remove daqui");
        a.hooks_erro = Some("settings.json inválido".into());
        assert!(hooks_claude(&a, Idioma::Pt).iter().any(|l| matches!(l, Linha::Erro(e) if e.contains("inválido"))));
    }

    #[test]
    fn sobre_credita_o_coucou() {
        for i in [Idioma::Pt, Idioma::En] {
            let texto: String = sobre(i).iter().filter_map(|l| if let Linha::Nota(n) = l { Some(n.as_str()) } else { None }).collect();
            assert!(texto.contains("Coucou") && texto.contains("Louis Raillé") && texto.contains("github.com/Louis-CFM/coucou"));
        }
    }

    #[test]
    fn secao_de_atualizacao() {
        let mut a = eavely_core::Ajustes::default();
        let tem = |a: &eavely_core::Ajustes| atualizacoes(a, Idioma::Pt);
        // Sem consulta e sem backup: nada de "em dia", "Instalar" nem "Voltar".
        let ls = tem(&a);
        assert!(!ls.iter().any(|l| matches!(l, Linha::Confirmar { .. })));
        assert!(ls.iter().any(|l| matches!(l, Linha::Botoes(b) if b.len() == 1)));
        a.atualizacao = crate::app::atualizacao_simulada("nova");
        assert!(tem(&a).iter().any(|l| matches!(l, Linha::Botoes(b) if b.len() == 2)));
        a.atualizacao = crate::app::atualizacao_simulada("baixando");
        assert!(!tem(&a).iter().any(|l| matches!(l, Linha::Botoes(_))));
        a.atualizacao = crate::app::atualizacao_simulada("anterior");
        assert!(tem(&a).iter().any(|l| matches!(l, Linha::Confirmar { rotulo, .. } if rotulo.contains("0.1.0"))));
    }

    #[test]
    fn paginas_do_porte() {
        let s = Situacao::default();
        for p in PAGINAS {
            let ls = linhas(p.0, &s, &[], Idioma::Pt);
            assert!(ls.len() > 1, "{:?} vazia", p.0);
            if matches!(p.0, Pagina::Abas | Pagina::Chat | Pagina::Integracoes | Pagina::Mail | Pagina::Regras | Pagina::Proibidas | Pagina::Vip) {
                assert!(ls.iter().all(|l| matches!(l, Linha::Secao(_) | Linha::Sub(_) | Linha::Nota(_) | Linha::Breve(..))), "{:?} finge funcionar", p.0);
            }
        }
        // Nenhum texto sem tradução (a chave crua apareceria na tela).
        for i in [Idioma::Pt, Idioma::En] {
            for p in PAGINAS {
                let texto = format!("{:?}{}{}", linhas(p.0, &s, &[], i), t(i, p.1, &[]), t(i, p.2, &[]));
                assert!(!texto.contains("janela."), "{:?}: {texto}", p.0);
            }
        }
    }

    #[test]
    fn combo_no_formato_da_casca() {
        for (tecla, mods, quer) in [("KeyT", (true, false, true, false), "Win+Alt+T"), ("F12", (false, true, false, true), "Ctrl+Shift+F12"), ("Key1", (false, true, false, false), "Ctrl+1"), ("Space", (false, true, true, false), "Ctrl+Alt+Space")] {
            let c = combo(tecla, mods.0, mods.1, mods.2, mods.3).unwrap();
            assert_eq!(c, quer);
            assert!(eavely_shell::atalho::ler(&c).is_ok(), "{c}");
        }
        assert_eq!(combo("KeyT", false, false, false, false), None, "sem modificador");
        assert_eq!(combo("Control", false, true, false, false), None, "só modificador");
    }

    #[test]
    fn as_acoes_ja_levam_o_valor_novo_e_respeitam_os_limites() {
        let mut s = Situacao::default();
        s.ajustes.monitor = "sumiu".into();
        let m = [InfoMonitor { nome: "A".into(), primario: true, largura: 1, altura: 1 }];
        let geral = linhas(Pagina::Geral, &s, &m, Idioma::Pt);
        let (opcoes, atual) = geral.iter().find_map(|l| if let Linha::Seletor { opcoes, atual, .. } = l { Some((opcoes, *atual)) } else { None }).unwrap();
        assert_eq!((opcoes.len(), atual), (2, 0), "monitor que sumiu = automático");
        assert_eq!(opcoes[1].1, AcaoConfig::Sistema(AcaoSistema::Monitor("A".into())));
        assert_eq!(aplicar(Campo::Recolher, 9999, s.pomodoro), AcaoConfig::Sistema(AcaoSistema::RecolherEm(*RECOLHER_S.end())));
        assert!(matches!(aplicar(Campo::Foco, 9999, s.pomodoro), AcaoConfig::Pomodoro(c) if c.foco_min == 180));
        assert!(matches!(aplicar(Campo::Ciclos, 9999, s.pomodoro), AcaoConfig::Pomodoro(c) if c == c.validada()));
    }

    #[test]
    fn atalhos_tem_chave_e_restaurar() {
        let mut s = Situacao::default();
        s.ajustes.atalho = "Ctrl+1".into();
        falso_agir(&mut s, &AcaoConfig::Sistema(AcaoSistema::AtalhoLigado(true)));
        falso_agir(&mut s, &AcaoConfig::Sistema(AcaoSistema::AtalhoTimerLigado(false)));
        let ls = linhas(Pagina::Atalhos, &s, &[], Idioma::Pt);
        let chaves: Vec<(bool, &str)> = ls.iter().filter_map(|l| if let Linha::Atalho { ligado, valor, .. } = l { Some((*ligado, valor.as_str())) } else { None }).collect();
        assert_eq!((chaves[0], chaves[1].0), ((true, "Ctrl+1"), false));
        assert!(ls.iter().any(|l| matches!(l, Linha::Restaurar(_))));
        falso_agir(&mut s, &AcaoConfig::Sistema(AcaoSistema::RestaurarAtalhos));
        assert_eq!((s.ajustes.atalho.as_str(), s.ajustes.atalho_timer_ligado), ("Win+Alt+E", true));
    }

    #[test]
    fn busca_acha_pelo_rotulo_e_o_cartao_mede_o_que_tem() {
        let s = Situacao::default();
        let achados = buscar("VOLUME", &s, &[], Idioma::Pt);
        assert_eq!(achados.len(), 1);
        assert_eq!(achados[0].1, Pagina::Huds);
        assert!(buscar("   ", &s, &[], Idioma::Pt).is_empty());
        // título + chave, nota, chave: 32 + 30 + 20 + 12 + 16 + 12 + 20
        let ls = vec![Linha::Chave { rotulo: "a".into(), ligado: true, acao: AcaoConfig::Sistema(AcaoSistema::HudVolume(false)) }, Linha::Nota("x".into()), Linha::Chave { rotulo: "b".into(), ligado: false, acao: AcaoConfig::Sistema(AcaoSistema::HudBateria(true)) }];
        assert_eq!(altura_cartao(true, &ls), 142.0);
    }
}
