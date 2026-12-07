//! Ícones reais do Windows para a prateleira (File shelf): `SHGetFileInfoW` (ícone grande, 32 px) convertido
//! para RGBA. Cache: arquivo comum pela extensão (todo `.txt` tem o mesmo ícone); `.exe`, `.lnk`, `.ico` e
//! `.url` pelo caminho (o ícone muda por arquivo); pasta por uma chave só.
//! shortcut: ícone sem canal alfa (alguns ícones antigos) sai opaco; sem ícone = a UI desenha o genérico.

use std::collections::HashMap;
use std::mem::size_of;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use eavely_shelf::Icone;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDIBits, GetObjectW, HBITMAP,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
use windows::core::PCWSTR;

/// Atributos de arquivo comum e de pasta (valores do Win32, sem puxar a feature de sistema de arquivos).
const ATRIB_ARQUIVO: u32 = 0x80;
const ATRIB_PASTA: u32 = 0x10;

static CACHE: OnceLock<Mutex<HashMap<String, Option<Icone>>>> = OnceLock::new();

/// Ícone do arquivo ou da pasta `caminho` (`pasta` = true para diretório). `None` se o Windows não der um.
pub fn de(caminho: &Path, pasta: bool) -> Option<Icone> {
    let chave = chave_do_cache(caminho, pasta);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&chave) {
        return hit.clone();
    }
    let icone = if pasta {
        extrair(&wide("pasta"), ATRIB_PASTA, true)
    } else if let Some(ext) = chave.strip_prefix("ext:") {
        // Nome falso com a extensão: o Windows acha o ícone pelo tipo, sem o arquivo existir.
        extrair(&wide(&format!("x{ext}")), ATRIB_ARQUIVO, true)
    } else {
        extrair(&wide(&caminho.to_string_lossy()), 0, false)
    };
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(chave, icone.clone());
    icone
}

/// Chave do cache: pasta; extensão comum; ou o caminho (para `.exe`, `.lnk`, `.ico`, `.url` e sem extensão).
fn chave_do_cache(caminho: &Path, pasta: bool) -> String {
    if pasta {
        return "pasta".into();
    }
    let ext = caminho.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "" | "exe" | "lnk" | "ico" | "url" => format!("path:{}", caminho.to_string_lossy()),
        _ => format!("ext:.{ext}"),
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn extrair(caminho: &[u16], atributos: u32, so_atributos: bool) -> Option<Icone> {
    let mut flags = SHGFI_ICON | SHGFI_LARGEICON;
    if so_atributos {
        flags |= SHGFI_USEFILEATTRIBUTES;
    }
    let mut info = SHFILEINFOW::default();
    // SAFETY: caminho terminado em zero; `info` tem o tamanho que o Windows espera.
    let ok = unsafe { SHGetFileInfoW(PCWSTR(caminho.as_ptr()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(atributos), Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let icone = info.hIcon;
    let mut ii = ICONINFO::default();
    let resultado = unsafe {
        if GetIconInfo(icone, &mut ii).is_ok() {
            let r = bitmap_rgba(ii.hbmColor);
            let _ = DeleteObject(ii.hbmColor.into());
            let _ = DeleteObject(ii.hbmMask.into());
            r
        } else {
            None
        }
    };
    unsafe {
        let _ = DestroyIcon(icone);
    }
    resultado
}

/// Bitmap de 32 bits → RGBA de cima para baixo. Alfa todo zero (ícone antigo) vira opaco.
fn bitmap_rgba(hbm: HBITMAP) -> Option<Icone> {
    if hbm.is_invalid() {
        return None;
    }
    unsafe {
        let mut bmp = BITMAP::default();
        if GetObjectW(hbm.into(), size_of::<BITMAP>() as i32, Some(&mut bmp as *mut _ as *mut _)) == 0 {
            return None;
        }
        let (w, h) = (bmp.bmWidth.max(1) as u32, bmp.bmHeight.max(1) as u32);
        let dc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(h as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let lidas = GetDIBits(dc, hbm, 0, h, Some(bgra.as_mut_ptr() as *mut _), &mut bmi, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        if lidas == 0 {
            return None;
        }
        let (pixels, _) = bgra.as_chunks::<4>();
        let mut rgba: Vec<u8> = pixels.iter().flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
        let (pixels_rgba, _) = rgba.as_chunks_mut::<4>();
        if pixels_rgba.iter().all(|p| p[3] == 0) {
            pixels_rgba.iter_mut().for_each(|p| p[3] = 255);
        }
        Some(Icone { w, h, rgba: rgba.into() })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Depende do Windows (ícones do sistema): um `.txt` e uma pasta têm ícone, com o tamanho do RGBA.
    #[test]
    fn arquivo_e_pasta_tem_icone_com_pixels() {
        for (caminho, pasta) in [(Path::new("nota.txt"), false), (Path::new("pasta"), true)] {
            let i = de(caminho, pasta).expect("ícone do sistema");
            assert!(i.w > 0 && i.h > 0);
            assert_eq!(i.rgba.len(), (i.w * i.h * 4) as usize);
        }
    }

    #[test]
    fn extensao_comum_compartilha_chave_e_exe_nao() {
        assert_eq!(chave_do_cache(Path::new("a.TXT"), false), chave_do_cache(Path::new("b.txt"), false));
        assert_ne!(chave_do_cache(Path::new("a.exe"), false), chave_do_cache(Path::new("b.exe"), false));
        assert_eq!(chave_do_cache(Path::new("qualquer"), true), "pasta");
    }
}
