//! Log em arquivo rotativo por canal: `<pasta>\logs\eavely-<canal>.<data>.log`, um por dia, 7 dias.
//! ID por pedido: tudo dentro de [`span_pedido`] sai com `pedido{id=…}` na linha (o mesmo `id` do protocolo).

use std::path::Path;

use tracing::Subscriber;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};

use crate::Canal;

pub const DIAS_GUARDADOS: usize = 7;

/// Assinante que escreve em `<pasta>\logs`. Guarde o `WorkerGuard` até o fim: ao cair, esvazia o buffer.
pub fn assinante(pasta: &Path, canal: Canal) -> Result<(impl Subscriber + Send + Sync, WorkerGuard), String> {
    let logs = pasta.join("logs");
    // A limpeza dos dias antigos (max_log_files) lê a pasta já no build: sem ela, erro no stderr.
    std::fs::create_dir_all(&logs).map_err(|e| format!("log: não criou {}: {e}", logs.display()))?;
    let arquivo = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(format!("eavely-{}", canal.nome()))
        .filename_suffix("log")
        .max_log_files(DIAS_GUARDADOS)
        .build(&logs)
        .map_err(|e: InitError| e.to_string())?;
    let (escritor, guarda) = tracing_appender::non_blocking(arquivo);
    let s = tracing_subscriber::fmt().with_writer(escritor).with_ansi(false).with_max_level(tracing::Level::INFO).finish();
    Ok((s, guarda))
}

/// Liga o log do processo inteiro. Chamar uma vez, no início.
pub fn iniciar(pasta: &Path, canal: Canal) -> Result<WorkerGuard, String> {
    let (s, guarda) = assinante(pasta, canal)?;
    tracing::subscriber::set_global_default(s).map_err(|e| e.to_string())?;
    Ok(guarda)
}

/// Span de um pedido: do hook até a decisão, toda linha leva o `id`.
pub fn span_pedido(id: &str) -> tracing::Span {
    tracing::info_span!("pedido", id)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn arquivo_por_canal_com_id_do_pedido() {
        let pasta = std::env::temp_dir().join(format!("eavely-log-teste-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&pasta);
        let (s, guarda) = assinante(&pasta, Canal::Dev).unwrap();
        // A pasta existe antes da 1ª linha (senão a limpeza dos dias antigos reclama no stderr).
        assert!(pasta.join("logs").is_dir());
        tracing::subscriber::with_default(s, || {
            let _e = span_pedido("5f3a-17e2").entered();
            tracing::info!(decisao = "deny", "respondido");
        });
        drop(guarda); // esvazia o buffer no arquivo

        let arquivos: Vec<_> = std::fs::read_dir(pasta.join("logs")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(arquivos.len(), 1);
        let nome = arquivos[0].file_name().unwrap().to_string_lossy().to_string();
        assert!(nome.starts_with("eavely-dev.") && nome.ends_with(".log"), "{nome}");
        let texto = std::fs::read_to_string(&arquivos[0]).unwrap();
        assert!(texto.contains("pedido{id=\"5f3a-17e2\"}") && texto.contains("respondido"), "{texto}");
        let _ = std::fs::remove_dir_all(&pasta);
    }
}
