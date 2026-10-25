//! `Mth`'s sine table against the JDK's (`tools/vectors/MthSin.java`): a digest of all 65,536
//! entries' bits, and a few entries outright.

use n3dsr_core::mth::SIN;

#[test]
fn the_table_is_java_s() {
    let data = include_str!("data/mth_sin.txt");
    let mut hash: u64 = 0xcbf29ce484222325;
    for entry in &SIN {
        for byte in entry.to_bits().to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    for line in data.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split(' ').collect();
        match fields[..] {
            ["fnv1a64", digest] => assert_eq!(format!("{hash:x}"), digest, "the table differs"),
            ["entry", i, bits] => assert_eq!(
                format!("{:x}", SIN[i.parse::<usize>().unwrap()].to_bits()),
                bits,
                "entry {i}"
            ),
            _ => panic!("not a record: {line}"),
        }
    }
}
