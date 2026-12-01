//! The ownership check and the proof it writes (DESIGN.md §2.2, §3.1).
//!
//! The check is the one online-mode servers make: the client tells Mojang's session server it is
//! joining a server ID (`joinServer`), and the "server", here us, asks whether that account did
//! (`hasJoinedServer`). Both are vanilla's own calls; the access token goes only to `joinServer`,
//! as when joining a server, and is never stored or logged.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha1_smol::Sha1;

use std::io::Read;

use crate::java::{
    self, FabricLoader, GameFolders, Instant, JObject, Minecraft, ModContainer, SharedConstants, Uuid, ZipFile,
};

/// Bumped when the proof's shape changes, so `lcer-build` can tell. 2 added `game_directory`; 3
/// `java`, `classpath`, `game_intermediary` and `mod_jar`, for the entity model helper (§3.8); 4
/// hashes with SHA-256, not SHA-1, whose collisions can be made (the build runs these jars).
const FORMAT: u32 = 4;

/// The mod's id in `fabric.mod.json`.
const MOD_ID: &str = "lcer-export";

/// The client jar's one class Mojang never obfuscates: the game's entrypoint.
const CLIENT_MAIN: &str = "net/minecraft/client/main/Main.class";

#[derive(Serialize)]
struct Proof {
    format: u32,
    release: String,
    account: Account,
    checked_at: String,
    /// Where `options.txt` and `resourcepacks/` are, for the resource packs (DESIGN.md §3.5).
    game_directory: String,
    client_jar: File,
    assets: Assets,
    /// The Java the game runs on, which `lcer-build` runs the entity model helper on.
    java: JavaRuntime,
    /// This mod's jar, which holds the helper.
    mod_jar: File,
    // Then, added as JSON text (see `hashed_array`): `classpath`, every jar the game was started
    // with (the launcher's libraries and the client jar), and `game_intermediary`, Fabric's copy of
    // the game in intermediary names, which the helper runs against.
}

#[derive(Serialize)]
struct JavaRuntime {
    /// `java.home`: `bin/java` (`bin\java.exe` on Windows) is the JVM.
    home: String,
    version: String,
}

#[derive(Serialize)]
struct Account {
    name: String,
    uuid: String,
}

#[derive(Serialize)]
struct File {
    path: String,
    sha256: String,
}

#[derive(Serialize)]
struct Assets {
    /// The launcher's asset store: `indexes/<index>.json` and `objects/<hash prefix>/<hash>`.
    directory: String,
    index: String,
    index_sha256: String,
}

/// Runs the check and writes the proof, returning its path, or why there's no proof.
pub fn check_and_write() -> Result<String, String> {
    let (minecraft, release) = unsafe {
        let minecraft = &*Minecraft::get_instance();
        let release = java::rstr((*SharedConstants::get_current_version()).id()).unwrap_or_default();
        (minecraft, release)
    };
    let started = java::millis();
    java::log(&format!("Checking ownership for Minecraft {release}"));
    let (name, uuid) = unsafe { verify_ownership(minecraft)? };
    java::log(&format!("Mojang confirmed that {name} ({uuid}) owns the game"));

    java::log("Finding the client jar on the classpath");
    let client_jar = find_client_jar().ok_or("couldn't find the client jar on the classpath")?;
    let folders = game_folders().ok_or("the game's folders weren't recorded")?;
    let (game_dir, assets_dir, index) = folders;
    java::log(&format!("Game directory: {game_dir}"));
    java::log(&format!("Assets: {assets_dir}, index {index}"));
    let index_file = Path::new(&assets_dir).join("indexes").join(format!("{index}.json"));
    java::log(&format!("Client jar: {client_jar}"));
    let client_jar = File {
        sha256: sha256_of(Path::new(&client_jar))?,
        path: client_jar,
    };
    // Every jar is hashed here, where the game has them open; some 130 MB, half a minute. Nothing
    // here owns a list: in a library the backend has no drop for a Vec of anything but bytes, nor
    // for a consuming iterator, so a list is walked as borrowed text and written out as JSON text.
    let classpath = java::property("java.class.path").unwrap_or_default();
    let separator = java::property("path.separator").unwrap_or_else(|| ":".into());
    let jars = classpath
        .split(separator.as_str())
        .filter(|entry| entry.ends_with(".jar") && Path::new(entry).is_file())
        .count();
    java::log(&format!("Hashing the {jars} jars the game was started with"));
    let classpath = hashed_array(
        classpath
            .split(separator.as_str())
            .filter(|entry| entry.ends_with(".jar") && Path::new(entry).is_file()),
        &client_jar,
    )?;
    java::log("Finding Fabric's copy of the game (intermediary names), for the entity model helper");
    let game_intermediary = hashed_array(mod_jars("minecraft")?.split('\0'), &client_jar)?;
    let mod_jar = mod_jars(MOD_ID)?.split('\0').next().unwrap_or_default().to_owned();
    java::log(&format!("This mod's jar (it holds the helper): {mod_jar}"));
    let mod_jar = File {
        sha256: sha256_of(Path::new(&mod_jar))?,
        path: mod_jar,
    };
    java::log(&format!("Asset index: {}", index_file.display()));
    let index_sha256 = sha256_of(&index_file)?;
    let java_home = java::property("java.home").ok_or("java.home isn't set")?;
    let java_version = java::property("java.version").unwrap_or_default();
    java::log(&format!("Java {java_version} at {java_home}"));

    let proof = Proof {
        format: FORMAT,
        release: release.clone(),
        account: Account { name, uuid },
        checked_at: java::display(Instant::now() as *mut JObject),
        game_directory: game_dir,
        client_jar,
        assets: Assets {
            index_sha256,
            directory: assets_dir,
            index,
        },
        java: JavaRuntime {
            home: java_home,
            version: java_version,
        },
        mod_jar,
    };

    let path = proofs_dir()?.join(format!("{release}.json"));
    java::log(&format!("Writing the proof to {}", path.display()));
    let mut text = serde_json::to_string_pretty(&proof).map_err(|e| e.to_string())?;
    // The lists go in before the closing brace.
    let end = text.rfind('}').ok_or("the proof didn't serialise as an object")?;
    text.truncate(end);
    let fields = format!(",\n  \"classpath\": {classpath},\n  \"game_intermediary\": {game_intermediary}\n}}\n");
    text = text.trim_end().to_owned() + &fields;
    write_atomically(&path, text.as_bytes())?;
    java::log(&format!(
        "Done in {}: proof written ({} bytes)",
        seconds(java::millis() - started),
        text.len()
    ));
    Ok(path.display().to_string())
}

/// Asks Mojang, as an online-mode server would, whether the signed-in account owns the game.
/// Returns its name and UUID.
unsafe fn verify_ownership(minecraft: &Minecraft) -> Result<(String, String), String> {
    unsafe {
        let user = &*minecraft.get_user();
        let sessions = &*(*minecraft.services()).session_service();
        let profile_id = user.get_profile_id();

        // A server ID only we know, so a stale "joined" record from elsewhere can't answer for us.
        let nonce = java::display(Uuid::random_uuid() as *mut JObject);
        let server_id = Sha1::from(nonce).digest().to_string();
        let server_id = java::jstr(&server_id);

        // The access token goes to Mojang here and nowhere else; it's never logged.
        java::log("Telling Mojang's session server this account is joining a server only we know");
        sessions.join_server(profile_id, user.get_access_token(), server_id);
        // No address: like an online-mode server without prevent-proxy-connections.
        let no_address = java::java_null() as *mut java::InetAddress;
        java::log("Asking Mojang, as that server would, whether the account joined it");
        let result = sessions.has_joined_server(user.get_name(), server_id, no_address);
        if java::null(result as *mut JObject) {
            java::log("Mojang didn't confirm the session");
            return Err("Mojang didn't confirm this session; is the game signed in?".into());
        }
        let confirmed = (*result).profile();
        if !(*((*confirmed).id() as *mut JObject)).equals(profile_id as *mut JObject) {
            return Err("Mojang confirmed a different account than the one signed in".into());
        }
        Ok((java::rstr(user.get_name()).unwrap_or_default(), java::display(profile_id as *mut JObject)))
    }
}

/// `[{"path": …, "sha256": …}, …]`, each jar hashed (the client jar's hash reused), as JSON text.
fn hashed_array<'a>(paths: impl Iterator<Item = &'a str>, client_jar: &File) -> Result<String, String> {
    let mut out = String::from("[");
    for path in paths {
        let sha256 = if path == client_jar.path {
            java::log(&format!("{path}: the client jar, already hashed"));
            client_jar.sha256.clone()
        } else {
            sha256_of(Path::new(path))?
        };
        if out.len() > 1 {
            out.push_str(", ");
        }
        out.push_str(&format!("{{\"path\": {}, \"sha256\": {}}}", json(path), json(&sha256)));
    }
    out.push(']');
    Ok(out)
}

/// A string as JSON, quoted and escaped.
fn json(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// The jars Fabric loaded a mod from, NUL-separated (a path can't hold NUL): for `minecraft`, its
/// own remapped copy of the game.
fn mod_jars(id: &str) -> Result<String, String> {
    unsafe {
        let loader = &*FabricLoader::get_instance();
        let container = (*loader.get_mod_container(java::jstr(id))).or_else(java::java_null());
        if java::null(container) {
            return Err(format!("Fabric has no mod {id}"));
        }
        let origin = &*(*(container as *mut ModContainer)).get_origin();
        let paths = &*origin.get_paths();
        let mut jars = String::new();
        for i in 0..paths.size() {
            let path = java::display(paths.get(i));
            if path.ends_with(".jar") && Path::new(&path).is_file() {
                if !jars.is_empty() {
                    jars.push('\0');
                }
                jars.push_str(&path);
            }
        }
        if jars.is_empty() {
            return Err(format!("Fabric loaded {id} from no jar"));
        }
        Ok(jars)
    }
}

/// The jar on the classpath holding the client's entrypoint. Fabric's runtime-remapped copy of
/// the game isn't on the classpath; the launcher's original is.
fn find_client_jar() -> Option<String> {
    let classpath = java::property("java.class.path")?;
    let separator = java::property("path.separator").unwrap_or_else(|| ":".into());
    classpath
        .split(separator.as_str())
        .filter(|entry| entry.ends_with(".jar"))
        .find(|jar| unsafe {
            let zip = ZipFile::new(java::jstr(jar));
            let found = !java::null((*zip).get_entry(java::jstr(CLIENT_MAIN)) as *mut JObject);
            (*zip).close();
            found
        })
        .map(str::to_owned)
}

/// The game directory, asset directory and asset index the game was started with (`--gameDir`,
/// `--assetsDir`, `--assetIndex`), as `MinecraftMixin` recorded them.
fn game_folders() -> Option<(String, String, String)> {
    unsafe {
        let folders = GameFolders::folders();
        if java::null(folders as *mut JObject) {
            return None;
        }
        let game = java::rstr((*(*folders).game_directory()).get_path())?;
        let assets = java::rstr((*(*folders).asset_directory()).get_path())?;
        Some((game, assets, java::rstr((*folders).asset_index())?))
    }
}

/// `<config dir>/lce-revival/proofs`, where `lcer-build` looks (the `dirs` crate's config directory).
fn proofs_dir() -> Result<PathBuf, String> {
    let os = java::property("os.name").unwrap_or_default().to_lowercase();
    let home = java::property("user.home").ok_or("no home directory")?;
    let config = if os.contains("win") {
        java::env("APPDATA").ok_or("APPDATA isn't set")?.into()
    } else if os.contains("mac") {
        Path::new(&home).join("Library/Application Support")
    } else {
        java::env("XDG_CONFIG_HOME")
            .filter(|dir| Path::new(dir).is_absolute())
            .map_or_else(|| Path::new(&home).join(".config"), PathBuf::from)
    };
    Ok(config.join("lce-revival").join("proofs"))
}

/// SHA-256, streamed, logging the file, its progress every 8 MB, and the hash. Slow on the JVM
/// backend (some 8 s for a 30 MB jar: every byte goes through its emulated memory), so only ever
/// on a background thread.
fn sha256_of(file: &Path) -> Result<String, String> {
    const REPORT_EVERY: u64 = 8 << 20;
    let fail = |e: std::io::Error| format!("couldn't read {}: {e}", file.display());
    let name = file.file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
    let size = fs::metadata(file).map(|m| m.len()).ok();
    java::log(&match size {
        Some(size) => format!("Hashing {} ({})", file.display(), megabytes(size)),
        None => format!("Hashing {}", file.display()),
    });
    let started = java::millis();
    let mut reader = fs::File::open(file).map_err(fail)?;
    let mut hash = hmac_sha256::Hash::new();
    let mut buffer = vec![0; 64 * 1024];
    let (mut read, mut reported) = (0u64, 0u64);
    loop {
        let n = reader.read(&mut buffer).map_err(fail)?;
        if n == 0 {
            let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
            java::log(&format!("  {name}: {} in {}", &hex[..16], seconds(java::millis() - started)));
            return Ok(hex);
        }
        hash.update(&buffer[..n]);
        read += n as u64;
        if read - reported >= REPORT_EVERY {
            reported = read;
            java::log(&match size {
                Some(size) => format!("  {name}: {} of {}", megabytes(read), megabytes(size)),
                None => format!("  {name}: {}", megabytes(read)),
            });
        }
    }
}

/// To a tenth, in integers: floats are best kept out of this backend's formatting.
fn megabytes(bytes: u64) -> String {
    let tenths = bytes * 10 >> 20;
    format!("{}.{} MB", tenths / 10, tenths % 10)
}

fn seconds(millis: i64) -> String {
    let tenths = millis.max(0) / 100;
    format!("{}.{} s", tenths / 10, tenths % 10)
}

/// Writes beside the target, then renames, so a half-written proof never sits where one is read.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("couldn't write {}: {e}", path.display());
    fs::create_dir_all(path.parent().unwrap()).map_err(fail)?;
    let partial = path.with_extension("json.partial");
    fs::write(&partial, bytes).map_err(fail)?;
    fs::rename(&partial, path).map_err(fail)
}
