//! Runtime inteiro sem interface: um "clique" é uma `Acao` pela Ponte, como a interface fará.
//! Pipe de teste, pasta temporária, mídia desligada (depende do que toca no PC).

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use eavely::{Fonte, Opcoes, Runtime, Sistema};
use eavely_common::Canal;
use eavely_core::{FaseAtualizacao, AcaoShelf, AcaoSistema};
use eavely_common::pipe::{conectar, ler_linha};
use eavely_common::protocolo::linha_tarefa;
use eavely_common::win::sid_atual;
use eavely_core::{Acao, AcaoTarefa, Escolha};
use eavely_shell::geometria::{Monitor, Plano, Rect};
use serde_json::json;

fn esperar(o_que: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(5), "não aconteceu: {o_que}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Manda uma linha numa thread e devolve a resposta (None = fechou sem nada).
fn cliente(pipe: &str, linha: String) -> std::thread::JoinHandle<Option<String>> {
    let pipe = pipe.to_string();
    std::thread::spawn(move || {
        let mut f = conectar(&pipe)?;
        f.write_all(linha.as_bytes()).ok()?;
        ler_linha(&mut f)
    })
}

fn pedido(id: &str) -> String {
    format!(
        "{}\n",
        json!({"v":1,"id":id,"kind":"pedido","agent":"claude-code","event":"PermissionRequest","cwd":"C:\\proj","tool_name":"Bash","tool_input":{"command":"git push"},"origin":{}})
    )
}

/// Tudo descartável: settings.json numa pasta temporária, chave Run de teste. NUNCA os de verdade.
fn sistema(pasta: &std::path::Path) -> Sistema {
    Sistema {
        canal: Canal::Stable,
        cli: pasta.join("bin").join("eavely-cli.exe"),
        exe: pasta.join("bin").join("eavely.exe"),
        settings_claude: Some(pasta.join("claude").join("settings.json")),
        chave_run: format!(r"Software\EavelyTeste-runtime-{}", std::process::id()),
        // Sem chave, nada pode ir à rede.
        atualizacao: Fonte { chave: None, baixar: Arc::new(|_, _, _| panic!("sem chave não se baixa")), reiniciar: Arc::new(|| false), primeira: Duration::from_millis(50) },
    }
}

fn opcoes(pasta: &std::path::Path, pipe: &str) -> Opcoes {
    Opcoes { pasta: pasta.to_path_buf(), pipe: pipe.to_string(), maestri: None, midia: false, atalho: false, sistema: sistema(pasta) }
}

#[test]
fn runtime_de_ponta_a_ponta() {
    let pasta = std::env::temp_dir().join(format!("eavely-runtime-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let pipe = format!(r"\\.\pipe\eavely-teste-runtime-{}-{}", std::process::id(), sid_atual().unwrap());
    let rt = Runtime::iniciar(opcoes(&pasta, &pipe)).unwrap();
    let p = rt.ponte.clone();
    let acordou = Arc::new(AtomicU32::new(0));
    let a = acordou.clone();
    p.ao_mudar(move || {
        a.fetch_add(1, Ordering::Relaxed);
    });

    // 1) Pedido aparece; "Sempre" responde always e grava a regra no disco.
    let c = cliente(&pipe, pedido("p1"));
    esperar("pedido na ilha", || p.estado().pendentes.len() == 1);
    assert!(acordou.load(Ordering::Relaxed) > 0, "a interface foi acordada");
    p.acao(Acao::Decidir { id: "p1".into(), escolha: Escolha::Sempre });
    let r = c.join().unwrap().expect("resposta");
    assert!(r.contains(r#""decision":"always""#), "{r}");
    esperar("regra no disco", || std::fs::read_to_string(pasta.join("regras.json")).is_ok_and(|t| t.contains("Bash")));

    // 2) Mesmo pedido: responde sozinho, sem aparecer.
    let r = cliente(&pipe, pedido("p2")).join().unwrap().unwrap();
    assert!(r.contains(r#""decision":"always""#), "{r}");
    assert!(p.estado().pendentes.is_empty());

    // 3) Revogar: volta a perguntar; Negar volta deny.
    let regra = p.estado().regras[0].clone();
    p.acao(Acao::RevogarRegra(regra));
    esperar("regra revogada", || p.estado().regras.is_empty());
    let c = cliente(&pipe, pedido("p3"));
    esperar("pedido de novo", || p.estado().pendentes.len() == 1);

    // 4) Tela cheia 100 vezes com o pedido pendente: a interface sai e volta, o estado (no núcleo) fica.
    let m = Monitor { id: 1, r: Rect { l: 0, t: 0, r: 1920, b: 1080 }, primario: true, dpi: 96 };
    for _ in 0..100 {
        rt.planos().send(Plano::Destruida("teste")).unwrap();
        esperar("tela cheia", || p.estado().tela_cheia);
        rt.planos().send(Plano::Em(m)).unwrap();
        esperar("voltou", || !p.estado().tela_cheia);
    }
    assert_eq!(rt.caixas.plano.ler(), Some(Plano::Em(m)));
    assert_eq!(p.estado().pendentes.len(), 1, "o pedido sobreviveu à tela cheia");
    p.acao(Acao::Decidir { id: "p3".into(), escolha: Escolha::Negar });
    assert!(c.join().unwrap().unwrap().contains(r#""decision":"deny""#));

    // 5) task add pelo pipe: a caixa de tarefas relê o banco; aceitar pela ilha vira tarefa aberta.
    {
        let mut b = eavely_tasks::Banco::abrir(&pasta.join("tarefas.db")).unwrap();
        b.propor("Ler o PR", Some("teste"), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64)
            .unwrap();
    }
    assert_eq!(cliente(&pipe, linha_tarefa("t1", json!({}), "Ler o PR", false)).join().unwrap(), None);
    esperar("proposta na caixa", || rt.caixas.tarefas.ler().propostas.len() == 1);
    esperar("aviso de tarefa", || p.estado().avisos.iter().any(|a| a.texto.as_deref() == Some("Ler o PR")));
    assert_eq!(p.estado().ilha, eavely_core::Ilha::Compacta);
    p.acao(Acao::DispensarAvisos);
    let id = rt.caixas.tarefas.ler().propostas[0].id;
    p.acao(Acao::Tarefa(AcaoTarefa::Aceitar(id)));
    esperar("tarefa aberta", || rt.caixas.tarefas.ler().abertas.len() == 1);
    assert!(rt.caixas.tarefas.ler().propostas.is_empty());

    // 6) Dono dos hooks, autostart e diagnóstico (só em cópias descartáveis).
    let s = sistema(&pasta);
    let settings = s.settings_claude.clone().unwrap();
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, r#"{"model":"opus","hooks":{"Stop":[{"hooks":[{"type":"command","command":"meu.exe"}]}]}}"#).unwrap();
    esperar("ajustes iniciais", || {
        let a = rt.caixas.ajustes.ler();
        a.hooks_dono.is_none() && !a.autostart && a.atalho == "Win+Alt+E"
    });
    p.acao(Acao::Sistema(AcaoSistema::Hooks(true)));
    esperar("dono stable", || rt.caixas.ajustes.ler().hooks_dono.as_deref() == Some("stable"));
    assert!(std::fs::read_to_string(&settings).unwrap().contains("meu.exe"), "hook do usuário ficou");
    // Outro canal assume; desligar no stable não derruba o dev.
    eavely_agents::hooks::instalar(&settings, &pasta.join("dev").join("eavely-cli.exe"), Canal::Dev).unwrap();
    p.acao(Acao::Sistema(AcaoSistema::Hooks(false)));
    esperar("ajustes relidos", || rt.caixas.ajustes.ler().hooks_dono.as_deref() == Some("dev"));
    // settings.json quebrado: erro na tela, arquivo intacto.
    std::fs::write(&settings, "{quebrado").unwrap();
    p.acao(Acao::Sistema(AcaoSistema::Hooks(true)));
    esperar("erro dos hooks", || rt.caixas.ajustes.ler().hooks_erro.is_some());
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), "{quebrado");
    p.acao(Acao::Sistema(AcaoSistema::Autostart(true)));
    esperar("autostart", || rt.caixas.ajustes.ler().autostart);
    p.acao(Acao::Sistema(AcaoSistema::Autostart(false)));
    esperar("autostart desligado", || !rt.caixas.ajustes.ler().autostart);
    assert!(rt.caixas.ajustes.ler().abrir_no_hover && !rt.caixas.ajustes.ler().reduzir_movimento, "hover ligado de fábrica; reduzir movimento desligado");
    p.acao(Acao::Sistema(AcaoSistema::AbrirNoHover(true)));
    p.acao(Acao::Sistema(AcaoSistema::ReduzirMovimento(true)));
    esperar("config gravada", || std::fs::read_to_string(pasta.join("config.json")).is_ok_and(|t| t.contains("\"reduzir_movimento\": true")));
    assert!(rt.caixas.ajustes.ler().abrir_no_hover);
    assert_eq!(rt.caixas.ajustes.ler().atalho, "Win+Alt+E", "padrão");
    // Chaves do HUD: ligadas de fábrica, cada uma desliga sozinha e grava.
    assert!(rt.caixas.ajustes.ler().hud_volume && rt.caixas.ajustes.ler().hud_bateria, "HUDs ligados de fábrica");
    p.acao(Acao::Sistema(AcaoSistema::HudVolume(false)));
    esperar("hud volume desligado", || !rt.caixas.ajustes.ler().hud_volume);
    assert!(rt.caixas.ajustes.ler().hud_bateria, "a outra chave não muda");
    p.acao(Acao::Sistema(AcaoSistema::HudBateria(false)));
    esperar("hud bateria desligado", || !rt.caixas.ajustes.ler().hud_bateria);
    esperar("hud gravado", || std::fs::read_to_string(pasta.join("config.json")).is_ok_and(|t| t.contains("\"hud_volume\": false") && t.contains("\"hud_bateria\": false")));
    // Trocar o atalho (combinação rara, para não brigar com uma ilha aberta no PC): registra e grava.
    p.acao(Acao::Sistema(AcaoSistema::Atalho("Ctrl+Alt+Shift+F22".into())));
    esperar("atalho trocado", || rt.caixas.ajustes.ler().atalho == "Ctrl+Alt+Shift+F22");
    assert!(std::fs::read_to_string(pasta.join("config.json")).unwrap().contains("Ctrl+Alt+Shift+F22"));
    // Inválido: erro na tela e o anterior continua.
    p.acao(Acao::Sistema(AcaoSistema::Atalho("Win+Batata".into())));
    esperar("erro do atalho", || rt.caixas.ajustes.ler().atalho_erro.is_some());
    assert_eq!(rt.caixas.ajustes.ler().atalho, "Ctrl+Alt+Shift+F22");
    assert_eq!(rt.caixas.ajustes.ler().diagnostico, None, "só monta quando pedem");
    p.acao(Acao::Sistema(AcaoSistema::PedirDiagnostico));
    esperar("diagnóstico", || rt.caixas.ajustes.ler().diagnostico.is_some());
    let d = rt.caixas.ajustes.ler().diagnostico.unwrap();
    println!("{d}");
    let sid = sid_atual().unwrap();
    assert!(d.contains("Eavely ") && d.contains("Tarefas: 1 abertas"), "{d}");
    assert!(!d.contains(&sid), "SID não vai no diagnóstico");
    if let Ok(perfil) = std::env::var("USERPROFILE") {
        assert!(!d.contains(&perfil), "caminho do perfil vira %USERPROFILE%");
    }

    // 6b) File shelf: soltar um arquivo guarda o CAMINHO do original (sem cópia); remover só tira da lista; erro vai para a caixa.
    let orig = pasta.join("solto.txt");
    std::fs::write(&orig, "conteúdo").unwrap();
    p.acao(Acao::Shelf(AcaoShelf::Adicionar(vec![orig.clone()])));
    esperar("item na shelf", || rt.caixas.shelf.ler().itens.len() == 1);
    let item = rt.caixas.shelf.ler().itens[0].clone();
    assert_eq!(item.nome, "solto.txt");
    assert_eq!(item.caminho, orig, "o item aponta para o original");
    assert!(!item.excluido, "o original existe");
    p.acao(Acao::Shelf(AcaoShelf::Adicionar(vec![pasta.join("sumiu.txt")])));
    esperar("erro na shelf", || rt.caixas.shelf.ler().erro.is_some());
    p.acao(Acao::Shelf(AcaoShelf::Remover(item.id)));
    esperar("shelf vazia", || rt.caixas.shelf.ler().itens.is_empty());
    assert_eq!(std::fs::read_to_string(&orig).unwrap(), "conteúdo", "original intacto");

    // 7) Reinício: regra revogada continua revogada, tarefa continua lá.
    drop(rt);
    let rt = Runtime::iniciar(opcoes(&pasta, &pipe)).unwrap();
    esperar("tarefas recarregadas", || rt.caixas.tarefas.ler().abertas.len() == 1);
    assert!(rt.ponte.estado().regras.is_empty());
    esperar("config relida", || rt.caixas.ajustes.ler().abrir_no_hover && rt.caixas.ajustes.ler().reduzir_movimento);
    drop(rt);
    // SAFETY: apaga só a chave de teste.
    let _ = unsafe {
        windows::Win32::System::Registry::RegDeleteTreeW(
            windows::Win32::System::Registry::HKEY_CURRENT_USER,
            &windows::core::HSTRING::from(sistema(&pasta).chave_run.as_str()),
        )
    };
    let _ = std::fs::remove_dir_all(&pasta);
}

/// A janela de Configurações (cliente do pipe): lê, muda, grava no config.json e NUNCA decide nada.
#[test]
fn config_pelo_pipe_nao_decide_nada() {
    use eavely_agents::ajustes::{AcaoConfig, Cliente};
    use eavely_core::pomodoro::Config as Pomodoro;

    let pasta = std::env::temp_dir().join(format!("eavely-runtime-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let pipe = format!(r"\\.\pipe\eavely-teste-config-{}-{}", std::process::id(), sid_atual().unwrap());
    let rt = Runtime::iniciar(opcoes(&pasta, &pipe)).unwrap();
    let c = Cliente::em(&pipe);

    let s = c.ler().unwrap();
    assert_eq!((s.ajustes.recolher_s, s.ajustes.monitor.as_str(), s.ajustes.relogio_parada), (15, "", true));

    let sis = |a| c.agir(AcaoConfig::Sistema(a)).unwrap().ajustes;
    assert_eq!(sis(AcaoSistema::RecolherEm(999)).recolher_s, 120, "limitado");
    assert_eq!(sis(AcaoSistema::RecolherEm(0)).recolher_s, 5);
    assert!(!sis(AcaoSistema::RelogioParada(false)).relogio_parada);
    assert_eq!(sis(AcaoSistema::Monitor(r"\\.\DISPLAY9".into())).monitor, r"\\.\DISPLAY9");
    let errado = sis(AcaoSistema::AtalhoTimer("T".into()));
    assert!(errado.atalho_timer_erro.is_some(), "sem modificador: recusado");
    let p = Pomodoro { foco_min: 50, auto: true, ..Pomodoro::default() };
    assert_eq!(c.agir(AcaoConfig::Pomodoro(p)).unwrap().pomodoro, p);
    // A interface da ilha vê ao vivo, e o arquivo guarda.
    assert_eq!(rt.caixas.ajustes.ler().recolher_s, 5);
    esperar("pomodoro no estado", || rt.ponte.estado().pomodoro.cfg == p);
    let (gravado, _) = eavely_common::config::carregar(&pasta);
    assert_eq!((gravado.recolher_s, gravado.relogio_parada, gravado.pomodoro_foco_min), (5, false, 50));
    assert_eq!(gravado.atalho_timer, "Win+Alt+T", "o inválido não foi gravado");

    // Chaves dos atalhos e "Restaurar padrões" (este runtime não registra nada no Windows).
    assert!(!sis(AcaoSistema::AtalhoLigado(false)).atalho_ligado);
    let a = sis(AcaoSistema::AtalhoTimerLigado(false));
    assert_eq!((a.atalho_timer_ligado, a.atalho_timer.as_str()), (false, "Win+Alt+T"), "desligado mostra a guardada");
    assert_eq!(sis(AcaoSistema::Atalho("Ctrl+Alt+F9".into())).atalho, "Ctrl+Alt+F9", "troca desligado: guarda");
    assert_eq!(sis(AcaoSistema::AtalhoTimer("Ctrl+Alt+F8".into())).atalho_timer, "Ctrl+Alt+F8");
    assert!(sis(AcaoSistema::Atalho("F9".into())).atalho_erro.is_some(), "inválido não entra nem desligado");
    let (gravado, _) = eavely_common::config::carregar(&pasta);
    assert_eq!((gravado.atalho_ligado, gravado.atalho_timer_ligado, gravado.atalho.as_str()), (false, false, "Ctrl+Alt+F9"));
    let a = sis(AcaoSistema::RestaurarAtalhos);
    assert_eq!((a.atalho.as_str(), a.atalho_ligado, a.atalho_timer_ligado), ("Win+Alt+E", true, true));
    let (g, _) = eavely_common::config::carregar(&pasta);
    assert_eq!((g.atalho.as_str(), g.atalho_timer.as_str(), g.atalho_ligado, g.atalho_timer_ligado), ("Win+Alt+E", "Win+Alt+T", true, true));
    assert_eq!(g.recolher_s, 5, "restaurar só mexe nos atalhos");

    // Atualização: a pergunta da 1ª vez é guardada; sem chave pública, consultar só diz que não está configurada.
    let a = c.ler().unwrap().ajustes;
    assert_eq!((a.atualizacao.checar, a.atualizacao.versao.as_str()), (None, env!("CARGO_PKG_VERSION")));
    assert_eq!(sis(AcaoSistema::ChecarAtualizacoes(false)).atualizacao.checar, Some(false));
    assert_eq!(eavely_common::config::carregar(&pasta).0.checar_atualizacao, Some(false));
    let a = sis(AcaoSistema::VerificarAtualizacao).atualizacao;
    assert!(a.erro.is_some() && a.nova.is_none() && a.ultima_ms.is_none(), "sem consulta não há 'em dia'");

    // Trava: com um pedido esperando, nada que venha como `config` responde ou cria regra.
    let esperando = cliente(&pipe, pedido("p9"));
    esperar("pedido na ilha", || rt.ponte.estado().pendentes.len() == 1);
    for acao in ["decidir", "permitir", "always", "regra"] {
        let l = format!("{}\n", json!({"v":1,"id":"p9","kind":"config","op":"acao","acao":acao,"valor":true,"decision":"allow"}));
        let r = cliente(&pipe, l).join().unwrap().expect("resposta");
        assert!(r.contains(r#""ok":false"#), "{acao}: {r}");
    }
    assert_eq!(rt.ponte.estado().pendentes.len(), 1, "o pedido segue esperando o clique");
    assert!(rt.ponte.estado().regras.is_empty());
    assert!(!esperando.is_finished(), "o agente não recebeu nada");
    rt.ponte.acao(Acao::Decidir { id: "p9".into(), escolha: Escolha::Negar });
    assert!(esperando.join().unwrap().unwrap().contains(r#""decision":"deny""#));

    drop(rt);
    let _ = std::fs::remove_dir_all(&pasta);
}

/// Registro de verdade no Windows, com combinações raras: desligado fica livre; ligado fica em uso.
#[test]
fn atalho_desligado_nao_e_registrado() {
    use eavely_agents::ajustes::{AcaoConfig, Cliente};
    use eavely_shell::atalho::Atalho;

    let (a, t) = ("Ctrl+Alt+Shift+F7", "Ctrl+Alt+Shift+F6");
    let livre = |c: &str| Atalho::iniciar(c, || {}).is_ok();
    assert!(livre(a) && livre(t), "outro app usa as combinações do teste");

    let pasta = std::env::temp_dir().join(format!("eavely-runtime-atalhos-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let c = eavely_common::config::Config {
        atalho: a.into(),
        atalho_timer: t.into(),
        atalho_ligado: false,
        atalho_timer_ligado: false,
        ..Default::default()
    };
    eavely_common::config::salvar(&pasta, &c).unwrap();
    let pipe = format!(r"\\.\pipe\eavely-teste-atalhos-{}-{}", std::process::id(), sid_atual().unwrap());
    let rt = Runtime::iniciar(Opcoes { atalho: true, ..opcoes(&pasta, &pipe) }).unwrap();
    let cli = Cliente::em(&pipe);
    let sis = |x| cli.agir(AcaoConfig::Sistema(x)).unwrap().ajustes;

    cli.ler().unwrap();
    assert!(livre(a) && livre(t), "desligados no início: nada registrado");
    sis(AcaoSistema::AtalhoLigado(true));
    assert!(!livre(a) && livre(t), "só o ligado");
    sis(AcaoSistema::AtalhoTimerLigado(true));
    assert!(!livre(a) && !livre(t));
    sis(AcaoSistema::AtalhoLigado(false));
    sis(AcaoSistema::AtalhoTimerLigado(false));
    assert!(livre(a) && livre(t), "desligar solta");

    drop(rt);
    let _ = std::fs::remove_dir_all(&pasta);
}

/// Atualização de ponta a ponta com chave de TESTE e transporte de mentira: checagem sozinha, "Depois",
/// baixar + trocar + reiniciar e, no "processo novo", voltar.
#[test]
fn atualiza_reinicia_e_volta() {
    use ed25519_dalek::{Signer, SigningKey};
    use sha2::{Digest, Sha256};

    let pasta = std::env::temp_dir().join(format!("eavely-runtime-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(pasta.join("bin")).unwrap();
    let exe = pasta.join("bin").join("eavely.exe");
    std::fs::write(&exe, b"velho").unwrap();

    let chave = SigningKey::from_bytes(&[7; 32]);
    let hex: String = Sha256::digest(b"novo").iter().map(|b| format!("{b:02x}")).collect();
    let manifesto = json!({"formato":1,"canais":{"stable":{"versao":"99.0.0","notas":"n","arquivos":[
        {"nome":"eavely.exe","url":"https://teste/eavely.exe","sha256":hex,"tamanho":4}]}}})
    .to_string()
    .into_bytes();
    let assinatura = chave.sign(&manifesto).to_bytes().to_vec();
    let reinicios = Arc::new(AtomicU32::new(0));
    let fecha = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let subir = || {
        let fecha = fecha.clone();
        let (m, s, r) = (manifesto.clone(), assinatura.clone(), reinicios.clone());
        let pipe = format!(r"\\.\pipe\eavely-teste-update-{}-{}", std::process::id(), sid_atual().unwrap());
        let mut o = opcoes(&pasta, &pipe);
        o.sistema.atualizacao = Fonte {
            chave: Some(chave.verifying_key().to_bytes()),
            baixar: Arc::new(move |url, _, progresso| {
                let bytes = if url.ends_with(".sig") { s.clone() } else if url.ends_with(".json") { m.clone() } else { b"novo".to_vec() };
                progresso(bytes.len() as u64);
                Ok(bytes)
            }),
            reiniciar: Arc::new(move || {
                r.fetch_add(1, Ordering::Relaxed);
                fecha.load(Ordering::Relaxed)
            }),
            primeira: Duration::from_millis(50),
        };
        Runtime::iniciar(o).unwrap()
    };

    let rt = subir();
    let sis = |a| rt.ponte.acao(Acao::Sistema(a));
    let at = || rt.caixas.ajustes.ler().atualizacao;
    sis(AcaoSistema::ChecarAtualizacoes(true));
    esperar("checagem sozinha", || at().nova.as_deref() == Some("99.0.0"));
    assert!(at().ultima_ms.is_some() && at().erro.is_none() && at().anterior.is_none());
    sis(AcaoSistema::AdiarAtualizacao);
    esperar("adiada", || at().adiada);
    assert_eq!(std::fs::read(&exe).unwrap(), b"velho", "nada se instala sem o clique");
    sis(AcaoSistema::AtualizarAgora);
    esperar("reiniciar", || reinicios.load(Ordering::Relaxed) == 1);
    assert_eq!(std::fs::read(&exe).unwrap(), b"novo");
    assert_eq!(at().fase, FaseAtualizacao::Reiniciando);
    drop(rt);

    let rt = subir();
    esperar("backup à vista", || rt.caixas.ajustes.ler().atualizacao.anterior.as_deref() == Some(env!("CARGO_PKG_VERSION")));
    rt.ponte.acao(Acao::Sistema(AcaoSistema::VoltarVersao));
    esperar("voltou", || reinicios.load(Ordering::Relaxed) == 2);
    assert_eq!(std::fs::read(&exe).unwrap(), b"velho");
    drop(rt);

    // Trocou mas a ilha não fechou: nada de oferecer a mesma versão de novo.
    fecha.store(false, Ordering::Relaxed);
    let rt = subir();
    let at = || rt.caixas.ajustes.ler().atualizacao;
    rt.ponte.acao(Acao::Sistema(AcaoSistema::VerificarAtualizacao));
    esperar("achou de novo", || at().nova.is_some());
    rt.ponte.acao(Acao::Sistema(AcaoSistema::AtualizarAgora));
    esperar("pede para reabrir", || at().erro.is_some() && at().fase == FaseAtualizacao::Parada);
    assert!(at().nova.is_none());
    let ultima = at().ultima_ms;
    rt.ponte.acao(Acao::Sistema(AcaoSistema::VerificarAtualizacao));
    rt.ponte.acao(Acao::Sistema(AcaoSistema::AtualizarAgora));
    esperar("recusa", || at().erro.as_deref() == Some("nenhuma versão nova para instalar"));
    assert!(at().nova.is_none() && at().ultima_ms == ultima, "não consultou");
    assert_eq!(std::fs::read(pasta.join("bin").join("eavely.exe.backup")).unwrap(), b"velho");
    drop(rt);
    let _ = std::fs::remove_dir_all(&pasta);
}
