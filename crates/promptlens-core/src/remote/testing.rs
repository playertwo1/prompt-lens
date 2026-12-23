//! Servidor HTTP local e dublês dos testes das fontes.

use super::cache::{CipherError, SourceCipher};
use super::lock;
use super::oauth::{RandomError, RandomSource};
use super::vault::{TokenVault, VaultError};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub head: String,
    pub body: String,
}

impl Request {
    pub fn bearer(&self) -> String {
        self.header("authorization")
            .trim_start_matches("Bearer ")
            .to_string()
    }

    pub fn header(&self, name: &str) -> String {
        self.head
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim().to_string())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone)]
pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Fecha a conexão depois de só uma parte do corpo.
    cut: bool,
    hang_up: bool,
}

impl Response {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self::status(200, body)
    }

    pub fn status(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
            cut: false,
            hang_up: false,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn cut(mut self) -> Self {
        self.cut = true;
        self
    }

    /// Fecha sem responder nada.
    pub fn hang_up() -> Self {
        Self {
            hang_up: true,
            ..Self::ok("")
        }
    }
}

pub struct Server {
    addr: SocketAddr,
    pub requests: Arc<Mutex<Vec<Request>>>,
    stopping: Arc<AtomicBool>,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

impl Server {
    pub fn start(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopping = Arc::new(AtomicBool::new(false));
        let (log, stop, handler) = (requests.clone(), stopping.clone(), Arc::new(handler));
        let accepting = thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let (Ok(stream), log, handler) = (stream, log.clone(), handler.clone()) else {
                    continue;
                };
                thread::spawn(move || serve(stream, &log, &*handler));
            }
        });
        Self {
            addr,
            requests,
            stopping,
            accepting: Mutex::new(Some(accepting)),
        }
    }

    /// Responde na ordem da lista.
    pub fn scripted(responses: Vec<Response>) -> Self {
        let queue = Mutex::new(responses.into_iter());
        Self::start(move |_| {
            lock(&queue)
                .next()
                .unwrap_or_else(|| Response::status(599, ""))
        })
    }

    pub fn base(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn count(&self) -> usize {
        lock(&self.requests).len()
    }

    pub fn request(&self, index: usize) -> Request {
        lock(&self.requests)[index].clone()
    }

    /// Fecha a porta: as próximas conexões são recusadas, como sem rede.
    pub fn stop(&self) {
        let Some(accepting) = lock(&self.accepting).take() else {
            return;
        };
        self.stopping.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.addr);
        accepting.join().unwrap();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}

fn serve(mut stream: TcpStream, log: &Mutex<Vec<Request>>, handler: &dyn Fn(&Request) -> Response) {
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    lock(log).push(request.clone());
    let response = handler(&request);
    if response.hang_up {
        return;
    }
    let mut head = format!(
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let end = if response.cut {
        response.body.len() / 2
    } else {
        response.body.len()
    };
    // O cliente pode desistir no meio.
    let _ = stream
        .write_all(head.as_bytes())
        .and_then(|()| stream.write_all(&response.body[..end]));
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    let end = loop {
        let count = stream.read(&mut buffer).ok().filter(|count| *count > 0)?;
        data.extend_from_slice(&buffer[..count]);
        if let Some(at) = data.windows(4).position(|end| end == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let mut first = head.lines().next()?.split(' ');
    let (method, target) = (first.next()?.to_string(), first.next()?.to_string());
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let mut request = Request {
        method,
        path: path.to_string(),
        query: query.to_string(),
        head: head.clone(),
        body: String::new(),
    };
    let length: usize = request.header("content-length").parse().unwrap_or(0);
    while data.len() < end + length {
        let count = stream.read(&mut buffer).ok().filter(|count| *count > 0)?;
        data.extend_from_slice(&buffer[..count]);
    }
    request.body = String::from_utf8_lossy(&data[end..]).into_owned();
    Some(request)
}

/// Cofre em memória.
#[derive(Default)]
pub struct MemoryVault {
    pub values: Mutex<BTreeMap<String, String>>,
    pub broken: AtomicBool,
}

impl MemoryVault {
    fn ready(&self) -> Result<(), VaultError> {
        if self.broken.load(Ordering::SeqCst) {
            Err(VaultError)
        } else {
            Ok(())
        }
    }
}

impl TokenVault for MemoryVault {
    fn get(&self, key: &str) -> Result<Option<String>, VaultError> {
        self.ready()?;
        Ok(lock(&self.values).get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<(), VaultError> {
        self.ready()?;
        lock(&self.values).insert(key.into(), value.into());
        Ok(())
    }
    fn delete(&self, key: &str) -> Result<(), VaultError> {
        self.ready()?;
        lock(&self.values).remove(key);
        Ok(())
    }
}

/// Cifra reversível: basta para provar que o disco não recebe texto plano.
pub struct XorCipher;

impl SourceCipher for XorCipher {
    fn seal(&self, plain: &[u8]) -> Result<Vec<u8>, CipherError> {
        Ok(plain.iter().map(|byte| byte ^ 0x5A).collect())
    }
    fn open(&self, sealed: &[u8]) -> Result<Vec<u8>, CipherError> {
        self.seal(sealed)
    }
}

/// Bytes previsíveis, diferentes a cada chamada.
#[derive(Default)]
pub struct CountingRandom(AtomicU8);

impl RandomSource for CountingRandom {
    fn fill(&self, out: &mut [u8]) -> Result<(), RandomError> {
        out.fill(self.0.fetch_add(1, Ordering::SeqCst));
        Ok(())
    }
}
