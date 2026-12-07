// Release sem console: senão o Windows cria um conhost.exe só para a ilha (aparecia como 2º processo
// na medição, somando memória) e pisca uma janela preta no autostart.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! eavely.exe, a ilha. `eavely [--canal stable|dev] [--autostart] | --autostart-ligar | --autostart-desligar`
//! `| --limpar-instalacao` (desinstalador) `| --config [--canal stable|dev] | --hooks-ligar | --hooks-desligar | --hooks-situacao [--hooks-arquivo settings.json]`
//! Ordem: canal → instância única → log → runtime (pipe, núcleo, tarefas, mídia) → vigia da casca → interface.

use eavely_agents::hooks;
use eavely_agents::maestri::Maestri;
use eavely_common::win::{ErroTrava, esperar_processo, sid_atual, travar, travar_config};
use eavely_common::{Canal, log};
use eavely_shell::bandeja::Comando;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
use eavely::{Fonte, Opcoes, Runtime, Sistema, autostart};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Tamanho (DIP) da ilha revelada para a área de hover da vigia: a pílula compacta.
const PILULA: (i32, i32) = (288, 32);

/// No reinício da atualização, o PID do processo anterior (bandeja, vigia, pipe e trava são dele até sair).
const ESPERAR_PID: &str = "EAVELY_ESPERAR_PID";

/// Fechar a janela encerra o laço da interface e o `main` segue até o fim.
fn fechar_ilha() -> bool {
    eavely_shell::janela::ilha().is_some_and(|h| unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() })
}

fn main() {
    // Atlas de texto do Makepad em 512 (padrão maior): medido: −6 MB com a ilha aberta (92,8 → ~87 MB,
    // e o desenho igual. Risco: com muitos glifos diferentes na tela (textos longos, vários idiomas) o
    // atlas enche e o Makepad despeja e redesenha glifos (custo de CPU, possível piscar). Respeita quem já
    // definiu a variável (diagnóstico).
    if std::env::var_os("MAKEPAD_TEXT_ATLAS_SIZE").is_none() {
        // SAFETY: primeira linha do main, antes de qualquer thread (o Rust 2024 exige unsafe por isso).
        unsafe { std::env::set_var("MAKEPAD_TEXT_ATLAS_SIZE", "512") };
    }
    if let Some(pid) = std::env::var(ESPERAR_PID).ok().and_then(|v| v.parse().ok()) {
        // SAFETY: como acima, ainda sem threads. Os filhos (Configurações) não herdam a espera.
        unsafe { std::env::remove_var(ESPERAR_PID) };
        esperar_processo(pid, Duration::from_secs(10));
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opcao = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let Some(canal) = Canal::de(&opcao("--canal").or_else(|| std::env::var("EAVELY_CANAL").ok()).unwrap_or_else(|| "stable".into())) else {
        eprintln!("eavely: canal inválido (stable ou dev)");
        std::process::exit(2);
    };
    // Janela de Configurações: antes da trava da ilha, do log e do runtime (a ilha continua sendo a única dona deles).
    if args.iter().any(|a| a == "--config") {
        match travar_config(canal) {
            Ok(_trava) => eavely_ui::app::rodar_config(canal, eavely_shell::config::titulo(canal).into()),
            // Já há uma: traz para frente (ela pode ainda estar subindo) e sai.
            Err(ErroTrava::JaAberta) => {
                eavely_shell::config::trazer_existente(eavely_shell::config::titulo(canal), Duration::from_secs(3));
            }
            Err(e) => eprintln!("eavely: trava das configurações: {e:?}"),
        }
        return;
    }
    let exe = std::env::current_exe().expect("caminho do exe");
    if args.iter().any(|a| a.starts_with("--hooks-") || a.starts_with("--autostart-")) {
        // Modos de linha de comando: sem console próprio (release), escreve no do terminal que chamou.
        // No PowerShell, `| Out-Host` faz esperar o fim (app de janela não segura o prompt).
        unsafe {
            let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);
        }
    }
    // Desinstalador: tira o início com o Windows e os hooks, só se apontam para ESTA pasta.
    if args.iter().any(|a| a == "--limpar-instalacao") {
        if autostart::ligado(autostart::RUN, canal, &exe)
            && let Err(e) = autostart::desligar(autostart::RUN, canal)
        {
            eprintln!("{e}");
        }
        if let Some(arq) = hooks::arquivo_claude()
            && hooks::aponta_para(&arq, &exe.with_file_name("eavely-cli.exe"), canal)
            && let Err(e) = hooks::desinstalar(&arq)
        {
            eprintln!("eavely: {e}");
        }
        return;
    }
    if args.iter().any(|a| a == "--autostart-ligar" || a == "--autostart-desligar") {
        let r = if args.iter().any(|a| a == "--autostart-ligar") {
            autostart::ligar(autostart::RUN, canal, &exe)
        } else {
            autostart::desligar(autostart::RUN, canal)
        };
        if let Err(e) = r {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    // Mesmo código do botão de Configurações (Acao::Sistema(Hooks)), para testar antes da tela existir.
    // --hooks-arquivo troca o ~/.claude/settings.json por outro (ex.: o .claude/settings.json de uma pasta de teste).
    let hooks_cmd = ["--hooks-ligar", "--hooks-desligar", "--hooks-situacao"].into_iter().find(|f| args.iter().any(|a| a == f));
    if let Some(cmd) = hooks_cmd {
        let Some(arq) = opcao("--hooks-arquivo").map(std::path::PathBuf::from).or_else(hooks::arquivo_claude) else {
            eprintln!("eavely: perfil do Claude Code não encontrado");
            std::process::exit(1);
        };
        let r = match cmd {
            "--hooks-ligar" => hooks::instalar(&arq, &exe.with_file_name("eavely-cli.exe"), canal).map(|m| if m { "instalado" } else { "já estava" }),
            "--hooks-desligar" => hooks::desinstalar(&arq).map(|m| if m { "desinstalado" } else { "não havia" }),
            _ => hooks::dono(&arq).map(|d| d.map_or("dono: nenhum", |c| if c == Canal::Dev { "dono: dev" } else { "dono: stable" })),
        };
        match r {
            Ok(msg) => println!("{msg} ({})", arq.display()),
            Err(e) => {
                eprintln!("eavely: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let _trava = match travar(canal) {
        Ok(t) => t,
        Err(ErroTrava::JaAberta) => return, // outra ilha deste canal já roda
        Err(e) => {
            eprintln!("eavely: trava de instância: {e:?}");
            std::process::exit(1);
        }
    };
    let Some(pasta) = canal.pasta_dados() else {
        eprintln!("eavely: sem pasta de dados (APPDATA)");
        std::process::exit(1);
    };
    let _log = log::iniciar(&pasta, canal).map_err(|e| eprintln!("eavely: log: {e}")).ok();
    let Some(sid) = sid_atual() else { std::process::exit(1) };
    // Atualização: depois de trocar (ou voltar) os exes, a ilha fecha e este processo abre o novo no fim.
    let reabrir = Arc::new(AtomicBool::new(false));
    let marca = reabrir.clone();
    let atualizacao = Fonte {
        chave: eavely_update::CHAVE_PUBLICA,
        baixar: Arc::new(eavely_update::baixar),
        reiniciar: Arc::new(move || {
            marca.store(true, Ordering::Relaxed);
            let fechou = fechar_ilha();
            if !fechou {
                marca.store(false, Ordering::Relaxed);
            }
            fechou
        }),
        primeira: Duration::from_secs(30),
    };
    let sistema = Sistema {
        canal,
        cli: exe.with_file_name("eavely-cli.exe"),
        exe: exe.clone(),
        settings_claude: hooks::arquivo_claude(),
        chave_run: autostart::RUN.to_string(),
        atualizacao,
    };
    let runtime = match Runtime::iniciar(Opcoes { pasta, pipe: canal.nome_pipe(&sid), maestri: Maestri::do_ambiente(), midia: true, atalho: true, sistema }) {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("runtime não subiu: {e}");
            std::process::exit(1);
        }
    };
    let vigia = eavely_shell::vigia::Vigia::iniciar(PILULA, runtime.planos()).map_err(|e| tracing::error!("vigia: {e}")).ok().map(std::sync::Arc::new);
    if let Some(v) = vigia.clone() {
        // Ponte ilha → vigia: o retângulo da ilha aberta (DIP, da UI) vira px da tela e vai ao gancho de clique
        // fora. Lê a cada 100 ms e só manda quando muda (custo de CPU baixo; sem isso o clique fora não existe).
        std::thread::Builder::new()
            .name("eavely-ponte-ilha".into())
            .spawn(move || {
                let mut ultimo = None;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    let dip = *eavely_ui::app::RETANGULO_ILHA.lock().unwrap_or_else(|e| e.into_inner());
                    if dip != ultimo {
                        ultimo = dip;
                        let px = dip.zip(eavely_shell::janela::ilha()).and_then(|(d, h)| eavely_shell::cursor::retangulo_px(h, d));
                        v.ilha_aberta(px);
                    }
                }
            })
            .map_err(|e| tracing::error!("ponte da ilha: {e}"))
            .ok();
    }
    // shortcut: textos em PT fixo, como a interface hoje (`Config::idioma` ainda não chega nela).
    let texto = |chave| eavely_ui::t(eavely_ui::Idioma::Pt, chave, &[]);
    let dica = if canal == Canal::Dev { "Eavely (dev)" } else { "Eavely" };
    let rotulos = [texto("bandeja.abrir"), texto("bandeja.config"), texto("bandeja.sair")];
    let vigia_bandeja = vigia.clone();
    let exe_bandeja = exe.clone();
    let _bandeja = eavely_shell::bandeja::Bandeja::iniciar(dica.into(), rotulos, move |c| match c {
        Comando::Abrir => {
            if let Some(v) = &vigia_bandeja {
                v.revelar();
            }
            eavely_ui::app::pedir_abrir(false);
        }
        Comando::Configuracoes => eavely_shell::config::abrir(&exe_bandeja, canal),
        Comando::Sair => {
            fechar_ilha();
        }
    })
    .map_err(|e| tracing::error!("bandeja: {e}"))
    .ok();
    tracing::info!("ilha pronta ({})", canal.nome());
    // Thread principal: só volta quando a janela fecha.
    let c = &runtime.caixas;
    let caixas = eavely_ui::app::Caixas {
        plano: c.plano.clone(),
        midia: c.midia.clone(),
        tarefas: c.tarefas.clone(),
        ajustes: c.ajustes.clone(),
        shelf: c.shelf.clone(),
    };
    eavely_ui::app::rodar(runtime.ponte.clone(), caixas);
    tracing::info!("janela fechou: ilha encerrada");
    // "Sair" (ou qualquer outro fim da ilha): sem ela a janela de Configurações não grava nada, fecha junto.
    let configuracoes = eavely_shell::config::fechar(eavely_shell::config::titulo(canal));
    // Cair solta vigia, runtime (pipe para de aceitar; quem esperava recebe EOF = sem decisão) e trava.
    if reabrir.load(Ordering::Relaxed) {
        // A janela de Configurações sai antes; bandeja, pipe e trava são soltos já (uma versão antiga, ao
        // voltar, não espera este processo).
        if let Some(pid) = configuracoes {
            esperar_processo(pid, Duration::from_secs(5));
        }
        drop(_bandeja);
        drop(runtime);
        drop(_trava);
        let mut novo = std::process::Command::new(&exe);
        novo.args(std::env::args_os().skip(1)).env(ESPERAR_PID, std::process::id().to_string());
        if let Err(e) = novo.spawn() {
            tracing::error!("atualização: não reabriu: {e}");
        }
    }
}
