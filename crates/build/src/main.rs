//! `lcer-build`: converts the game files a proof names into the 3DS app's assets (DESIGN.md
//! §3.2–3.4). The player runs it on the proof the mod wrote.

mod biome;
mod block;
mod blocksound;
mod creative;
mod font;
mod icon;
mod proof;
mod release;
mod shapes;
mod sky;
mod support;
mod tags;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};
use clap::Parser;

use lcer_assets::bake::{ModelState, Models, Octahedral, Sprites};
use lcer_assets::entitymodel::{AtlasSprite, EntityModels};
use lcer_assets::modeldata::{
    self, BakedModel, BlockStateData, Choice, ItemData, ModelData, SpriteRef,
};
use lcer_assets::pack::Pack;
use lcer_assets::sound::{Clip, Registry, encode_effect};
use lcer_assets::source::{AssetIndex, Layered, Source, Zip};
use lcer_assets::sprite::Sprite;
use lcer_assets::stack::Stack;
use lcer_assets::{atlas, model, options, pica, standalone, stitch};
use proof::Proof;

/// The repository, which a player builds from: converted assets go in its gitignored `assets/`.
const REPOSITORY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The proof the mod wrote, e.g. ~/.config/lce-revival/proofs/1.21.11.json.
    proof: PathBuf,
    /// Development: only rewrite `romfs/blocks.bin` from this block table (what `./gradlew
    /// blockStates` writes in mod/), without the helper, the jar check or any other step.
    #[arg(long, value_name = "BLOCKS_TXT")]
    blocks_txt: Option<PathBuf>,
    /// Development: only rewrite `romfs/sky.bin` and `romfs/clouds.bin` from the jar (vanilla's picture), without any other step.
    #[arg(long)]
    sky_only: bool,
    /// Development: only rewrite `romfs/shapes.bin` and `romfs/support.bin` from `blocks.bin` and
    /// `game-data/` already in `assets/<release>/`.
    #[arg(long)]
    shapes_only: bool,
}

/// The game's own pack stack (DESIGN.md §3.5): the vanilla pack (the client jar, then the asset
/// store), under the packs `options.txt` enables.
fn pack_stack(proof: &Proof) -> Result<Stack> {
    let vanilla = Layered(vec![
        Box::new(Zip::open(&proof.client_jar.path)?),
        Box::new(AssetIndex::open(
            &proof.assets.directory,
            &proof.assets.index,
        )?),
    ]);
    let vanilla = Pack::built_in("vanilla".into(), Box::new(vanilla));
    let options = fs::read_to_string(proof.game_directory.join("options.txt")).unwrap_or_default();
    let enabled = options::enabled_packs(&options);
    let (stack, notes) = options::stack(
        &enabled,
        vanilla,
        &proof.game_directory.join("resourcepacks"),
    );
    println!("Resource packs, lowest first:");
    for pack in &stack.packs {
        println!("  {}", pack.id);
    }
    for note in notes {
        println!("  note: {}: {}", note.pack, note.note);
    }
    Ok(stack)
}

/// Every atlas the game builds, packed into GPU pages with their index, and previews of each page
/// (DESIGN.md §3.6).
fn atlases(stack: &Stack, out: &Path) -> Result<(BTreeSet<(String, String)>, ModelSprites)> {
    let mut in_atlases = BTreeSet::new();
    let mut sprites = ModelSprites::default();
    let romfs = out.join("romfs/atlases");
    let preview = out.join("preview");
    fs::create_dir_all(&romfs)?;
    fs::create_dir_all(&preview)?;
    println!("Atlases:");
    for &(name, mipmaps) in atlas::KNOWN {
        let atlas = atlas::load(stack, name)?;
        in_atlases.extend(atlas.files.iter().cloned());
        let wanted = if mipmaps { MIP_LEVELS } else { 0 };
        let stitched = stitch::stitch(&atlas.sprites, wanted);
        let pages: Vec<String> = stitched
            .pages
            .iter()
            .map(|p| format!("{}×{} {:?}", p.width(), p.height(), p.format))
            .collect();
        println!(
            "  {name}: {} sprites, {} mip levels, pages {}",
            atlas.sprites.len(),
            stitched.levels,
            pages.join(", ")
        );
        for note in &atlas.notes {
            println!("    note: {note}");
        }
        let limiting = stitch::limiting_sprites(&atlas.sprites, wanted);
        if !limiting.is_empty() {
            let named: Vec<&str> = limiting.iter().take(3).map(|(id, _)| *id).collect();
            println!(
                "    note: {} sprite(s) limit the mip levels from {wanted} to {}, as in the game: {}{}",
                limiting.len(),
                stitched.levels,
                named.join(", "),
                if limiting.len() > 3 { ", …" } else { "" }
            );
        }
        for (index, page) in stitched.pages.iter().enumerate() {
            fs::write(romfs.join(format!("{name}-{index}.bin")), page.to_bytes())?;
            page.levels[0].write_png(&preview.join(format!("{name}-{index}.png")))?;
            let gpu = page.to_bytes();
            let on_3ds = pica::untile(&gpu[10..], page.width(), page.height(), page.format);
            on_3ds.write_png(&preview.join(format!("{name}-{index}-3ds.png")))?;
        }
        let index = serde_json::json!({
            "levels": stitched.levels,
            "pages": stitched.pages.iter().map(|p| serde_json::json!({
                "format": p.format, "width": p.width(), "height": p.height(), "levels": p.levels.len(),
            })).collect::<Vec<_>>(),
            "sprites": stitched.sprites,
        });
        fs::write(
            romfs.join(format!("{name}.json")),
            serde_json::to_vec(&index)?,
        )?;
        for (index, sprite) in atlas.sprites.iter().enumerate() {
            sprites
                .everywhere
                .entry(sprite.id.clone())
                .or_insert((name.to_owned(), index as u32));
        }
        match name {
            "blocks" => sprites.blocks = atlas.sprites,
            "items" => sprites.items = atlas.sprites,
            _ => {}
        }
    }
    println!("Previews: {}", preview.display());
    Ok((in_atlases, sprites.indexed()))
}

/// The blocks and items atlases' sprites, for models: `block_or_item` looks in items, then blocks.
#[derive(Default)]
struct ModelSprites {
    blocks: Vec<Sprite>,
    items: Vec<Sprite>,
    block_index: HashMap<String, usize>,
    item_index: HashMap<String, usize>,
    /// Every atlas's sprites by id: the first atlas holding it, and its index there.
    everywhere: HashMap<String, (String, u32)>,
}

impl ModelSprites {
    fn indexed(mut self) -> Self {
        self.block_index = self
            .blocks
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        self.item_index = self
            .items
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        self
    }

    fn reference(&self, texture: Option<&str>) -> SpriteRef {
        let Some(texture) = texture else {
            return SpriteRef::Missing;
        };
        if let Some(&i) = self.item_index.get(texture) {
            SpriteRef::Items(i as u16)
        } else if let Some(&i) = self.block_index.get(texture) {
            SpriteRef::Blocks(i as u16)
        } else {
            SpriteRef::Missing
        }
    }
}

impl Sprites for ModelSprites {
    fn sprite(&self, texture: &str) -> Option<&Sprite> {
        match self.reference(Some(texture)) {
            SpriteRef::Items(i) => Some(&self.items[i as usize]),
            SpriteRef::Blocks(i) => Some(&self.blocks[i as usize]),
            SpriteRef::Missing => None,
        }
    }
}

/// Every texture no atlas took (but those the build leaves out), as GPU textures of their own,
/// with an index; and the colour maps as data too (DESIGN.md §3.6).
fn standalone(stack: &Stack, out: &Path, in_atlases: &BTreeSet<(String, String)>) -> Result<()> {
    let romfs = out.join("romfs");
    let rows: BTreeMap<(String, String), u32> =
        standalone::font_row_heights(stack)?.into_iter().collect();
    let mut index = serde_json::Map::new();
    let (mut count, mut bytes) = (0, 0);
    for (namespace, path) in stack.list_all("textures")? {
        let key = (namespace.clone(), path.clone());
        if !path.ends_with(".png")
            || in_atlases.contains(&key)
            || standalone::left_out(&namespace, &path)
        {
            continue;
        }
        let texture = match standalone::load(stack, &namespace, &path, rows.get(&key).copied()) {
            Ok(texture) => texture,
            Err(note) => {
                println!("  note: {note}");
                continue;
            }
        };
        // romfs/textures/<namespace>/<path without textures/ and .png>[-<strip>].bin
        let stem = romfs
            .join("textures")
            .join(&namespace)
            .join(&path["textures/".len()..path.len() - ".png".len()]);
        fs::create_dir_all(stem.parent().unwrap())?;
        for (strip, page) in texture.pages.iter().enumerate() {
            let file = if texture.pages.len() == 1 {
                stem.with_extension("bin")
            } else {
                stem.with_file_name(format!(
                    "{}-{strip}.bin",
                    stem.file_name().unwrap().to_string_lossy()
                ))
            };
            let data = page.to_bytes();
            bytes += data.len();
            fs::write(file, data)?;
        }
        if let Some(name) = path.strip_prefix(standalone::COLORMAP_DIR) {
            let raw = romfs
                .join("colormap")
                .join(&namespace)
                .join(name)
                .with_extension("rgb");
            fs::create_dir_all(raw.parent().unwrap())?;
            let image =
                texture.pages[0].levels[0].crop(0, 0, texture.entry.width, texture.entry.height);
            fs::write(raw, standalone::colormap_rgb(&image))?;
        }
        index.insert(texture.id, serde_json::to_value(texture.entry)?);
        count += 1;
    }
    fs::write(romfs.join("textures.json"), serde_json::to_vec(&index)?)?;
    println!("Standalone textures: {count}, {:.1} MB", bytes as f64 / 1e6);
    Ok(())
}

/// Every model the stack's blockstates and item definitions name, baked once per orientation,
/// with the blockstates' selectors and the item definitions, into `romfs/models.bin` (DESIGN.md
/// §3.7).
fn models(stack: &Stack, out: &Path, sprites: &ModelSprites) -> Result<()> {
    let mut files = HashMap::new();
    let mut notes = Vec::new();
    for (namespace, path) in stack.list_all("models")? {
        let Some(stem) = path
            .strip_prefix("models/")
            .and_then(|p| p.strip_suffix(".json"))
        else {
            continue;
        };
        let bytes = stack.read(&namespace, &path)?.unwrap().bytes;
        match model::Model::parse(&bytes) {
            Ok(m) => {
                files.insert(format!("{namespace}:{stem}"), m);
            }
            Err(e) => notes.push(format!("{namespace}:{path}: {e}")),
        }
    }
    let mut models = Models::new(files);
    let mut data = ModelData {
        format: modeldata::FORMAT,
        ..ModelData::default()
    };
    let mut baked_index: HashMap<model::Variant, u32> = HashMap::new();
    let mut states: HashMap<(u8, u8, u8, bool), ModelState> = HashMap::new();
    let mut bake = |variant: &model::Variant, data: &mut ModelData, models: &mut Models| -> u32 {
        if let Some(&index) = baked_index.get(variant) {
            return index;
        }
        let state = states
            .entry((variant.x.0, variant.y.0, variant.z.0, variant.uvlock))
            .or_insert_with(|| {
                ModelState::new(
                    Octahedral::from_xyz(variant.x, variant.y, variant.z),
                    variant.uvlock,
                )
            });
        let baked = models.bake(&variant.model, state, sprites);
        data.models
            .push(BakedModel::pack(&baked, |t| sprites.reference(t)));
        let index = data.models.len() as u32 - 1;
        baked_index.insert(variant.clone(), index);
        index
    };
    let choices =
        |list: &[model::Weighted],
         data: &mut ModelData,
         models: &mut Models,
         bake: &mut dyn FnMut(&model::Variant, &mut ModelData, &mut Models) -> u32| {
            list.iter()
                .map(|w| Choice {
                    model: bake(&w.variant, data, models),
                    weight: w.weight,
                })
                .collect::<Vec<_>>()
        };

    for (namespace, path) in stack.list_all("blockstates")? {
        let Some(stem) = path
            .strip_prefix("blockstates/")
            .and_then(|p| p.strip_suffix(".json"))
        else {
            continue;
        };
        let bytes = stack.read(&namespace, &path)?.unwrap().bytes;
        let state = match model::BlockState::parse(&bytes) {
            Ok(state) => state,
            Err(e) => {
                notes.push(format!("{namespace}:{path}: {e}"));
                continue;
            }
        };
        let mut entry = BlockStateData {
            id: format!("{namespace}:{stem}"),
            variants: Vec::new(),
            multipart: Vec::new(),
        };
        for (key, list) in &state.variants {
            let picked = choices(list, &mut data, &mut models, &mut bake);
            entry.variants.push((key.clone(), picked));
        }
        for part in &state.multipart {
            let picked = choices(&part.apply, &mut data, &mut models, &mut bake);
            entry.multipart.push((part.when.clone(), picked));
        }
        data.blockstates.push(entry);
    }

    for (namespace, path) in stack.list_all("items")? {
        let Some(stem) = path
            .strip_prefix("items/")
            .and_then(|p| p.strip_suffix(".json"))
        else {
            continue;
        };
        let bytes = stack.read(&namespace, &path)?.unwrap().bytes;
        let Ok(definition) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
            notes.push(format!("{namespace}:{path}: not JSON"));
            continue;
        };
        let mut named = BTreeSet::new();
        item_models(&definition, &mut named);
        let mut item = ItemData {
            id: format!("{namespace}:{stem}"),
            definition: serde_json::to_string(&definition)?,
            models: Vec::new(),
        };
        for model_id in named {
            let variant = model::Variant {
                model: model_id.clone(),
                x: model::Quadrant(0),
                y: model::Quadrant(0),
                z: model::Quadrant(0),
                uvlock: false,
            };
            item.models
                .push((model_id, bake(&variant, &mut data, &mut models)));
        }
        data.items.push(item);
    }

    notes.extend(models.notes.iter().cloned());
    let bytes = data.to_bytes();
    // What the 3DS will read back must be what was meant.
    anyhow::ensure!(
        ModelData::from_bytes(&bytes).map_err(anyhow::Error::msg)? == data,
        "models.bin doesn't read back"
    );
    let quads: usize = data.models.iter().map(|m| m.quads.len()).sum();
    fs::write(out.join("romfs/models.bin"), &bytes)?;
    println!(
        "Models: {} baked ({quads} quads), {} blockstates, {} items, {:.1} MB",
        data.models.len(),
        data.blockstates.len(),
        data.items.len(),
        bytes.len() as f64 / 1e6
    );
    notes.sort();
    notes.dedup();
    for note in notes.iter().take(8) {
        println!("  note: {note}");
    }
    if notes.len() > 8 {
        println!("  note: … and {} more", notes.len() - 8);
    }
    Ok(())
}

/// Every model a `minecraft:model` item model names, anywhere in an item definition.
fn item_models(json: &serde_json::Value, out: &mut BTreeSet<String>) {
    match json {
        serde_json::Value::Object(map) => {
            let is_model = map
                .get("type")
                .and_then(|t| t.as_str())
                .is_some_and(|t| t == "model" || t == "minecraft:model");
            if let (true, Some(model)) = (is_model, map.get("model").and_then(|m| m.as_str()))
                && let Ok(id) = model::id(model)
            {
                out.insert(id);
            }
            map.values().for_each(|v| item_models(v, out));
        }
        serde_json::Value::Array(list) => list.iter().for_each(|v| item_models(v, out)),
        _ => {}
    }
}

/// Mip levels for atlases that have them: Java's most (its Mipmap Levels option's top), which
/// the 3DS can use fewer of.
const MIP_LEVELS: u32 = 4;

/// The helper in the mod's jar that writes the game's entity model geometry (DESIGN.md §3.8).
const ENTITY_GEOMETRY: &str = "io.github.pomsky2011.lcer.EntityGeometry";
const BLOCK_STATES: &str = "io.github.pomsky2011.lcer.BlockStates";
const GAME_DATA: &str = "io.github.pomsky2011.lcer.GameData";

/// Every entity model layer, from the game's own code run on the game's own Java against Fabric's
/// intermediary copy of the game (DESIGN.md §3.8).
/// Runs one of the mod jar's helpers on a JVM, outside Fabric, against Fabric's intermediary copy of
/// the game, in `out`: the game's logging writes logs/latest.log where it starts.
fn run_helper(proof: &Proof, out: &Path, class: &str, what: &str, files: &[&Path]) -> Result<()> {
    // The original client jar stays off: its classes and resources would shadow the remapped ones.
    let classpath = std::env::join_paths(
        std::iter::once(&proof.mod_jar)
            .chain(&proof.game_intermediary)
            .chain(
                proof
                    .classpath
                    .iter()
                    .filter(|f| f.path != proof.client_jar.path),
            )
            .map(|f| &f.path),
    )?;
    println!("Running the {what} helper on Java {}", proof.java.version);
    let mut helper = std::process::Command::new(proof.java())
        .current_dir(out)
        .arg("-cp")
        .arg(&classpath)
        .arg(class)
        .args(files)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .with_context(|| format!("running {}", proof.java().display()))?;
    // Its steps as they come (marked `lcer: `; the game's own logging shares stdout); the rest,
    // and stderr, kept for if it fails.
    let stderr = helper.stderr.take().unwrap();
    let errors = std::thread::spawn(move || std::io::read_to_string(stderr).unwrap_or_default());
    let mut logged = String::new();
    for line in std::io::BufRead::lines(std::io::BufReader::new(helper.stdout.take().unwrap())) {
        let line = line?;
        match line.strip_prefix("lcer: ") {
            Some(step) => println!("  helper {step}"),
            None => logged += &(line + "\n"),
        }
    }
    let status = helper.wait()?;
    if !status.success() {
        anyhow::bail!(
            "the {what} helper failed ({status}):\n{logged}{}",
            errors.join().unwrap_or_default()
        );
    }
    Ok(())
}

/// Every block and state, from the game's registry (DESIGN.md §13, 2026-11-01), as `blocks.bin`.
fn blocks(proof: &Proof, out: &Path) -> Result<()> {
    let text = out.join("blocks.txt");
    run_helper(proof, out, BLOCK_STATES, "block state", &[&text])?;
    write_blocks(proof, &text, out)
}

/// What only the game's code knows, as the helper's raw text dumps in `game-data/` (registry ids,
/// items, creative tabs, block sounds, hardness and shapes, entity types, attributes, effects,
/// potions, fluids, game rules, packet ids): kept as they are for later steps to convert, so the
/// player's mod never needs running again for them (DESIGN.md §13, 2026-12-02).
fn game_data(proof: &Proof, out: &Path) -> Result<()> {
    let dir = out.join("game-data");
    fs::create_dir_all(&dir)?;
    run_helper(proof, out, GAME_DATA, "game data", &[&dir])
}

/// `blocks.bin` from a block table's text.
fn write_blocks(proof: &Proof, text: &Path, out: &Path) -> Result<()> {
    let table = block::parse(&fs::read_to_string(text)?)
        .map_err(|e| anyhow::anyhow!("{}: {e}", text.display()))?;
    let bytes = postcard::to_stdvec(&table)?;
    lcer_core::block::BlockTable::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    fs::write(out.join("romfs/blocks.bin"), &bytes)?;
    println!(
        "Blocks: {} blocks, {} states, {:.1} KB, on Java {}",
        table.blocks.len(),
        table.states.len(),
        bytes.len() as f64 / 1e3,
        proof.java.version
    );
    Ok(())
}

/// The biomes' colours and climate, from the jar's data, as `biomes.bin`.
fn biomes(proof: &Proof, out: &Path) -> Result<()> {
    let jar = Zip::open(&proof.client_jar.path)?;
    let table = biome::read(&jar).map_err(|e| anyhow::anyhow!("biomes: {e}"))?;
    let bytes = postcard::to_stdvec(&table)?;
    lcer_core::biome::BiomeTable::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("biomes.bin: {e}"))?;
    fs::write(out.join("romfs/biomes.bin"), &bytes)?;
    println!(
        "Biomes: {}, {:.1} KB",
        table.biomes.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// The timelines and dimensions' base sky, from the jar's data, as `sky.bin`.
fn sky(proof: &Proof, out: &Path) -> Result<()> {
    let jar = Zip::open(&proof.client_jar.path)?;
    let data = sky::read(&jar).map_err(|e| anyhow::anyhow!("sky: {e}"))?;
    let bytes = postcard::to_stdvec(&data)?;
    lcer_core::sky::SkyData::from_bytes(&bytes).map_err(|e| anyhow::anyhow!("sky.bin: {e}"))?;
    fs::write(out.join("romfs/sky.bin"), &bytes)?;
    println!(
        "Sky: {} timelines, {} dimensions, {:.1} KB",
        data.timelines.len(),
        data.dimensions.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// The outline and interaction shapes, offsets and replaceable flags, from the helper's dump, as
/// `shapes.bin` (after `blocks.bin` and `game-data/`, which it is matched to).
fn shapes(proof: &Proof, out: &Path) -> Result<()> {
    let table = lcer_core::block::BlockTable::from_bytes(&fs::read(out.join("romfs/blocks.bin"))?)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    let text = fs::read_to_string(out.join("game-data/block_info.txt"))
        .context("game-data/block_info.txt (the game-data helper writes it)")?;
    let jar = Zip::open(&proof.client_jar.path)?;
    let wall_post =
        tags::block_tag(&jar, "wall_post_override").map_err(|e| anyhow::anyhow!("tags: {e}"))?;
    let shapes =
        shapes::read(&text, &table, &wall_post).map_err(|e| anyhow::anyhow!("shapes: {e}"))?;
    let bytes = postcard::to_stdvec(&shapes)?;
    lcer_core::shapes::ShapeTable::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("shapes.bin: {e}"))?;
    fs::write(out.join("romfs/shapes.bin"), &bytes)?;
    println!(
        "Shapes: {} states, {} distinct shapes, {:.1} KB",
        shapes.states.len(),
        shapes.shapes.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// The sounds blocks make, from the helper's dumps, as `blocksounds.bin` (after `blocks.bin` and
/// `game-data/`).
fn block_sounds(proof: &Proof, out: &Path) -> Result<()> {
    let table = lcer_core::block::BlockTable::from_bytes(&fs::read(out.join("romfs/blocks.bin"))?)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    let types = fs::read_to_string(out.join("game-data/sound_types.txt"))
        .context("game-data/sound_types.txt (the game-data helper writes it)")?;
    let info = fs::read_to_string(out.join("game-data/block_info.txt"))
        .context("game-data/block_info.txt (the game-data helper writes it)")?;
    let jar = Zip::open(&proof.client_jar.path)?;
    let tag = |name: &str| tags::block_tag(&jar, name).map_err(|e| anyhow::anyhow!("tags: {e}"));
    let sounds = blocksound::read(
        &types,
        &info,
        &table,
        &tag("inside_step_sound_blocks")?,
        &tag("combination_step_sound_blocks")?,
        &tag("crystal_sound_blocks")?,
    )
    .map_err(|e| anyhow::anyhow!("block sounds: {e}"))?;
    let bytes = postcard::to_stdvec(&sounds)?;
    lcer_core::blocksound::BlockSounds::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("blocksounds.bin: {e}"))?;
    fs::write(out.join("romfs/blocksounds.bin"), &bytes)?;
    println!(
        "Block sounds: {} sound types, {:.1} KB",
        sounds.types.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// What each block needs beside it to stay, from the helper's dump, as `support.bin` (after
/// `blocks.bin` and `game-data/`).
fn support(out: &Path) -> Result<()> {
    let table = lcer_core::block::BlockTable::from_bytes(&fs::read(out.join("romfs/blocks.bin"))?)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    let text = fs::read_to_string(out.join("game-data/support.txt"))
        .context("game-data/support.txt (the game-data helper writes it)")?;
    let (data, report) =
        support::read(&text, &table).map_err(|e| anyhow::anyhow!("support: {e}"))?;
    let bytes = postcard::to_stdvec(&data)?;
    lcer_core::support::SupportTable::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("support.bin: {e}"))?;
    fs::write(out.join("romfs/support.bin"), &bytes)?;
    println!(
        "Support: {} classes ({} that need more than neighbours), {:.1} KB",
        report.classes,
        report.unusable,
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// The creative tabs and item names, as `creative.bin` (after `game-data/`).
fn creative_tabs(stack: &Stack, out: &Path) -> Result<()> {
    let tabs = fs::read_to_string(out.join("game-data/creative_tabs.txt"))
        .context("game-data/creative_tabs.txt (the game-data helper writes it)")?;
    let items = fs::read_to_string(out.join("game-data/items.txt"))
        .context("game-data/items.txt (the game-data helper writes it)")?;
    let creative =
        creative::build(&tabs, &items, stack).map_err(|e| anyhow::anyhow!("creative: {e}"))?;
    let bytes = postcard::to_stdvec(&creative)?;
    fs::write(out.join("romfs/creative.bin"), &bytes)?;
    println!(
        "Creative inventory: {} tabs, {} items listed, {} named, {:.1} KB",
        creative.tabs.len(),
        creative.tabs.iter().map(|t| t.items.len()).sum::<usize>(),
        creative.items.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

/// The default font's glyphs from the pack stack, as `font.bin`.
fn fonts(stack: &Stack, out: &Path) -> Result<()> {
    let (font, notes) = font::build(stack).map_err(|e| anyhow::anyhow!("font: {e}"))?;
    let bytes = postcard::to_stdvec(&font)?;
    fs::write(out.join("romfs/font.bin"), &bytes)?;
    println!(
        "Font: {} glyphs from {} pictures, {} gaps, {:.1} KB",
        font.glyphs.len(),
        font.textures.len(),
        font.spaces.len(),
        bytes.len() as f64 / 1e3
    );
    for note in notes.iter().collect::<std::collections::BTreeSet<_>>() {
        println!("  {note}");
    }
    Ok(())
}

/// The cloud grid from the picture's alpha, as `clouds.bin`.
fn clouds_from(png: &[u8], out: &Path) -> Result<()> {
    let image = lcer_assets::image::Image::decode_png(png)?;
    let grid = lcer_core::clouds::CloudGrid::from_alpha(
        image.width,
        image.height,
        image.rgba.as_chunks::<4>().0.iter().map(|p| p[3]),
    );
    let bytes = postcard::to_stdvec(&grid)?;
    lcer_core::clouds::CloudGrid::from_bytes(&bytes)
        .map_err(|e| anyhow::anyhow!("clouds.bin: {e}"))?;
    fs::write(out.join("romfs/clouds.bin"), &bytes)?;
    println!(
        "Clouds: {} x {} cells, {} bytes",
        image.width,
        image.height,
        bytes.len()
    );
    Ok(())
}

/// The clouds from the resource pack stack's `clouds.png`.
fn clouds(stack: &Stack, out: &Path) -> Result<()> {
    let found = stack
        .read("minecraft", "textures/environment/clouds.png")?
        .context("no clouds.png in the pack stack")?;
    clouds_from(&found.bytes, out)
}

/// Every state matched to the models it draws, from the two tables just written (DESIGN.md §3.7),
/// as `state_models.bin`.
fn state_models(out: &Path) -> Result<()> {
    let models = ModelData::from_bytes(&fs::read(out.join("romfs/models.bin"))?)
        .map_err(|e| anyhow::anyhow!("models.bin: {e}"))?;
    let table = lcer_core::block::BlockTable::from_bytes(&fs::read(out.join("romfs/blocks.bin"))?)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    let matched = lcer_assets::statemodels::StateModels::build(&table, &models);
    let bytes = matched.to_bytes();
    fs::write(out.join("romfs/state_models.bin"), &bytes)?;
    println!(
        "State models: {} states, {} distinct shapes, {:.1} KB",
        matched.states.len(),
        matched.shapes.len(),
        bytes.len() as f64 / 1e3
    );
    Ok(())
}

fn entity_models(proof: &Proof, out: &Path, sprites: &ModelSprites) -> Result<()> {
    let text = out.join("entity_geometry.txt");
    let renders = out.join("entity_renders.txt");
    let animations = out.join("entity_animations.txt");
    let block_entities = out.join("block_entities.txt");
    // A mod jar from before block entities were recorded leaves the last file unwritten.
    let _ = fs::remove_file(&block_entities);
    run_helper(
        proof,
        out,
        ENTITY_GEOMETRY,
        "entity model",
        &[&text, &renders, &animations, &block_entities],
    )?;
    let mut models = EntityModels::parse(&fs::read_to_string(&text)?)
        .map_err(|e| anyhow::anyhow!("{}: {e}", text.display()))?;
    let mut notes = models
        .add_states(&fs::read_to_string(&renders)?)
        .map_err(|e| anyhow::anyhow!("{}: {e}", renders.display()))?;
    notes.extend(
        models
            .add_animations(&fs::read_to_string(&animations)?)
            .map_err(|e| anyhow::anyhow!("{}: {e}", animations.display()))?,
    );
    // A texture with no file of its own is a sprite in an atlas (the shulker's): draw it from there.
    for draw in models.states.iter_mut().flat_map(|s| &mut s.draws) {
        let Some((namespace, stem)) = draw.texture.as_deref().and_then(|t| {
            let (namespace, path) = t.split_once(':')?;
            Some((
                namespace,
                path.strip_prefix("textures/")?.strip_suffix(".png")?,
            ))
        }) else {
            continue;
        };
        let file = out
            .join("romfs/textures")
            .join(namespace)
            .join(format!("{stem}.bin"));
        if !file.exists()
            && let Some((atlas, sprite)) = sprites.everywhere.get(&format!("{namespace}:{stem}"))
        {
            draw.atlas = Some(AtlasSprite {
                atlas: atlas.clone(),
                sprite: *sprite,
            });
        }
    }
    let (parts, faces) = models.layers.iter().fold((0, 0), |(p, f), layer| {
        (
            p + layer.parts.len(),
            f + layer.parts.iter().map(|x| x.faces.len()).sum::<usize>(),
        )
    });
    let bytes = models.to_bytes();
    fs::write(out.join("romfs/entity_models.bin"), &bytes)?;
    println!(
        "Entity models: {} layers ({parts} parts, {faces} faces), {} entity states, {} animations, \
         {:.1} MB, on Java {}",
        models.layers.len(),
        models.states.len(),
        models.animations.len(),
        bytes.len() as f64 / 1e6,
        proof.java.version
    );
    for note in notes {
        println!("  note: {note}");
    }
    write_block_entities(out, &models, &block_entities)?;
    Ok(())
}

/// Every block state's block entity baked at rest, as `block_entities.bin` (DESIGN.md §3.8), from
/// what the helper recorded of the game's own renderers.
fn write_block_entities(out: &Path, models: &EntityModels, recorded: &Path) -> Result<()> {
    let Ok(text) = fs::read_to_string(recorded) else {
        println!(
            "Block entities: not recorded (the installed mod is older than block entities): \
             install the current mod jar and run its ownership check again to draw them"
        );
        return Ok(());
    };
    let recording = lcer_assets::blockentity::Recording::parse(&text)
        .map_err(|e| anyhow::anyhow!("{}: {e}", recorded.display()))?;
    let blocks = lcer_core::block::BlockTable::from_bytes(&fs::read(out.join("romfs/blocks.bin"))?)
        .map_err(|e| anyhow::anyhow!("blocks.bin: {e}"))?;
    let layers: HashMap<&str, _> = models.layers.iter().map(|l| (l.id.as_str(), l)).collect();
    // Each atlas's sprites by id, as its index lists them.
    let mut sheets: HashMap<String, HashMap<String, u16>> = HashMap::new();
    for sheet in [
        "blocks",
        "chests",
        "signs",
        "beds",
        "banner_patterns",
        "shulker_boxes",
        "decorated_pot",
    ] {
        let index: serde_json::Value =
            serde_json::from_slice(&fs::read(out.join(format!("romfs/atlases/{sheet}.json")))?)?;
        let ids = index["sprites"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(|(i, s)| Some((s["id"].as_str()?.to_owned(), i as u16)))
            .collect();
        sheets.insert(sheet.to_owned(), ids);
    }
    let sprite = |sheet: &str, id: &str| sheets.get(sheet)?.get(id).copied();
    let (table, notes) =
        lcer_assets::blockentity::Table::build(&recording, &layers, &blocks, &sprite);
    let bytes = postcard::to_stdvec(&table)?;
    fs::write(out.join("romfs/block_entities.bin"), &bytes)?;
    let drawn = table.states.iter().filter(|&&s| s != 0).count();
    let quads: usize = table.shapes.iter().map(|s| s.quads.len()).sum();
    println!(
        "Block entities: {drawn} states in {} shapes ({quads} quads), {:.1} KB; {} renderers, \
         {} states the game couldn't be asked about",
        table.shapes.len(),
        bytes.len() as f64 / 1e3,
        recording.renderers.len(),
        recording.failed.len()
    );
    // Many states share a note (every rotation of a banner): one line per kind.
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for note in notes {
        let kind = note
            .split_once(": ")
            .map_or(note.as_str(), |(_, k)| k)
            .to_owned();
        *kinds.entry(kind).or_default() += 1;
    }
    for (kind, n) in kinds {
        println!("  note: {kind} ({n} states)");
    }
    Ok(())
}

/// Every sound event's list and files (DESIGN.md §8.3): effects encoded for the DSP into one file,
/// streamed sounds copied as they are.
/// The three biome colour maps (256 x 256 each, from the pack stack), as `colormaps.bin`: grass,
/// foliage, dry foliage, RGB, row by row.
fn colormaps(stack: &Stack, out: &Path) -> Result<()> {
    let mut bytes = Vec::with_capacity(3 * 256 * 256 * 3);
    for name in ["grass", "foliage", "dry_foliage"] {
        let path = format!("textures/colormap/{name}.png");
        let found = stack
            .read("minecraft", &path)?
            .with_context(|| format!("no {path} in the pack stack"))?;
        let image = lcer_assets::image::Image::decode_png(found.bytes.as_slice())?;
        anyhow::ensure!(
            (image.width, image.height) == (256, 256),
            "{path} is {} x {}, not 256 x 256",
            image.width,
            image.height
        );
        bytes.extend(
            image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2]]),
        );
    }
    fs::write(out.join("romfs/colormaps.bin"), &bytes)?;
    println!(
        "Colour maps: grass, foliage, dry foliage, {} KB",
        bytes.len() / 1000
    );
    Ok(())
}

fn sounds(stack: &Stack, out: &Path) -> Result<()> {
    let registry = Registry::load(stack)?;
    let files = registry.files();
    let music = out.join("romfs/music");

    let mut loaded = Vec::with_capacity(files.len());
    for file in &files {
        let (namespace, path) = file
            .location
            .split_once(':')
            .context("a sound without a namespace")?;
        let name = format!("sounds/{path}.ogg");
        let found = stack
            .read(namespace, &name)?
            .with_context(|| format!("{name} went missing"))?;
        loaded.push(found.bytes);
    }

    // The slow part, and each file's own, so one worker per core.
    let next = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism()?.get();
    let encoded: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let (Some(file), Some(bytes)) = (files.get(index), loaded.get(index))
                        else {
                            return done;
                        };
                        if !file.stream {
                            done.push((index, encode_effect(bytes)));
                        }
                    }
                })
            })
            .collect();
        let mut all: Vec<_> = handles
            .into_iter()
            .flat_map(|handle| handle.join().expect("a sound worker panicked"))
            .collect();
        all.sort_by_key(|(index, _)| *index);
        all
    });

    let mut encoded = encoded.into_iter().peekable();
    let mut clips = Vec::with_capacity(files.len());
    let mut effects = Vec::new();
    let mut streamed = 0u64;
    let mut stereo = 0;
    for (index, file) in files.iter().enumerate() {
        if file.stream {
            let relative = format!("{}.ogg", file.location.replace(':', "/"));
            let target = music.join(&relative);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&target, &loaded[index])?;
            streamed += loaded[index].len() as u64;
            clips.push(Clip::Stream(relative));
            continue;
        }
        let (_, result) = encoded.next().context("a sound was not encoded")?;
        let (mut effect, bytes) = result.unwrap_or_else(|error| {
            // Java plays nothing for such a file either.
            println!("Sound {} can't be read: {error}", file.location);
            (lcer_assets::sound::silence(), Vec::new())
        });
        effect.offset = effects.len() as u32;
        stereo += usize::from(effect.channels.len() == 2);
        effects.extend(bytes);
        clips.push(Clip::Effect(effect));
    }

    let bank = registry.bank(clips);
    fs::write(out.join("romfs/effects.bin"), &effects)?;
    fs::write(
        out.join("romfs/sounds.bin"),
        postcard::to_stdvec(&bank).context("encoding the sound bank")?,
    )?;
    println!(
        "Sounds: {} events, {} effects ({stereo} stereo) in {:.1} MB, {} streamed in {:.1} MB",
        bank.events.len(),
        files.iter().filter(|file| !file.stream).count(),
        effects.len() as f64 / 1e6,
        files.iter().filter(|file| file.stream).count(),
        streamed as f64 / 1e6,
    );
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let proof = Proof::read(&cli.proof)?;
    release::check(&proof.release)?;

    if let Some(text) = &cli.blocks_txt {
        let repository = Path::new(REPOSITORY).canonicalize()?;
        let out = repository.join("assets").join(&proof.release);
        return write_blocks(&proof, text, &out);
    }
    if cli.shapes_only {
        let repository = Path::new(REPOSITORY).canonicalize()?;
        let out = repository.join("assets").join(&proof.release);
        shapes(&proof, &out)?;
        support(&out)?;
        return block_sounds(&proof, &out);
    }
    if cli.sky_only {
        let repository = Path::new(REPOSITORY).canonicalize()?;
        let out = repository.join("assets").join(&proof.release);
        fs::create_dir_all(out.join("romfs"))?;
        sky(&proof, &out)?;
        // The vanilla picture, without the packs the full build puts on top.
        let jar = Zip::open(&proof.client_jar.path)?;
        let png = jar
            .read("assets/minecraft/textures/environment/clouds.png")?
            .context("no clouds.png in the jar")?;
        return clouds_from(&png, &out);
    }

    println!("Checking the game files against the proof…");
    proof.verify()?;

    let stack = pack_stack(&proof)?;

    let repository = Path::new(REPOSITORY).canonicalize()?;
    let out = repository.join("assets").join(&proof.release);
    fs::create_dir_all(&out)?;

    let texture = stack
        .read("minecraft", icon::TEXTURE)?
        .with_context(|| format!("no pack has {}", icon::TEXTURE))?;
    let texture = icon::Image::decode_png(texture.bytes.as_slice())?;
    let (large, small) = icon::icons(&texture)?;
    large.write_png(&out.join("icon.png"))?;
    small.write_png(&out.join("icon-small.png"))?;
    // cargo-3ds uses the client crate's icon.png when there is one (it can't take a small icon;
    // step 2h, building the app here, will pass both).
    let client_icon = repository.join("crates/client/icon.png");
    fs::copy(out.join("icon.png"), &client_icon)?;
    println!(
        "Icons: {} (and icon-small.png), {}",
        out.join("icon.png").display(),
        client_icon.display()
    );

    let (in_atlases, sprites) = atlases(&stack, &out)?;
    standalone(&stack, &out, &in_atlases)?;
    models(&stack, &out, &sprites)?;
    blocks(&proof, &out)?;
    game_data(&proof, &out)?;
    shapes(&proof, &out)?;
    support(&out)?;
    block_sounds(&proof, &out)?;
    state_models(&out)?;
    biomes(&proof, &out)?;
    sky(&proof, &out)?;
    clouds(&stack, &out)?;
    fonts(&stack, &out)?;
    creative_tabs(&stack, &out)?;
    colormaps(&stack, &out)?;
    entity_models(&proof, &out, &sprites)?;
    sounds(&stack, &out)?;
    // Whose skin the app fetches, as the app reads it.
    fs::write(
        out.join("romfs/account.json"),
        serde_json::to_string(&proof.account)?,
    )?;
    Ok(())
}
