//! Config em `<pasta>\config.json` com `schema_version`.
//! - Migração só para frente, um passo por versão, com cópia de segurança antes (`config.json.v<N>.bak`).
//! - Arquivo quebrado: vira `config.json.quebrado` (não se perde) e o app segue com o padrão.
//! - Versão mais nova que a do app (voltou de versão): usa o padrão em memória e NÃO mexe no arquivo.
//! - Gravação atômica: escreve `config.json.tmp` e renomeia.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Versão atual do esquema.
pub const SCHEMA: u64 = 1;

/// Uma migração leva o JSON da versão `n` para `n + 1`. `MIGRACOES[i]` sai da versão `i + 1`.
pub type Migracao = fn(&mut Value);
pub const MIGRACOES: &[Migracao] = &[];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub schema_version: u64,
    /// `pt` ou `en`.
    pub idioma: String,
    /// Acessibilidade: troca animações por transições curtas. Desligado de fábrica.
    pub reduzir_movimento: bool,
    /// Abrir a ilha ao passar o mouse (Coucou: Configurações → Geral). Ligado de fábrica.
    pub abrir_no_hover: bool,
    /// HUD de volume e de bateria (um aviso na compacta, ~1,5 s). Cada um tem a sua chave; ligados de fábrica.
    pub hud_volume: bool,
    pub hud_bateria: bool,
    /// Relógio (hora e data) na ilha parada. Ligado de fábrica.
    pub relogio_parada: bool,
    /// Segundos até a ilha aberta recolher depois de o mouse sair (5 a 120; Coucou: "Auto-close").
    pub recolher_s: u32,
    /// Monitor fixo da ilha (`\\.\DISPLAYn`). Vazio = automático (o primeiro sem app maximizado).
    pub monitor: String,
    /// Atalho global de acessibilidade (traz a ilha com o foco do teclado). Ver `eavely_shell::atalho`.
    pub atalho: String,
    /// Chave de cada atalho (Configurações → Atalhos): desligado não é registrado no Windows. Ligados de fábrica.
    pub atalho_ligado: bool,
    pub atalho_timer_ligado: bool,
    /// Checar atualizações a cada 6 h. `None` = a pergunta da 1ª vez ainda não foi respondida (não consulta).
    pub checar_atualizacao: Option<bool>,
    /// Pomodoro (Ajustes): durações em minutos, focos até a pausa longa e avanço automático.
    pub pomodoro_foco_min: u32,
    pub pomodoro_pausa_min: u32,
    pub pomodoro_pausa_longa_min: u32,
    pub pomodoro_ciclos: u8,
    pub pomodoro_auto: bool,
    /// Atalho global do timer (começar/pausar). Padrão Win+Alt+T; em conflito, só registra no log.
    pub atalho_timer: String,
    /// "Tempo focado hoje" (ms) e o dia local (yyyymmdd) a que se refere: sobrevive a fechar e abrir.
    /// O núcleo zera se o dia salvo não for hoje.
    pub pomodoro_foco_hoje_ms: u64,
    pub pomodoro_dia: u32,
}

// Campos novos com padrão não mudam o SCHEMA: arquivo antigo sem eles carrega com o padrão (serde(default)).
impl Default for Config {
    fn default() -> Self {
        Config {
            schema_version: SCHEMA,
            idioma: "pt".into(),
            reduzir_movimento: false,
            abrir_no_hover: true,
            hud_volume: true,
            hud_bateria: true,
            relogio_parada: true,
            recolher_s: 15,
            monitor: String::new(),
            atalho: "Win+Alt+E".into(),
            atalho_ligado: true,
            atalho_timer_ligado: true,
            checar_atualizacao: None,
            pomodoro_foco_min: 25,
            pomodoro_pausa_min: 5,
            pomodoro_pausa_longa_min: 15,
            pomodoro_ciclos: 4,
            pomodoro_auto: false,
            atalho_timer: "Win+Alt+T".into(),
            pomodoro_foco_hoje_ms: 0,
            pomodoro_dia: 0,
        }
    }
}

/// Como a config foi carregada (vai para o log).
#[derive(Debug, PartialEq, Eq)]
pub enum Origem {
    Arquivo,
    NaoExistia,
    Migrada { de: u64 },
    Quebrada,
    VersaoNova { versao: u64 },
}

pub fn caminho(pasta: &Path) -> PathBuf {
    pasta.join("config.json")
}

pub fn carregar(pasta: &Path) -> (Config, Origem) {
    carregar_com(pasta, SCHEMA, MIGRACOES)
}

/// `carregar` com esquema e migrações explícitos (os testes usam uma v2 de mentira).
pub fn carregar_com(pasta: &Path, atual: u64, migracoes: &[Migracao]) -> (Config, Origem) {
    let arq = caminho(pasta);
    let Ok(texto) = fs::read_to_string(&arq) else { return (padrao(atual), Origem::NaoExistia) };
    let Some(mut v) = serde_json::from_str::<Value>(&texto).ok().filter(Value::is_object) else {
        return quebrada(&arq, atual);
    };
    let versao = v.get("schema_version").and_then(Value::as_u64).unwrap_or(1);
    if versao == 0 {
        return quebrada(&arq, atual);
    }
    if versao > atual {
        return (padrao(atual), Origem::VersaoNova { versao });
    }
    let origem = if versao < atual {
        if fs::copy(&arq, pasta.join(format!("config.json.v{versao}.bak"))).is_err() {
            // Sem cópia de segurança não se migra: segue com o padrão e deixa o arquivo como está.
            return (padrao(atual), Origem::Quebrada);
        }
        for m in &migracoes[(versao - 1) as usize..(atual - 1) as usize] {
            m(&mut v);
        }
        v["schema_version"] = atual.into();
        Origem::Migrada { de: versao }
    } else {
        Origem::Arquivo
    };
    match serde_json::from_value::<Config>(v) {
        Ok(c) => {
            if matches!(origem, Origem::Migrada { .. }) {
                let _ = salvar(pasta, &c);
            }
            (c, origem)
        }
        Err(_) => quebrada(&arq, atual),
    }
}

fn padrao(atual: u64) -> Config {
    Config { schema_version: atual, ..Config::default() }
}

fn quebrada(arq: &Path, atual: u64) -> (Config, Origem) {
    let _ = fs::rename(arq, arq.with_extension("json.quebrado"));
    (padrao(atual), Origem::Quebrada)
}

pub fn salvar(pasta: &Path, c: &Config) -> std::io::Result<()> {
    fs::create_dir_all(pasta)?;
    let tmp = pasta.join("config.json.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    fs::rename(tmp, caminho(pasta))
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);
    impl Pasta {
        fn nova(nome: &str) -> Pasta {
            let p = std::env::temp_dir().join(format!("eavely-config-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
        fn escrever(&self, texto: &str) {
            fs::write(caminho(&self.0), texto).unwrap();
        }
    }
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// v1 tinha `lingua`; a v2 de mentira renomeia para `idioma`.
    fn v1_para_v2(v: &mut Value) {
        if let Some(l) = v.as_object_mut().and_then(|o| o.remove("lingua")) {
            v["idioma"] = l;
        }
    }

    #[test]
    fn sem_arquivo_usa_padrao() {
        let p = Pasta::nova("sem");
        assert_eq!(carregar(&p.0), (Config::default(), Origem::NaoExistia));
    }

    #[test]
    fn salva_e_le_de_volta() {
        let p = Pasta::nova("ida-volta");
        let c = Config { idioma: "en".into(), ..Config::default() };
        salvar(&p.0, &c).unwrap();
        assert_eq!(carregar(&p.0), (c, Origem::Arquivo));
    }

    #[test]
    fn pomodoro_e_atalho_do_timer_persistem() {
        let p = Pasta::nova("pomodoro");
        let c = Config {
            pomodoro_foco_min: 50,
            pomodoro_auto: true,
            atalho_timer: "Ctrl+Alt+T".into(),
            pomodoro_foco_hoje_ms: 3_000_000,
            pomodoro_dia: 20261130,
            ..Config::default()
        };
        salvar(&p.0, &c).unwrap();
        assert_eq!(carregar(&p.0).0, c);
        // Arquivo antigo, sem os campos novos: carrega com o padrão.
        p.escrever(r#"{"schema_version":1,"idioma":"en"}"#);
        let (antigo, _) = carregar(&p.0);
        assert_eq!((antigo.pomodoro_foco_min, antigo.pomodoro_ciclos, antigo.atalho_timer.as_str()), (25, 4, "Win+Alt+T"));
        assert!(antigo.atalho_ligado && antigo.atalho_timer_ligado, "config antiga: atalhos ligados");
    }

    #[test]
    fn migra_v1_para_v2_com_copia() {
        let p = Pasta::nova("migra");
        let v1 = r#"{"schema_version":1,"lingua":"en"}"#;
        p.escrever(v1);
        let (c, o) = carregar_com(&p.0, 2, &[v1_para_v2]);
        assert_eq!(o, Origem::Migrada { de: 1 });
        assert_eq!((c.schema_version, c.idioma.as_str()), (2, "en"));
        assert_eq!(fs::read_to_string(p.0.join("config.json.v1.bak")).unwrap(), v1, "cópia antes");
        // Gravou já migrado: a próxima leitura não migra de novo.
        assert_eq!(carregar_com(&p.0, 2, &[v1_para_v2]).1, Origem::Arquivo);
    }

    #[test]
    fn arquivo_quebrado_volta_ao_padrao_e_guarda_o_quebrado() {
        for (i, lixo) in ["{nao é json", "[1,2]", r#"{"idioma": 5}"#, r#"{"schema_version":0}"#].iter().enumerate() {
            let p = Pasta::nova(&format!("quebrado{i}"));
            p.escrever(lixo);
            assert_eq!(carregar(&p.0), (Config::default(), Origem::Quebrada), "{lixo}");
            assert_eq!(fs::read_to_string(p.0.join("config.json.quebrado")).unwrap(), *lixo);
            assert!(!caminho(&p.0).exists());
        }
    }

    #[test]
    fn versao_nova_nao_mexe_no_arquivo() {
        let p = Pasta::nova("nova");
        let v9 = r#"{"schema_version":9,"idioma":"en"}"#;
        p.escrever(v9);
        assert_eq!(carregar(&p.0), (Config::default(), Origem::VersaoNova { versao: 9 }));
        assert_eq!(fs::read_to_string(caminho(&p.0)).unwrap(), v9);
    }

    #[test]
    fn campo_faltando_usa_padrao_do_campo() {
        let p = Pasta::nova("faltando");
        p.escrever(r#"{"schema_version":1}"#);
        assert_eq!(carregar(&p.0), (Config::default(), Origem::Arquivo));
    }
}
