//! NTFS: identidade de um arquivo (volume + índice) e reabrir por essa identidade depois de mover/renomear.
//! shortcut: a identidade vale no MESMO volume; se o arquivo foi para outro volume, não acha (vira "excluído").

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileIdType, GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION, OPEN_EXISTING, OpenFileById,
};
use windows::core::PCWSTR;

/// Identidade NTFS: número de série do volume + índice do arquivo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdArquivo {
    pub volume: u32,
    pub indice: u64,
}

const COMPARTILHAR: windows::Win32::Storage::FileSystem::FILE_SHARE_MODE =
    windows::Win32::Storage::FileSystem::FILE_SHARE_MODE(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0);

/// Abre um caminho só para ler atributos (funciona para arquivo e pasta).
fn abrir_leitura(caminho: &Path) -> Option<HANDLE> {
    let w: Vec<u16> = caminho.as_os_str().encode_wide_com_nul();
    unsafe { CreateFileW(PCWSTR(w.as_ptr()), FILE_READ_ATTRIBUTES.0, COMPARTILHAR, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, None) }.ok()
}

trait ComNul {
    fn encode_wide_com_nul(&self) -> Vec<u16>;
}

impl ComNul for std::ffi::OsStr {
    fn encode_wide_com_nul(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain(Some(0)).collect()
    }
}

fn info(h: HANDLE) -> Option<IdArquivo> {
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(h, &mut i) }.ok()?;
    Some(IdArquivo { volume: i.dwVolumeSerialNumber, indice: ((i.nFileIndexHigh as u64) << 32) | i.nFileIndexLow as u64 })
}

/// Identidade do caminho agora. `None` se não existe ou o NTFS não deu.
pub fn id_do_arquivo(caminho: &Path) -> Option<IdArquivo> {
    let h = abrir_leitura(caminho)?;
    let r = info(h);
    unsafe {
        let _ = CloseHandle(h);
    }
    r
}

/// Acha o arquivo com a identidade `id`, usando `ancora` (uma pasta do mesmo volume) como ponto de partida.
/// Devolve o caminho atual (sem o prefixo `\\?\`) se o arquivo ainda está no volume.
pub fn caminho_por_id(ancora: &Path, id: IdArquivo) -> Option<PathBuf> {
    let a = abrir_leitura(ancora)?;
    let r = (|| {
        let desc = FILE_ID_DESCRIPTOR {
            dwSize: std::mem::size_of::<FILE_ID_DESCRIPTOR>() as u32,
            Type: FileIdType,
            Anonymous: FILE_ID_DESCRIPTOR_0 { FileId: id.indice as i64 },
        };
        let h = unsafe { OpenFileById(a, &desc, FILE_READ_ATTRIBUTES.0, COMPARTILHAR, None, FILE_FLAG_BACKUP_SEMANTICS) }.ok()?;
        let achado = info(h).filter(|x| x.volume == id.volume && x.indice == id.indice).and_then(|_| caminho_do_handle(h));
        unsafe {
            let _ = CloseHandle(h);
        }
        achado
    })();
    unsafe {
        let _ = CloseHandle(a);
    }
    r
}

fn caminho_do_handle(h: HANDLE) -> Option<PathBuf> {
    let mut buf = vec![0u16; 1024];
    let n = unsafe { GetFinalPathNameByHandleW(h, &mut buf, Default::default()) } as usize;
    if n == 0 || n > buf.len() {
        return None;
    }
    let texto = PathBuf::from(OsString::from_wide(&buf[..n]));
    // `\\?\C:\...` → `C:\...`
    let s = texto.to_string_lossy();
    Some(PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s)))
}
