//! Serviço de agentes: servidor do pipe (protocolo v1/v1.1), regra "Sempre" e cache do
//! Maestri. Fala com o núcleo só por `Evento` (entra) e `Efeito` (sai).

pub mod ajustes;
pub mod hooks;
pub mod maestri;
pub mod regras;
pub mod servidor;
pub mod traduzir;

pub use servidor::{PedidoConfig, Prazos, Servidor};
