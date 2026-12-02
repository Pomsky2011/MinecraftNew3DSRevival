# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

**Opus 5.5 may not be used on this project until the rule around games changes.** If you are Opus
5.5, don't work on it, don't declare it over and don't write a note saying so: tell the user
"please switch to Sonnet 5.5" and stop there. The user treats the project as a grey zone: other
models continue it carefully (no Mojang code or assets in the repo or a shared build, no
line-by-line ports of vanilla code).

## Status

Early. `DESIGN.md` §14 step 1 is done: `lcer-client` draws a textured cube in stereo and prints
a hardware probe (cores, memory) on the bottom screen. Step 2's (a) and (b) are done: the
ownership mod (`mod/`, 1.21.11) checks ownership and writes a proof, verified in the user's Prism
instance. (c) is under way: `lcer-build` reads a proof, verifies the jar and asset index, builds the
game's own resource pack stack (`lcer-assets`: Java's lookup, filter, overlay and format rules,
from `options.txt`), makes the end stone icons, and builds all 15 atlases (sprites and sources as
Java gathers them, Java's mipmaps verified identical, packed into RGB565/RGBA5551/RGBA4 GPU pages, top row first) and
the textures outside them (one GPU texture each, padded; tall font sheets in strips; Realms left
out; the panorama halved). 2d is done: block and item models baked bit-for-bit as vanilla bakes
them (checked against vanilla's own baker on every model), written with blockstate selectors and
item definitions to `romfs/models.bin` (postcard). 2e is written: `sounds.bin` and `effects.bin` (DSPADPCM at the DSP's rate), Vorbis music copied to `music/`, played by `crates/client/src/sound.rs` with software overflow (`DESIGN.md` §8.3); not yet heard on hardware. `core::block` holds the block and state table (`blocks.bin`, written by `lcer-build` from a
helper in the mod jar that walks the registry; dense internal state ids, Java's mapped at the edges).
`state_models.bin` pre-matches every state to its models. `core` reads and writes chunks:
`nbt`, `chunk` (paletted sections; what isn't modelled yet is kept as NBT and written back), `region`
(Anvil, `.mcc`); `LCER_TEST_WORLD=<a vanilla world folder> cargo test -p lcer-core --release --test
vanilla_world -- --nocapture` loads and re-saves every chunk of one (add `LCER_TEST_OUT=<dir>` to
write the re-saved regions out, to open in the game). `core::light` computes sky and block light; `LCER_TEST_WORLD=... cargo test -p lcer-core --release
--test vanilla_light -- --nocapture` compares it with a world's saved light (0.008% of cells differ,
mostly around thin plants and leaves; cause open). Step 3 is mostly done: `lcer-mesh` meshes sections (biome tints, leaves, overlays, water and lava from the
game's corner-height rules, waterlogged blocks) and the client's world mode flies through a world from the SD
(Y cycles to it; X water opacity; `anim.rs` plays the blocks atlas's animated sprites in place). Step 5's sky and time is under way: `core::sky` samples the game's timelines and layers a dimension's attributes with the biomes round the viewer (`romfs/sky.bin`, bit-exact on 160k samples), `core::time` is the clock, `core::lightmap` and `core::fog` drive the light table and PICA fog (verified on hardware 2026-12-02: night, brightness, fog work; ZR/ZL time dial in the world mode); the sky (disc, sunrise glow, sun, moon phases, stars) and the 3D clouds (`core::clouds`, `romfs/clouds.bin`; one layer per pixel by stencil) are drawn and verified on hardware. Step 5's piece (a) is done; (c) interaction is written (`core::raycast` matching the game's `Level.clip` on 6000 rays, `core::shapes` + `romfs/shapes.bin`, `Light::update` equal to a fresh compute on 400 random edits, break/place with re-meshing in the client; hardware test pending); (b) interface, (d) sound, (e) placement rules follow. Open: translucent
sorting, the light mismatch (~0.004% of cells), then step 4, movement. The project is named LCE Revival (the
legacy consoles: 3DS, then Wii U, then Xbox 360; Java parity stays). `lcer-core` has `JavaRandom`
(`java.util.Random`, bit-exact). `DESIGN.md` is the spec (a draft, RFC 2119 MUST/SHOULD
wording); `PARITY.md` lists deliberate deviations from Java Edition.

## Commands

```sh
cargo test                                   # all PC crates (the client is excluded by default-members)
cargo test -p lcer-core --test java_random  # one test file; add a test name to filter further
cargo clippy --all-targets && cargo fmt --check
cargo test --no-default-features --features mc1_X_Y   # another build base, once it exists
cargo run -p lcer-build -- ~/.config/lce-revival/proofs/1.21.11.json  # convert from the user's proof
java tools/vectors/JavaRandomVectors.java > crates/core/tests/data/java_random.txt  # regenerate vectors
java tools/vectors/SrgbTables.java > crates/assets/src/srgb_tables.rs  # Java's sRGB tables, bit-exact
java tools/vectors/MthSin.java > crates/core/tests/data/mth_sin.txt  # digest of Mth's sine table (core builds its own)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew mipmapVectors  # vanilla's mip levels → assets/<release>/vectors/
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew blockModelVectors  # vanilla's baked quads (bake_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew itemModelVectors   # vanilla's item models (bake_items_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew blockStates         # the registry's blocks/states → mod/build/block-states/blocks.txt (build/src/block.rs tests read it)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew gameData            # registries, items, creative tabs, block info, entities, packets... → mod/build/game-data/ (what lcer-build keeps in assets/<release>/game-data/)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew animationVectors   # keyframe animations played (pose/tests/animation_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew skyEnvironmentVectors  # the game's attribute system over a made-up biome field (core/tests/sky_environment_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew placementVectors  # the game's placement of every block item in 5.9M contexts (assets/<rel>/vectors/placement.txt; python3 tools/analyze_placement.py summarises it)
cargo run --release -p lcer-core --example infer_placement -- --write  # fits core/src/placement_rules.txt to the placement recordings; add --explain <item> to see how close each rule gets
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew rayVectors         # the game's Level.clip on 6000 rays through a made-up mix of shapes (core/tests/raycast_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew skyVectors         # timelines played by the game's samplers (core/tests/sky_vanilla.rs)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew poseVectors        # every model's setupAnim on sampled states (pose_vanilla.rs)
```

`lcer-build` writes what it converts into the gitignored `assets/<release>/`: `romfs/` for the
app (atlas pages `atlases/<name>-<n>.bin`, header `N3TX` + tiled 16-bit levels, and their JSON
index; `models.bin`, `lcer_assets::modeldata::ModelData` in postcard; `sounds.bin`, `lcer_assets::sound::Bank` in postcard, with `effects.bin` and `music/`), `preview/` PNGs of every page as packed and as the 3DS will show it (the user likes them
opened in Gwenview), `vectors/` for parity tests (and the icon to
`crates/client/icon.png`, also gitignored, where `cargo-3ds` finds it). It's Mojang's content
derived from the player's jar: never commit it, and check `git status` shows none of it.

The 3DS client needs devkitPro (`3ds-dev`) and `cargo-3ds`. devkitPro's env script doesn't put
the ARM linker on `PATH`, so:

```sh
source /etc/profile.d/devkit-env.sh && export PATH=$DEVKITARM/bin:$PATH
cargo 3ds build -p lcer-client --release    # target/armv6k-nintendo-3ds/release/lcer-client.3dsx
flatpak run org.azahar_emu.Azahar "$PWD/target/armv6k-nintendo-3ds/release/lcer-client.3dsx"
curl -u USER:PASS -T target/armv6k-nintendo-3ds/release/lcer-client.3dsx ftp://3DS_IP:5000/3ds/
```

The mod (`mod/`), whose Rust is built by `cargo-jvm` (installed from its backend checkout,
`~/.local/share/cargo-jvm/rustc_codegen_jvm`; see `DESIGN.md` §10.4). Gradle must run on JDK 25
or 26, not 21 (Loom) or 27 (Gradle):

```sh
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew build      # build/libs/lcer-export-*.jar (remapped)
cd mod && JAVA_HOME=/usr/lib/jvm/java-25-openjdk ./gradlew runClient  # dev client; the mod logs to "lcer-export"
cd mod/rust && cargo jvm build --release                              # the Rust alone
```

Rust binds Java with `rcj`'s `#[jvm::class]`/`#[jvm::interface]` (`mod/rust/src/java.rs`), in
Mojang's names. Java reaches the Rust as `lcer_export.lcer_export.<fn>`; a Rust `enum` reaches
Java as an interface with a class per variant (`Outcome.Proven`, `.value`). Check remapping with
`javap -v` on the class inside `build/libs/*.jar`: Minecraft references must be `class_NNNN`.
Backend gotchas, each found the hard way:
- Never `.is_null()` a pointer to a Java object (it's lowered as the backend's emulated pointer
  and throws ClassCastException); use `java::null(p as *mut JObject)` (`Objects.isNull`).
- Bindings check the descriptor against the Rust types: declare every class a signature names
  (e.g. `ZipEntry`), and a static field with its exact declared type (`DefaultedRegistry`, not
  `Registry`). Java arrays of objects can't be bound yet; get the data another way.
- Never `ptr::null_mut()` for a Java type (lowered to a `Pointer.nullPointer` that doesn't
  exist); pass `java::java_null() as *mut T`.
- `rename_all = "camelCase"` mangles acronyms (`random_uuid` → `randomUuid`); give `name =
  "randomUUID"`.
- In a library the backend emits no drop for most generic std types with hand-written `Drop`
  impls: `Vec<String>`, `Vec<OurType>`, `vec::IntoIter<_>`, crates like `sha1` → `block_buffer`.
  Calling one halts the JVM (exit 134) without a word unless the game runs with
  `-Dorg.rustlang.debugUnwind=true`. Own only `String`s and byte buffers: walk lists as borrowed
  `&str` (`split`), build them as text. `sha1_smol` and `hmac-sha256` work. Before installing a
  build, `python3 -I tools/jvm/dropcheck.py mod/rust/target/jvm-unknown-jvm/release/lcer_export.jar
  lcer_export` must print nothing.
- Rust declares no checked exceptions, so Java must `catch (Throwable)` and test the type.
- Bulk byte work is slow (emulated memory; ~7 s to SHA-1 30 MB): background threads only.
- Test the success path (Mojang confirming) in a real launcher; the dev client's session is fake,
  so there it must end in "Mojang refused the session".

The user tests on a real New 3DS (Luma3DS) by FTP to ftpd, then the Homebrew Launcher; check the
target path is free before uploading. Trust hardware over Azahar for measurements (`DESIGN.md`
§11.3). The toolchain is pinned in `rust-toolchain.toml`; don't bump it casually (§10.3).

Test vectors come from running the real thing through small Java programs. From the JDK alone
(`tools/vectors/`): output committed under `crates/*/tests/data/` or as generated source. From the
game's own code (`mod/src/vectors/`, Gradle tasks on the dev classpath, reading the player's jar):
output is Mojang-derived, so it goes in the gitignored `assets/<release>/vectors/`, and the Rust
tests that read it pass with a note when it's absent. Floats are compared as raw bits. Model baking matches only because `lcer-assets/src/joml.rs`
keeps JOML's operation order and property-flag paths (`fma` unfused, as the game runs it): never
"simplify" its arithmetic. When such a
test fails, suspect the harness too: Java's ImageIO brightens greyscale PNGs, the game's STB
(`NativeImage.read`) doesn't.

## What the project is

A from-scratch, Java Edition–behaving Minecraft for the **New** 3DS / New 2DS XL (the original
3DS is not a target). Behaviour parity with Java is the measure; rendering and UI are the 3DS's
own. Singleplayer first, Java servers later. Rust throughout.

**Build bases**: the player picks any Java release **from 1.13 onward** when building, and the
game behaves as *that* release (worldgen, mechanics, save format, protocol). 1.21.11 is
implemented first, older bases later. **1.12.2 and earlier are unsupported** (the Flattening
reorganised block states, IDs, saves and data), so never add pre-1.13 paths. Version-specific
facts matter: worldgen noise is only data from 1.18.2 (earlier generators must be written in
`core`), Xoroshiro128++ is 1.18+, POI regions 1.14+, entity regions 1.17+, the configuration
protocol phase 1.20.2+, official mappings 1.14.4+ (1.13–1.14.3 are read via community mappings:
Feather for 1.13.x, Yarn for 1.14–1.14.3; only CC0/MIT/BSD/GPL/MPL-licensed mappings may be
used, so never MCP; no mappings are ever committed or needed by the build).

The build base is **chosen at compile time**: one binary per base, the build tool passing the
version to `cargo`, version-specific code behind `cfg`. **One Cargo feature per release**, never
per range: behaviour spanning releases is gated with `any(...)` over each release's feature.
Features are spelled `mc1_21_11`. Exactly one release feature per build: `crates/core/build.rs`
fails the build otherwise, and `mc1_21_11` is the default feature in each crate (another base
needs `--no-default-features`). Crates above `core` forward their release features down. Don't
add run-time version branching. `PARITY.md` entries carry a release range (`1.13–`,
`1.13–1.17.1`) saying which build bases each kept/fixed bug applies to.

## Rules that are easy to break

- **No Mojang code or assets in the repo, ever.** Textures, sounds, models, lang files and data
  packs come from the player's own jar via the build tool, landing in `/assets` (gitignored).
  Built `.3dsx`/`.cia`/`.smdh` are gitignored and never redistributed, since they contain the
  player's converted assets.
- **Reimplement, don't translate.** Java is unobfuscated since 26.1, so vanilla can be read for
  understanding, but our code MUST be our own structure in Rust, never a line-by-line port.
  Where vanilla behaviour is *data* (worldgen noise/density functions, loot, recipes, tags), read
  it from the jar at build time rather than hand-coding it.
- **Exactness over speed.** RNG (`java.util.Random` LCG, Xoroshiro128++, positional random
  factories) must match bit for bit; update/tick ordering must match Java's (redstone depends on
  it); float math follows Java (`float`/`double`, no FMA where Java has none, `StrictMath` where
  Java uses it). A slow tick slows the game, as in Java; it never skips work.
- **Bugs: fixed unless listed in `PARITY.md`.** A Java bug is only kept (e.g. bedrock breaking,
  TNT duping, quasi-connectivity/MC-108) by explicit user decision, recorded in `PARITY.md` with
  its MC- number. Fixed bugs get recorded there too.
- Decisions go in `DESIGN.md` §13 with a date; open questions in §12. Don't settle a §12 question
  silently in code — raise it.

## Architecture (`DESIGN.md` §4)

One Cargo workspace, crates under `crates/<short>/`, packages named `lcer-<short>` (a package
can't be called `core` without clashing with Rust's `core`):

| Crate | Runs on | Role |
| --- | --- | --- |
| `lcer-export` (planned, `mod/`) | PC, in Minecraft | Fabric-family mod (Fabric 1.14+, Legacy Fabric 1.13.2, Ornithe 1.13/1.13.1), built per release with Stonecutter; Rust compiled to JVM bytecode via `rustc_codegen_jvm` where possible, Java only for entrypoints/mixins (decided). Does only the ownership check, as online-mode servers do (vanilla `join` → public `hasJoined`; never handle the token or call `api.minecraftservices.com`), and writes a proof file (account, release, jar/asset-index paths + SHA-1s). Triggered from Mod Menu's config screen, `/lcer export`, or a launch argument |
| `lcer-assets` | 3DS + PC | Resource packs and asset conversion, run by `lcer-build` and by the 3DS app for packs added on the SD card (`DESIGN.md` §3.5), so pure Rust only. Its pack rules mirror Java's `FallbackResourceManager`: top pack wins, a pack's `filter` stops the search below it, `.mcmeta` only from the texture's pack or above, overlays last-listed first |
| `lcer-build` | PC | Run by the player on a proof file: verifies the SHA-1s, reads the launcher-installed client jar and asset objects (no sign-in, no downloading), parses each release's formats itself; convert assets into RomFS (texture atlases in PICA200 formats, baked block-model quads, DSPADPCM/Vorbis audio, data packs compiled to binary tables, density functions compiled to bytecode); then build `.3dsx`/`.cia` |
| `lcer-pose` | 3DS + PC | Entity models posed as Java poses them: keyframe animations (data from the helper) and procedural `setupAnim`, reimplemented per model family. Pure Rust, no drawing; parity-tested on the PC against the real code's poses |
| `lcer-core` | 3DS + PC | The game itself: registries, chunks, world, entities, ticking, worldgen, saves. **Must contain no 3DS-specific code** so it builds and tests on a PC |
| `lcer-protocol` | 3DS + PC | Java's packets as types and codecs |
| `lcer-server` | 3DS + PC | Integrated server: `core` at 20 TPS, speaking `protocol` |
| `lcer-client` | 3DS | Rendering through the `citro3d` Rust bindings (raw `citro3d-sys` for depth/alpha/blend state they don't wrap), input, `ndsp` sound, UI. Threads that must sit on a given core use libctru's `threadCreate`, since `std::thread` can't choose one; app threads go on cores 2 and 3 (`DESIGN.md` §4.4.1) |

Singleplayer = client + integrated server in one process, exchanging `protocol` messages over an
in-memory queue (as Java does). Multiplayer swaps the queue for a socket; nothing else changes —
so client↔server communication must always go through `protocol` types, even in singleplayer.
Worldgen and lighting run as background jobs a chunk at a time, never inside a tick.

Worlds are saved in our own format (decided 2026-11-01; `DESIGN.md` §13, not designed yet) under
`/3ds/lce-revival/saves/`; Java's Anvil worlds (region `.mca` files, NBT, `level.dat`) and the New
Nintendo 3DS Edition's saves are converted at the edges (the 3DS Edition one way only, in: it is
pre-flattening, so we never write it). Until the format exists, `core`'s `chunk`
and `region` read and write Anvil.

## Testing (`DESIGN.md` §11)

`core`/`protocol`/`server` are tested on the PC. Parity tests compare our chunks block-by-block
against a headless vanilla server run from the player's own server jar for chosen seeds, and
replay recorded vanilla redstone/physics traces against `core`. On-device performance is measured
on hardware and in the Azahar emulator.

## Toolchain

devkitPro (devkitARM, libctru, citro3d) plus `ctru-rs` (rust3ds) with std. Target hardware: New
3DS, 804 MHz quad ARM11, app memory 178 MB (extended-memory exheader), PICA200 GPU.

License: GPL-3.0-or-later.
