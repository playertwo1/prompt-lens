//! Anexos (`src/images.ts` e `src/image-limits.ts` do fork): validação de tamanho e tipo e a pasta
//! `attachments/` dentro do diretório de dados.
//!
//! - até 4 imagens de até 5 MB cada (PNG, JPEG, GIF ou WebP, identificadas pelos bytes, não pela extensão);
//! - qualquer anexo até 10 MB; os que não são imagem precisam ser texto (UTF-8, sem bytes nulos).

use crate::presets::{Profile, ProviderKind};
use crate::providers::ImageData;
use crate::storage::{Storage, new_id};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const MAX_IMAGES: usize = 4;
pub const MAX_IMAGE_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_ATTACHMENT_BYTES: usize = 10 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageType {
    pub fn mime(self) -> &'static str {
        match self {
            ImageType::Png => "image/png",
            ImageType::Jpeg => "image/jpeg",
            ImageType::Gif => "image/gif",
            ImageType::Webp => "image/webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            ImageType::Png => "png",
            ImageType::Jpeg => "jpg",
            ImageType::Gif => "gif",
            ImageType::Webp => "webp",
        }
    }
}

/// Identifica a imagem pelos primeiros bytes.
pub fn sniff_image(bytes: &[u8]) -> Option<ImageType> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        Some(ImageType::Png)
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageType::Jpeg)
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(ImageType::Gif)
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(ImageType::Webp)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    Image(ImageType),
    Text,
}

#[derive(Debug)]
pub enum AttachmentError {
    Empty,
    /// Acima do limite (`limit` bytes) para esse tipo de anexo.
    TooLarge {
        limit: usize,
        actual: usize,
    },
    /// Nem imagem reconhecida nem texto (ex.: executável, PDF, imagem com bytes que não batem).
    UnsupportedType,
    /// Passaria de `MAX_IMAGES` imagens.
    TooManyImages,
    Io(std::io::Error),
}

impl fmt::Display for AttachmentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AttachmentError::Empty => write!(f, "anexo vazio"),
            AttachmentError::TooLarge { limit, actual } => {
                write!(f, "anexo grande demais: {actual} bytes (limite {limit})")
            }
            AttachmentError::UnsupportedType => write!(f, "tipo de anexo não suportado"),
            AttachmentError::TooManyImages => write!(f, "no máximo {MAX_IMAGES} imagens"),
            AttachmentError::Io(e) => write!(f, "erro de arquivo: {e}"),
        }
    }
}

impl std::error::Error for AttachmentError {}

impl From<std::io::Error> for AttachmentError {
    fn from(e: std::io::Error) -> Self {
        AttachmentError::Io(e)
    }
}

fn looks_like_image_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp"]
        .iter()
        .any(|e| lower.ends_with(&format!(".{e}")))
}

fn is_text(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(8192)];
    !head.contains(&0) && std::str::from_utf8(bytes).is_ok()
}

/// Lê no máximo `max_bytes + 1` bytes de um leitor, rejeitando payloads acima do limite sem
/// alocar memória sem teto.
fn read_bounded_reader<R: Read>(reader: R, max_bytes: usize) -> Result<Vec<u8>, AttachmentError> {
    let cap = max_bytes.saturating_add(1);
    let mut buf = Vec::new();
    reader.take(cap as u64).read_to_end(&mut buf)?;
    if buf.len() > max_bytes {
        return Err(AttachmentError::TooLarge {
            limit: max_bytes,
            actual: buf.len(),
        });
    }
    Ok(buf)
}

/// Lê um arquivo de anexo do disco de forma limitada: verifica o tamanho nos metadados antes de
/// abrir/ler e limita a leitura a `MAX_ATTACHMENT_BYTES + 1` bytes para que arquivos grandes,
/// links simbólicos ou arquivos em crescimento nunca aloquem memória sem limite.
pub fn read_attachment_file(path: &Path) -> Result<Vec<u8>, AttachmentError> {
    let meta = std::fs::metadata(path)?;
    if meta.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Err(AttachmentError::TooLarge {
            limit: MAX_ATTACHMENT_BYTES,
            actual: usize::try_from(meta.len()).unwrap_or(usize::MAX),
        });
    }
    let file = std::fs::File::open(path)?;
    if let Ok(file_meta) = file.metadata()
        && file_meta.len() > MAX_ATTACHMENT_BYTES as u64
    {
        return Err(AttachmentError::TooLarge {
            limit: MAX_ATTACHMENT_BYTES,
            actual: usize::try_from(file_meta.len()).unwrap_or(usize::MAX),
        });
    }
    read_bounded_reader(file, MAX_ATTACHMENT_BYTES)
}

/// Valida tamanho e tipo de um anexo (sem gravar nada).
pub fn classify(name: &str, bytes: &[u8]) -> Result<AttachmentKind, AttachmentError> {
    if bytes.is_empty() {
        return Err(AttachmentError::Empty);
    }
    if bytes.len() > MAX_ATTACHMENT_BYTES {
        return Err(AttachmentError::TooLarge {
            limit: MAX_ATTACHMENT_BYTES,
            actual: bytes.len(),
        });
    }
    if let Some(t) = sniff_image(bytes) {
        if bytes.len() > MAX_IMAGE_BYTES {
            return Err(AttachmentError::TooLarge {
                limit: MAX_IMAGE_BYTES,
                actual: bytes.len(),
            });
        }
        return Ok(AttachmentKind::Image(t));
    }
    if looks_like_image_name(name) || !is_text(bytes) {
        return Err(AttachmentError::UnsupportedType);
    }
    Ok(AttachmentKind::Text)
}

/// Nome seguro para o disco: só `[A-Za-z0-9._-]`, sem pontos iniciais, no máximo 80 caracteres.
pub fn sanitize_file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_start_matches('.');
    let name: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        "attachment".to_string()
    } else {
        name
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedAttachment {
    pub path: PathBuf,
    pub name: String,
    pub bytes: u64,
    pub kind: AttachmentKind,
}

impl SavedAttachment {
    pub fn is_image(&self) -> bool {
        matches!(self.kind, AttachmentKind::Image(_))
    }

    pub fn mime(&self) -> &'static str {
        match self.kind {
            AttachmentKind::Image(t) => t.mime(),
            AttachmentKind::Text => "text/plain",
        }
    }

    /// Imagem em base64 para provedores com suporte a `data`.
    pub fn image_data(&self) -> Result<ImageData, AttachmentError> {
        let bytes = std::fs::read(&self.path)?;
        Ok(ImageData {
            media_type: self.mime().to_string(),
            base64: STANDARD.encode(bytes),
        })
    }

    /// Versão assíncrona de [`image_data`](Self::image_data): lê o arquivo e codifica em base64 no
    /// pool bloqueante do Tokio para não travar os workers de I/O.
    pub async fn image_data_async(&self) -> Result<ImageData, AttachmentError> {
        let path = self.path.clone();
        let media_type = self.mime().to_string();
        tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&path)?;
            Ok(ImageData {
                media_type,
                base64: STANDARD.encode(bytes),
            })
        })
        .await
        .map_err(|e| AttachmentError::Io(std::io::Error::other(e.to_string())))?
    }
}

/// Texto de um anexo em UTF-8, mesmo que venha em UTF-16 com BOM ou com bytes inválidos,
/// para que a máscara sempre enxergue o conteúdo.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks::<2>().0.iter().map(|c| unit(*c)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Guarda o caminho de uma cópia temporária mascarada e a remove no `Drop`.
#[derive(Debug, PartialEq, Eq)]
pub struct RedactedFileGuard {
    path: PathBuf,
    removed: bool,
}

impl RedactedFileGuard {
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Remove a cópia temporária no pool bloqueante do Tokio e desarma o `Drop`.
    pub async fn remove_async(mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        let path = std::mem::take(&mut self.path);
        if path.as_os_str().is_empty() {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let _ = handle
                .spawn_blocking(move || {
                    let _ = std::fs::remove_file(path);
                })
                .await;
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for RedactedFileGuard {
    fn drop(&mut self) {
        if self.removed {
            return;
        }
        self.removed = true;
        let path = std::mem::take(&mut self.path);
        if path.as_os_str().is_empty() {
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            drop(handle.spawn_blocking(move || {
                let _ = std::fs::remove_file(path);
            }));
        } else {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Anexo de texto pronto para envio: quando segredos são encontrados, grava uma cópia
/// temporária mascarada e a remove automaticamente no `Drop`.
#[derive(Debug)]
pub struct RedactedAttachment {
    pub path: PathBuf,
    pub report: crate::context::secrets::RedactionReport,
    guard: Option<RedactedFileGuard>,
}

impl RedactedAttachment {
    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join("promptlens-redacted")
    }

    /// Lê um anexo de texto e aplica redação de segredos.
    /// Se nenhum segredo for encontrado (ou se for imagem), mantém o caminho original.
    pub fn prepare(attachment: &SavedAttachment) -> Result<Self, AttachmentError> {
        if attachment.is_image() {
            return Ok(Self {
                path: attachment.path.clone(),
                report: crate::context::secrets::RedactionReport {
                    text: String::new(),
                    count: 0,
                    entries: Vec::new(),
                },
                guard: None,
            });
        }
        let raw = decode_text(&std::fs::read(&attachment.path)?);
        let report = crate::context::secrets::redact_attachment_detailed(&attachment.name, &raw);
        if report.count == 0 {
            return Ok(Self {
                path: attachment.path.clone(),
                report,
                guard: None,
            });
        }
        let dir = Self::temp_dir();
        std::fs::create_dir_all(&dir)?;
        let safe = sanitize_file_name(&attachment.name);
        let temp_path = dir.join(format!("{}-{safe}", new_id()));
        std::fs::write(&temp_path, &report.text)?;
        Ok(Self {
            path: temp_path.clone(),
            report,
            guard: Some(RedactedFileGuard {
                path: temp_path,
                removed: false,
            }),
        })
    }

    /// Versão assíncrona de [`prepare`](Self::prepare): executa leitura, redação e escrita da
    /// cópia temporária no pool bloqueante do Tokio para não travar os workers de I/O.
    pub async fn prepare_async(attachment: &SavedAttachment) -> Result<Self, AttachmentError> {
        if attachment.is_image() {
            return Self::prepare(attachment);
        }
        let attachment = attachment.clone();
        tokio::task::spawn_blocking(move || Self::prepare(&attachment))
            .await
            .map_err(|e| AttachmentError::Io(std::io::Error::other(e.to_string())))?
    }

    /// Transfere a posse da cópia temporária sem reter o texto do relatório em memória.
    pub fn into_guard(self) -> Option<RedactedFileGuard> {
        self.guard
    }

    /// Remove cópias temporárias mascaradas órfãs com mais de `max_age`.
    pub fn prune_older_than(max_age: std::time::Duration) -> usize {
        prune_dir_older_than(&Self::temp_dir(), max_age)
    }
}

fn prune_dir_older_than(dir: &Path, max_age: std::time::Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = std::time::SystemTime::now();
    entries
        .filter_map(std::result::Result::ok)
        .filter(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > max_age)
        })
        .filter(|e| std::fs::remove_file(e.path()).is_ok())
        .count()
}

/// Pasta `attachments/` do diretório de dados.
pub struct AttachmentStore {
    dir: PathBuf,
}

impl AttachmentStore {
    pub fn new(storage: &Storage) -> Self {
        Self {
            dir: storage.attachments_dir(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Valida o lote inteiro (tamanhos, tipos e no máximo `MAX_IMAGES` imagens) antes de gravar
    /// qualquer arquivo: ou grava todos, ou nenhum.
    pub fn save_all(
        &self,
        files: &[(&str, &[u8])],
    ) -> Result<Vec<SavedAttachment>, AttachmentError> {
        self.save_all_with_existing_images(files, 0)
    }

    /// Valida o lote inteiro considerando `existing_images` imagens já anexadas na sessão
    /// (tamanhos, tipos e no máximo `MAX_IMAGES` imagens no total) antes de gravar qualquer
    /// arquivo: ou grava todos, ou nenhum.
    pub fn save_all_with_existing_images(
        &self,
        files: &[(&str, &[u8])],
        existing_images: usize,
    ) -> Result<Vec<SavedAttachment>, AttachmentError> {
        let mut kinds = Vec::with_capacity(files.len());
        for (name, bytes) in files {
            kinds.push(classify(name, bytes)?);
        }
        let incoming_images = kinds
            .iter()
            .filter(|k| matches!(k, AttachmentKind::Image(_)))
            .count();
        if incoming_images > 0 && existing_images.saturating_add(incoming_images) > MAX_IMAGES {
            return Err(AttachmentError::TooManyImages);
        }
        std::fs::create_dir_all(&self.dir)?;
        let mut saved: Vec<SavedAttachment> = Vec::new();
        for ((name, bytes), kind) in files.iter().zip(kinds) {
            let safe = sanitize_file_name(name);
            let path = self.dir.join(format!("{}-{safe}", new_id()));
            if let Err(e) = std::fs::write(&path, bytes) {
                for s in &saved {
                    let _ = std::fs::remove_file(&s.path);
                }
                return Err(e.into());
            }
            saved.push(SavedAttachment {
                path,
                name: safe,
                bytes: bytes.len() as u64,
                kind,
            });
        }
        Ok(saved)
    }

    pub fn save(&self, name: &str, bytes: &[u8]) -> Result<SavedAttachment, AttachmentError> {
        self.save_with_existing_images(name, bytes, 0)
    }

    pub fn save_with_existing_images(
        &self,
        name: &str,
        bytes: &[u8],
        existing_images: usize,
    ) -> Result<SavedAttachment, AttachmentError> {
        Ok(self
            .save_all_with_existing_images(&[(name, bytes)], existing_images)?
            .remove(0))
    }

    /// Remove um anexo (só vale para arquivos dentro da pasta de anexos).
    pub fn remove(&self, attachment: &SavedAttachment) -> bool {
        attachment.path.parent() == Some(self.dir.as_path())
            && std::fs::remove_file(&attachment.path).is_ok()
    }

    /// Apaga tudo o que tem mais de `max_age` (limpeza periódica). Devolve quantos arquivos saíram.
    pub fn prune_older_than(&self, max_age: std::time::Duration) -> usize {
        prune_dir_older_than(&self.dir, max_age)
    }
}

/// Como um perfil recebe imagens (`imageSupport`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageSupport {
    /// Embutidas em base64 na requisição.
    Data,
    /// Por caminho de arquivo (`codex -i`).
    File,
    None,
}

pub fn image_support(profile: &Profile) -> ImageSupport {
    match profile.provider {
        ProviderKind::Anthropic => ImageSupport::Data,
        ProviderKind::OpenAi
            if matches!(profile.preset.as_str(), "openai" | "openrouter" | "gemini") =>
        {
            ImageSupport::Data
        }
        ProviderKind::Cli if profile.preset == "codex" => ImageSupport::File,
        _ => ImageSupport::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0];
    const JPEG: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0, 0x10];
    const GIF: &[u8] = b"GIF89a\x01\x00";
    const WEBP: &[u8] = b"RIFF\x00\x00\x00\x00WEBPVP8 ";

    fn store() -> (tempfile::TempDir, AttachmentStore) {
        let dir = tempfile::tempdir().unwrap();
        let storage = Storage::open(dir.path().join("PromptLens")).unwrap();
        (dir, AttachmentStore::new(&storage))
    }

    #[test]
    fn sniffs_the_four_supported_formats() {
        assert_eq!(sniff_image(PNG), Some(ImageType::Png));
        assert_eq!(sniff_image(JPEG), Some(ImageType::Jpeg));
        assert_eq!(sniff_image(GIF), Some(ImageType::Gif));
        assert_eq!(sniff_image(WEBP), Some(ImageType::Webp));
        assert_eq!(sniff_image(b"BM\x00\x00"), None);
        assert_eq!(sniff_image(b"RIFF\x00\x00\x00\x00WAVE"), None);
        assert_eq!(sniff_image(b""), None);
        assert_eq!(ImageType::Jpeg.mime(), "image/jpeg");
        assert_eq!(ImageType::Webp.extension(), "webp");
    }

    #[test]
    fn classify_applies_fork_limits() {
        assert!(matches!(
            classify("a.png", PNG),
            Ok(AttachmentKind::Image(ImageType::Png))
        ));
        assert!(matches!(
            classify("notes.md", b"# hello"),
            Ok(AttachmentKind::Text)
        ));
        assert!(matches!(classify("x", b""), Err(AttachmentError::Empty)));

        let mut big_image = PNG.to_vec();
        big_image.resize(MAX_IMAGE_BYTES + 1, 0);
        assert!(matches!(
            classify("big.png", &big_image),
            Err(AttachmentError::TooLarge {
                limit: MAX_IMAGE_BYTES,
                ..
            })
        ));
        let mut ok_image = PNG.to_vec();
        ok_image.resize(MAX_IMAGE_BYTES, 0);
        assert!(classify("ok.png", &ok_image).is_ok());

        // texto entre 5 MB e 10 MB passa; acima de 10 MB não
        let text = vec![b'a'; MAX_IMAGE_BYTES + 10];
        assert!(matches!(
            classify("log.txt", &text),
            Ok(AttachmentKind::Text)
        ));
        let huge = vec![b'a'; MAX_ATTACHMENT_BYTES + 1];
        assert!(matches!(
            classify("log.txt", &huge),
            Err(AttachmentError::TooLarge {
                limit: MAX_ATTACHMENT_BYTES,
                ..
            })
        ));
    }

    #[test]
    fn mime_is_decided_by_bytes_not_by_name() {
        // extensão de imagem com conteúdo que não é imagem = rejeitado
        assert!(matches!(
            classify("fake.png", b"just text"),
            Err(AttachmentError::UnsupportedType)
        ));
        // imagem de verdade com nome enganoso continua imagem
        assert!(matches!(
            classify("report.txt", PNG),
            Ok(AttachmentKind::Image(ImageType::Png))
        ));
        // binário qualquer
        assert!(matches!(
            classify("tool.exe", b"MZ\x90\x00\x03\x00"),
            Err(AttachmentError::UnsupportedType)
        ));
        // UTF-8 inválido
        assert!(matches!(
            classify("x.txt", &[0xff, 0xfe, 0xfd]),
            Err(AttachmentError::UnsupportedType)
        ));
    }

    #[test]
    fn sanitize_file_name_blocks_traversal() {
        assert_eq!(sanitize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(
            sanitize_file_name("C:\\Users\\me\\shot 1.png"),
            "shot_1.png"
        );
        assert_eq!(sanitize_file_name(".hidden"), "hidden");
        assert_eq!(sanitize_file_name("..."), "attachment");
        assert_eq!(sanitize_file_name("aç ão.txt"), "a___o.txt");
        assert_eq!(sanitize_file_name(&"x".repeat(200)).len(), MAX_NAME_CHARS);
    }

    #[test]
    fn save_writes_inside_the_attachments_dir_only() {
        let (_d, s) = store();
        let saved = s.save("../../escape.png", PNG).unwrap();
        assert_eq!(saved.path.parent().unwrap(), s.dir());
        assert!(saved.path.is_file());
        assert!(saved.is_image());
        assert_eq!(saved.mime(), "image/png");
        assert_eq!(saved.bytes, PNG.len() as u64);
        assert!(saved.name.ends_with("escape.png"));
        assert!(s.remove(&saved));
        assert!(!saved.path.exists());
        assert!(!s.remove(&saved));
        let foreign = SavedAttachment {
            path: PathBuf::from("C:/Windows/notepad.exe"),
            ..saved
        };
        assert!(!s.remove(&foreign));
    }

    #[test]
    fn at_most_four_images_and_batches_are_all_or_nothing() {
        let (_d, s) = store();
        let imgs: Vec<(&str, &[u8])> = vec![
            ("1.png", PNG),
            ("2.jpg", JPEG),
            ("3.gif", GIF),
            ("4.webp", WEBP),
        ];
        assert_eq!(s.save_all(&imgs).unwrap().len(), MAX_IMAGES);
        let mut five = imgs.clone();
        five.push(("5.png", PNG));
        let before = std::fs::read_dir(s.dir()).unwrap().count();
        assert!(matches!(
            s.save_all(&five),
            Err(AttachmentError::TooManyImages)
        ));
        assert_eq!(
            std::fs::read_dir(s.dir()).unwrap().count(),
            before,
            "nada foi gravado"
        );
        // um inválido no meio também cancela o lote
        let mixed: Vec<(&str, &[u8])> = vec![("a.png", PNG), ("b.exe", b"MZ\x00\x01")];
        assert!(s.save_all(&mixed).is_err());
        assert_eq!(std::fs::read_dir(s.dir()).unwrap().count(), before);
        // texto não conta como imagem
        let mut with_text = imgs;
        with_text.push(("notes.txt", b"hi"));
        assert_eq!(s.save_all(&with_text).unwrap().len(), 5);
    }

    #[test]
    fn image_data_is_base64() {
        let (_d, s) = store();
        let saved = s.save("a.png", PNG).unwrap();
        let data = saved.image_data().unwrap();
        assert_eq!(data.media_type, "image/png");
        assert_eq!(STANDARD.decode(&data.base64).unwrap(), PNG);
    }

    #[test]
    fn prune_removes_only_old_files() {
        let (_d, s) = store();
        let saved = s.save("a.txt", b"hello").unwrap();
        assert_eq!(s.prune_older_than(std::time::Duration::from_secs(3600)), 0);
        assert!(saved.path.exists());
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(s.prune_older_than(std::time::Duration::from_millis(1)), 1);
        assert!(!saved.path.exists());
    }

    #[test]
    fn image_support_matrix_from_the_spec() {
        let p = |preset: &str| Profile::from_preset("x", preset);
        for preset in ["openai", "openrouter", "gemini"] {
            assert_eq!(image_support(&p(preset)), ImageSupport::Data, "{preset}");
        }
        assert_eq!(image_support(&p("anthropic")), ImageSupport::Data);
        for preset in [
            "groq", "deepseek", "mistral", "ollama", "lmstudio", "custom",
        ] {
            assert_eq!(image_support(&p(preset)), ImageSupport::None, "{preset}");
        }
        assert_eq!(image_support(&p("codex")), ImageSupport::File);
        for preset in ["claude-code", "agy-cli", "custom-cli"] {
            assert_eq!(image_support(&p(preset)), ImageSupport::None, "{preset}");
        }
    }

    #[test]
    fn redacted_attachment_masks_secrets_and_cleans_temp_file_on_drop() {
        let (_d, s) = store();
        let raw = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        let saved = s.save("notes.txt", raw.as_bytes()).unwrap();
        let temp_path = {
            let prepared = RedactedAttachment::prepare(&saved).unwrap();
            assert_eq!(prepared.report.count, 1);
            assert_ne!(prepared.path, saved.path);
            let on_disk = std::fs::read_to_string(&prepared.path).unwrap();
            assert!(on_disk.contains("[REDACTED_OPENAI_API_KEY]"), "{on_disk}");
            assert!(!on_disk.contains("abcdef1234567890"));
            // original attachment remains untouched
            assert_eq!(std::fs::read_to_string(&saved.path).unwrap(), raw);
            prepared.path.clone()
        };
        assert!(
            !temp_path.exists(),
            "temp redacted attachment should be removed on drop"
        );
    }

    #[test]
    fn text_attachments_mask_unquoted_config_secrets_but_source_code_does_not_change() {
        let (_d, s) = store();
        let key = concat!("sk", "-proj-", "abcdef1234567890abcdef123456");
        let raw = format!("password=hunter2abc\nAPI_KEY={key}\n");
        let send = |name: &str| {
            let saved = s.save(name, raw.as_bytes()).unwrap();
            let prepared = RedactedAttachment::prepare(&saved).unwrap();
            std::fs::read_to_string(&prepared.path).unwrap()
        };

        for name in ["notes.txt", "app.log", "data.json", "LEIAME"] {
            let sent = send(name);
            assert!(!sent.contains("hunter2abc"), "{name}: {sent}");
            assert!(!sent.contains(key), "{name}: {sent}");
        }

        // Código-fonte segue com a máscara conservadora de sempre.
        let sent = send("main.rs");
        let current = crate::context::secrets::redact_attachment_detailed("main.rs", &raw);
        assert_eq!(sent, current.text);
        assert!(sent.contains("password=hunter2abc"), "{sent}");
        assert!(!sent.contains(key), "{sent}");
    }

    #[test]
    fn redacted_attachment_reuses_path_when_clean_or_image() {
        let (_d, s) = store();
        let clean = s.save("clean.txt", b"hello world").unwrap();
        let prepared = RedactedAttachment::prepare(&clean).unwrap();
        assert_eq!(prepared.report.count, 0);
        assert_eq!(prepared.path, clean.path);

        let img = s.save("pic.png", PNG).unwrap();
        let prepared_img = RedactedAttachment::prepare(&img).unwrap();
        assert_eq!(prepared_img.report.count, 0);
        assert_eq!(prepared_img.path, img.path);
        assert!(prepared.into_guard().is_none());
        assert!(prepared_img.into_guard().is_none());
    }

    #[test]
    fn redacted_attachment_into_guard_keeps_temp_file_until_last_arc_drops() {
        use std::sync::Arc;

        let (_d, s) = store();
        let raw = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        let saved = s.save("secret.env", raw.as_bytes()).unwrap();
        let prepared = RedactedAttachment::prepare(&saved).unwrap();
        let expected_path = prepared.path.clone();
        let guard = Arc::new(
            prepared
                .into_guard()
                .expect("redacted file should have guard"),
        );
        assert_eq!(guard.path(), expected_path.as_path());
        assert!(expected_path.exists());

        let clone = Arc::clone(&guard);
        drop(guard);
        assert!(
            expected_path.exists(),
            "temp file should stay alive while another Arc holds the guard"
        );

        drop(clone);
        assert!(
            !expected_path.exists(),
            "temp file should be deleted when the last Arc drops"
        );
    }

    #[test]
    fn redacted_prune_removes_only_expired_files() {
        let dir = tempfile::tempdir().unwrap();
        let old_file = dir.path().join("old-secret.txt");
        std::fs::write(&old_file, "redacted old").unwrap();
        let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        std::fs::File::options()
            .write(true)
            .open(&old_file)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();
        let fresh_file = dir.path().join("fresh-secret.txt");
        std::fs::write(&fresh_file, "redacted fresh").unwrap();

        assert_eq!(
            prune_dir_older_than(dir.path(), std::time::Duration::from_secs(3 * 3600)),
            0
        );
        assert!(old_file.exists());
        assert!(fresh_file.exists());

        assert_eq!(
            prune_dir_older_than(dir.path(), std::time::Duration::from_secs(3600)),
            1
        );
        assert!(!old_file.exists());
        assert!(fresh_file.exists());

        // Also verify RedactedAttachment::prune_older_than leaves fresh files untouched.
        let (_d, s) = store();
        let raw = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        let saved = s.save("live.txt", raw.as_bytes()).unwrap();
        let prepared = RedactedAttachment::prepare(&saved).unwrap();
        let _guard = prepared.into_guard().unwrap();
        let _ = RedactedAttachment::prune_older_than(std::time::Duration::from_secs(3600));
        assert!(_guard.path().exists());
    }

    #[tokio::test]
    async fn prepare_async_masks_secrets_and_remove_async_cleans_file() {
        let (_d, s) = store();
        let raw = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        let saved = s.save("async-notes.txt", raw.as_bytes()).unwrap();

        let prepared = RedactedAttachment::prepare_async(&saved).await.unwrap();
        assert_eq!(prepared.report.count, 1);
        assert_ne!(prepared.path, saved.path);
        let on_disk = std::fs::read_to_string(&prepared.path).unwrap();
        assert!(on_disk.contains("[REDACTED_OPENAI_API_KEY]"), "{on_disk}");
        assert!(!on_disk.contains("abcdef1234567890"));

        let guard = prepared
            .into_guard()
            .expect("redacted file should have guard");
        let temp_path = guard.path().to_path_buf();
        assert!(temp_path.exists());

        guard.remove_async().await;
        assert!(
            !temp_path.exists(),
            "remove_async should delete the temporary file before returning"
        );

        // Clean text and image attachments reuse the original path without creating a guard.
        let clean = s.save("clean-async.txt", b"hello async").unwrap();
        let clean_prepared = RedactedAttachment::prepare_async(&clean).await.unwrap();
        assert_eq!(clean_prepared.report.count, 0);
        assert_eq!(clean_prepared.path, clean.path);
        assert!(clean_prepared.into_guard().is_none());

        let img = s.save("pic-async.png", PNG).unwrap();
        let img_prepared = RedactedAttachment::prepare_async(&img).await.unwrap();
        assert_eq!(img_prepared.report.count, 0);
        assert_eq!(img_prepared.path, img.path);
        assert!(img_prepared.into_guard().is_none());

        // Missing file surfaces as an IO error.
        let missing = SavedAttachment {
            path: s.dir().join("missing-async.txt"),
            name: "missing-async.txt".into(),
            bytes: 1,
            kind: AttachmentKind::Text,
        };
        assert!(matches!(
            RedactedAttachment::prepare_async(&missing).await,
            Err(AttachmentError::Io(_))
        ));
    }

    #[tokio::test]
    async fn guard_drop_inside_tokio_removes_file_without_blocking() {
        let (_d, s) = store();
        let raw = "OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456";
        let saved = s.save("drop-async.txt", raw.as_bytes()).unwrap();

        let prepared = RedactedAttachment::prepare_async(&saved).await.unwrap();
        let temp_path = prepared.path.clone();
        assert!(temp_path.exists());

        drop(prepared);

        // Drop offloads deletion to the blocking pool; wait briefly for it to complete.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while temp_path.exists() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(
            !temp_path.exists(),
            "dropping RedactedFileGuard inside Tokio should delete the temp file via spawn_blocking"
        );
    }

    #[test]
    fn prepare_async_does_not_starve_two_worker_runtime_during_large_redaction() {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        let (_d, s) = store();
        let mut payload = "line of benign log output without secrets\n".repeat(230_000);
        payload.push_str("OPENAI_API_KEY=sk-proj-abcdef1234567890abcdef123456\n");
        payload.truncate(MAX_ATTACHMENT_BYTES);
        let saved = s.save("large-10mb.log", payload.as_bytes()).unwrap();

        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        rt.block_on(async move {
            let max_jitter = Arc::new(Mutex::new(Duration::ZERO));
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let jitter_ref = Arc::clone(&max_jitter);
            let done_ref = Arc::clone(&done);

            let timer = tokio::spawn(async move {
                let mut ticks = 0usize;
                while !done_ref.load(std::sync::atomic::Ordering::Relaxed) || ticks < 5 {
                    let t0 = Instant::now();
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    let jitter = t0.elapsed().saturating_sub(Duration::from_millis(10));
                    let mut peak = jitter_ref.lock().unwrap();
                    if jitter > *peak {
                        *peak = jitter;
                    }
                    ticks += 1;
                    if ticks > 200 {
                        break;
                    }
                }
            });

            let mut jobs = Vec::new();
            for _ in 0..2 {
                let a = saved.clone();
                jobs.push(tokio::spawn(async move {
                    let prepared = RedactedAttachment::prepare_async(&a).await.unwrap();
                    assert_eq!(prepared.report.count, 1);
                    let guard = prepared.into_guard().expect("expected redacted temp file");
                    let path = guard.path().to_path_buf();
                    guard.remove_async().await;
                    assert!(!path.exists());
                }));
            }

            for j in jobs {
                j.await.unwrap();
            }
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            timer.await.unwrap();

            let peak = *max_jitter.lock().unwrap();
            assert!(
                peak < Duration::from_millis(150),
                "2-worker Tokio runtime starved during 10 MB attachment redaction: peak jitter {peak:?}"
            );
        });
    }

    #[test]
    fn bounded_reader_stops_at_max_plus_one_bytes() {
        struct CountingReader {
            remaining: usize,
            bytes_read: usize,
        }

        impl Read for CountingReader {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                let n = buf.len().min(self.remaining);
                buf[..n].fill(b'a');
                self.remaining -= n;
                self.bytes_read += n;
                Ok(n)
            }
        }

        let mut oversized = CountingReader {
            remaining: MAX_ATTACHMENT_BYTES * 5,
            bytes_read: 0,
        };
        let err = read_bounded_reader(&mut oversized, MAX_ATTACHMENT_BYTES).unwrap_err();
        assert!(matches!(
            err,
            AttachmentError::TooLarge {
                limit: MAX_ATTACHMENT_BYTES,
                actual,
            } if actual == MAX_ATTACHMENT_BYTES + 1
        ));
        assert_eq!(
            oversized.bytes_read,
            MAX_ATTACHMENT_BYTES + 1,
            "bounded reader must never read past MAX_ATTACHMENT_BYTES + 1"
        );

        let mut exact = CountingReader {
            remaining: MAX_ATTACHMENT_BYTES,
            bytes_read: 0,
        };
        let ok = read_bounded_reader(&mut exact, MAX_ATTACHMENT_BYTES).unwrap();
        assert_eq!(ok.len(), MAX_ATTACHMENT_BYTES);
        assert_eq!(exact.bytes_read, MAX_ATTACHMENT_BYTES);
    }

    #[test]
    fn read_attachment_file_rejects_oversized_file_before_reading() {
        let dir = tempfile::tempdir().unwrap();

        let oversized_path = dir.path().join("huge.log");
        let file = std::fs::File::create(&oversized_path).unwrap();
        file.set_len((MAX_ATTACHMENT_BYTES + 1) as u64).unwrap();
        drop(file);

        let err = read_attachment_file(&oversized_path).unwrap_err();
        assert!(matches!(
            err,
            AttachmentError::TooLarge {
                limit: MAX_ATTACHMENT_BYTES,
                actual,
            } if actual == MAX_ATTACHMENT_BYTES + 1
        ));

        let ok_path = dir.path().join("small.txt");
        std::fs::write(&ok_path, b"hello bounded world").unwrap();
        assert_eq!(
            read_attachment_file(&ok_path).unwrap(),
            b"hello bounded world"
        );
    }

    #[test]
    fn save_all_with_existing_images_enforces_cumulative_cap_and_writes_zero_files_on_reject() {
        let (_d, s) = store();

        // Save an initial batch of 3 images.
        let initial: Vec<(&str, &[u8])> = vec![("1.png", PNG), ("2.jpg", JPEG), ("3.gif", GIF)];
        let saved = s.save_all_with_existing_images(&initial, 0).unwrap();
        assert_eq!(saved.len(), 3);
        let before = std::fs::read_dir(s.dir()).unwrap().count();
        assert_eq!(before, 3);

        // Adding 2 more images (plus a text file) exceeds MAX_IMAGES (3 + 2 > 4): writes zero files.
        let overflow: Vec<(&str, &[u8])> =
            vec![("notes.txt", b"hello"), ("4.webp", WEBP), ("5.png", PNG)];
        assert!(matches!(
            s.save_all_with_existing_images(&overflow, 3),
            Err(AttachmentError::TooManyImages)
        ));
        assert_eq!(
            std::fs::read_dir(s.dir()).unwrap().count(),
            before,
            "rejected batch must write zero files"
        );

        // Adding 1 more image reaches MAX_IMAGES (3 + 1 == 4): succeeds.
        let fourth = s.save_with_existing_images("4.webp", WEBP, 3).unwrap();
        assert!(fourth.is_image());
        assert_eq!(std::fs::read_dir(s.dir()).unwrap().count(), 4);

        // At MAX_IMAGES (4), adding another image fails and writes nothing.
        assert!(matches!(
            s.save_with_existing_images("5.png", PNG, 4),
            Err(AttachmentError::TooManyImages)
        ));
        assert_eq!(std::fs::read_dir(s.dir()).unwrap().count(), 4);

        // At MAX_IMAGES (4), adding a text file still succeeds.
        let text = s
            .save_with_existing_images("notes.txt", b"still allowed", 4)
            .unwrap();
        assert!(!text.is_image());
        assert_eq!(std::fs::read_dir(s.dir()).unwrap().count(), 5);
    }
}
