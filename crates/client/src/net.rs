//! The player's skin and cape, fetched on the console (DESIGN.md §13, 2026-10-25) through the
//! 3DS's own HTTP service, `httpc`: the session server's profile for the account's UUID, then the
//! textures it names, and OptiFine's cape for the name. Fetched files are cached on the SD card
//! and used when a fetch fails.
//!
//! Mojang's servers speak only TLS 1.2 with ECDHE suites (checked from a PC), chained to DigiCert
//! Global Root G2, which the console doesn't know: it's added to each secure request. Whether the
//! console's TLS stack takes those suites is what the first run on hardware shows.

use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use n3dsr_assets::image::Image;
use n3dsr_assets::skin;
use serde::Deserialize;

/// DigiCert Global Root G2, as published by DigiCert (DER).
const DIGICERT_GLOBAL_ROOT_G2: &[u8] = include_bytes!("../certs/digicert_global_root_g2.der");
/// Skins and capes are small; anything bigger isn't one.
const LIMIT: usize = 1 << 20;
const REDIRECTS: u32 = 5;
const CHUNK: usize = 0x4000;
const STACK: usize = 0x10000;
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

fn cache_dir(account: &Account) -> PathBuf {
    PathBuf::from(format!("sdmc:/3ds/n3dsr/cache/{}", account.uuid))
}

fn fetch(account: &Account) -> PlayerTextures {
    let mut found = PlayerTextures::default();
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
                notes.push(format!("{url}: {e}"));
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
            match self.once(&url)? {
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
            if url.starts_with("https:") {
                check(
                    "httpcAddTrustedRootCA",
                    ctru_sys::httpcAddTrustedRootCA(
                        context,
                        DIGICERT_GLOBAL_ROOT_G2.as_ptr(),
                        DIGICERT_GLOBAL_ROOT_G2.len() as u32,
                    ),
                )?;
            }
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
