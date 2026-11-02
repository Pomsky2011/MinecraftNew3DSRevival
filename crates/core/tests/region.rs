use std::io::{Cursor, Write};

use flate2::Compression;
use flate2::write::GzEncoder;
use n3dsr_core::nbt::{Compound, Tag};
use n3dsr_core::random::JavaRandom;
use n3dsr_core::region::{Error, Region};

fn chunk(marker: i32, bulk: usize, seed: i64) -> Compound {
    // Incompressible filler (random bytes) when a test wants a chunk of a given size.
    let mut random = JavaRandom::new(seed);
    let filler: Vec<i8> = (0..bulk)
        .map(|_| random.next_int_bounded(256) as i8)
        .collect();
    Compound(vec![
        ("marker".into(), Tag::Int(marker)),
        ("filler".into(), Tag::ByteArray(filler)),
    ])
}

fn empty() -> Region<Cursor<Vec<u8>>> {
    Region::open(Cursor::new(Vec::new()), None).unwrap()
}

#[test]
fn chunks_round_trip_and_survive_reopening() {
    let mut region = empty();
    // Negative coordinates land in the region by their low five bits.
    for (cx, cz, marker) in [(0, 0, 1), (-1, -1, 2), (31, 5, 3), (-32, 40, 4)] {
        region
            .write_nbt(
                cx,
                cz,
                &chunk(marker, 100, marker as i64),
                1000 + marker as u32,
            )
            .unwrap();
    }
    assert!(region.has_chunk(31, 31) && region.has_chunk(-1, -1) && !region.has_chunk(1, 1));
    assert_eq!(region.chunks().count(), 4);
    let bytes = region.into_inner().into_inner();
    assert_eq!(bytes.len() % 4096, 0);

    let mut region = Region::open(Cursor::new(bytes), None).unwrap();
    assert_eq!(region.timestamp(-1, -1), 1002);
    for (cx, cz, marker) in [(0, 0, 1), (-1, -1, 2), (31, 5, 3), (-32, 40, 4)] {
        let back = region.read_nbt(cx, cz).unwrap().unwrap();
        assert_eq!(back, chunk(marker, 100, marker as i64));
    }
    assert!(region.read_nbt(2, 2).unwrap().is_none());
}

#[test]
fn rewriting_reuses_freed_sectors_and_keeps_the_others() {
    let mut region = empty();
    // 3 sectors of filler each, so they sit at 2.., 5.., 8...
    for (cx, marker) in [(0, 1), (1, 2), (2, 3)] {
        region
            .write_nbt(cx, 0, &chunk(marker, 10_000, marker as i64), 1)
            .unwrap();
    }
    let size = region.into_inner().into_inner();
    let length = size.len();
    let mut region = Region::open(Cursor::new(size), None).unwrap();
    // The middle one shrinks to a sector, then another that fits the hole is placed in it.
    region.write_nbt(1, 0, &chunk(20, 100, 20), 2).unwrap();
    region.write_nbt(5, 0, &chunk(50, 6_000, 50), 3).unwrap();
    let bytes = region.into_inner().into_inner();
    // Nothing needed new room: 1 sector + 2 sectors fit the 3 the middle chunk had.
    assert_eq!(bytes.len(), length);
    let mut region = Region::open(Cursor::new(bytes), None).unwrap();
    assert_eq!(region.read_nbt(0, 0).unwrap().unwrap(), chunk(1, 10_000, 1));
    assert_eq!(region.read_nbt(1, 0).unwrap().unwrap(), chunk(20, 100, 20));
    assert_eq!(region.read_nbt(2, 0).unwrap().unwrap(), chunk(3, 10_000, 3));
    assert_eq!(
        region.read_nbt(5, 0).unwrap().unwrap(),
        chunk(50, 6_000, 50)
    );
}

#[test]
fn a_chunk_over_255_sectors_goes_to_an_mcc_file_and_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut region = Region::open(Cursor::new(Vec::new()), Some(dir.path().to_path_buf())).unwrap();
    let big = chunk(7, 1_100_000, 7);
    region.write_nbt(-3, 4, &big, 9).unwrap();
    assert!(dir.path().join("c.-3.4.mcc").exists());
    // The region holds only a one-sector marker.
    let bytes = region.into_inner().into_inner();
    assert_eq!(bytes.len(), 3 * 4096);
    let mut region = Region::open(Cursor::new(bytes), Some(dir.path().to_path_buf())).unwrap();
    assert_eq!(region.read_nbt(-3, 4).unwrap().unwrap(), big);
    // Replaced by a small one, the .mcc is gone.
    region.write_nbt(-3, 4, &chunk(8, 10, 8), 10).unwrap();
    assert!(!dir.path().join("c.-3.4.mcc").exists());
    assert_eq!(region.read_nbt(-3, 4).unwrap().unwrap(), chunk(8, 10, 8));
}

#[test]
fn a_big_chunk_with_nowhere_to_go_is_an_error() {
    let mut region = empty();
    let result = region.write_nbt(0, 0, &chunk(1, 1_100_000, 1), 1);
    assert!(matches!(result, Err(Error::NoDirectory)));
}

/// A region with one chunk at slot 0 stored as `method` with `packed`.
fn raw(method: u8, packed: &[u8]) -> Vec<u8> {
    let mut file = vec![0; 8192];
    file[..4].copy_from_slice(&(2u32 << 8 | 1).to_be_bytes());
    file.extend(((packed.len() + 1) as u32).to_be_bytes());
    file.push(method);
    file.extend(packed);
    file.resize(3 * 4096, 0);
    file
}

#[test]
fn other_compression_methods_are_read() {
    let tag = chunk(5, 300, 5);
    let nbt = n3dsr_core::nbt::write("", &tag).unwrap();

    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    gzip.write_all(&nbt).unwrap();
    let gz = gzip.finish().unwrap();
    let mut region = Region::open(Cursor::new(raw(1, &gz)), None).unwrap();
    assert_eq!(region.read_nbt(0, 0).unwrap().unwrap(), tag);

    let mut region = Region::open(Cursor::new(raw(3, &nbt)), None).unwrap();
    assert_eq!(region.read_nbt(0, 0).unwrap().unwrap(), tag);

    // lz4-java's framing: one compressed block, then the empty end block.
    let packed = lz4_flex::block::compress(&nbt);
    let mut stream = Vec::new();
    let block = |out: &mut Vec<u8>, token: u8, packed: &[u8], unpacked: usize| {
        out.extend(b"LZ4Block");
        out.push(token);
        out.extend((packed.len() as i32).to_le_bytes());
        out.extend((unpacked as i32).to_le_bytes());
        out.extend(0i32.to_le_bytes());
        out.extend(packed);
    };
    block(&mut stream, 0x20 | 9, &packed, nbt.len());
    block(&mut stream, 0x10 | 9, &[], 0);
    let mut region = Region::open(Cursor::new(raw(4, &stream)), None).unwrap();
    assert_eq!(region.read_nbt(0, 0).unwrap().unwrap(), tag);

    let mut region = Region::open(Cursor::new(raw(9, &nbt)), None).unwrap();
    assert!(matches!(region.read_nbt(0, 0), Err(Error::Unsupported(9))));
}

#[test]
fn damaged_entries_are_ignored_or_refused_never_trusted() {
    let mut bytes = raw(3, &n3dsr_core::nbt::write("", &chunk(1, 0, 1)).unwrap());
    // Slot 1 points into the header, slot 2 far past the end.
    bytes[4..8].copy_from_slice(&(1u32 << 8 | 1).to_be_bytes());
    bytes[8..12].copy_from_slice(&(900u32 << 8 | 1).to_be_bytes());
    let mut region = Region::open(Cursor::new(bytes.clone()), None).unwrap();
    assert!(!region.has_chunk(1, 0) && !region.has_chunk(2, 0));
    assert!(region.read_nbt(0, 0).unwrap().is_some());
    // A length longer than its sector.
    bytes[8192..8196].copy_from_slice(&u32::MAX.to_be_bytes());
    let mut region = Region::open(Cursor::new(bytes), None).unwrap();
    assert!(matches!(region.read_nbt(0, 0), Err(Error::Corrupt(_))));
}
