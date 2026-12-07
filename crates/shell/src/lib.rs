//! Casca de janela.
//! - [`geometria`]: regras puras (monitor livre, faixa, histerese, tela cheia).
//! - [`janela`]: aplica a casca num HWND que já existe (o da interface).
//! - [`vigia`]: thread com os ganchos do Windows; publica [`geometria::Plano`] por um canal.

pub mod atalho;
pub mod bandeja;
pub mod config;
pub mod cursor;
pub mod geometria;
pub mod hora;
pub mod icones;
pub mod janela;
pub mod som;
pub mod soltar;
pub mod vigia;

pub use geometria::{Monitor, Plano, Rect};
