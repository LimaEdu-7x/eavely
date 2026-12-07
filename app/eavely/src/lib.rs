//! A ilha: runtime (núcleo + serviços) e autostart. O binário (main.rs) liga isto à casca e à interface.

pub mod autostart;
pub mod runtime;

pub use runtime::{Caixas, Opcoes, Runtime, Fonte, Sistema};
