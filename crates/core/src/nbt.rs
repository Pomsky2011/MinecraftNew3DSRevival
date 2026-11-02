//! NBT as Java writes it to disk (big-endian, strings in modified UTF-8), enough to read and
//! write chunks and `level.dat`. Order inside a compound is kept, so a tag written back is the tag
//! read, whatever Java's own order was.

use std::fmt;

#[derive(Clone, PartialEq, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    ByteArray(Vec<i8>),
    String(String),
    /// Every element is of the one type, `id` (an empty list keeps the id it had).
    List(u8, Vec<Tag>),
    Compound(Compound),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Compound(pub Vec<(String, Tag)>);

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// The data ended inside a tag.
    Truncated,
    BadTag(u8),
    /// Compounds or lists nested past Java's limit of 512.
    TooDeep,
    /// A string over 65535 bytes, or not valid modified UTF-8.
    BadString,
    /// A root that isn't a compound, or bytes after it.
    BadRoot,
    /// A list whose elements aren't all of its type.
    MixedList,
    /// An array or list longer than the data left.
    TooLong,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "bad NBT: {self:?}")
    }
}

impl std::error::Error for Error {}

impl Tag {
    pub fn id(&self) -> u8 {
        match self {
            Tag::Byte(_) => 1,
            Tag::Short(_) => 2,
            Tag::Int(_) => 3,
            Tag::Long(_) => 4,
            Tag::Float(_) => 5,
            Tag::Double(_) => 6,
            Tag::ByteArray(_) => 7,
            Tag::String(_) => 8,
            Tag::List(..) => 9,
            Tag::Compound(_) => 10,
            Tag::IntArray(_) => 11,
            Tag::LongArray(_) => 12,
        }
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tag::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Tag]> {
        match self {
            Tag::List(_, items) => Some(items),
            _ => None,
        }
    }

    /// Any of byte, short, int and long, widened.
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Tag::Byte(v) => Some(v.into()),
            Tag::Short(v) => Some(v.into()),
            Tag::Int(v) => Some(v.into()),
            Tag::Long(v) => Some(v),
            _ => None,
        }
    }
}

impl Compound {
    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.0.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Sets `key`, in place if it's there, else at the end.
    pub fn insert(&mut self, key: &str, tag: Tag) {
        match self.get_mut(key) {
            Some(slot) => *slot = tag,
            None => self.0.push((key.to_owned(), tag)),
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        let at = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(at).1)
    }
}

const MAX_DEPTH: usize = 512;

/// Reads a root compound (its type byte, its name, which is returned, then the tags) and refuses
/// anything after it.
pub fn read(bytes: &[u8]) -> Result<(String, Compound), Error> {
    let mut input = Reader { bytes, depth: 0 };
    if input.u8()? != 10 {
        return Err(Error::BadRoot);
    }
    let name = input.string()?;
    let root = input.compound()?;
    if !input.bytes.is_empty() {
        return Err(Error::BadRoot);
    }
    Ok((name, root))
}

/// Writes `root` as a root compound named `name` (chunks and `level.dat` use "").
pub fn write(name: &str, root: &Compound) -> Result<Vec<u8>, Error> {
    let mut out = vec![10];
    string(&mut out, name)?;
    compound(&mut out, root, 0)?;
    Ok(out)
}

struct Reader<'a> {
    bytes: &'a [u8],
    depth: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if self.bytes.len() < n {
            return Err(Error::Truncated);
        }
        let (head, rest) = self.bytes.split_at(n);
        self.bytes = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        Ok(self.take(N)?.try_into().unwrap())
    }

    /// A length prefix, for elements of `size` bytes at least: it can't promise more than is left.
    fn length(&mut self, size: usize) -> Result<usize, Error> {
        let n = i32::from_be_bytes(self.array()?);
        let n = usize::try_from(n).unwrap_or(0);
        if n.saturating_mul(size) > self.bytes.len() {
            return Err(Error::TooLong);
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<String, Error> {
        let n = u16::from_be_bytes(self.array()?) as usize;
        decode_modified_utf8(self.take(n)?)
    }

    fn compound(&mut self) -> Result<Compound, Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(Error::TooDeep);
        }
        let mut tags = Vec::new();
        loop {
            let id = self.u8()?;
            if id == 0 {
                break;
            }
            let name = self.string()?;
            tags.push((name, self.tag(id)?));
        }
        self.depth -= 1;
        Ok(Compound(tags))
    }

    fn tag(&mut self, id: u8) -> Result<Tag, Error> {
        Ok(match id {
            1 => Tag::Byte(self.u8()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(i32::from_be_bytes(self.array()?)),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Float(f32::from_be_bytes(self.array()?)),
            6 => Tag::Double(f64::from_be_bytes(self.array()?)),
            7 => {
                let n = self.length(1)?;
                Tag::ByteArray(self.take(n)?.iter().map(|&b| b as i8).collect())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let element = self.u8()?;
                let min = match element {
                    0 => 0,
                    1 => 1,
                    2 => 2,
                    3 | 5 | 7 | 11 | 12 => 4,
                    4 | 6 => 8,
                    8 => 2,
                    9 | 10 => 1,
                    other => return Err(Error::BadTag(other)),
                };
                let n = self.length(min)?;
                if element == 0 && n > 0 {
                    return Err(Error::BadTag(0));
                }
                self.depth += 1;
                if self.depth > MAX_DEPTH {
                    return Err(Error::TooDeep);
                }
                let items = (0..n)
                    .map(|_| self.tag(element))
                    .collect::<Result<_, _>>()?;
                self.depth -= 1;
                Tag::List(element, items)
            }
            10 => Tag::Compound(self.compound()?),
            11 => {
                let n = self.length(4)?;
                Tag::IntArray(
                    (0..n)
                        .map(|_| Ok(i32::from_be_bytes(self.array()?)))
                        .collect::<Result<_, Error>>()?,
                )
            }
            12 => {
                let n = self.length(8)?;
                Tag::LongArray(
                    (0..n)
                        .map(|_| Ok(i64::from_be_bytes(self.array()?)))
                        .collect::<Result<_, Error>>()?,
                )
            }
            other => return Err(Error::BadTag(other)),
        })
    }
}

fn string(out: &mut Vec<u8>, s: &str) -> Result<(), Error> {
    let bytes = encode_modified_utf8(s);
    let n = u16::try_from(bytes.len()).map_err(|_| Error::BadString)?;
    out.extend(n.to_be_bytes());
    out.extend(bytes);
    Ok(())
}

fn length(out: &mut Vec<u8>, n: usize) {
    out.extend(
        i32::try_from(n)
            .expect("an NBT array under 2^31")
            .to_be_bytes(),
    );
}

fn compound(out: &mut Vec<u8>, c: &Compound, depth: usize) -> Result<(), Error> {
    if depth >= MAX_DEPTH {
        return Err(Error::TooDeep);
    }
    for (name, tag) in &c.0 {
        out.push(tag.id());
        string(out, name)?;
        payload(out, tag, depth)?;
    }
    out.push(0);
    Ok(())
}

fn payload(out: &mut Vec<u8>, tag: &Tag, depth: usize) -> Result<(), Error> {
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::ByteArray(v) => {
            length(out, v.len());
            out.extend(v.iter().map(|&b| b as u8));
        }
        Tag::String(s) => string(out, s)?,
        Tag::List(element, items) => {
            if depth + 1 >= MAX_DEPTH {
                return Err(Error::TooDeep);
            }
            if items.iter().any(|t| t.id() != *element) {
                return Err(Error::MixedList);
            }
            out.push(*element);
            length(out, items.len());
            for item in items {
                payload(out, item, depth + 1)?;
            }
        }
        Tag::Compound(c) => compound(out, c, depth + 1)?,
        Tag::IntArray(v) => {
            length(out, v.len());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            length(out, v.len());
            v.iter().for_each(|x| out.extend(x.to_be_bytes()));
        }
    }
    Ok(())
}

/// Java's `DataInput.readUTF` encoding: UTF-16 units each as one to three bytes, NUL as two,
/// supplementary characters as two surrogates of three bytes each.
fn decode_modified_utf8(bytes: &[u8]) -> Result<String, Error> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let a = bytes[i];
        let (unit, used) = match a >> 4 {
            0..=7 => (u16::from(a), 1),
            12 | 13 => {
                let b = *bytes.get(i + 1).ok_or(Error::BadString)?;
                if b & 0xC0 != 0x80 {
                    return Err(Error::BadString);
                }
                (u16::from(a & 0x1F) << 6 | u16::from(b & 0x3F), 2)
            }
            14 => {
                let (Some(&b), Some(&c)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                    return Err(Error::BadString);
                };
                if b & 0xC0 != 0x80 || c & 0xC0 != 0x80 {
                    return Err(Error::BadString);
                }
                (
                    u16::from(a & 0x0F) << 12 | u16::from(b & 0x3F) << 6 | u16::from(c & 0x3F),
                    3,
                )
            }
            _ => return Err(Error::BadString),
        };
        units.push(unit);
        i += used;
    }
    Ok(String::from_utf16_lossy(&units))
}

fn encode_modified_utf8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for unit in s.encode_utf16() {
        match unit {
            1..=0x7F => out.push(unit as u8),
            0 | 0x80..=0x7FF => {
                out.push(0xC0 | (unit >> 6) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
            _ => {
                out.push(0xE0 | (unit >> 12) as u8);
                out.push(0x80 | (unit >> 6 & 0x3F) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
        }
    }
    out
}
