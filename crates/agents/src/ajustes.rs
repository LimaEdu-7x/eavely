//! Mensagem `config` do pipe: a janela de Configurações (outro processo) lê e muda os ajustes da ilha.
//! Só a ilha grava o `config.json`.
//!
//! Trava de segurança no tipo: o que sai daqui é [`AcaoConfig`], que não tem decisão de pedido, resposta de
//! pergunta nem regra "Sempre". Mensagem com nome fora da lista é recusada.

use std::io::Write;
use std::sync::atomic::{AtomicU32, Ordering};

use eavely_common::Canal;
use eavely_common::pipe::{conectar, ler_linha};
use eavely_common::protocolo::VERSAO;
use eavely_common::win::sid_atual;
use eavely_core::pomodoro::Config as Pomodoro;
use eavely_core::{AcaoSistema, Ajustes, Atualizacao, FaseAtualizacao};
use serde_json::{Value, json};

/// Tudo que a janela pode mudar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AcaoConfig {
    Sistema(AcaoSistema),
    Pomodoro(Pomodoro),
}

/// O que a ilha devolve a cada pedido: o estado depois da ação.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Situacao {
    pub ajustes: Ajustes,
    pub pomodoro: Pomodoro,
}

/// Pedido já lido da linha. `acao = None` é só leitura.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pedido {
    pub id: String,
    pub acao: Option<AcaoConfig>,
}

/// `None`: não é mensagem `config` (segue o protocolo do relay). `Some(Err(id))`: é, mas fora da lista.
pub fn de_linha(linha: &str) -> Option<Result<Pedido, String>> {
    let v: Value = serde_json::from_str(linha.trim()).ok()?;
    if v.get("kind")?.as_str()? != "config" {
        return None;
    }
    let id = v.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let acao = match (v.get("v").and_then(Value::as_u64), v.get("op").and_then(Value::as_str)) {
        (Some(VERSAO), Some("ler")) => Some(None),
        (Some(VERSAO), Some("acao")) => v.get("acao").and_then(Value::as_str).and_then(|n| acao_de(n, &v["valor"])).map(Some),
        _ => None,
    };
    Some(match acao {
        Some(acao) => Ok(Pedido { id, acao }),
        None => Err(id),
    })
}

fn acao_de(nome: &str, valor: &Value) -> Option<AcaoConfig> {
    use AcaoSistema as S;
    let ligado = || valor.as_bool();
    let texto = || valor.as_str().filter(|t| t.len() <= 200).map(str::to_string);
    let s = match nome {
        "hooks" => S::Hooks(ligado()?),
        "autostart" => S::Autostart(ligado()?),
        "diagnostico" => S::PedirDiagnostico,
        "reduzir_movimento" => S::ReduzirMovimento(ligado()?),
        "abrir_no_hover" => S::AbrirNoHover(ligado()?),
        "hud_volume" => S::HudVolume(ligado()?),
        "hud_bateria" => S::HudBateria(ligado()?),
        "relogio_parada" => S::RelogioParada(ligado()?),
        "recolher_s" => S::RecolherEm(u32::try_from(valor.as_u64()?).ok()?),
        "monitor" => S::Monitor(texto()?),
        "atalho" => S::Atalho(texto()?),
        "atalho_ligado" => S::AtalhoLigado(ligado()?),
        "atalho_timer_ligado" => S::AtalhoTimerLigado(ligado()?),
        "restaurar_atalhos" => S::RestaurarAtalhos,
        "checar_atualizacoes" => S::ChecarAtualizacoes(ligado()?),
        "verificar_atualizacao" => S::VerificarAtualizacao,
        "atualizar_agora" => S::AtualizarAgora,
        "adiar_atualizacao" => S::AdiarAtualizacao,
        "voltar_versao" => S::VoltarVersao,
        "atalho_timer" => S::AtalhoTimer(texto()?),
        "pomodoro" => return pomodoro_de(valor).map(AcaoConfig::Pomodoro),
        _ => return None,
    };
    Some(AcaoConfig::Sistema(s))
}

fn para_json(acao: &AcaoConfig) -> (&'static str, Value) {
    use AcaoSistema as S;
    match acao {
        AcaoConfig::Pomodoro(p) => ("pomodoro", pomodoro_json(p)),
        AcaoConfig::Sistema(s) => match s {
            S::Hooks(v) => ("hooks", json!(v)),
            S::Autostart(v) => ("autostart", json!(v)),
            S::PedirDiagnostico => ("diagnostico", Value::Null),
            S::ReduzirMovimento(v) => ("reduzir_movimento", json!(v)),
            S::AbrirNoHover(v) => ("abrir_no_hover", json!(v)),
            S::HudVolume(v) => ("hud_volume", json!(v)),
            S::HudBateria(v) => ("hud_bateria", json!(v)),
            S::RelogioParada(v) => ("relogio_parada", json!(v)),
            S::RecolherEm(v) => ("recolher_s", json!(v)),
            S::Monitor(v) => ("monitor", json!(v)),
            S::Atalho(v) => ("atalho", json!(v)),
            S::AtalhoLigado(v) => ("atalho_ligado", json!(v)),
            S::AtalhoTimerLigado(v) => ("atalho_timer_ligado", json!(v)),
            S::RestaurarAtalhos => ("restaurar_atalhos", Value::Null),
            S::ChecarAtualizacoes(v) => ("checar_atualizacoes", json!(v)),
            S::VerificarAtualizacao => ("verificar_atualizacao", Value::Null),
            S::AtualizarAgora => ("atualizar_agora", Value::Null),
            S::AdiarAtualizacao => ("adiar_atualizacao", Value::Null),
            S::VoltarVersao => ("voltar_versao", Value::Null),
            S::AtalhoTimer(v) => ("atalho_timer", json!(v)),
            // Só a ilha abre a janela: de propósito fora da lista que a ilha aceita.
            S::AbrirConfig => ("abrir_config", Value::Null),
        },
    }
}

fn pomodoro_json(p: &Pomodoro) -> Value {
    json!({"foco_min": p.foco_min, "pausa_min": p.pausa_min, "pausa_longa_min": p.pausa_longa_min, "ciclos": p.ciclos, "auto": p.auto})
}

fn pomodoro_de(v: &Value) -> Option<Pomodoro> {
    let n = |k: &str| v.get(k)?.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(Pomodoro {
        foco_min: n("foco_min")?,
        pausa_min: n("pausa_min")?,
        pausa_longa_min: n("pausa_longa_min")?,
        ciclos: u8::try_from(n("ciclos")?).ok()?,
        auto: v.get("auto")?.as_bool()?,
    })
}

fn atualizacao_json(a: &Atualizacao) -> Value {
    let (fase, pct) = match a.fase {
        FaseAtualizacao::Parada => ("parada", None),
        FaseAtualizacao::Verificando => ("verificando", None),
        FaseAtualizacao::Baixando(p) => ("baixando", Some(p)),
        FaseAtualizacao::Reiniciando => ("reiniciando", None),
    };
    json!({"checar": a.checar, "versao": a.versao, "nova": a.nova, "notas": a.notas, "adiada": a.adiada,
        "fase": fase, "pct": pct, "ultima_ms": a.ultima_ms, "anterior": a.anterior, "erro": a.erro})
}

fn atualizacao_de(v: &Value) -> Option<Atualizacao> {
    let texto = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let fase = match v.get("fase")?.as_str()? {
        "parada" => FaseAtualizacao::Parada,
        "verificando" => FaseAtualizacao::Verificando,
        "baixando" => FaseAtualizacao::Baixando(u8::try_from(v.get("pct")?.as_u64()?).ok()?),
        "reiniciando" => FaseAtualizacao::Reiniciando,
        _ => return None,
    };
    Some(Atualizacao {
        checar: v.get("checar").and_then(Value::as_bool),
        versao: texto("versao")?,
        nova: texto("nova"),
        notas: texto("notas")?,
        adiada: v.get("adiada")?.as_bool()?,
        fase,
        ultima_ms: v.get("ultima_ms").and_then(Value::as_u64),
        anterior: texto("anterior"),
        erro: texto("erro"),
    })
}

/// Linha de resposta. `None` = pedido recusado.
pub fn resposta(id: &str, situacao: Option<&Situacao>) -> String {
    let m = match situacao {
        None => json!({"v": VERSAO, "id": id, "ok": false}),
        Some(s) => {
            let a = &s.ajustes;
            json!({"v": VERSAO, "id": id, "ok": true, "pomodoro": pomodoro_json(&s.pomodoro), "ajustes": {
                "canal": a.canal, "atualizacao": atualizacao_json(&a.atualizacao),
                "hooks_dono": a.hooks_dono, "hooks_erro": a.hooks_erro, "autostart": a.autostart, "diagnostico": a.diagnostico,
                "reduzir_movimento": a.reduzir_movimento, "abrir_no_hover": a.abrir_no_hover,
                "hud_volume": a.hud_volume, "hud_bateria": a.hud_bateria,
                "relogio_parada": a.relogio_parada, "recolher_s": a.recolher_s, "monitor": a.monitor,
                "atalho": a.atalho, "atalho_erro": a.atalho_erro,
                "atalho_timer": a.atalho_timer, "atalho_timer_erro": a.atalho_timer_erro,
                "atalho_ligado": a.atalho_ligado, "atalho_timer_ligado": a.atalho_timer_ligado,
            }})
        }
    };
    format!("{m}\n")
}

fn ler_resposta(linha: &str, id: &str) -> Option<Situacao> {
    let v: Value = serde_json::from_str(linha.trim()).ok()?;
    if v.get("v")?.as_u64()? != VERSAO || v.get("id")?.as_str()? != id || !v.get("ok")?.as_bool()? {
        return None;
    }
    let a = v.get("ajustes")?;
    let ligado = |k: &str| a.get(k)?.as_bool();
    let texto = |k: &str| a.get(k)?.as_str().map(str::to_string);
    let talvez = |k: &str| a.get(k).and_then(Value::as_str).map(str::to_string);
    Some(Situacao {
        pomodoro: pomodoro_de(v.get("pomodoro")?)?,
        ajustes: Ajustes {
            canal: texto("canal")?,
            atualizacao: atualizacao_de(a.get("atualizacao")?)?,
            hooks_dono: talvez("hooks_dono"),
            hooks_erro: talvez("hooks_erro"),
            autostart: ligado("autostart")?,
            diagnostico: talvez("diagnostico"),
            reduzir_movimento: ligado("reduzir_movimento")?,
            abrir_no_hover: ligado("abrir_no_hover")?,
            hud_volume: ligado("hud_volume")?,
            hud_bateria: ligado("hud_bateria")?,
            relogio_parada: ligado("relogio_parada")?,
            recolher_s: u32::try_from(a.get("recolher_s")?.as_u64()?).ok()?,
            monitor: texto("monitor")?,
            atalho: texto("atalho")?,
            atalho_erro: talvez("atalho_erro"),
            atalho_ligado: ligado("atalho_ligado")?,
            atalho_timer_ligado: ligado("atalho_timer_ligado")?,
            atalho_timer: texto("atalho_timer")?,
            atalho_timer_erro: talvez("atalho_timer_erro"),
        },
    })
}

/// Cliente da janela de Configurações. Cada chamada é uma conexão; sem polling.
/// Bloqueia até a ilha responder (ela desiste em 5 s).
pub struct Cliente {
    caminho: String,
}

impl Cliente {
    pub fn do_canal(canal: Canal) -> Option<Cliente> {
        Some(Cliente { caminho: canal.nome_pipe(&sid_atual()?) })
    }

    /// Pipe com outro nome (testes).
    pub fn em(caminho: impl Into<String>) -> Cliente {
        Cliente { caminho: caminho.into() }
    }

    pub fn ler(&self) -> Result<Situacao, String> {
        self.trocar(json!({"op": "ler"}))
    }

    /// Aplica e devolve o estado novo. Falha de registro de atalho ou de hooks vem dentro dos ajustes.
    pub fn agir(&self, acao: AcaoConfig) -> Result<Situacao, String> {
        let (nome, valor) = para_json(&acao);
        self.trocar(json!({"op": "acao", "acao": nome, "valor": valor}))
    }

    fn trocar(&self, mut m: Value) -> Result<Situacao, String> {
        static N: AtomicU32 = AtomicU32::new(0);
        let id = format!("cfg-{:x}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        m["v"] = json!(VERSAO);
        m["id"] = json!(id);
        m["kind"] = json!("config");
        let mut pipe = conectar(&self.caminho).ok_or("a ilha não está aberta")?;
        pipe.write_all(format!("{m}\n").as_bytes()).map_err(|e| e.to_string())?;
        let linha = ler_linha(&mut pipe).ok_or("a ilha não respondeu")?;
        ler_resposta(&linha, &id).ok_or_else(|| "a ilha recusou o pedido".to_string())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn linha(acao: &AcaoConfig) -> String {
        let (nome, valor) = para_json(acao);
        json!({"v": 1, "id": "i", "kind": "config", "op": "acao", "acao": nome, "valor": valor}).to_string()
    }

    #[test]
    fn toda_acao_vai_e_volta() {
        use AcaoSistema as S;
        let sistema = [
            S::Hooks(true),
            S::Autostart(false),
            S::PedirDiagnostico,
            S::ReduzirMovimento(true),
            S::AbrirNoHover(false),
            S::HudVolume(true),
            S::HudBateria(false),
            S::RelogioParada(false),
            S::RecolherEm(30),
            S::Monitor(r"\\.\DISPLAY2".into()),
            S::Atalho("Ctrl+Shift+F12".into()),
            S::AtalhoTimer("Ctrl+Alt+P".into()),
            S::AtalhoLigado(false),
            S::AtalhoTimerLigado(true),
            S::RestaurarAtalhos,
            S::ChecarAtualizacoes(true),
            S::VerificarAtualizacao,
            S::AtualizarAgora,
            S::AdiarAtualizacao,
            S::VoltarVersao,
        ];
        let pomodoro = AcaoConfig::Pomodoro(Pomodoro { foco_min: 50, pausa_min: 10, pausa_longa_min: 20, ciclos: 3, auto: true });
        for a in sistema.into_iter().map(AcaoConfig::Sistema).chain([pomodoro]) {
            assert_eq!(de_linha(&linha(&a)), Some(Ok(Pedido { id: "i".into(), acao: Some(a) })));
        }
    }

    #[test]
    fn nada_de_decisao_nem_regra_por_aqui() {
        for nome in ["decidir", "permitir", "allow", "always", "responder", "regra", "revogar_regra", "abrir_config"] {
            let l = json!({"v": 1, "id": "p1", "kind": "config", "op": "acao", "acao": nome, "valor": true, "decision": "allow"}).to_string();
            assert_eq!(de_linha(&l), Some(Err("p1".into())), "{nome}");
        }
        assert_eq!(de_linha(r#"{"v":2,"id":"x","kind":"config","op":"ler"}"#), Some(Err("x".into())), "versão desconhecida");
        assert_eq!(de_linha(r#"{"v":1,"id":"x","kind":"pedido"}"#), None, "o relay segue o caminho dele");
        let abrir = AcaoConfig::Sistema(AcaoSistema::AbrirConfig);
        assert_eq!(de_linha(&linha(&abrir)), Some(Err("i".into())));
    }

    #[test]
    fn situacao_vai_e_volta() {
        let s = Situacao {
            ajustes: Ajustes {
                canal: "dev".into(),
                atualizacao: Atualizacao {
                    checar: Some(true),
                    versao: "0.1.0".into(),
                    nova: Some("0.2.0".into()),
                    notas: "linha 1\nlinha 2".into(),
                    adiada: true,
                    fase: FaseAtualizacao::Baixando(42),
                    ultima_ms: Some(1),
                    anterior: Some("0.0.9".into()),
                    erro: Some("sem rede".into()),
                },
                hooks_dono: Some("dev".into()),
                autostart: true,
                reduzir_movimento: true,
                abrir_no_hover: true,
                hud_volume: false,
                hud_bateria: false,
                relogio_parada: false,
                recolher_s: 45,
                monitor: r"\\.\DISPLAY2".into(),
                atalho: "Win+Alt+E".into(),
                atalho_erro: Some("em uso".into()),
                atalho_timer: "Win+Alt+T".into(),
                atalho_ligado: false,
                atalho_timer_ligado: false,
                ..Ajustes::default()
            },
            pomodoro: Pomodoro { foco_min: 50, ..Pomodoro::default() },
        };
        assert_eq!(ler_resposta(&resposta("i", Some(&s)), "i"), Some(s.clone()));
        assert_eq!(ler_resposta(&resposta("i", Some(&s)), "outro"), None);
        assert_eq!(ler_resposta(&resposta("i", None), "i"), None);
    }

    #[test]
    fn sem_ilha_o_cliente_avisa() {
        let c = Cliente::em(r"\\.\pipe\eavely-teste-config-ninguem");
        assert_eq!(c.ler(), Err("a ilha não está aberta".into()));
    }
}
