//! Anvil region files (DESIGN.md §6.1): `r.<x>.<z>.mca`, 32 x 32 chunks. An 8 KiB header of
//! sector offsets and counts (3 bytes and 1) and timestamps, then chunks in 4 KiB sectors, each a
//! length, a compression byte and the compressed NBT. A chunk too big for 255 sectors goes to
//! `c.<x>.<z>.mcc` beside the region (from 1.15), its entry flagged external (§6.1.1).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::read::{GzDecoder, ZlibDecoder};
use flate2::write::ZlibEncoder;

use crate::nbt::{self, Compound};

const SECTOR: usize = 4096;
const EXTERNAL: u8 = 128;
/// The most one chunk may unpack to; Java bounds it too.
const MAX_UNPACKED: u64 = 256 << 20;

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Corrupt(&'static str),
    /// A compression method we don't have.
    Unsupported(u8),
    /// A chunk that needs a `.mcc` file, with nowhere to put it.
    NoDirectory,
    Nbt(nbt::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "region file: {e}"),
            Error::Corrupt(what) => write!(f, "region file corrupt: {what}"),
            Error::Unsupported(m) => write!(f, "region file: compression method {m}"),
            Error::NoDirectory => write!(
                f,
                "region file: a chunk needs a .mcc file and there's no directory"
            ),
            Error::Nbt(e) => write!(f, "region file: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<nbt::Error> for Error {
    fn from(e: nbt::Error) -> Self {
        Error::Nbt(e)
    }
}

pub struct Region<F> {
    file: F,
    /// Each chunk's sector offset (high 24 bits) and count (low 8); 0 for none.
    offsets: [u32; 1024],
    times: [u32; 1024],
    /// Which sectors are taken; the first two are the header.
    used: Vec<bool>,
    /// Where `.mcc` files go, and are looked for.
    directory: Option<PathBuf>,
}

impl Region<std::fs::File> {
    /// Opens (or makes) `path`, with `.mcc` files in its folder.
    pub fn open_path(path: &Path) -> Result<Self, Error> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        Self::open(file, path.parent().map(Path::to_path_buf))
    }
}

impl Region<std::fs::File> {
    /// Opens `path` if it exists (never making one), with `.mcc` files in its folder.
    pub fn open_existing(path: &Path) -> Result<Option<Self>, Error> {
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        Self::open(file, path.parent().map(Path::to_path_buf)).map(Some)
    }
}

impl<F: Read + Write + Seek> Region<F> {
    pub fn open(mut file: F, directory: Option<PathBuf>) -> Result<Self, Error> {
        let length = file.seek(SeekFrom::End(0))? as usize;
        let mut region = Self {
            file,
            offsets: [0; 1024],
            times: [0; 1024],
            used: vec![true, true],
            directory,
        };
        if length < 2 * SECTOR {
            // New (or cut short before its header was done): an empty header.
            region.file.seek(SeekFrom::Start(0))?;
            region.file.write_all(&[0; 2 * SECTOR])?;
            return Ok(region);
        }
        let mut header = vec![0; 2 * SECTOR];
        region.file.seek(SeekFrom::Start(0))?;
        region.file.read_exact(&mut header)?;
        let sectors = length.div_ceil(SECTOR);
        region.used.resize(sectors, false);
        for i in 0..1024 {
            let entry = u32::from_be_bytes(header[i * 4..i * 4 + 4].try_into().unwrap());
            region.times[i] = u32::from_be_bytes(
                header[SECTOR + i * 4..SECTOR + i * 4 + 4]
                    .try_into()
                    .unwrap(),
            );
            let (first, count) = ((entry >> 8) as usize, (entry & 0xFF) as usize);
            // Entries pointing into the header or past the end are ignored, as Java does.
            if entry != 0 && first >= 2 && first + count <= sectors {
                region.offsets[i] = entry;
                region.used[first..first + count].fill(true);
            }
        }
        Ok(region)
    }

    pub fn into_inner(self) -> F {
        self.file
    }

    fn slot(cx: i32, cz: i32) -> usize {
        (cx & 31) as usize + (cz & 31) as usize * 32
    }

    /// Whether the chunk (absolute chunk coordinates) is stored.
    pub fn has_chunk(&self, cx: i32, cz: i32) -> bool {
        self.offsets[Self::slot(cx, cz)] != 0
    }

    /// The stored chunks, as coordinates within the region (0..32).
    pub fn chunks(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        (0..1024)
            .filter(|&i| self.offsets[i] != 0)
            .map(|i| ((i % 32) as i32, (i / 32) as i32))
    }

    pub fn timestamp(&self, cx: i32, cz: i32) -> u32 {
        self.times[Self::slot(cx, cz)]
    }

    /// The chunk's unpacked NBT bytes.
    pub fn read_chunk(&mut self, cx: i32, cz: i32) -> Result<Option<Vec<u8>>, Error> {
        let entry = self.offsets[Self::slot(cx, cz)];
        if entry == 0 {
            return Ok(None);
        }
        let (first, count) = ((entry >> 8) as usize, (entry & 0xFF) as usize);
        self.file.seek(SeekFrom::Start((first * SECTOR) as u64))?;
        let mut head = [0; 5];
        self.file.read_exact(&mut head)?;
        let length = u32::from_be_bytes(head[..4].try_into().unwrap()) as usize;
        if length == 0 || length > count * SECTOR - 4 {
            return Err(Error::Corrupt("a chunk longer than its sectors"));
        }
        let method = head[4];
        if method & EXTERNAL != 0 {
            let path = self.external_path(cx, cz).ok_or(Error::NoDirectory)?;
            let packed = std::fs::read(path)?;
            return unpack(method & !EXTERNAL, &packed).map(Some);
        }
        let mut packed = vec![0; length - 1];
        self.file.read_exact(&mut packed)?;
        unpack(method, &packed).map(Some)
    }

    pub fn read_nbt(&mut self, cx: i32, cz: i32) -> Result<Option<Compound>, Error> {
        match self.read_chunk(cx, cz)? {
            Some(bytes) => Ok(Some(nbt::read(&bytes)?.1)),
            None => Ok(None),
        }
    }

    /// Stores a chunk's NBT bytes, compressed with zlib, replacing what was there. A chunk over 255
    /// sectors goes to a `.mcc` file.
    pub fn write_chunk(
        &mut self,
        cx: i32,
        cz: i32,
        nbt: &[u8],
        timestamp: u32,
    ) -> Result<(), Error> {
        let mut packed = Vec::new();
        {
            let mut z = ZlibEncoder::new(&mut packed, Compression::default());
            z.write_all(nbt)?;
            z.finish()?;
        }
        let slot = Self::slot(cx, cz);
        let needed = (packed.len() + 5).div_ceil(SECTOR);
        // The old sectors are free for the new data to take, and the old .mcc is no longer needed.
        let old = self.offsets[slot];
        let old_external = old != 0 && self.is_external(old)?;
        self.free(old);
        let (body, count) = if needed >= 256 {
            let path = self.external_path(cx, cz).ok_or(Error::NoDirectory)?;
            std::fs::write(path, &packed)?;
            (vec![0, 0, 0, 1, 2 | EXTERNAL], 1)
        } else {
            let mut body = Vec::with_capacity(packed.len() + 5);
            body.extend(((packed.len() + 1) as u32).to_be_bytes());
            body.push(2);
            body.extend(&packed);
            (body, needed)
        };
        if old_external
            && needed < 256
            && let Some(path) = self.external_path(cx, cz)
        {
            let _ = std::fs::remove_file(path);
        }
        let first = self.allocate(count);
        self.file.seek(SeekFrom::Start((first * SECTOR) as u64))?;
        self.file.write_all(&body)?;
        self.file.write_all(&vec![0; count * SECTOR - body.len()])?;
        self.offsets[slot] = (first as u32) << 8 | count as u32;
        self.times[slot] = timestamp;
        self.file.seek(SeekFrom::Start((slot * 4) as u64))?;
        self.file.write_all(&self.offsets[slot].to_be_bytes())?;
        self.file
            .seek(SeekFrom::Start((SECTOR + slot * 4) as u64))?;
        self.file.write_all(&timestamp.to_be_bytes())?;
        Ok(())
    }

    pub fn write_nbt(
        &mut self,
        cx: i32,
        cz: i32,
        root: &Compound,
        timestamp: u32,
    ) -> Result<(), Error> {
        self.write_chunk(cx, cz, &nbt::write("", root)?, timestamp)
    }

    fn is_external(&mut self, entry: u32) -> Result<bool, Error> {
        self.file
            .seek(SeekFrom::Start(((entry >> 8) as usize * SECTOR + 4) as u64))?;
        let mut method = [0];
        self.file.read_exact(&mut method)?;
        Ok(method[0] & EXTERNAL != 0)
    }

    fn free(&mut self, entry: u32) {
        let (first, count) = ((entry >> 8) as usize, (entry & 0xFF) as usize);
        if entry != 0 {
            self.used[first..first + count].fill(false);
        }
    }

    /// The first run of `count` free sectors, else the end of the file; marked taken.
    fn allocate(&mut self, count: usize) -> usize {
        let mut run = 0;
        for i in 0..self.used.len() {
            run = if self.used[i] { 0 } else { run + 1 };
            if run == count {
                let first = i + 1 - count;
                self.used[first..=i].fill(true);
                return first;
            }
        }
        // A free run at the very end carries on into new sectors.
        let trailing = self.used.iter().rev().take_while(|&&u| !u).count();
        let first = self.used.len() - trailing;
        self.used.resize(first + count, true);
        first
    }

    fn external_path(&self, cx: i32, cz: i32) -> Option<PathBuf> {
        Some(self.directory.as_ref()?.join(format!("c.{cx}.{cz}.mcc")))
    }
}

fn unpack(method: u8, packed: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    match method {
        1 => GzDecoder::new(packed)
            .take(MAX_UNPACKED)
            .read_to_end(&mut out)
            .map(drop)?,
        2 => ZlibDecoder::new(packed)
            .take(MAX_UNPACKED)
            .read_to_end(&mut out)
            .map(drop)?,
        3 => out.extend_from_slice(packed),
        4 => return lz4_block_stream(packed),
        other => return Err(Error::Unsupported(other)),
    }
    Ok(out)
}

/// lz4-java's block stream, which is what the game calls LZ4: blocks of `LZ4Block`, a token (0x10
/// stored, 0x20 compressed), the compressed and unpacked lengths and a checksum (not checked here),
/// then the data; the stream ends with an empty block.
fn lz4_block_stream(mut input: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    while !input.is_empty() {
        if input.len() < 21 || &input[..8] != b"LZ4Block" {
            return Err(Error::Corrupt("an LZ4 block without its header"));
        }
        let method = input[8] & 0xF0;
        let packed = i32::from_le_bytes(input[9..13].try_into().unwrap());
        let unpacked = i32::from_le_bytes(input[13..17].try_into().unwrap());
        let (Ok(packed), Ok(unpacked)) = (usize::try_from(packed), usize::try_from(unpacked))
        else {
            return Err(Error::Corrupt("an LZ4 block of negative length"));
        };
        let data = input
            .get(21..21 + packed)
            .ok_or(Error::Corrupt("an LZ4 block cut short"))?;
        if out.len() as u64 + unpacked as u64 > MAX_UNPACKED {
            return Err(Error::Corrupt("a chunk that unpacks too large"));
        }
        match method {
            0x10 => out.extend_from_slice(data),
            0x20 => out.extend(
                lz4_flex::block::decompress(data, unpacked)
                    .map_err(|_| Error::Corrupt("bad LZ4 data"))?,
            ),
            _ => return Err(Error::Corrupt("an unknown LZ4 block type")),
        }
        input = &input[21 + packed..];
    }
    Ok(out)
}
