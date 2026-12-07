//! Canal Dev/estável e tudo que muda por canal: pasta de dados, pipe e trava de instância.
//! Os dois canais instalados juntos não se enxergam ("Dev e estável").

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Canal {
    Stable,
    Dev,
}

impl Canal {
    /// `stable` ou `dev`. Qualquer outra coisa é inválida (o cliente cai em sem decisão).
    pub fn de(s: &str) -> Option<Canal> {
        match s {
            "stable" => Some(Canal::Stable),
            "dev" => Some(Canal::Dev),
            _ => None,
        }
    }

    pub fn nome(self) -> &'static str {
        match self {
            Canal::Stable => "stable",
            Canal::Dev => "dev",
        }
    }

    /// Nome da pasta em `%APPDATA%`: `Eavely` ou `EavelyDev`.
    pub fn pasta(self) -> &'static str {
        match self {
            Canal::Stable => "Eavely",
            Canal::Dev => "EavelyDev",
        }
    }

    /// `<base>\Eavely[Dev]`.
    pub fn pasta_dados_em(self, base: &Path) -> PathBuf {
        base.join(self.pasta())
    }

    /// `%APPDATA%\Eavely[Dev]`. `None` se `APPDATA` não existir.
    pub fn pasta_dados(self) -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|b| self.pasta_dados_em(Path::new(&b)))
    }

    /// `\\.\pipe\eavely-<canal>-<SID>`.
    /// `\\.\pipe\eavely-<canal>-<SID>`. Com `EAVELY_PIPE_TESTE=<marca>` (só letras, números e hífen), vira
    /// `eavely-teste-<marca>-<canal>-<SID>`: os testes de ponta a ponta não brigam com uma ilha de verdade aberta.
    /// Não abre brecha: o cliente só confia numa ilha do mesmo usuário e da mesma pasta (pipe.rs).
    pub fn nome_pipe(self, sid: &str) -> String {
        match std::env::var("EAVELY_PIPE_TESTE").ok().filter(|m| !m.is_empty() && m.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
            Some(marca) => format!(r"\\.\pipe\eavely-teste-{marca}-{}-{sid}", self.nome()),
            None => format!(r"\\.\pipe\eavely-{}-{sid}", self.nome()),
        }
    }

    /// Mutex da instância única: `Local\eavely-<canal>-<SID>` (sessão atual, um por canal).
    pub fn nome_trava(self, sid: &str) -> String {
        format!(r"Local\eavely-{}-{sid}", self.nome())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nomes_por_canal() {
        let sid = "S-1-5-21-1";
        assert_eq!(Canal::Stable.nome_pipe(sid), r"\\.\pipe\eavely-stable-S-1-5-21-1");
        assert_eq!(Canal::Dev.nome_pipe(sid), r"\\.\pipe\eavely-dev-S-1-5-21-1");
        assert_eq!(Canal::Dev.nome_trava(sid), r"Local\eavely-dev-S-1-5-21-1");
        assert_ne!(Canal::Stable.nome_trava(sid), Canal::Dev.nome_trava(sid));
        let base = Path::new(r"C:\dados\Roaming");
        assert_eq!(Canal::Stable.pasta_dados_em(base), base.join("Eavely"));
        assert_eq!(Canal::Dev.pasta_dados_em(base), base.join("EavelyDev"));

        // Marca de teste: pipe próprio, canais seguem separados; marca inválida é ignorada.
        // SAFETY: nenhum outro teste deste processo define essa variável; os que leem o nome aceitam qualquer um.
        unsafe { std::env::set_var("EAVELY_PIPE_TESTE", "hook-42") };
        assert_eq!(Canal::Dev.nome_pipe(sid), r"\\.\pipe\eavely-teste-hook-42-dev-S-1-5-21-1");
        assert_ne!(Canal::Dev.nome_pipe(sid), Canal::Stable.nome_pipe(sid));
        unsafe { std::env::set_var("EAVELY_PIPE_TESTE", r"..\x") };
        assert_eq!(Canal::Dev.nome_pipe(sid), r"\\.\pipe\eavely-dev-S-1-5-21-1");
        unsafe { std::env::remove_var("EAVELY_PIPE_TESTE") };
    }

    #[test]
    fn canal_invalido() {
        assert_eq!(Canal::de("dev"), Some(Canal::Dev));
        assert_eq!(Canal::de("Stable"), None);
        assert_eq!(Canal::de(""), None);
    }
}
