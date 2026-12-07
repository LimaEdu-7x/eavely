//! Textos PT/EN embutidos (`i18n/*.txt`, `chave = texto`), com reserva em EN.
//! Fluent só entra se aparecer plural ou gênero.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idioma {
    Pt,
    En,
}

const PT: &str = include_str!("../i18n/pt.txt");
const EN: &str = include_str!("../i18n/en.txt");

fn tabela(idioma: Idioma) -> &'static HashMap<&'static str, &'static str> {
    static T: [OnceLock<HashMap<&str, &str>>; 2] = [OnceLock::new(), OnceLock::new()];
    let (i, fonte) = match idioma {
        Idioma::Pt => (0, PT),
        Idioma::En => (1, EN),
    };
    T[i].get_or_init(|| ler(fonte))
}

fn ler(fonte: &str) -> HashMap<&str, &str> {
    fonte
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim(), v.trim())))
        .collect()
}

/// Texto da `chave` no idioma, com `{nome}` trocado pelos argumentos. Falta no idioma → EN;
/// falta em EN → a própria chave (aparece na tela em vez de sumir).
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
    fn argumentos_e_reserva() {
        assert_eq!(t(Idioma::Pt, "pedido.titulo", &[("agente", "Claude"), ("ferramenta", "Bash")]), "Claude quer usar Bash");
        assert_eq!(t(Idioma::En, "pedido.permitir", &[]), "Allow");
        assert_eq!(t(Idioma::Pt, "nao.existe", &[]), "nao.existe");
    }

    #[test]
    fn falta_no_pt_cai_no_en() {
        // Só o mecanismo: a tabela real é completa (teste acima).
        let pt = ler("a = A");
        let en = ler("a = A\nb = B");
        assert_eq!(pt.get("b").or_else(|| en.get("b")), Some(&"B"));
    }
}
