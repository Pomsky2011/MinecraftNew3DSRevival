//! The proof the mod writes (DESIGN.md §3.1), and checking the game's files against it (§3.2).

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The proof format this build reads; the mod's `FORMAT`.
const FORMAT: u32 = 4;

#[derive(Debug, Deserialize)]
pub struct Proof {
    pub format: u32,
    pub release: String,
    /// Whose game it is: the app fetches this account's skin (DESIGN.md §13, 2026-10-25).
    pub account: Account,
    /// Where `options.txt` and `resourcepacks/` are.
    pub game_directory: PathBuf,
    pub client_jar: GameFile,
    pub assets: Assets,
    /// The Java the game runs on.
    pub java: JavaRuntime,
    /// Every jar the game was started with: the launcher's libraries and the client jar.
    pub classpath: Vec<GameFile>,
    /// Fabric's copy of the game in intermediary names.
    pub game_intermediary: Vec<GameFile>,
    /// The mod's jar, which holds the entity model helper (DESIGN.md §3.8).
    pub mod_jar: GameFile,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Account {
    pub name: String,
    pub uuid: String,
}

#[derive(Debug, Deserialize)]
pub struct JavaRuntime {
    pub home: PathBuf,
    pub version: String,
}

#[derive(Debug, Deserialize)]
pub struct GameFile {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
pub struct Assets {
    /// The launcher's asset store: `indexes/<index>.json` and `objects/<hash prefix>/<hash>`.
    pub directory: PathBuf,
    pub index: String,
    pub index_sha256: String,
}

impl Proof {
    pub fn read(path: &Path) -> Result<Self> {
        let text =
            fs::read(path).with_context(|| format!("reading the proof {}", path.display()))?;
        let proof: Self = serde_json::from_slice(&text)
            .with_context(|| format!("reading the proof {}", path.display()))?;
        if proof.format != FORMAT {
            bail!(
                "the proof is format {}, this build reads format {FORMAT}; update the mod or this source",
                proof.format
            );
        }
        Ok(proof)
    }

    pub fn index_path(&self) -> PathBuf {
        self.assets
            .directory
            .join("indexes")
            .join(format!("{}.json", self.assets.index))
    }

    /// Checks that every file the proof names is still the one the mod saw, so a launcher update
    /// or a modified jar isn't converted (or run) by mistake.
    pub fn verify(&self) -> Result<()> {
        expect_sha256(&self.client_jar.path, &self.client_jar.sha256)?;
        expect_sha256(&self.index_path(), &self.assets.index_sha256)?;
        for file in self
            .classpath
            .iter()
            .chain(&self.game_intermediary)
            .chain([&self.mod_jar])
        {
            expect_sha256(&file.path, &file.sha256)?;
        }
        Ok(())
    }

    /// The game's `java` executable.
    pub fn java(&self) -> PathBuf {
        let name = if cfg!(windows) { "java.exe" } else { "java" };
        self.java.home.join("bin").join(name)
    }
}

fn expect_sha256(file: &Path, expected: &str) -> Result<()> {
    let actual = sha256_of(file).with_context(|| format!("reading {}", file.display()))?;
    if actual != expected {
        bail!(
            "{} has changed since the proof was written (SHA-256 {actual}, expected {expected}); run \
             the mod's check again",
            file.display()
        );
    }
    Ok(())
}

pub fn sha256_of(file: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut reader = File::open(file)?;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            return Ok(hex::encode(hasher.finalize()));
        }
        hasher.update(&buffer[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proof_with(dir: &Path, jar_sha256: &str) -> Proof {
        Proof {
            format: FORMAT,
            release: "1.21.11".into(),
            account: Account {
                name: "x".into(),
                uuid: "y".into(),
            },
            game_directory: dir.to_owned(),
            client_jar: GameFile {
                path: dir.join("client.jar"),
                sha256: jar_sha256.into(),
            },
            assets: Assets {
                directory: dir.to_owned(),
                index: "29".into(),
                // SHA-256 of "{}".
                index_sha256: "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
                    .into(),
            },
            java: JavaRuntime {
                home: dir.to_owned(),
                version: "21".into(),
            },
            classpath: Vec::new(),
            game_intermediary: Vec::new(),
            mod_jar: GameFile {
                path: dir.join("client.jar"),
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            },
        }
    }

    fn game_files() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("client.jar"), b"abc").unwrap();
        fs::create_dir(dir.path().join("indexes")).unwrap();
        fs::write(dir.path().join("indexes/29.json"), b"{}").unwrap();
        dir
    }

    #[test]
    fn matching_files_verify() {
        let dir = game_files();
        // FIPS 180's SHA-256 of "abc".
        proof_with(
            dir.path(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .verify()
        .unwrap();
    }

    #[test]
    fn a_changed_jar_is_refused() {
        let dir = game_files();
        let error = proof_with(dir.path(), "0000000000000000000000000000000000000000")
            .verify()
            .unwrap_err();
        assert!(error.to_string().contains("has changed"), "{error}");
    }

    #[test]
    fn reads_what_the_mod_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("1.21.11.json");
        // Shaped like the mod's output (the time is ignored here).
        fs::write(
            &path,
            r#"{"format": 4, "release": "1.21.11",
            "account": {"name": "x", "uuid": "y"}, "checked_at": "z", "game_directory": "/g",
            "client_jar": {"path": "/a/client.jar", "sha256": "ab"},
            "assets": {"directory": "/a/assets", "index": "29", "index_sha256": "cd"},
            "java": {"home": "/j", "version": "21.0.8"},
            "classpath": [{"path": "/a/lib.jar", "sha256": "ef"}, {"path": "/a/client.jar", "sha256": "ab"}],
            "game_intermediary": [{"path": "/g/client-intermediary.jar", "sha256": "01"}],
            "mod_jar": {"path": "/g/mods/n3dsr-export.jar", "sha256": "23"}}"#,
        )
        .unwrap();
        let proof = Proof::read(&path).unwrap();
        assert_eq!(proof.release, "1.21.11");
        assert_eq!(proof.index_path(), Path::new("/a/assets/indexes/29.json"));
        assert_eq!(proof.classpath.len(), 2);
        assert_eq!(proof.mod_jar.sha256, "23");
    }
}
