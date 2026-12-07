//! File shelf: guarda CAMINHOS de arquivos e pastas (sem cópia, sem limite de tamanho). O original nunca é
//! tocado: quem sai daqui é só um atalho para ele.
//! - Registro em `<raiz>\shelf.json` (escrita atômica): caminho, pasta ou arquivo, id, instante e a identidade
//!   NTFS (volume + índice).
//! - Mover ou renomear o original: ao abrir o shelf ou ao usar o item, o caminho é achado pela identidade e
//!   atualizado. Sem polling.
//! - Não achou (apagado ou em outro volume): o item fica marcado `excluido` (não some), e a UI avisa.
//! - Vence em [`VALIDADE_MS`]: sai da lista (o original fica onde estiver).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

mod nt;
pub use nt::IdArquivo;

pub const MAX_ITENS: usize = 30;
pub const VALIDADE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const REGISTRO: &str = "shelf.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub id: u64,
    /// Só o nome (texto puro).
    pub nome: String,
    /// Tamanho do original agora (0 para pasta ou se excluído).
    pub tamanho: u64,
    pub pasta: bool,
    /// Onde o original está agora (atualizado se foi movido ou renomeado).
    pub caminho: PathBuf,
    pub criado_ms: i64,
    pub expira_ms: i64,
    /// O original não foi achado (apagado, ou foi para outro volume).
    pub excluido: bool,
}

/// O que a interface lê: itens do mais novo ao mais antigo e o último erro.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prateleira {
    pub itens: Vec<Item>,
    pub erro: Option<String>,
    /// Ícone real do arquivo/pasta (RGBA, 32 x 32), por `Item::id`. Vazio = sem ícone (a UI desenha o genérico).
    pub icones: std::collections::HashMap<u64, Icone>,
}

/// Imagem pequena de ícone: RGBA, `w * h * 4` bytes, de cima para baixo.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icone {
    pub w: u32,
    pub h: u32,
    pub rgba: Arc<[u8]>,
}

/// Registro persistido de um item.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Registro {
    id: u64,
    caminho: PathBuf,
    pasta: bool,
    criado_ms: i64,
    volume: Option<u32>,
    indice: Option<u64>,
}

#[derive(Clone)]
pub struct Shelf {
    raiz: PathBuf,
    /// Uma escrita por vez (registro e identidades andam juntos).
    trava: Arc<Mutex<()>>,
}

impl Shelf {
    pub fn nova(raiz: impl Into<PathBuf>) -> Shelf {
        Shelf { raiz: raiz.into(), trava: Arc::default() }
    }

    /// Itens do mais novo ao mais antigo. Resolve os caminhos movidos e marca os que sumiram.
    pub fn listar(&self) -> Vec<Item> {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut regs = self.carregar();
        let mut mudou = false;
        for r in regs.iter_mut() {
            if !r.caminho.exists()
                && let Some(novo) = self.achar(r)
            {
                r.caminho = novo;
                mudou = true;
            }
        }
        if mudou {
            self.gravar(&regs);
        }
        let mut itens: Vec<Item> = regs.iter().map(|r| self.item(r)).collect();
        itens.sort_by_key(|i| std::cmp::Reverse(i.id));
        itens
    }

    /// Põe os caminhos na shelf (nada é copiado). Pastas entram como arquivos. Já na shelf = ignora.
    pub fn adicionar(&self, origens: &[PathBuf], agora_ms: i64) -> Result<Vec<Item>, String> {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        fs::create_dir_all(&self.raiz).map_err(|e| format!("não criou a pasta da shelf: {e}"))?;
        let mut regs = self.carregar();
        let raiz = fs::canonicalize(&self.raiz).unwrap_or_else(|_| self.raiz.clone());
        let mut novos = Vec::new();
        for origem in origens {
            if !origem.exists() {
                return Err(format!("{} não existe mais", origem.display()));
            }
            if fs::canonicalize(origem).is_ok_and(|o| o.starts_with(&raiz) || raiz.starts_with(&o)) {
                return Err("não dá para pôr a própria shelf na shelf".into());
            }
            if regs.iter().any(|r| r.caminho == *origem) {
                continue;
            }
            if regs.len() >= MAX_ITENS {
                return Err(format!("a shelf já tem {MAX_ITENS} itens"));
            }
            // id único e crescente mesmo com dois itens no mesmo ms.
            let mut id = agora_ms.max(0) as u64;
            while regs.iter().any(|r| r.id == id) {
                id += 1;
            }
            let id_nt = nt::id_do_arquivo(origem);
            let r = Registro {
                id,
                caminho: origem.clone(),
                pasta: origem.is_dir(),
                criado_ms: agora_ms,
                volume: id_nt.map(|x| x.volume),
                indice: id_nt.map(|x| x.indice),
            };
            novos.push(self.item(&r));
            regs.push(r);
        }
        self.gravar(&regs);
        Ok(novos)
    }

    /// Tira UM item da shelf. O original não é tocado. `false` se não existe.
    pub fn remover(&self, id: u64) -> bool {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut regs = self.carregar();
        let antes = regs.len();
        regs.retain(|r| r.id != id);
        let tirou = regs.len() != antes;
        if tirou {
            self.gravar(&regs);
        }
        tirou
    }

    /// Tira todos os itens da shelf. Os originais ficam onde estão. Devolve quantos saíram.
    pub fn limpar(&self) -> usize {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let n = self.carregar().len();
        self.gravar(&[]);
        n
    }

    /// Caminho atual do item para usar (arrastar, abrir): resolve se foi movido. `None` se excluído ou sem item.
    pub fn caminho_de(&self, id: u64) -> Option<PathBuf> {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut regs = self.carregar();
        let r = regs.iter_mut().find(|r| r.id == id)?;
        if !r.caminho.exists() {
            let novo = self.achar(r)?;
            r.caminho = novo;
            let atual = r.caminho.clone();
            self.gravar(&regs);
            return Some(atual);
        }
        Some(r.caminho.clone())
    }

    /// Tira da shelf os itens vencidos. Chamar ao abrir o app.
    pub fn limpar_vencidos(&self, agora_ms: i64) -> usize {
        let _t = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut regs = self.carregar();
        let antes = regs.len();
        regs.retain(|r| r.criado_ms + VALIDADE_MS > agora_ms);
        let tirados = antes - regs.len();
        if tirados > 0 {
            self.gravar(&regs);
        }
        tirados
    }

    fn achar(&self, r: &Registro) -> Option<PathBuf> {
        let id = IdArquivo { volume: r.volume?, indice: r.indice? };
        nt::caminho_por_id(&self.raiz, id)
    }

    fn item(&self, r: &Registro) -> Item {
        let existe = r.caminho.exists();
        let nome = r.caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| r.caminho.to_string_lossy().into_owned());
        let tamanho = if existe && !r.pasta { fs::metadata(&r.caminho).map(|m| m.len()).unwrap_or(0) } else { 0 };
        Item {
            id: r.id,
            nome,
            tamanho,
            pasta: r.pasta,
            caminho: r.caminho.clone(),
            criado_ms: r.criado_ms,
            expira_ms: r.criado_ms + VALIDADE_MS,
            excluido: !existe,
        }
    }

    fn carregar(&self) -> Vec<Registro> {
        fs::read_to_string(self.raiz.join(REGISTRO)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn gravar(&self, regs: &[Registro]) {
        let tmp = self.raiz.join(format!("{REGISTRO}.tmp"));
        let Ok(texto) = serde_json::to_string_pretty(regs) else { return };
        if fs::create_dir_all(&self.raiz).is_ok() && fs::write(&tmp, texto).is_ok() {
            let _ = fs::rename(&tmp, self.raiz.join(REGISTRO));
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    struct Pasta(PathBuf);
    impl Pasta {
        fn nova(nome: &str) -> Pasta {
            let p = std::env::temp_dir().join(format!("eavely-shelf-{nome}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Pasta(p)
        }
    }
    impl Drop for Pasta {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    const T0: i64 = 1_800_000_000_000;

    #[test]
    fn guarda_caminho_sem_copiar() {
        let p = Pasta::nova("caminho");
        fs::write(p.0.join("nota.txt"), "oi").unwrap();
        let s = Shelf::nova(p.0.join("shelf"));
        let novos = s.adicionar(&[p.0.join("nota.txt")], T0).unwrap();
        assert_eq!(novos.len(), 1);
        assert_eq!(novos[0].caminho, p.0.join("nota.txt"));
        assert!(!p.0.join("shelf").join(novos[0].id.to_string()).exists(), "nenhuma cópia");
        assert_eq!(s.listar()[0].tamanho, 2);
    }

    #[test]
    fn segue_o_arquivo_quando_e_movido_e_renomeado() {
        let p = Pasta::nova("mover");
        fs::create_dir_all(p.0.join("destino")).unwrap();
        fs::write(p.0.join("a.txt"), "a").unwrap();
        let s = Shelf::nova(p.0.join("shelf"));
        let id = s.adicionar(&[p.0.join("a.txt")], T0).unwrap()[0].id;
        // Moveu para outra pasta.
        fs::rename(p.0.join("a.txt"), p.0.join("destino").join("a.txt")).unwrap();
        let l = s.listar();
        assert!(!l[0].excluido, "achou pelo ID");
        assert_eq!(l[0].caminho, p.0.join("destino").join("a.txt"));
        // Renomeou.
        fs::rename(p.0.join("destino").join("a.txt"), p.0.join("destino").join("b.txt")).unwrap();
        assert_eq!(s.caminho_de(id).unwrap(), p.0.join("destino").join("b.txt"));
        assert_eq!(s.listar()[0].nome, "b.txt");
        // O registro foi atualizado: lido de novo, continua certo.
        assert_eq!(Shelf::nova(p.0.join("shelf")).listar()[0].caminho, p.0.join("destino").join("b.txt"));
    }

    #[test]
    fn apagado_vira_excluido_sem_sumir() {
        let p = Pasta::nova("apagar");
        fs::write(p.0.join("a.txt"), "a").unwrap();
        let s = Shelf::nova(p.0.join("shelf"));
        let id = s.adicionar(&[p.0.join("a.txt")], T0).unwrap()[0].id;
        fs::remove_file(p.0.join("a.txt")).unwrap();
        let l = s.listar();
        assert_eq!(l.len(), 1, "continua na lista");
        assert!(l[0].excluido);
        assert!(s.caminho_de(id).is_none());
        assert!(s.remover(id), "dá para tirar o item excluído");
        assert!(s.listar().is_empty());
    }

    #[test]
    fn pasta_entra_como_qualquer_item() {
        let p = Pasta::nova("pasta");
        fs::create_dir_all(p.0.join("projeto").join("src")).unwrap();
        fs::write(p.0.join("projeto").join("src").join("main.rs"), "fn main() {}").unwrap();
        let s = Shelf::nova(p.0.join("shelf"));
        let novos = s.adicionar(&[p.0.join("projeto")], T0).unwrap();
        assert_eq!(novos.len(), 1);
        let l = s.listar();
        assert!(l[0].pasta && !l[0].excluido);
        assert_eq!(l[0].nome, "projeto");
    }

    #[test]
    fn arquivo_de_1_gb_entra_na_hora() {
        let p = Pasta::nova("grande");
        let f = fs::File::create(p.0.join("grande.bin")).unwrap();
        f.set_len(1024 * 1024 * 1024).unwrap(); // 1 GB sem escrever
        drop(f);
        let s = Shelf::nova(p.0.join("shelf"));
        s.adicionar(&[p.0.join("grande.bin")], T0).unwrap();
        assert_eq!(s.listar()[0].tamanho, 1024 * 1024 * 1024);
    }

    #[test]
    fn limites_e_erros() {
        let p = Pasta::nova("limites");
        let s = Shelf::nova(p.0.join("shelf"));
        fs::write(p.0.join("a.txt"), "a").unwrap();
        assert!(s.adicionar(&[p.0.join("nao-existe.txt")], T0).is_err());
        assert!(s.adicionar(&[p.0.join("shelf")], T0).is_err_and(|e| e.contains("própria shelf")));
        // Já na shelf: não repete.
        s.adicionar(&[p.0.join("a.txt")], T0).unwrap();
        assert!(s.adicionar(&[p.0.join("a.txt")], T0 + 1).unwrap().is_empty());
        assert_eq!(s.listar().len(), 1);
    }

    #[test]
    fn limpar_e_vencidos_nao_mexem_nos_originais() {
        let p = Pasta::nova("limpar");
        fs::write(p.0.join("a.txt"), "a").unwrap();
        fs::write(p.0.join("b.txt"), "b").unwrap();
        let s = Shelf::nova(p.0.join("shelf"));
        s.adicionar(&[p.0.join("a.txt")], T0).unwrap();
        s.adicionar(&[p.0.join("b.txt")], T0 + VALIDADE_MS / 2).unwrap();
        assert_eq!(s.limpar_vencidos(T0 + VALIDADE_MS), 1, "o primeiro venceu");
        assert_eq!(s.limpar(), 1);
        assert!(s.listar().is_empty());
        assert!(p.0.join("a.txt").exists() && p.0.join("b.txt").exists(), "originais intactos");
    }

    #[test]
    fn mesmo_ms_nao_colide() {
        let p = Pasta::nova("colide");
        let s = Shelf::nova(p.0.join("shelf"));
        fs::write(p.0.join("a.txt"), "a").unwrap();
        fs::write(p.0.join("b.txt"), "b").unwrap();
        s.adicionar(&[p.0.join("a.txt"), p.0.join("b.txt")], T0).unwrap();
        let ids: Vec<_> = s.listar().iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1]);
    }
}
