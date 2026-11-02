use n3dsr_core::nbt::*;

fn sample() -> Compound {
    Compound(vec![
        ("byte".into(), Tag::Byte(-3)),
        ("short".into(), Tag::Short(-300)),
        ("int".into(), Tag::Int(i32::MIN)),
        ("long".into(), Tag::Long(i64::MAX)),
        ("float".into(), Tag::Float(1.5)),
        ("double".into(), Tag::Double(-0.0)),
        ("bytes".into(), Tag::ByteArray(vec![1, -2, 3])),
        (
            "string".into(),
            Tag::String("a\0b\u{e9}\u{20ac}\u{1F600}".into()),
        ),
        ("list".into(), Tag::List(3, vec![Tag::Int(1), Tag::Int(2)])),
        ("empty".into(), Tag::List(10, vec![])),
        (
            "nested".into(),
            Tag::Compound(Compound(vec![("x".into(), Tag::LongArray(vec![1, 2]))])),
        ),
        ("ints".into(), Tag::IntArray(vec![7, 8, 9])),
    ])
}

#[test]
fn a_compound_round_trips_in_order() {
    let bytes = write("", &sample()).unwrap();
    let (name, back) = read(&bytes).unwrap();
    assert_eq!(name, "");
    assert_eq!(back, sample());
    assert_eq!(write("", &back).unwrap(), bytes);
}

#[test]
fn strings_are_java_modified_utf8() {
    let bytes = write(
        "",
        &Compound(vec![("s".into(), Tag::String("\0\u{1F600}".into()))]),
    )
    .unwrap();
    // NUL as C0 80; the emoji as the surrogate pair D83D DE00, three bytes each.
    let at = bytes.windows(2).position(|w| w == [0xC0, 0x80]).unwrap();
    assert_eq!(
        bytes[at..at + 8],
        [0xC0, 0x80, 0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80]
    );
}

#[test]
fn malformed_input_is_refused_not_trusted() {
    let bytes = write("", &sample()).unwrap();
    for cut in 0..bytes.len() {
        assert!(read(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    let mut more = bytes.clone();
    more.push(0);
    assert_eq!(read(&more), Err(Error::BadRoot));
    // A long array claiming a billion entries in a few bytes.
    let mut lie = vec![10, 0, 0, 12, 0, 1, b'a'];
    lie.extend(1_000_000_000i32.to_be_bytes());
    assert_eq!(read(&lie), Err(Error::TooLong));
    // Nesting past 512.
    let mut deep = vec![10, 0, 0];
    for _ in 0..600 {
        deep.extend([10, 0, 1, b'a']);
    }
    deep.extend(std::iter::repeat_n(0, 601));
    assert_eq!(read(&deep), Err(Error::TooDeep));
}

#[test]
fn writing_refuses_a_mixed_list() {
    let bad = Compound(vec![(
        "l".into(),
        Tag::List(3, vec![Tag::Int(1), Tag::Byte(2)]),
    )]);
    assert_eq!(write("", &bad), Err(Error::MixedList));
}
