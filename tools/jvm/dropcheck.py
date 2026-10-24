"""Finds drops the mod's Rust would call that rustc_codegen_jvm never emitted (CLAUDE.md, the mod's
backend gotchas). In a library the backend emits no `drop` for most generic instantiations of std
types with hand-written Drop impls (`Vec<String>`, `Vec<OurType>`, `vec::IntoIter<_>`…); the runtime
looks `drop` up by reflection, finds nothing, and an error while unwinding halts the JVM (exit 134),
silently. Each drop call carries its descriptor `(L<owner>;)V` as a String constant, so this lists
owners with no `drop` method: those the crate's own classes name, and any `Vec`, `RawVec` or
`vec::IntoIter` over `String` or the crate's own types, wherever it's named (the std code the
backend monomorphises for the crate names those: that's where `IntoIter<String>` came from).

    python3 -I tools/jvm/dropcheck.py mod/rust/target/jvm-unknown-jvm/release/n3dsr_export.jar n3dsr_export

`org/rustlang/runtime/Pointer` is listed too: an ordinary signature, not a drop.
"""
import re, struct, sys, zipfile

def parse(data):
    """(this class name, String constants, method names) of one class file."""
    count = struct.unpack('>H', data[8:10])[0]
    pool, i, n = [None] * count, 10, 1
    while n < count:
        tag = data[i]
        if tag == 1:
            ln = struct.unpack('>H', data[i+1:i+3])[0]
            pool[n] = ('utf8', data[i+3:i+3+ln].decode('utf-8', 'replace')); i += 3 + ln
        elif tag in (7, 8, 16, 19, 20):
            pool[n] = (tag, struct.unpack('>H', data[i+1:i+3])[0]); i += 3
        elif tag in (3, 4, 9, 10, 11, 12, 17, 18):
            i += 5
        elif tag in (5, 6):
            i += 9; n += 1
        elif tag == 15:
            i += 4
        else:
            raise ValueError(f'tag {tag}')
        n += 1
    this = pool[pool[struct.unpack('>H', data[i+2:i+4])[0]][1]][1]
    strings = [pool[e[1]][1] for e in pool if e and e[0] == 8]
    i += 6
    ifaces = struct.unpack('>H', data[i:i+2])[0]; i += 2 + 2 * ifaces
    def members(i):
        names, cnt = [], struct.unpack('>H', data[i:i+2])[0]; i += 2
        for _ in range(cnt):
            names.append(pool[struct.unpack('>H', data[i+2:i+4])[0]][1])
            ac = struct.unpack('>H', data[i+6:i+8])[0]; i += 8
            for _ in range(ac):
                i += 6 + struct.unpack('>I', data[i+2:i+6])[0]
        return names, i
    _, i = members(i)
    methods, _ = members(i)
    return this, strings, methods


def main():
    jar_path, crate = sys.argv[1], sys.argv[2]
    has_drop, named = set(), set()
    with zipfile.ZipFile(jar_path) as jar:
        for entry in jar.namelist():
            if not entry.endswith('.class'):
                continue
            this, strings, methods = parse(jar.read(entry))
            if 'drop' in methods:
                has_drop.add(this)
            for s in strings:
                m = re.fullmatch(r'\(L([\w/$]+);\)V', s)
                if not m:
                    continue
                owner = m.group(1)
                ours = this.startswith(crate + '/')
                if ours or re.fullmatch(
                    r'org/rustlang/alloc/(vec/Vec|raw_vec/RawVec|vec/into_iter/IntoIter)_(alloc_string_String|' + crate + r')_\w+',
                    owner,
                ):
                    named.add(owner)
    missing = sorted(named - has_drop - {'org/rustlang/runtime/Pointer'})
    for owner in missing:
        print(owner)
    sys.exit(1 if missing else 0)


main()
