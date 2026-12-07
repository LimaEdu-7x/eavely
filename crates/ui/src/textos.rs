//! Textos da interface em PT/EN (`crates/ui/i18n/*.txt`), mesmo formato e mesma reserva em EN do
//! `eavely_common::i18n`. Arquivo separado porque estes textos são da interface.

pub use eavely_common::i18n::Idioma;
use std::collections::HashMap;
use std::sync::OnceLock;

const PT: &str = include_str!("../i18n/pt.txt");
const EN: &str = include_str!("../i18n/en.txt");

fn tabela(idioma: Idioma) -> &'static HashMap<&'static str, &'static str> {
    static T: [OnceLock<HashMap<&str, &str>>; 2] = [OnceLock::new(), OnceLock::new()];
    let (i, fonte) = match idioma {
        Idioma::Pt => (0, PT),
        Idioma::En => (1, EN),
    };
    T[i].get_or_init(|| {
        fonte
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim(), v.trim())))
            .collect()
    })
}

/// Texto da `chave`, com `{nome}` trocado. Falta no idioma → EN; falta em EN → a própria chave.
pub fn t(idioma: Idioma, chave: &str, args: &[(&str, &str)]) -> String {
    let base = tabela(idioma).get(chave).or_else(|| tabela(Idioma::En).get(chave)).copied().unwrap_or(chave);
    args.iter().fold(base.to_string(), |s, (k, v)| s.replace(&format!("{{{k}}}"), v))
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn todo_idioma_tem_todas_as_chaves() {
        let pt: BTreeSet<_> = tabela(Idioma::Pt).keys().collect();
        let en: BTreeSet<_> = tabela(Idioma::En).keys().collect();
        assert_eq!(pt.difference(&en).collect::<Vec<_>>(), Vec::<&&&str>::new(), "faltam em en.txt");
        assert_eq!(en.difference(&pt).collect::<Vec<_>>(), Vec::<&&&str>::new(), "faltam em pt.txt");
    }

    #[test]
    fn mesmos_argumentos_nos_dois_idiomas() {
        let args = |s: &str| s.split('{').skip(1).filter_map(|p| p.split_once('}').map(|(a, _)| a.to_string())).collect::<BTreeSet<_>>();
        for (k, v) in tabela(Idioma::Pt) {
            assert_eq!(args(v), args(tabela(Idioma::En)[k]), "argumentos diferentes em {k}");
        }
    }

    #[test]
    fn textos_do_coucou() {
        assert_eq!(t(Idioma::Pt, "aprovacao.precisa", &[]), "precisa de permissão");
        assert_eq!(t(Idioma::En, "aprovacao.permitir", &[]), "Allow");
        assert_eq!(t(Idioma::Pt, "a11y.musica", &[("texto", "x")]), "Tocando: x");
        assert_eq!(t(Idioma::Pt, "nao.existe", &[]), "nao.existe");
    }

    /// "Grep sem string fixa no código": a interface não escreve texto visível por conta própria.
    /// Todo `draw_abs` recebe texto vindo de `t()`, da hora ou do Estado.
    #[test]
    fn app_sem_texto_fixo_na_tela() {
        let src = include_str!("app.rs");
        for (n, l) in src.lines().enumerate() {
            if l.contains("draw_abs(") {
                assert!(!l.contains("draw_abs(cx, dvec2") || !l.contains(", \""), "texto fixo em app.rs:{}: {l}", n + 1);
            }
        }
    }
}
