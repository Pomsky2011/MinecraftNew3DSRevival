//! The player's skin and cape, fetched on the console (DESIGN.md §13, 2026-10-25) through the
//! 3DS's own HTTP service, `httpc`: the session server's profile for the account's UUID, then the
//! textures it names, and OptiFine's cape for the name. Fetched files are cached on the SD card
//! and used when a fetch fails.
//!
//! Mojang's servers speak only TLS 1.2 with ECDHE suites or TLS 1.3, which the console's own TLS
//! can't complete a handshake with (even with certificate checks off, it fails: tried on hardware
//! 2025-10-25). So `https` requests run TLS in software, rustls with a RustCrypto provider, over
//! a plain socket, checking the chain against DigiCert Global Root G2. `http` ones go through
//! `httpc`.

use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use n3dsr_assets::image::Image;
use n3dsr_assets::skin;
use serde::Deserialize;

/// DigiCert Global Root G2, as published by DigiCert (DER).
const DIGICERT_GLOBAL_ROOT_G2: &[u8] = include_bytes!("../certs/digicert_global_root_g2.der");
/// Skins and capes are small; anything bigger isn't one.
const LIMIT: usize = 1 << 20;
const REDIRECTS: u32 = 5;
const CHUNK: usize = 0x4000;
/// TLS in software, and the big integers its signatures are checked with, are stack-hungry.
const STACK: usize = 0x80000;
const TIMEOUT: Duration = Duration::from_secs(15);
/// An app's main thread has 0x30; the fetch yields to it.
const PRIORITY: i32 = 0x31;
/// App threads go on cores 2 and 3 (DESIGN.md §4.4.1).
const CORE: i32 = 2;

/// Who the player is: what `n3dsr-build` took from the proof (`account.json`).
#[derive(Deserialize)]
pub struct Account {
    pub name: String,
    pub uuid: String,
}

impl Account {
    pub fn load() -> Result<Self, String> {
        let file = format!("{}account.json", crate::data::root());
        let text = fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
        serde_json::from_str(&text).map_err(|e| format!("{file}: {e}"))
    }
}

/// What a fetch found: each texture as an `N3TX` page the viewer can load, and how it went.
#[derive(Default)]
pub struct PlayerTextures {
    pub slim: bool,
    pub skin: Option<Vec<u8>>,
    pub mojang_cape: Option<Vec<u8>>,
    pub optifine_cape: Option<Vec<u8>>,
    /// One line each for what failed or came from the cache.
    pub notes: Vec<String>,
}

/// Starts fetching `account`'s textures on a thread of its own; the result comes through the
/// receiver.
pub fn start(account: Account) -> Receiver<PlayerTextures> {
    let (send, receive) = mpsc::channel();
    spawn(Box::new(move || {
        let _ = send.send(fetch(&account));
    }));
    receive
}

type Job = Box<dyn FnOnce() + Send>;

/// Rust's std can't choose a thread's core on the 3DS, so this thread is libctru's.
fn spawn(job: Job) {
    let job = Box::into_raw(Box::new(job));
    // SAFETY: `run` takes the box back exactly once; a thread that couldn't be made gives it
    // back below.
    unsafe {
        let thread = ctru_sys::threadCreate(Some(run), job.cast(), STACK, PRIORITY, CORE, true);
        if thread.is_null() {
            drop(Box::from_raw(job));
        }
    }
}

unsafe extern "C" fn run(job: *mut c_void) {
    // SAFETY: `spawn` made it with `Box::into_raw` and hands it over once.
    let job = unsafe { Box::from_raw(job.cast::<Job>()) };
    job();
}

/// A URL's host, for notes that must fit the bottom screen.
fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

fn cache_dir(account: &Account) -> PathBuf {
    PathBuf::from(format!("sdmc:/3ds/n3dsr/cache/{}", account.uuid))
}

fn fetch(account: &Account) -> PlayerTextures {
    let mut found = PlayerTextures::default();
    // Sockets (the secure requests') need the console's socket service.
    let _sockets = match ctru::services::soc::Soc::new() {
        Ok(soc) => Some(soc),
        Err(e) => {
            found.notes.push(format!("no sockets: {e}"));
            None
        }
    };
    let cache = cache_dir(account);
    let _ = fs::create_dir_all(&cache);
    let http = match Http::new() {
        Ok(http) => Some(http),
        Err(e) => {
            found.notes.push(format!("no HTTP service: {e}"));
            None
        }
    };
    let get = |url: &str, notes: &mut Vec<String>| {
        http.as_ref().and_then(|h| match h.get(url) {
            Ok(body) => Some(body),
            Err(e) => {
                notes.push(format!("{}: {e}", host(url)));
                None
            }
        })
    };

    let uuid = account.uuid.replace('-', "");
    let profile = get(
        &format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}"),
        &mut found.notes,
    );
    let textures = profile.as_deref().and_then(|body| {
        skin::parse_profile(&String::from_utf8_lossy(body))
            .map_err(|e| found.notes.push(format!("profile: {e}")))
            .ok()
    });
    // The profile's own name, if renamed since the proof; OptiFine goes by name.
    let name = profile
        .as_deref()
        .and_then(|body| serde_json::from_slice::<HashMap<String, serde_json::Value>>(body).ok())
        .and_then(|p| p.get("name")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| account.name.clone());

    // A texture is the fresh fetch, when the profile was read, else the cache's.
    let mut skin_png = None;
    let mut mojang_png = None;
    if let Some(textures) = &textures {
        found.slim = textures.slim;
        let _ = fs::write(cache.join("slim"), [u8::from(textures.slim)]);
        skin_png = textures
            .skin
            .as_deref()
            .and_then(|url| get(url, &mut found.notes));
        mojang_png = textures
            .cape
            .as_deref()
            .and_then(|url| get(url, &mut found.notes));
        store(&cache, "skin.png", skin_png.as_deref());
        // An account with no Mojang cape (now) has none cached either.
        if textures.cape.is_none() {
            let _ = fs::remove_file(cache.join("cape.png"));
        } else {
            store(&cache, "cape.png", mojang_png.as_deref());
        }
    } else if let Ok(slim) = fs::read(cache.join("slim")) {
        found.slim = slim == [1];
    }
    // OptiFine answers 404 for a name with no cape; only a missing answer keeps the cache's.
    let optifine = http
        .as_ref()
        .map(|h| h.get(&format!("http://s.optifine.net/capes/{name}.png")));
    let optifine_png = match optifine {
        Some(Ok(body)) => {
            store(&cache, "optifine_cape.png", Some(&body));
            Some(body)
        }
        Some(Err(Error::Status(404))) => {
            let _ = fs::remove_file(cache.join("optifine_cape.png"));
            None
        }
        Some(Err(e)) => {
            found.notes.push(format!("OptiFine cape: {e}"));
            None
        }
        None => None,
    };

    let mut cached = |png: Option<Vec<u8>>, file: &str, label: &str| match png {
        Some(png) => Some(png),
        None => fs::read(cache.join(file)).ok().inspect(|_| {
            found.notes.push(format!("{label}: from the cache"));
        }),
    };
    let skin_png = cached(skin_png, "skin.png", "skin");
    let mojang_png = cached(mojang_png, "cape.png", "cape");
    let optifine_png = cached(optifine_png, "optifine_cape.png", "OptiFine cape");

    found.skin = skin_png.and_then(|png| {
        page_of(&png, |image| skin::process_skin(image))
            .map_err(|e| found.notes.push(format!("skin: {e}")))
            .ok()
    });
    found.mojang_cape = mojang_png.and_then(|png| {
        page_of(&png, Ok)
            .map_err(|e| found.notes.push(format!("cape: {e}")))
            .ok()
    });
    found.optifine_cape = optifine_png.and_then(|png| {
        page_of(&png, |image| Ok(skin::optifine_cape(&image)))
            .map_err(|e| found.notes.push(format!("OptiFine cape: {e}")))
            .ok()
    });
    // The whole story for whoever reads the SD card.
    let _ = fs::write(cache.join("notes.txt"), found.notes.join("\n"));
    found
}

/// A PNG, put through `process`, as an `N3TX` page.
fn page_of(
    png: &[u8],
    process: impl FnOnce(Image) -> Result<Image, String>,
) -> Result<Vec<u8>, String> {
    let image = Image::decode_png(png).map_err(|e| e.to_string())?;
    Ok(skin::page(&process(image)?).to_bytes())
}

fn store(dir: &std::path::Path, file: &str, body: Option<&[u8]>) {
    if let Some(body) = body {
        let _ = fs::write(dir.join(file), body);
    }
}

/// Why a request failed.
#[derive(Debug)]
pub enum Error {
    /// The server answered, not with success.
    Status(u32),
    /// A service call failed, with libctru's result code.
    Service(&'static str, i32),
    TooBig,
    Redirects,
    /// A secure request failed: the socket, the handshake, the certificates or the reply.
    Tls(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Status(code) => write!(f, "HTTP {code}"),
            Self::Service(call, code) => {
                write!(f, "{call} failed: {:#010x}", *code as u32)?;
                // 3dbrew's SSL and HTTP result descriptions, for what a first run is likely to hit.
                match *code as u32 {
                    0xD8A0_A03C => write!(f, " (server's root certificate not trusted)"),
                    0xD820_A069 => write!(f, " (timed out)"),
                    0xD840_A028 => write!(f, " (not found)"),
                    _ => Ok(()),
                }
            }
            Self::TooBig => write!(f, "larger than {LIMIT} bytes"),
            Self::Redirects => write!(f, "too many redirects"),
            Self::Tls(what) => write!(f, "{what}"),
        }
    }
}

/// The `httpc` service, up for as long as this lives.
struct Http;

impl Http {
    fn new() -> Result<Self, String> {
        // SAFETY: a plain service call.
        let result = unsafe { ctru_sys::httpcInit(0) };
        if ctru_sys::R_FAILED(result) {
            return Err(format!("{:#010x}", result as u32));
        }
        Ok(Self)
    }

    /// The body of a successful GET of `url`, following redirects.
    fn get(&self, url: &str) -> Result<Vec<u8>, Error> {
        let mut url = url.to_owned();
        for _ in 0..REDIRECTS {
            let answer = if url.starts_with("https:") {
                secure_once(&url)?
            } else {
                self.once(&url)?
            };
            match answer {
                Answer::Body(body) => return Ok(body),
                Answer::Redirect(to) => url = to,
            }
        }
        Err(Error::Redirects)
    }

    fn once(&self, url: &str) -> Result<Answer, Error> {
        fn check(call: &'static str, result: i32) -> Result<(), Error> {
            if ctru_sys::R_FAILED(result) {
                Err(Error::Service(call, result))
            } else {
                Ok(())
            }
        }
        let c_url = CString::new(url).map_err(|_| Error::Service("a URL with a NUL", -1))?;
        let mut context = Context::open(&c_url)?;
        let context = &mut context.0;
        // SAFETY: `context` is open until `Context` drops; every pointer outlives its call.
        unsafe {
            check(
                "httpcSetKeepAlive",
                ctru_sys::httpcSetKeepAlive(context, ctru_sys::HTTPC_KEEPALIVE_DISABLED),
            )?;
            check(
                "httpcAddRequestHeaderField",
                ctru_sys::httpcAddRequestHeaderField(
                    context,
                    c"User-Agent".as_ptr(),
                    c"n3dsr".as_ptr(),
                ),
            )?;
            check("httpcBeginRequest", ctru_sys::httpcBeginRequest(context))?;
            let mut status = 0;
            check(
                "httpcGetResponseStatusCode",
                ctru_sys::httpcGetResponseStatusCode(context, &mut status),
            )?;
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let mut location = [0u8; 512];
                check(
                    "httpcGetResponseHeader",
                    ctru_sys::httpcGetResponseHeader(
                        context,
                        c"Location".as_ptr(),
                        location.as_mut_ptr().cast(),
                        location.len() as u32,
                    ),
                )?;
                let end = location
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(location.len());
                return Ok(Answer::Redirect(
                    String::from_utf8_lossy(&location[..end]).into_owned(),
                ));
            }
            if status != 200 {
                return Err(Error::Status(status));
            }
            let mut body = Vec::new();
            loop {
                let at = body.len();
                body.resize(at + CHUNK, 0);
                let mut read = 0;
                let result = ctru_sys::httpcDownloadData(
                    context,
                    body[at..].as_mut_ptr(),
                    CHUNK as u32,
                    &mut read,
                );
                body.truncate(at + read as usize);
                if body.len() > LIMIT {
                    return Err(Error::TooBig);
                }
                if result as u32 != ctru_sys::HTTPC_RESULTCODE_DOWNLOADPENDING {
                    check("httpcDownloadData", result)?;
                    return Ok(Answer::Body(body));
                }
            }
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        // SAFETY: matches `httpcInit`.
        unsafe { ctru_sys::httpcExit() };
    }
}

/// One GET of an `https` URL, over TLS run here. HTTP/1.0 with the connection closed after, so the
/// body is whatever follows the headers, never chunked.
fn secure_once(url: &str) -> Result<Answer, Error> {
    let tls = |what: &str| {
        let what = what.to_owned();
        move |e: &dyn std::fmt::Display| Error::Tls(format!("{what}: {e}"))
    };
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| Error::Tls("not an https URL".into()))?;
    let (host, path) = rest
        .split_once('/')
        .map_or((rest, "/".to_owned()), |(h, p)| (h, format!("/{p}")));
    let address = (host, 443)
        .to_socket_addrs()
        .map_err(|e| tls("resolving")(&e))?
        .next()
        .ok_or_else(|| Error::Tls("resolving: no address".into()))?;
    let mut tcp =
        TcpStream::connect_timeout(&address, TIMEOUT).map_err(|e| tls("connecting")(&e))?;
    tcp.set_read_timeout(Some(TIMEOUT))
        .map_err(|e| tls("socket")(&e))?;
    tcp.set_write_timeout(Some(TIMEOUT))
        .map_err(|e| tls("socket")(&e))?;

    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(rustls::pki_types::CertificateDer::from(
            DIGICERT_GLOBAL_ROOT_G2.to_vec(),
        ))
        .map_err(|e| tls("root certificate")(&e))?;
    let config =
        rustls::ClientConfig::builder_with_provider(Arc::new(rustls_rustcrypto::provider()))
            .with_safe_default_protocol_versions()
            .map_err(|e| tls("protocol versions")(&e))?
            .with_root_certificates(roots)
            .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(host.to_owned())
        .map_err(|e| tls("server name")(&e))?;
    let mut connection =
        rustls::ClientConnection::new(Arc::new(config), name).map_err(|e| tls("handshake")(&e))?;
    let mut stream = rustls::Stream::new(&mut connection, &mut tcp);
    write!(
        stream,
        "GET {path} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: n3dsr\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| tls("request")(&e))?;

    let mut reply = Vec::new();
    let mut chunk = [0u8; CHUNK];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                reply.extend_from_slice(&chunk[..n]);
                if reply.len() > LIMIT + 4096 {
                    return Err(Error::TooBig);
                }
            }
            // A server that closes without saying so ends the reply as well.
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !reply.is_empty() => break,
            Err(e) => return Err(tls("reading")(&e)),
        }
    }
    let split = reply
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| Error::Tls("reply: no end of headers".into()))?;
    let head = String::from_utf8_lossy(&reply[..split]);
    let mut lines = head.lines();
    let status: u32 = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| Error::Tls("reply: no status".into()))?;
    if matches!(status, 301 | 302 | 303 | 307 | 308) {
        let location = lines
            .filter_map(|l| l.split_once(':'))
            .find(|(name, _)| name.eq_ignore_ascii_case("location"))
            .map(|(_, value)| value.trim().to_owned())
            .ok_or_else(|| Error::Tls("redirect with no Location".into()))?;
        return Ok(Answer::Redirect(location));
    }
    if status != 200 {
        return Err(Error::Status(status));
    }
    let body = reply[split + 4..].to_vec();
    if body.len() > LIMIT {
        return Err(Error::TooBig);
    }
    Ok(Answer::Body(body))
}

enum Answer {
    Body(Vec<u8>),
    Redirect(String),
}

/// An open request, closed when this drops.
struct Context(ctru_sys::httpcContext);

impl Context {
    fn open(url: &CString) -> Result<Self, Error> {
        let mut context = std::mem::MaybeUninit::<ctru_sys::httpcContext>::zeroed();
        // SAFETY: `httpcOpenContext` fills `context`, the default proxy asked for.
        let result = unsafe {
            ctru_sys::httpcOpenContext(
                context.as_mut_ptr(),
                ctru_sys::HTTPC_METHOD_GET,
                url.as_ptr(),
                1,
            )
        };
        if ctru_sys::R_FAILED(result) {
            return Err(Error::Service("httpcOpenContext", result));
        }
        // SAFETY: opened above.
        Ok(Self(unsafe { context.assume_init() }))
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: opened by `Context::open`.
        let _ = unsafe { ctru_sys::httpcCloseContext(&mut self.0) };
    }
}
