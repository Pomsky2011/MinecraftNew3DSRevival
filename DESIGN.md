# LCE Revival: design specification

Status: **draft** (2026-10-22), for review. Nothing is built yet.

The key words MUST, MUST NOT, SHOULD, SHOULD NOT and MAY are to be interpreted as described in
RFC 2119.

## 1. Goals

1.1. **A Minecraft for the New Nintendo 3DS (and New 2DS XL) that behaves like Java Edition**:
the same blocks, items, mobs, crafting, redstone, fluids and world generation (the same world from
the same seed). Behaviour is the measure, not looks: rendering and the interface are the 3DS's own
(§7, §8).

1.1.1. **Build bases: any Java release from 1.13 onward.** The player picks a release when building
(§3), and the game behaves as that release: its blocks, its world generation, its saves, its
protocol. 1.21.11 comes first; older releases are added after it, and new ones as Java publishes
them (26.1 onward). 1.12.2 and earlier are not supported: 1.13 ("the Flattening", data version
1519) reorganised block states, item IDs, the save format and the data layout, and everything here
is built on the post-1.13 structure.

1.2. **Bugs players rely on are kept, the others fixed.** Kept: breaking bedrock (piston and TNT
methods), TNT duplication, quasi-connectivity, and whatever else technical players build on; the
list is `PARITY.md`'s, and a bug goes on it only by decision. Every other known bug is fixed, and
the fix noted there too.

1.3. **Singleplayer first** (decided §13): the game and its world run on the 3DS. Java servers
come after (§9), sharing the same core.

1.4. **Java's worlds**: worlds are saved in Java's format (§6), so a world moves between a PC and
the 3DS by copying its folder.

1.5. **Not targeted**: the original 3DS and 2DS (a third of the CPU, half the memory); Java 1.12.2
and earlier (§1.1.1); Bedrock Edition's servers or worlds; mods.

## 2. What we ship, and what you bring

2.1. **This project ships no Mojang code and no Mojang assets.** Its own code is GPL-3.0-or-later.
Textures, sounds, models, language files and data packs are Mojang's: each player's build reads
them from their own installed copy of the game, once a mod of ours has confirmed they own it (§3).

2.2. **The build needs a game signed in to an account that owns Minecraft: Java Edition.** The
mod (§3.1) runs inside the player's own game, launched by their own launcher, and checks
ownership exactly as an online-mode server does: the game's own code sends Mojang's session
server a `join`, and the public `hasJoined` endpoint confirms the account has a Java Edition
profile. The access token is read from the game only to hand straight back to vanilla's
`joinServer`, as vanilla's own login does, and is never stored, logged or sent anywhere else; no
API is called that vanilla doesn't call. An offline or cracked launch can't pass (decided §13). Signing in from a tool of
our own was dropped: Mojang serves its API only to Azure apps it has approved, by a review with
no stated timeline (§12). The proof the mod writes is a checkpoint, not DRM: it can be forged by
hand, and isn't meant to stop someone determined to.

2.3. **Behaviour is reimplemented, not copied.** Java Edition is unobfuscated since 26.1 (2025),
and Mojang has published official mappings since 1.14.4, so how vanilla works can be read for
nearly every build base. 1.13, 1.13.1, 1.13.2, 1.14, 1.14.1, 1.14.2 and 1.14.3 have no official
mappings and are read through community-made ones, **only under CC0, MIT, BSD, GPL or MPL**
(decided §13; MCP's terms rule it out): FabricMC's Yarn (CC0) for 1.14 to 1.14.3, and OrnitheMC's
Feather (CC0) for 1.13 to 1.13.2, which Yarn does not cover. Mappings of any kind are only for
reading: none are committed, shipped or needed by the build. Our code is written from that understanding, in our own
structure and in Rust, never translated line by line from Mojang's. Where vanilla's behaviour is
data (§3.3), we read the data from the player's jar instead of rewriting it.

2.4. Releases are source and the build tool; a built `.3dsx`/`.cia` holds the player's converted
assets and is never redistributed.

## 3. Export and build

Two parts (decided §13): a mod that confirms ownership from inside the running game, and a
converter the player runs afterwards on the game files the player's launcher installed.

3.1. **The mod (`lcer-export`)**, one build per release, on the Fabric Loader family: Fabric for
1.14 onward, Legacy Fabric for 1.13.2, Ornithe for 1.13 and 1.13.1 (neither of the others reaches
them). It does only what proving ownership needs (decided §13):
- it shows in Mod Menu (and the like), and opening its config screen starts the build setup; it
  also runs on a client command (`/lcer export`), and on a launch argument, at the title screen
  and then quitting, for scripts and for building many releases in a row;
- it checks ownership (§2.2);
- it writes a proof file, `<config dir>/lce-revival/proofs/<release>.json` (decided §13; the config
  dir is the one Rust's `dirs` crate gives, `~/.config` on Linux, so `lcer-build` finds it): the
  account's name and UUID, the release, the time, and the paths and SHA-256s of the client jar and
  asset index the game is running from, and where the asset objects are. Then it tells the
  player the `lcer-build` command to run next. The client jar is the one on the classpath with
  `net/minecraft/client/main/Main.class` (never obfuscated; Fabric's remapped copy isn't on the
  classpath); the asset folders are the ones the game was started with, kept by a mixin on
  `Minecraft`'s constructor, since the game doesn't keep them.

3.1.1. **The mod is Rust** (decided §13): compiled to JVM bytecode by `rustc_codegen_jvm`, which
can call Java classes, so the Rust calls the game's own classes directly. Java only where Fabric
requires a JVM class of its own shape: entrypoints and mixins. Stonecutter builds the mod per
release and switches its Java between releases; the Rust uses the same per-release Cargo
features as `core` (§5.6). Before 26.1 the game's classes run under Fabric's intermediary names,
and the Rust's classes go into the mod's jar before Loom's `remapJar`, which remaps them with the
Java's. Proven by step 2a (2026-10-23): Rust bound to `BuiltInRegistries.BLOCK` and
`DefaultedRegistry.size()` came out as `class_7923.field_41175` and `class_7922.method_10204`
(`size` resolved through `IdMap`, where it's declared), and counted 1166 blocks in a 1.21.11
client. The Rust compiles to Java 8 class files, so the same holds for the oldest releases.
Step 2b (2026-10-23) ran the whole check in the user's Prism instance: Mojang confirmed the
account, and the proof's client jar and asset index SHA-1s matched Mojang's published ones for
1.21.11 (`ba2df812…`, index 29 `a2f0558b…`).

3.1.2. Two costs found by the spike, for later: `cargo jvm package` bundles the whole Rust
standard library (a 17 MB jar of some 14,000 classes, most unused); and its runtime lives in
`org.rustlang.*`, which would clash with another mod built the same way unless relocated (§12).

3.2. **The converter (`lcer-build`, Rust, on the PC)** takes a proof file, checks the jar and
asset index against the SHA-256s in it, and reads the game's files from where the player's launcher
installed them: the client jar, and the asset objects (sounds, and all language files but
`en_us`, which aren't in the jar). It downloads nothing. Since it parses the jar itself, it parses
each release's formats itself.

3.3. **Convert**, everything the 3DS needs from those files, into the app's RomFS:
- textures: packed into atlases and converted to the 3DS GPU's formats (§7.3), mipmapped;
- block models and blockstates: baked into per-state quad lists (the work Java does at resource
  load, done once on the PC);
- sounds: effects decoded and re-encoded for the 3DS's DSP (DSPADPCM, the only compressed format
  it plays), streamed sounds kept as the Vorbis they are (§8.3);
- data packs (world generation's noise settings, density functions, biomes, structures, features;
  loot tables; recipes; tags; advancements): compiled into compact binary tables, and density
  functions into a small bytecode the core interprets (§5.4). Only from 1.18.2 is world
  generation's noise data in the jar; 1.16.2 to 1.18.1 have biomes, features and noise settings as
  data but the noise itself in code, and 1.13 to 1.16.1 have it all in code. For those, `core`
  carries the generator itself (§5.4);
- registries and language files.

3.4. **Build**: the converted assets, then the app (`cargo` for the 3DS target, §10), into a
`.3dsx` (homebrew launcher) and a `.cia`.

3.4.1. **The app's icon is end stone** (decided §13), from the player's own jar
(`assets/minecraft/textures/block/end_stone.png`, the same path in every release from 1.13): the
48×48 icon by nearest-neighbour ×3, the 24×24 by averaging the 48×48's 2×2 blocks. `lcer-build`
makes both, since `smdhtool`'s own small icon averages each block's top-left and bottom-right
pixels twice and the other two never. Builds without a proof keep libctru's default icon.

3.5. **Resource packs, as Java takes them** (decided §13): a zip or folder with `pack.mcmeta` and
`assets/`, stacked over the vanilla jar, each pack overriding the ones below it, with Java's pack
format check (`major.minor` from 1.21.x), overlays (per-format subfolders, 1.20.2 onward) and
filters (`filter.block`, hiding lower packs' files). At build time the stack is the game's own:
`options.txt`'s `resourcePacks`, lowest priority first (`vanilla`, built-ins such as
`programmer_art`, and `file/<name>` from `resourcepacks/`; packs that mods provide are left out,
with a warning), so the proof records the game directory (proof format 2). Packs can also be
dropped on the SD card and chosen in the game, converted on the 3DS when chosen. The pack stack
and all the texture conversion below therefore live in a crate both run, `lcer-assets` (3DS and
PC, pure Rust: `png`, `zip`), with `lcer-build` a front end to it.

3.6. **Textures** (decided §13): everything, in step 2c.
- Atlases are built from the stack's `atlases/*.json` (1.19.3 onward; earlier releases' atlas
  contents are code, per release): `directory`, `single`, `paletted_permutations` (armor trims),
  `unstitch` and `filter` sources. 1.21.11 has 15 atlases; the block atlas is some 1,650 tiles of
  16×16 with every animation frame, within one 1024×1024 page (the PICA200's largest texture).
  Textures outside atlases (entities, environment, fonts and the like) become textures of their
  own, padded to the GPU's power-of-two sizes.
- Formats: the narrowest that keeps a sprite's alpha. Opaque sprites go to RGB565 pages, cutout
  ones (every alpha 0 or 255) to RGBA5551, the rest to RGBA4, so an atlas can be three pages.
  Cutout mip levels are thresholded to one bit at the sprite's alpha cutoff (0.5, `strict_cutout`
  0.3), the test their coverage was kept for. A format with too few sprites for a page of its own
  (under 64×64, or 1/16 of the wider formats' area) moves up to the next wider one. Textures
  outside atlases take the same choice.
- Mipmaps as the release's Java makes them. 1.21.11's: a strategy per texture (`texture`
  section's `mipmap_strategy`: `mean`, `cutout`, `strict_cutout`, `dark_cutout`; `auto` is cutout
  if any pixel is transparent), the 2×2 mean in linear light through Java's 10-bit tables, alpha
  rescaled per level to keep the level-0 alpha-test coverage (`alpha_cutoff_bias`), and cutout
  textures' transparent pixels first filled from their nearest opaque ones (`solidify`, or a
  darkened colour for `dark_cutout`). Levels up to the game's Mipmap Levels option (0–4).
- Animations: every frame gets its own tile, and faces switch frames by their UVs on Java's
  timing (`frametime`, `frames`). Interpolated animations (23 in 1.21.11) blend on the GPU: their
  faces carry the current and next frames' UVs and the texture combiner mixes them by the tick's
  progress, as Java does each tick.
- Each page's PNG preview is written beside it (as packed, and decoded back from its GPU format),
  for looking at.
- Textures outside atlases (mobs, GUI, sky, fonts) are one GPU texture each, as Java draws them
  (decided §13), padded top left to power-of-two sides, with their `.mcmeta` `blur` and `clamp`.
  Realms' textures are left out (the `realms` namespace and `textures/gui/realms/`); the title
  panorama's faces are halved to 512 in linear light (the top screen shows some 420 pixels of a
  face); a texture taller than 1024 is cut into strips, on glyph rows when a bitmap font uses it
  (1.21.11's `accented` and `nonlatin_european`). The colour maps are also kept as RGB data, for
  biome tints on the CPU.

3.7. **Block and item models** (decided §13), baked by the build as the release's Java bakes them:
- Models: the parent chain (geometry and `ambientocclusion` from the nearest that has them;
  textures merged parent first, `#references` resolved to a fixed point), elements (from/to,
  1.21.11's any-angle and Euler rotations with rescale, `shade`, `light_emission`), faces (UV,
  default UVs from the element, quarter-turn `rotation`, `cullface`, `tintindex`).
- Blockstates: every variant (model, x/y/z quarter turns as one of the cube's 48 symmetries,
  `uvlock`, weight) and multipart part is baked; their selectors (variant keys, multipart
  conditions with `|`, `!`, `AND`, `OR`) are kept as data. The game matches states to models by
  Java's rules and caches what it matched; once `core` defines the release's blocks, the build
  also lists every state from it and stores the matches, so the game only looks them up. The
  states aren't in the jar's data, and the data generator that lists them is only in the server
  jar, which launchers don't install.
- Items: 1.21.4+ item definitions (`items/*.json`) and their model selection, and the flat item
  models Java extrudes from a sprite's edges (`ItemModelGenerator`).
- Quads keep sprite-local UVs (0–1 in the sprite) and the sprite's index, not atlas UVs, since
  animated sprites move between frames. Stored in a compact binary: positions as 16-bit fixed
  point (1/4096 of a block), UVs 16-bit, the rest packed.
- Selection as Java's: a state takes the variant whose key it matches (keys may not overlap), else
  every multipart part whose condition it passes (a property passes if its value matches any of
  its `|` terms, `!v` meaning not `v`). Weighted choices are drawn from `java.util.Random` seeded
  with the position's seed (`Mth.getSeed`): `nextInt` of the total weight; multipart draws one
  `nextLong` and reseeds with it before each part. Doors, beds and double plants seed from their
  lower or head half, so both halves draw alike: that's per block, for `core`. Checked against
  the game for every vanilla block's every state.
- Fluids and block entities (chests, signs, beds, banners, skulls…) aren't in these files; they're
  drawn by code, with the entity models (§3.8).
- Checked against the game: a dev harness bakes every model with vanilla's own code, and every
  quad is compared, floats as raw bits.

3.8. **Entity models** (decided §13). Java has their geometry only as code (each model's
`createBodyLayer`, gathered by `LayerDefinitions.createRoots`, from 1.17; built in the model's
constructor before), so it's taken by running that code, never written into ours:
- A helper program, built in `mod/` beside the mod (Mojang's names in its source, remapped to
  intermediary by Loom as the mod is), which `lcer-build` runs on a JVM against Fabric's own
  intermediary copy of the game (`.fabric/remappedJars/…/client-intermediary.jar`) and the
  launcher's libraries. The mod adds that jar's path and SHA-256 to the proof, and the build checks
  it as it checks the client jar. Legacy Fabric and Ornithe (1.13.x) remap to their own
  intermediaries the same way.
- It writes every layer's part tree: each part's pose and each cube face as the game draws it
  (positions in model pixels, UVs over the texture's size), floats as raw bits.
- And how each entity draws, asked of its own renderer: every renderer is built (no GPU: the real
  model set, stand-ins for what only a running game has), each entity made in a stub level holding
  the vanilla data pack's registries, its render state taken as the game takes it (adult, and baby
  where it has one), and the renderer's `submit` run into a collector that notes each model or
  part it would draw, with the render type, texture and colour. What it draws that isn't a model
  is kept beside the models as such: an item by its item model and display context, a block by
  its state as blockstate files name it (item frames by their own fake states), custom geometry
  by its render type and texture, text. The stand-ins give item and block models that are only
  their names (the 3DS has its own, baked from the same jar), atlases whose sprites are only
  names, a never-opened window, and a camera to displays alone (others ask for one only to place
  name tags). A texture with no file of its own (the shulker's, the shulker bullet's) is drawn
  from the sprite in the atlas it lives in (`shulker_boxes`). Not covered yet: variants beyond a
  new entity's default, nor resource packs' metadata (villager hats).
- Keyframe animations (`AnimationDefinition`, 50 played in 1.21.11: the warden's, the sniffer's,
  the camel's, …), listed by the helper under labels of ours, keyframes as raw bits. The layers
  each plays on are found in the game: every model the renderers build is searched for the
  animations it baked (the warden's five layers, babies' own), and the helper notes any animation
  it doesn't list, any listed that nothing bakes, and any baked below its layer's root. Played in
  Rust as the game plays them: parts looked up in `createPartLookup`'s order, the keyframe pair
  found by binary search, the next keyframe's interpolation, JOML's lerp and `Mth.catmullrom` in
  their own operation order, unfused. `animationVectors` runs the real player on sampled times;
  every play's every part must match bit for bit.
- Procedural animation (each model's `setupAnim`: walking legs, heads following the look, …) is
  reimplemented in Rust per model family, in a pure-Rust crate of its own that runs on the PC and
  the 3DS, `pose` (decided §13), so its parity tests run on the PC and the client only draws. The helper
  runs the real `setupAnim` on sampled render states and records every part's pose to test
  against. Done for every entity model the renderers build in 1.21.11 (336 models, the player's
  with its cape and ears): 128 samples each, their fields filled at random (numbers, flags, enums,
  animation states, held spears, armor stand poses, positions, a dragon's flight history), 43,008
  poses bit-exact. A model's own running counter (the fox's `legMotionPos`) is recorded before each
  call and carried in the state. Constructor-time facts the game bakes in (an armor stand's or an
  illager's hidden hat, the illusioner's shown again by its renderer) are encoded per entity.
  `Math.pow`, `sin` and `atan2` go through `core`'s `libm`, so the 3DS computes them as the PC does.
- In Java, not Rust: the geometry is in `Polygon[]`/`Vertex[]`, arrays of objects, which the Rust
  bindings can't take yet (§3.1.1). The proof (format 3) records the game's Java, its classpath
  and Fabric's intermediary jar, each with its SHA-256, so the build runs only what the game ran.

## 4. Architecture

4.1. One Rust workspace:

| Crate | Runs on | Holds |
| --- | --- | --- |
| `lcer-build` | PC | §3.2–3.4 |
| `lcer-pose` | 3DS and PC | entity models posed as Java poses them: keyframe and procedural animation (§3.8). Draws nothing: the client draws the poses, the PC tests them. |
| `lcer-core` | 3DS and PC | the game: registries, blocks, chunks, the world, entities, ticking, world generation, saves. No 3DS code: it builds and tests on a PC (§11). |
| `lcer-protocol` | 3DS and PC | Java's packets, as types and codecs |
| `lcer-server` | 3DS and PC | the integrated server: `core` driven at 20 ticks a second, speaking `protocol` |
| `lcer-client` | 3DS | rendering, input, sound, the interface; speaks `protocol` |

Beside the workspace, in `mod/`: the ownership mod, `lcer-export` (§3.1), a Gradle build of its
Java and of a Rust crate compiled for the JVM by its own pinned toolchain (§10.4).

Packages are prefixed `lcer-` (a crate named `core` would clash with Rust's own); the text below
uses the short names.

4.2. **Singleplayer is a client and an integrated server in one process**, as in Java: the
server's thread runs the world, and client and server exchange `protocol`'s messages through an
in-memory queue. Joining a Java server (§9) swaps the queue for a socket; nothing else changes.

4.3. The server runs on the cores the client doesn't (§4.4). World generation and lighting run as
jobs in the background, a chunk at a time, never inside a tick.

4.4. **The hardware** (New 3DS): an 804 MHz quad-core ARM11 MPCore, 256 MB of FCRAM, the PICA200
GPU. An app gets 124 MB of memory by default, or 178 MB if its extended header asks for it (which
turns off the system browser and Miiverse overlay): we ask for 178 MB. That takes an extended
header, so a `.cia`; a `.3dsx` gets the 124 MB of whatever title the Homebrew Launcher runs in
(measured, §14 step 1).

4.4.1. **Cores, measured on a New 3DS** (2026-10-23, Luma3DS, `.3dsx`, 804 MHz on): threads created
on cores 0, 2 and 3 ran there, each at the same speed (a 2,000,000-iteration loop in 22.4, 22.4
and 23.3 ms). A thread created on core 1 (the system core, with 30% of it granted first) ran on
core 2 instead, at full speed; why is open (§12). So the server, world generation and lighting
have cores 2 and 3 to themselves, the client keeping core 0. Rust's `std::thread` can't choose a
core on the 3DS: such threads are created through libctru's `threadCreate`. The sound thread
(§8.3) is on core 3 above the background work's priority, so mixing never takes from the frame.

## 5. The simulation

5.1. **20 ticks a second, as Java**, within the simulation distance (default 4 chunks, a setting;
Java's minimum is 5). When a tick runs long the game slows, as Java's does, rather than skipping
work: behaviour is exact before it is fast.

5.2. **Exact randomness**: `java.util.Random`'s LCG, Xoroshiro128++ (1.18 onward) and their seeding (positional
random factories included) reimplemented bit for bit, since world generation and many behaviours
depend on their exact sequence.

5.3. **Exact order**: block updates, neighbour updates, scheduled ticks, random ticks, block
events and entity ticking run in Java's order, which redstone depends on (quasi-connectivity
included, §1.2).

5.4. **World generation from the data** (§3.3): noise router, density functions (as bytecode),
surface rules, carvers, features and structures, by Java's chunk stages (structure starts,
references, biomes, noise, surface, carvers, features, light). The same seed MUST give the same
blocks as Java of the build base (§11.2). Before 1.18.2 the generator is code, not data (§3.3):
`core` reimplements each era's (1.13–1.17, 1.18–1.18.1) as its own generator.

5.6. **Per-version behaviour**: where releases differ (world generation, mechanics, the bugs of
§1.2), `core` follows the build base, **chosen at compile time** (decided §13): one binary per
build base, the build tool passing the version to `cargo`, and version-specific code selected with
`cfg`, so the 3DS binary carries only its own release's behaviour. **One Cargo feature per
release** (decided §13), never per range: a behaviour spanning releases is gated on every feature
in its span (`any(...)`), not on a range alias, so what a build contains is always readable from
the release alone. Exactly one release feature is on per build; the build fails otherwise.
Features are spelled `mc1_21_11` (decided §13; dots aren't allowed in feature names). Tests run per
build base (§11.2).

5.5. Floating point: Java's `float`/`double` semantics (IEEE 754, no fused multiply-add where Java
has none), and `StrictMath` where Java uses it, so physics and generation round as Java's do. The
3DS's VFP has double precision.

## 6. Worlds

6.1. **Java's format**, as the build base writes it: a world folder of `level.dat`, region files
(`.mca`, Anvil: chunks as zlib-compressed NBT, sectors of 4 KiB), POI regions (1.14 onward),
entity regions (1.17 onward), player data; the data version of the build base. On the SD card under `/3ds/lce-revival/saves/`.

6.1.1. A chunk too big for its region file (over 255 sectors, about 1 MB compressed: a chest of
books of random 3-byte characters will do it) is written as Java does from 1.15, to an `.mcc`
file beside the region, the region's entry flagged as external; read back the same way. A parity
case (§11.2).

6.2. A world from a release newer than the build base is refused, not opened (as Java does); an older one is
upgraded by the same data fixes Java applies, as far as we implement them, and otherwise refused.

## 7. Rendering (`client`)

7.1. citro3d (devkitPro's PICA200 library), through FFI from Rust (§10).

7.2. Chunk sections (16³) meshed on a background job when they change: faces against opaque
neighbours culled, per-vertex light and ambient occlusion (Java's smooth lighting), opaque,
cutout and translucent passes, translucent faces sorted. Render distance separate from simulation
distance (§5.1).

7.3. Textures in the GPU's formats (ETC1 where it looks right, RGBA4/RGB565 or RGBA8 where it
doesn't), atlases within the GPU's size limits (§12); animated textures by updating atlas tiles.

7.4. Stereoscopic 3D from the slider. The bottom screen holds the hotbar, inventory, crafting,
chat and the map, touch-driven.

## 8. Input, interface, sound

8.1. Circle pad to move (or the D-pad: a setting, for a worn or broken pad), C-stick to look, ZL
use, ZR attack, L/R hotbar, A jump, B sneak, X inventory, Y drop; all rebindable.

8.2. Menus are the 3DS's own layout, with Java's options and semantics behind them.

8.3. Sound through the DSP (`ndsp`), from one thread that owns all of it; the game sends requests
and never waits.
- **Events**: every pack's `sounds.json`, merged and resolved as `SoundManager` does, weighted
  choice included, into `sounds.bin`.
- **Effects** (all but streamed sounds, 73 MB of Vorbis): DSPADPCM at the DSP's own 32.7 kHz, above
  which nothing reaches the speakers, 141 MB in one file, `effects.bin`. That can't fit in
  memory, so effects are read on first use into an 8 MB cache in linear memory.
- **Streamed sounds** (music and discs, 273 MB): the Vorbis files as they are, decoded on the sound
  thread by `lewton` (pure Rust, as packs on the console need it anyway). Two at once.
- **Channels**: of the DSP's 24, 2 are streams, 1 the software mix, 21 effects (a stereo effect
  takes two, since DSPADPCM is mono). When those run out, further effects are decoded and mixed on
  the sound thread into the software channel, up to Java's 247 sounds; past that they're dropped,
  as in Java.
- Pitch, volume, reach and distance follow `SoundEngine` and OpenAL's linear model; the left/right
  pan is ours, constant power (OpenAL's depends on the output device).

## 9. Java servers (after singleplayer)

9.1. One protocol version at a time: the build base's (1.21.11: protocol 774, to confirm; 1.13:
393). Handshake, status, login, configuration (1.20.2 onward; registries from the server), play.

9.2. **Sign-in on the 3DS**: the device-code flow on the 3DS itself (the code shown on screen,
typed in on a phone or PC), tokens kept on the SD card and refreshed (decided §13). Online-mode
servers' encryption (RSA, then AES/CFB8) and compression (zlib), via mbedTLS.

9.3. **Chat signing off by default**, as the No Chat Reports mod: messages are sent unsigned, and
signed only to a server that requires it (`enforce-secure-profile`), which the player is asked to
allow once per server. **No telemetry**: nothing is ever sent to Mojang or Microsoft but sign-in
and session joining; what the client tells a server (view distance, language, skin parts, server
listing) is the player's settings, each one off-able.

9.4. Not aimed for: the large networks' anti-cheat (Hypixel and the like).

## 10. Language and toolchain

10.1. Rust throughout: `ctru-rs` (the rust3ds project's safe wrapper over libctru) on the 3DS, with
std. The GPU through citro3d's Rust bindings, `citro3d` (decided §13): they cover render targets
with depth, stereo projection, shaders (assembled by `picasso` at compile time), vertex and index
buffers, textures and texture combiners. What they don't wrap yet (setting the depth test, alpha
test and blending, which the passes of §7.2 need; fog) is called through `citro3d-sys` directly.
None of rust3ds's crates are on crates.io: they come from Git, Cargo.lock pinning the commit.

10.3. The toolchain is a pinned nightly (`rust-toolchain.toml`), since the 3DS target builds its
standard library from source. Moving it is deliberate: rust3ds's on-device test harness tracks
rustc's unstable test internals, which changed twice between June and September 2026.

10.2. devkitPro's devkitARM, libctru and citro3d are build dependencies, as is the player's copy
of Minecraft (§2.2).

10.4. The export mod: Gradle (9.7.1, by its wrapper) with Fabric Loom (Legacy Fabric's and
Ornithe's for their releases) and Stonecutter. Gradle itself runs on JDK 25 or 26: Loom 1.18 needs
25, and Gradle 9.7.1 can't read JDK 27's class files. The mod is compiled for the JDK each release
needs (8 for 1.13 to 1.16, 16 for 1.17, 17 for 1.18 to 1.20.4, 21 from 1.20.5, and what 26.x
asks). `rustc_codegen_jvm` (`cargo-jvm`) with the nightly it pins, separate from the 3DS's
(§10.3); `cargo-jvm` installed from the backend's own checkout, and `rcj` (its interop macros)
taken from Git at the backend's commit, since crates.io's copies of both lag the backend that
`cargo jvm setup` clones.

## 11. Testing

11.1. `core`, `protocol` and `server` build and test on the PC; nothing in them knows the 3DS.

11.2. **Parity tests against vanilla**, per supported build base: for chosen seeds, chunks generated by a vanilla server
(headless, from the player's own server jar) are compared block by block with ours; redstone and
physics cases are recorded from vanilla (a contraption's states tick by tick, an entity's
positions) and replayed against `core`.

11.3. On the 3DS: frame time, tick time and memory, measured on hardware and in the Azahar
emulator, per step. Hardware is the authority: Azahar reported nonsense for a thread's core
(`svcGetProcessorID`) and for memory in use, where the console gave sane values.

## 12. Open questions

- Why a thread created on core 1 runs on core 2 (§4.4.1), and whether core 1 is worth having at
  all, given its share is capped.
- The PICA200's texture size and format limits as citro3d exposes them, and how much VRAM the
  chunk meshes may take.
- Whether 1.18+ world generation can run fast enough to keep ahead of walking (and flying) speed
  at a small render distance, and what to do when it can't.
- How far back worlds are upgraded (§6.2).
- Mojang's terms (checked 2026-10-23: the Minecraft EULA, the Usage Guidelines, the Microsoft
  Services Agreement) allow mods outright, and are relaxed about what a player makes for
  themselves. They don't address a third-party program that reimplements the game; nothing grants
  it, and the Usage Guidelines can be withdrawn without notice. A risk accepted, not solved. The
  name breaks the Usage Guidelines' naming rule ("Minecraft" mustn't be the dominant part of a
  title); kept by decision (§13).
- Trimming the mod's Rust jar to what it uses, and relocating `org.rustlang.*` (§3.1.2).
- Sign-in for online-mode servers (§9.2) still needs an Azure app Mojang has approved
  (`aka.ms/mce-reviewappid`); whether to apply, and when.
- Which releases after 1.21.11 to follow, and how quickly; in what order the older build bases
  (1.13–1.21.10) are added.
- `asaneevee` (raised 2026-11-01): the user's own mod, used by their skyblock and "eevee" worlds.
  It adds no blocks or items: it changes entity behaviour and adds a few gamerules and controls.
  So converting those worlds needs no new block names; it needs the extra gamerules kept in the
  level data, and (if wanted in the game) its entity behaviour and controls reimplemented. The user
  wants all of it supported, but only when turned on, in a private branch or behind a switch (a
  Cargo feature?); open: which, and where its behaviour is specified (§3.5 leaves mod packs out of
  the resource stack).
- Our native world format (decided 2026-11-01, §13; not designed): chunk and section layout,
  compression, how a world is split into files, how much of Minecraft's model it assumes, and how
  the Anvil edge's NBT is kept for what isn't modelled. Reading the New Nintendo 3DS Edition's saves
  needs its block-id table (not found in the community's documentation), its `cdb` compression
  (unidentified) and its chunk and world bounds.
- Small-world options (raised 2026-11-01, not designed yet): a limited world size, and a skyblock
  world option that swaps the overworld for an empty, Protosky-style world and makes every
  advancement, block and item obtainable inside a small area, for the console's sake (the inverse
  of vanilla, where reaching things needs a big world). Needs: how size is bounded (border,
  generation limit); how each unobtainable item gets a source (sky-island structures, recipes,
  trades?); whether it is a new world type or a rule layered on the existing generators; and the
  `PARITY.md` entries it adds as a deliberate deviation from Java.

## 13. Decisions

- 2026-10-22 (user): a separate repository, `MinecraftNew3DSRevival`; exact Java parity in
  behaviour, keeping the bugs players rely on (breaking bedrock, TNT duping, quasi-connectivity);
  released as source with a build tool that needs a real copy of Minecraft and an account that
  owns it; Rust (or C++) over ctru; Java server compatibility, the big networks not aimed for;
  singleplayer first; sign-in by device code on the 3DS; No Chat Reports-style chat signing and
  control over what is sent; GPL-3.0.
- 2026-10-22: GPL-3.0-or-later (the FSF's recommended form; `-only` if preferred); the original 3DS
  not targeted (§1.5); worlds in Java's format (§6).
- 2026-10-23 (user): build bases are every Java release from 1.13 onward, and the game behaves as
  the chosen one (§1.1.1); 1.12.2 and earlier unsupported (the Flattening reorganised the data).
  1.21.11 first.
- 2026-10-23 (user): the build base is chosen at compile time (§5.6); `PARITY.md` tracks kept and
  fixed bugs with the releases each applies to; 1.13 to 1.14.3 are read through unofficial
  mappings (§2.3).
- 2026-10-23 (user): mappings only under CC0, MIT, BSD, GPL or MPL: Yarn and Feather, not MCP
  (§2.3); one Cargo feature per release (§5.6).
- 2026-10-23 (user): features spelled `mc1_21_11`; development starts with §14 step 1 and `core`'s
  foundations (Java's random generators) in parallel.
- 2026-10-23 (user): step 2 converts everything in §3.3. The game's files come from a mod in the
  player's own running game (Fabric, Legacy Fabric for 1.13.2, Ornithe for 1.13 and 1.13.1), which
  checks ownership with Mojang through the game's session; the player runs `lcer-build` on the
  export afterwards (§3). The mod is Rust compiled to JVM bytecode where that works, built per
  release by Stonecutter (§3.1.1). Mod Menu's config screen, a client command and a launch
  argument all start an export.
- 2026-10-23 (user): resource packs as Java takes them, from the game's own enabled list at build
  time and from the SD card at run time (§3.5); all textures in step 2c, RGB565 for opaque
  sprites and RGBA4 for the rest, every animation frame in the atlas, interpolation blended on
  the GPU, Java's mipmapping (§3.6).
- 2026-10-24 (user): block and item models in step 2; states matched in the game (cached) and,
  once `core` defines blocks, at build time too; compact binary quads; every model checked
  against vanilla's baking (§3.7).
- 2026-10-24 (user): textures outside atlases one GPU texture each; padded, not resampled; colour
  maps as textures and as data; Realms' textures left out; the title panorama downscaled (§3.6).
- 2026-10-24 (user): cutout sprites to RGBA5551 pages, partial transparency only to RGBA4: tinted
  greyscale cutouts (the grass side overlay, leaves) lost their detail at RGBA4's 4 bits (§3.6).
- 2026-10-24 (user): entity model geometry from running the game's own code at build time, in a
  helper JVM on Fabric's intermediary copy of the game, its path and SHA-256 in the proof (§3.8);
  not exported by the mod, nor read from bytecode, nor through a remapper of ours.
- 2026-10-24 (user): the proof hashes with SHA-256, not SHA-1: SHA-1 collisions can be made
  (SHAttered; chosen-prefix since 2020), and the build runs code from the jars it names (§3.1).
- 2026-10-24 (user): that helper is Java, in the mod's jar (the bindings can't take arrays of
  objects), run on the game's own Java with the classpath the mod recorded; each entity's layers,
  textures and render types asked of the game's own renderers (§3.8).
- 2026-10-24 (user): entities' non-model draws kept as such; textures without a file drawn from
  their atlas sprite; keyframe animations exported as data and played in Rust, checked bit for bit
  against the game's player (§3.8).
- 2026-10-24 (user): procedural animation (`setupAnim`) reimplemented in Rust per model family,
  not run from the game or exported as data, each family checked against the real code's poses;
  it lives in a new pure-Rust crate for PC and 3DS, `lcer-pose`, not in `client`; the keyframe
  player moves there too, `assets` keeping the data and its format (§3.8). The entities the helper
  can't yet export come first.
- 2026-10-24 (user): `Mth`'s sine table in `core`, filled by `build.rs` on the PC and baked in as a
  constant (the 3DS's libm never computes it), checked entry by entry against the JDK's
  `Math.sin`. `pose` maps layers to model families by a table of its own, the parity test catching
  any layer mapped wrong; the viewer previews walking and looking.
- 2026-10-24 (user): every animation the game has is reimplemented in `pose`: all entity
  models' `setupAnim`, the player model, block entities' (chest lids, bell, enchanting book,
  conduit, skulls, banners, pots) and held items' drawn by code (shield, trident, first-person
  arms). Committed a family at a time once bit-exact on the PC; the viewer gets named toggles per
  family for their states.
- 2026-10-24 (user): the panda's sneeze is fixed, not kept: its head eases back up as the code
  plainly means, where Java's integer division leaves it down (PARITY.md).
- 2026-10-23 (user): the app's icon is the player's end stone texture, the small one averaged
  down from the large (§3.4.1).
- 2026-10-23 (user): the mod's proofs go in our config directory; its config screen waits for a
  "Check ownership" press; the launch argument is `-Dlcer.export=true`; Mod Menu is optional.
- 2026-10-23 (user): `rustc_codegen_jvm` is used for the mod (§3.1.1). The mod does only what
  proving ownership needs, checking it as online-mode servers do (`join`, `hasJoined`), and writes
  a proof; `lcer-build` reads the launcher-installed jar and assets itself (§3). The name stays,
  though it breaks the Usage Guidelines' naming rule (§12).
- 2026-10-23: the GPU through the `citro3d` Rust bindings, with `citro3d-sys` for what they lack
  (§10.1), after step 1 drew a textured cube in stereo on a New 3DS at 60 frames a second;
  threads on cores 2 and 3 (§4.4.1).
- 2026-10-25 (user): the player is drawn from the game's own avatar renderers (wide and slim,
  exported as `minecraft:player` states) with the account's real skin and cape, fetched **on the
  3DS at run time**, not by the build tool or the mod (which stay offline and token-free): the
  public session-server profile for the UUID (TLS to Mojang, which needs DigiCert Global Root G2
  added to the HTTP context; to be proven on hardware), then the skin and cape textures from
  `textures.minecraft.net`, and OptiFine's cape by name over plain HTTP. An in-app setting picks
  the cape (Mojang, OptiFine, none), Mojang's first by default. Fetched files are cached on the SD
  card and refreshed once per launch; offline, the cache or a default skin is used.
- 2026-10-25 (user): the console's own TLS (`httpc`) can't complete a handshake with Mojang's
  servers (error 0xd8a0a03c even with certificate checks off), so `https` requests run TLS in
  software on the console: rustls with a RustCrypto provider (`rustls-rustcrypto-azul`: pure Rust,
  TLS 1.3 / 1.2 ECDHE, RSA signature checks), over a plain socket, checking the chain against
  DigiCert Global Root G2 (embedded). Checked against the live session server from a PC first.
  `http` requests (textures, OptiFine capes) still use `httpc`. Replaces the "added to the HTTP
  context" wording of the entry above. Not audited; carries only a skin's profile, no secrets.

- 2026-11-01 (user): effects are DSPADPCM at the DSP's rate, loaded on demand; music stays Vorbis,
  decoded by `lewton`, to be measured on the console, with Tremor the fallback if it can't keep up.
  Overflow past the DSP's channels is mixed in software, not dropped or stolen, to reach Java's
  count. IMA-ADPCM, the earlier plan, isn't something the DSP plays. The first pass includes the
  viewer's sound test and its entities' ambient and step sounds. Category volumes wait for the
  options menu (§8.2): everything plays at 1.0 until there is one.
- 2026-11-01 (user): block and block-state definitions come from the game, read at build time:
  a helper in the mod jar (as the entity model helper) walks the registry and writes a table
  (every block, its properties, every state with its attributes) that `lcer-build` turns into
  `blocks.bin`; `core` loads it. Behaviour (ticks, interactions) stays written in `core`. `core`
  numbers states by its own dense internal IDs, mapping to Java's global state IDs at the edges
  (saves, protocol, parity tests); the table carries both. The first slice is every block of
  1.21.11, not a handful.
- 2026-11-01 (user): chunks in `core` hold each section's blocks paletted as Java's (a single value
  costs nothing, then a palette of `StateId`s with bit-packed indices, no entry spanning longs),
  so memory stays low and the save format is the memory format. A chunk keeps the NBT of what it
  doesn't model yet (biomes, light, heightmaps, block entities, structures) and writes it back
  untouched, so a loaded and saved vanilla world loses nothing; that data goes stale where blocks
  change until each part is modelled. The first slice is the whole round trip: NBT, sections,
  region files (zlib, gzip, uncompressed and LZ4 read; zlib written; `.mcc` both ways), tested
  against the player's own vanilla worlds (gitignored, via `LCER_TEST_WORLD`).

- 2026-11-01 (user): the game's native world format is our own, not Anvil, and Anvil (Java
  worlds) and the New Nintendo 3DS Edition's saves are converted at the edges. This amends §6.1
  and the architecture note that a world folder copies unchanged between PC Java and the 3DS: it
  no longer does, only through the converter. Priority: reading the 3DS Edition's saves into our
  format and Anvil (reading can't damage the original; the community's documentation of its
  `cdb`/`.vdb` chunk files is preliminary). **Never the other way**: nothing is written into the
  3DS Edition's format, since it is pre-flattening (numeric block ids and data values), like the
  pre-1.13 Java releases the project doesn't support. Wherever
  possible the world storage and converters stay free of Minecraft's rules, so they are reusable.
  The format itself is open (§12) until designed. The `core::nbt`, `chunk` and `region` modules
  are the Anvil edge.
- 2026-11-30 (user): water and lava are meshed with the game's own corner-height rules, in our own
  code (`lcer-mesh::fluid`); water first, with waterlogged blocks. What fluid a state holds comes
  from `core::block` (the `water`/`lava` `level`, `waterlogged`, kelp, seagrass, bubble columns),
  checked against the helper's fluid flag on every state; the helper now also writes
  `isSolid()` (`flags::SOLID`), which the corner averaging needs. Known gap: a fluid face is hidden
  only by a full neighbour face, where the game also hides it behind partial ones (a low flow beside
  a bottom slab). Translucent sorting, then animating every atlas sprite (their frames are already
  in the atlas), come after.
- 2026-12-01 (user): the project will be renamed LCE Revival, everything included (repo folder, crate
  prefix, the app's name, the SD and config paths, the mod id), after the current water test on
  hardware. "LCE" names the platforms, the legacy consoles of Legacy Console Edition: behaviour
  stays Java Edition parity (§1, PARITY.md), and nothing from LCE's own code is used. Targets in
  order: the New 3DS first, then the Wii U, then the Xbox 360 (jailbroken). Until the rename, `lcer`
  stays the prefix. What each target needs of the client and the asset converter, and PowerPC's
  big-endian byte order, are open (§12) until the Wii U is started; `core`, `protocol`, `server`,
  `assets`, `mesh` and `pose` stay free of any one console, as §4 already requires.
- 2026-12-01 (user): animated sprites in the world play by copying the frame to show over the
  sprite's first frame's slot in the atlas page, at every mip level, and uploading only the changed
  tiles (`lcer-assets::animate`, the client's `anim.rs`), before the frame begins (inside a citro3d
  frame the copies are only queued and libctru's queue panics when full). The vertices never change,
  so nothing is re-meshed, and only the sprites the built world shows are played (6 of the blocks
  atlas's 73 in the test world). Sprites with `interpolate` step instead of blending; the viewer still
  rebuilds UVs per tick for its own batches, and the world restores every sprite's first frame on
  leaving.
- 2026-12-02 (user): world generation gets a **looser milestone**, in a bounded world, ahead of
  the exact one (this narrows §5.4, which asks for Java's blocks from the same seed, for these world
  types; the Java-seed generator stays the long goal). Two world types, selectable per world: an
  **LCE-style generator** written in `core` from the older releases' behaviour (noise terrain and the
  classic biome layers, the classic caves and ores, and the structures that make everything
  obtainable in one world; never from LCE's source, §1 and the grey-zone rule), and the **data-driven
  1.21.11 generator** (§3.3) made finite. The world is **8192 by 8192 blocks** in every dimension, 384
  high in the Overworld (-64 to 320) and 256 high in the Nether and the End, the End with many outer
  islands, with a hard edge as LCE's worlds have. Checked by rules (biomes, ore heights, structure
  spacing, every needed structure present) and by rendered previews, not block by block against
  Java. Open: the Nether's portal scale against an Overworld of the same size, and the End's
  layout. Comes after the sandbox milestone (steps 5 and 9).
- 2026-12-02 (user): step 5 (blocks and items) is planned in five pieces, in this order, each testable
  on the 3DS: **(a) sky and time**: a day of 24000 ticks with the sky colour and fog following it,
  the sun, the moon's phases, stars and clouds (`celestials` and `environment` textures);
  **(b) the interface**: text from the game's fonts, sprites and nine-patches from the `gui` atlas,
  the HUD (hotbar, crosshair), the pause menu and the creative inventory with the game's own tabs in
  its order and names from the language files; **(c) interaction**: a ray from the eye to the block
  looked at, the selection outline (the blocks' outline shapes, not their collision shapes),
  breaking (instant in creative) and placing, with the sections that change meshed and lit again;
  **(d) sound**: break, place, step, fall and hit sounds by each block's sound type, footsteps, the
  interface's clicks; **(e) placement and neighbour rules**: the state a placed block takes
  (facing from the look, halves from the aim, waterlogging) and the shape updates that follow
  (fence, wall and pane connections, stairs corners, snowy grass, redstone dust...), checked by
  recording the game's own results in the test level, as the movement was. The interface has two
  **layouts, a setting**: by default the New Nintendo 3DS Edition's (as the user remembers it, with
  OptiCraft Heritage's build as a visual reference only, never its code or assets, and pictures the
  user supplies), and Java Edition's. Data still to export for this: language files, creative tabs,
  outline shapes, block sound types. Putting the neighbour updates inside the first interaction
  milestone makes step 5 the longest so far (the estimate moves from 2-4 weeks to 6-10).
- 2026-12-02 (user): **step 5, piece 0: export everything the game's code holds, once**, so no later
  step needs the mod changed or the player's export repeated. `GameData` (in the mod's jar, run by
  `lcer-build` like the other helpers) writes raw text dumps to `assets/<release>/game-data/`
  (gitignored: Mojang-derived): `registries.txt` (every built-in registry's numeric ids),
  `items.txt` (default data components as JSON), `creative_tabs.txt` (each tab's row, column, icon
  and stacks, and the search tab's), `block_info.txt` (per state: sound type, hardness, blast
  resistance, tool need, push reaction, map colour, solid render, pathfinding, outline, interaction
  and support shapes) with `sound_types.txt`, `entities.txt` (size, category, tracking, default
  attributes), `attributes.txt`, `effects.txt` (with attribute modifiers), `potions.txt`,
  `fluids.txt` (tick delay, drop off, slope distance, lava's per dimension), `game_rules.txt`,
  `packets.txt` (each protocol phase's packet ids, both directions). Language files, sounds.json
  and the data packs are in the jar and the asset index, which the build tool reads itself. The
  dumps are converted to the app's binary tables by the step that first needs them. After the
  player installs this mod build and exports a fresh proof (it pins the jar's SHA-256), nothing
  here needs the mod again; a new release needs only its own run.
- 2026-12-02 (user): **step 5 (a), sky and time**, decided: the game keeps the sky as data in the
  jar (1.21.11's environment attributes: `dimension_type/*.json` `attributes` for sky, fog and cloud
  colour and cloud height; each biome's `attributes`; `timeline/day.json` and `moon.json` as
  keyframe tracks with easing and a modifier per attribute: sun, moon and star angle, sky and fog
  colour multipliers, star brightness, sunrise/sunset colour, cloud colour, sky light level, factor
  and colour). `lcer-build` reads that data; `core::sky` samples it as the game does (bit-exact,
  checked against the game's own attribute system on sampled ticks, as the movement was). Pieces,
  in order: **a1** the day clock and sampling (`core::sky`, `core::time`; parity vectors);
  **a2** the sky dome, sky and fog colour, the sunrise glow, sun, moon (phases from the `moon`
  timeline), stars (the game's fixed-seed layout); **a3** hardware fog on the PICA200's fog unit
  from the game's colours (start and end from the view distance as the game sets them; water and
  lava have their own) and the night's darkening of the world by the game's sky light level, factor
  and colour (no brightness tweak; the lighter night the user declined); **a4** clouds, **3D only**
  (the game's "Fancy": no setting for flat or off), scrolling by the game's rules at the dimension's
  cloud height (192.33 in the Overworld), tinted by the timeline. Time runs at 20 ticks a second (a
  day is 24000), with a debug dial: set dawn, noon, dusk, midnight, or run 60x. Weather (rain,
  thunder, their sky darkening) waits for ticking; the Nether has no sky and the End its own, so
  both wait for dimensions, but the data path takes any dimension's attributes.
- 2026-12-02 (user's screenshots of the New Nintendo 3DS Edition, kept outside the repo): the
  interface's **default layout** follows what the user's own copy shows, redrawn from the Java
  jar's textures and fonts, never its assets. **Top screen**: the world with a crosshair, status
  messages along the bottom (such as the auto-save notice), and, in survival, the experience bar
  across the top, hearts at the left and hunger at the right under it, the held item at the
  lower right. **Bottom screen** (320 wide, centred): the hotbar in a strip across the top (nine slots,
  the selected one outlined, a count under each stack), then a bar with the player's coordinates
  (`X: 3136, Y: 65, Z: 4`), then a map panel on the left and, down the right, three large buttons:
  the inventory (a chest), crafting (a crafting table) and pause. The menus are on the bottom screen
  too, as lists of wide buttons with an icon, a title bar and legends for the face buttons (A
  select, B back), under the logo and splash text on the top screen. The bottom screen is a
  touch screen, so those buttons are touch targets as well as button-driven. The Java layout, the
  other setting, keeps everything on the top screen.
- 2026-12-02 (user): the **HUD's first pass**: the bottom screen shows the 3DS Edition layout by
  default, and a button flips it to the debug readout and back (the layer-toggle tap moves to that
  page). The map panel becomes a live top-down map of the loaded chunks from each block's map
  colour, centred on the player (an empty frame first). Slots, buttons and digits are laid out as the
  3DS Edition has them but drawn with the Java jar's own GUI sprites and font, scaled up; the hotbar
  shows real item icons (blocks in 3D at the GUI angle, flat items), from the baked item models.
- 2026-12-02 (user's screenshots of the 3DS Edition's inventories, kept outside the repo): the
  **inventory screens** are on the bottom screen, under the same hotbar strip. A panel holds the
  armour slots (four outlined icons in a row) over the 3 by 9 inventory grid; along the bottom, a tab
  bar of large icon buttons, with the selected tab raised and the inventory tab (a chest) at the
  right. The creative tabs show a title ("Building Blocks"), a grid of 3 rows by 8 items with the
  selected one outlined, and a scrollbar with up and down arrows; the survival crafting tabs
  ("Structures") show the recipe's count and result in a box at the right of the title, the items
  craftable bright and the rest dimmed. The top screen shows the player's model, the screen's name
  ("Inventory"), a bar with the selected item's name, and the face-button legends (A Take All,
  B Exit, X Quick Move, Y Take Half). Tabs here follow the game's own creative tabs and order (as
  decided), in this layout.
- 2026-12-02 (user): **3D depth**: the world lies behind the screen from a block away (the screen
  plane 1 block out, the eyes up to 1/16 block apart), and the first-person hand, nearer, just in
  front of it, with the same eyes, so the hand and what it overlaps (the block outline) never
  disagree. Before, the screen plane was 8 blocks out and the world popped out of the screen.
- 2026-12-02 (user): **step 5 (e), placement and neighbour rules**, decided: no block's rules are hand-
  written one by one. A harness (`PlacementVectors`, the game's own `getStateForPlacement` and
  `canSurvive` called through a real player in a stub level) records, for every block, the state it
  places or that it cannot be placed, across the clicked face, where on it, the player's yaw (16
  steps) and pitch, sneaking, and whether the place is in water. `lcer-core` implements a small
  library of rules (facing from the look or the face, axis from the face, half from where it was
  aimed, waterlogged from the water, wall or floor mounting...) and a table says which rules each
  block's properties follow; a test replays the recordings and every block must match, and a block
  whose recorded behaviour no rule fits is listed in `PARITY.md` as unhandled (placed in its default
  state) rather than silently wrong. Neighbour updates (fences, walls, panes and bars connecting, stairs'
  corners, snowy grass, a torch whose support goes) come after, family by family, by the same
  method, and run on both placing and breaking a block.
- 2026-12-02 (user): **block entities** (chests, signs, beds, banners, heads...) are drawn from a
  recording of the game's own block entity renderers (the mod's `BlockEntityRenders`: every state's
  models, poses, sprites and sign text slots), baked at rest into the section meshes like block
  models (`block_entities.bin`); moving parts (banner sway, bells, the enchanting book, the conduit)
  will be drawn each frame. Signs show the world's text in the game's font and are written on the
  bottom screen's own sign screen (a QWERTY keyboard worked by the stylus or the buttons), or with
  the 3DS's keyboard: `sign_editor = own | system` in `controls.txt`, own by default.
- 2026-12-02 (user): **crashes**: a Rust panic or a CPU exception (any of the app's threads) shows
  what happened on the bottom screen (the panic and where; or the exception, the address it
  touched, the registers) and writes it to `crash.txt` beside the game's data, stamped with the
  build's commit; START goes back to the Homebrew Launcher. Addresses are read against that build's
  `.elf`.

## 14. Steps

Each step its own commit, its tests passing.

1. **Toolchain**: a Rust app on ctru-rs drawing a textured cube through citro3d, on hardware and
   Azahar; the decision §10.1 leaves open.
2. **Ownership and build** (§3), in parts: (a) the plumbing: a Fabric mod for 1.21.11 whose Java
   entrypoint calls Rust compiled to JVM bytecode, reading something real from the game, remapped
   and running; (b) the mod for 1.21.11: Mod Menu, command, launch argument, the ownership check,
   the proof; (c) `lcer-build`: reading a proof, the jar and the assets; texture atlases;
   (d) models and blockstates; (e) sounds; (f) data packs, density functions as bytecode;
   (g) registries and language files; (h) the RomFS, `.3dsx` and `.cia`.
3. **A Java world on screen**: a world copied from a PC, its region files read (§6) and rendered,
   flown through; no simulation yet.
4. **Movement**: the player's physics (collision, gravity, sprinting, swimming), checked against
   recorded vanilla traces.
5. **Blocks and items**, in the pieces of §13 (2026-12-02): (a) sky and time, (b) the interface and the
   creative inventory, (c) breaking and placing, (d) sound, (e) placement and neighbour rules; then
   survival's inventory and crafting from the recipes.
6. **Ticking**: block updates, redstone, fluids, random ticks, in Java's order; the parity cases.
7. **World generation**: superflat; then the bounded 8192 world of §13 (2026-12-02), as an LCE-style
   generator and a data-driven one, checked by rules and renders; then seed parity tests (§11.2)
   for 1.21.11.
8. **Entities and mobs**: AI, spawning, combat, the loot tables.
9. **Saving** (§6), so a world goes back to the PC.
10. **Java servers** (§9).
11. **Older build bases** (§1.1.1): back towards 1.13, each with its own parity tests.
