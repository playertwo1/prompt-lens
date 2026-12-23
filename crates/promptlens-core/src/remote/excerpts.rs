//! Trechos selecionáveis de uma fonte e a identidade dos anexos que nascem deles.

/// Tamanho em que um parágrafo sem quebras vira mais de um trecho, em unidades UTF-16 como no Android.
const MAX_EXCERPT_UNITS: usize = 1_200;
const GAP: &str = "[…]";

/// Divide o texto em trechos: parágrafos, e linhas quando o parágrafo é longo demais.
pub fn excerpts_of(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    let mut paragraphs: Vec<Vec<&str>> = vec![Vec::new()];
    for line in text.split('\n') {
        if line.trim_matches([' ', '\t']).is_empty() {
            paragraphs.push(Vec::new());
        } else if let Some(current) = paragraphs.last_mut() {
            current.push(line);
        }
    }
    paragraphs
        .into_iter()
        .map(|lines| lines.join("\n"))
        .flat_map(|paragraph| {
            if units(&paragraph) <= MAX_EXCERPT_UNITS {
                vec![paragraph]
            } else {
                split_long(&paragraph)
            }
        })
        .map(|excerpt| excerpt.trim_end().to_string())
        .filter(|excerpt| !excerpt.trim().is_empty())
        .collect()
}

/// Junta os trechos escolhidos na ordem do documento e marca onde algo ficou de fora.
pub fn join_excerpts(excerpts: &[String], selected: &[usize]) -> String {
    let mut out = String::new();
    let mut previous = None;
    for (index, excerpt) in excerpts.iter().enumerate() {
        if !selected.contains(&index) {
            continue;
        }
        if let Some(previous) = previous {
            out.push_str("\n\n");
            if previous + 1 != index {
                out.push_str(GAP);
                out.push_str("\n\n");
            }
        }
        out.push_str(excerpt);
        previous = Some(index);
    }
    out
}

fn units(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

fn split_long(paragraph: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for line in paragraph.split('\n') {
        for piece in chunks(line) {
            if !current.is_empty() && units(&current) + units(piece) > MAX_EXCERPT_UNITS {
                out.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push('\n');
            }
            current.push_str(piece);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Pedaços da linha sem dividir um caractere.
fn chunks(line: &str) -> Vec<&str> {
    let (mut out, mut start, mut size) = (Vec::new(), 0, 0);
    for (index, ch) in line.char_indices() {
        if size + ch.len_utf16() > MAX_EXCERPT_UNITS {
            out.push(&line[start..index]);
            (start, size) = (index, 0);
        }
        size += ch.len_utf16();
    }
    out.push(&line[start..]);
    out
}

/// Identificador de um anexo que nasceu de uma fonte: o vínculo e se a pessoa aceitou uma cópia sem rede.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceAttachmentId {
    pub source_id: String,
    pub stale_accepted: bool,
    pub nonce: String,
}

impl SourceAttachmentId {
    pub(super) const PREFIX: &'static str = "fonte:";

    /// Texto guardado como id do anexo.
    pub fn encode(&self) -> String {
        let mode = if self.stale_accepted {
            "copia"
        } else {
            "atual"
        };
        format!("{}{mode}:{}:{}", Self::PREFIX, self.source_id, self.nonce)
    }

    /// Nulo quando o anexo não veio de uma fonte.
    pub fn parse(id: &str) -> Option<Self> {
        let mut parts = id.strip_prefix(Self::PREFIX)?.split(':');
        let (mode, source_id, nonce) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            source_id: source_id.to_string(),
            stale_accepted: mode == "copia",
            nonce: nonce.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_by_paragraph_and_marks_gaps() {
        let parts = excerpts_of("\u{FEFF}Um\r\n\r\nDois\nlinhas\n\n\n\nTrês\n");
        assert_eq!(parts, ["Um", "Dois\nlinhas", "Três"]);
        assert_eq!(join_excerpts(&parts, &[2, 0]), "Um\n\n[…]\n\nTrês");
        assert_eq!(join_excerpts(&parts, &[0, 1]), "Um\n\nDois\nlinhas");
        assert_eq!(join_excerpts(&parts, &[]), "");
    }

    #[test]
    fn long_paragraph_keeps_every_character() {
        let text = format!("a{}", "😀".repeat(2_000));
        let parts = excerpts_of(&text);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|part| units(part) <= MAX_EXCERPT_UNITS));
        assert_eq!(parts.concat(), text);
    }

    #[test]
    fn attachment_id_round_trips_and_ignores_common_ids() {
        let id = SourceAttachmentId {
            source_id: "f1".into(),
            stale_accepted: true,
            nonce: "x".into(),
        };
        assert_eq!(SourceAttachmentId::parse(&id.encode()), Some(id));
        for other in ["7f0c-uuid", "fonte:atual:f1", "fonte:atual:f1:n:x"] {
            assert_eq!(SourceAttachmentId::parse(other), None);
        }
    }
}
