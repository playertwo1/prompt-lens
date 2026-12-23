//! Cifra do usuário do Windows (DPAPI), aleatório do sistema e abertura de páginas no navegador.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom, CRYPT_INTEGER_BLOB,
    CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{PCWSTR, w};

/// O sistema recusou a operação. Sem detalhe, para não vazar conteúdo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtectError;

/// Separa estes blocos dos de outros programas do mesmo usuário.
const ENTROPY: &[u8] = b"PromptLens/sources/v1";

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, ProtectError> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| ProtectError)?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copia e libera um bloco devolvido pela DPAPI.
fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if out.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: a DPAPI devolveu `cbData` bytes em `pbData`, alocados com LocalAlloc.
    unsafe {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        bytes
    }
}

/// Cifra para o usuário atual do Windows. Só ele, neste computador, abre.
pub fn seal(plain: &[u8]) -> Result<Vec<u8>, ProtectError> {
    let (input, entropy) = (blob(plain)?, blob(ENTROPY)?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: os blocos de entrada vivem até o fim da chamada e a DPAPI não os altera.
    unsafe {
        CryptProtectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .map_err(|_| ProtectError)?;
    Ok(take(out))
}

/// Abre um bloco de [`seal`]; alterado ou de outro usuário é erro.
pub fn unseal(sealed: &[u8]) -> Result<Vec<u8>, ProtectError> {
    let (input, entropy) = (blob(sealed)?, blob(ENTROPY)?);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: como em `seal`.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    }
    .map_err(|_| ProtectError)?;
    Ok(take(out))
}

/// Preenche `out` com o gerador criptográfico do sistema.
pub fn fill_random(out: &mut [u8]) -> Result<(), ProtectError> {
    // SAFETY: `out` é um buffer válido pelo tamanho informado.
    unsafe { BCryptGenRandom(None, out, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }
        .ok()
        .map_err(|_| ProtectError)
}

/// Só páginas `https`: nenhum outro esquema chega ao shell.
fn is_web_page(url: &str) -> bool {
    url.starts_with("https://") && url.bytes().all(|b| b.is_ascii_graphic() && b != b'"')
}

/// Abre a página no navegador padrão; `false` se o endereço não é aceito ou o Windows recusou.
pub fn open_web_page(url: &str) -> bool {
    if !is_web_page(url) {
        return false;
    }
    let wide: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` termina em zero e vive até o fim da chamada.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    result.0 as usize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seals_for_the_user_and_rejects_tampering() {
        let sealed = seal("trecho do documento".as_bytes()).unwrap();
        assert!(!sealed.windows(6).any(|w| w == b"trecho"));
        assert_eq!(unseal(&sealed).unwrap(), "trecho do documento".as_bytes());
        let mut broken = sealed;
        let last = broken.len() - 1;
        broken[last] ^= 1;
        assert_eq!(unseal(&broken), Err(ProtectError));
    }

    #[test]
    fn random_fills_every_call_differently() {
        let (mut a, mut b) = ([0; 32], [0; 32]);
        fill_random(&mut a).unwrap();
        fill_random(&mut b).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn only_https_reaches_the_shell() {
        for bad in [
            "file:///c:/x",
            "http://a",
            "cmd.exe",
            "https://a b",
            "https://a\"b",
        ] {
            assert!(!is_web_page(bad), "{bad}");
        }
        assert!(is_web_page("https://github.com/login/device"));
    }
}
