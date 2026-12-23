//! Retorno do navegador em `http://127.0.0.1:<porta efêmera>`: uma resposta válida e a porta fecha.

use super::vault::SecretText;
use reqwest::Url;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;

const MAX_HEAD_BYTES: usize = 16 * 1024;
const MAX_OPEN_CONNECTIONS: usize = 16;
const IO_TIMEOUT: Duration = Duration::from_secs(5);

/// HTML completo que a pessoa vê no navegador ao voltar. O texto é da interface.
#[derive(Debug, Clone, Default)]
pub struct ReturnPage {
    pub accepted: String,
    pub refused: String,
}

/// O que o navegador trouxe de volta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Answer {
    Code {
        code: SecretText,
        picked: Vec<String>,
    },
    /// A pessoa recusou ou cancelou na tela do Google.
    Denied,
    /// O Google devolveu outro erro.
    Failed,
}

pub(super) struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    /// Abre uma porta livre, só para este computador.
    pub async fn bind() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        Ok(Self { listener, port })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Espera a resposta com o `state` deste pedido. As demais são recusadas e não encerram a espera.
    pub async fn answer(self, state: &str, page: &ReturnPage) -> Answer {
        let listener = self.listener;
        let mut open = JoinSet::new();
        loop {
            // Em paralelo: o navegador costuma abrir conexões ociosas antes da que traz a resposta.
            tokio::select! {
                accepted = listener.accept(), if open.len() < MAX_OPEN_CONNECTIONS => match accepted {
                    Ok((stream, _)) => { open.spawn(read_target(stream)); }
                    Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                },
                Some(done) = open.join_next(), if !open.is_empty() => {
                    let Ok(Some((stream, target))) = done else { continue };
                    match parse(&target, state) {
                        Parsed::Other => reply(stream, "404 Not Found", "").await,
                        Parsed::Refused => reply(stream, "400 Bad Request", &page.refused).await,
                        Parsed::Valid(answer) => {
                            // Fecha antes de responder: uma segunda resposta não tem mais quem a receba.
                            drop(listener);
                            drop(open);
                            let body = if matches!(answer, Answer::Code { .. }) { &page.accepted } else { &page.refused };
                            reply(stream, "200 OK", body).await;
                            return answer;
                        }
                    }
                }
            }
        }
    }
}

/// Alvo da primeira linha de um GET.
async fn read_target(mut stream: TcpStream) -> Option<(TcpStream, String)> {
    let read = async {
        let mut head = Vec::new();
        let mut buffer = [0; 2048];
        while !head.windows(4).any(|end| end == b"\r\n\r\n") {
            let count = stream.read(&mut buffer).await.ok()?;
            if count == 0 || head.len() + count > MAX_HEAD_BYTES {
                return None;
            }
            head.extend_from_slice(&buffer[..count]);
        }
        let line = String::from_utf8(head.split(|byte| *byte == b'\r').next()?.to_vec()).ok()?;
        let mut parts = line.split(' ');
        (parts.next()? == "GET").then(|| parts.next().map(str::to_string))?
    };
    let target = tokio::time::timeout(IO_TIMEOUT, read).await.ok()??;
    Some((stream, target))
}

enum Parsed {
    Valid(Answer),
    Refused,
    Other,
}

fn parse(target: &str, state: &str) -> Parsed {
    let Ok(url) = Url::parse(&format!("http://127.0.0.1{target}")) else {
        return Parsed::Other;
    };
    if url.path() != "/" || url.query().is_none() {
        return Parsed::Other;
    }
    let all = |name: &str| -> Vec<String> {
        url.query_pairs()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .collect()
    };
    if all("state") != [state] {
        return Parsed::Refused;
    }
    match (all("code").as_slice(), all("error").as_slice()) {
        ([code], []) if !code.trim().is_empty() => Parsed::Valid(Answer::Code {
            code: SecretText::new(code),
            picked: picked_ids(&all("picked_file_ids").join(",")),
        }),
        ([], [error]) if error == "access_denied" => Parsed::Valid(Answer::Denied),
        ([], [_]) => Parsed::Valid(Answer::Failed),
        _ => Parsed::Refused,
    }
}

/// Ids separados por vírgula, sem repetição e só no formato do Drive.
fn picked_ids(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in raw.split(',').map(str::trim) {
        if super::drive::is_valid_file_id(id) && !out.iter().any(|seen| seen == id) {
            out.push(id.to_string());
        }
    }
    out
}

async fn reply(mut stream: TcpStream, status: &str, body: &str) {
    let text = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    // A página é cortesia: se o navegador já fechou, a autorização continua valendo.
    let _ = tokio::time::timeout(IO_TIMEOUT, async {
        stream.write_all(text.as_bytes()).await?;
        stream.shutdown().await
    })
    .await;
}
