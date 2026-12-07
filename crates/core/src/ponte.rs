//! Ponte runtime ↔ interface.
//! - O runtime publica; a interface lê o último valor e é acordada por `ao_mudar` (o SignalToUI dela).
//! - A interface manda `Acao` sem bloquear e sem relógio: o instante é do núcleo (o runtime chama `passo`).
//! - [`Caixa`] é genérica: o runtime usa uma para o `Estado` e outras para o plano da casca, a mídia e as
//!   tarefas (tipos de crates que o núcleo não conhece).

use std::sync::{Arc, Mutex};

use crate::{Acao, Estado, Instante};

type Acordar = Box<dyn Fn() + Send + Sync>;

/// Último valor publicado + quem acordar quando muda.
pub struct Caixa<T> {
    valor: Mutex<T>,
    acordar: Mutex<Option<Acordar>>,
}

impl<T: Clone> Caixa<T> {
    pub fn nova(v: T) -> Caixa<T> {
        Caixa { valor: Mutex::new(v), acordar: Mutex::new(None) }
    }

    pub fn ler(&self) -> T {
        self.valor.lock().unwrap().clone()
    }

    /// Troca o valor e acorda a interface (fora da trava do valor).
    pub fn publicar(&self, v: T) {
        *self.valor.lock().unwrap() = v;
        if let Some(f) = self.acordar.lock().unwrap().as_ref() {
            f();
        }
    }

    /// Registra quem acordar (substitui o anterior). Acorda já uma vez: quem registra depois de o runtime ter
    /// publicado (a interface na partida) lê o valor atual, em vez de esperar o próximo clique.
    /// Chamado de qualquer thread do runtime: não pode bloquear.
    pub fn ao_mudar(&self, f: impl Fn() + Send + Sync + 'static) {
        f();
        *self.acordar.lock().unwrap() = Some(Box::new(f));
    }
}

/// O que a interface recebe para o núcleo.
pub struct Ponte {
    pub estado: Caixa<Arc<Estado>>,
    acoes: Box<dyn Fn(Acao) + Send + Sync>,
    /// Zero do relógio do núcleo: runtime e interface comparam prazos no MESMO relógio.
    inicio: std::time::Instant,
}

impl Ponte {
    /// `acoes` entrega a ação ao runtime (ex.: `send` de um canal sem limite). Não pode bloquear.
    pub fn nova(acoes: impl Fn(Acao) + Send + Sync + 'static) -> Ponte {
        Ponte { estado: Caixa::nova(Arc::default()), acoes: Box::new(acoes), inicio: std::time::Instant::now() }
    }

    /// Agora no relógio do núcleo (ms desde a criação da ponte). Use para tudo que compara com o `Estado`
    /// (`pomodoro.restante`, prazo do pedido).
    pub fn agora(&self) -> Instante {
        self.inicio.elapsed().as_millis() as Instante
    }

    pub fn estado(&self) -> Arc<Estado> {
        self.estado.ler()
    }

    pub fn acao(&self, a: Acao) {
        (self.acoes)(a);
    }

    pub fn ao_mudar(&self, f: impl Fn() + Send + Sync + 'static) {
        self.estado.ao_mudar(f);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;

    /// Mídia publicada antes da interface: ao registrar, a interface já acorda para ler o valor atual.
    #[test]
    fn ao_registrar_acorda_com_o_valor_ja_publicado() {
        let c = Caixa::nova(0u8);
        c.publicar(7);
        let acordou = Arc::new(AtomicU32::new(0));
        let a = acordou.clone();
        c.ao_mudar(move || {
            a.fetch_add(1, Ordering::SeqCst);
        });
        assert_eq!(acordou.load(Ordering::SeqCst), 1, "acorda ao registrar");
        assert_eq!(c.ler(), 7);
        c.publicar(8);
        assert_eq!(acordou.load(Ordering::SeqCst), 2, "e depois de cada publicação");
    }

    #[test]
    fn publica_acorda_e_acao_chega() {
        let (tx, rx) = mpsc::channel();
        let p = Ponte::nova(move |a| {
            let _ = tx.send(a);
        });
        assert_eq!(p.estado().versao, 0);
        let acordou = Arc::new(AtomicU32::new(0));
        let a = acordou.clone();
        p.ao_mudar(move || {
            a.fetch_add(1, Ordering::Relaxed);
        });
        // Registrar já acorda uma vez (lê o valor atual); a publicação acorda de novo.
        assert_eq!(acordou.load(Ordering::Relaxed), 1);
        p.estado.publicar(Arc::new(Estado { versao: 7, ..Default::default() }));
        assert_eq!((p.estado().versao, acordou.load(Ordering::Relaxed)), (7, 2));
        p.acao(Acao::AbrirIlha);
        assert_eq!(rx.recv().unwrap(), Acao::AbrirIlha);
        // Relógio único: anda, e começa perto de zero.
        let a = p.agora();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(p.agora() >= a + 20 && a < 1_000);
    }
}
