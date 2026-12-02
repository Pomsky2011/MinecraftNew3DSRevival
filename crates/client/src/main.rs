//! The 3DS app: rendering, input, sound and the interface (DESIGN.md §7, §8).
//!
//! For now, a model viewer: every block and item model `lcer-build` baked, drawn in stereo with
//! its atlas pages from the SD card, and on the bottom screen what's shown and what the hardware
//! gives an app (`probe`).

mod anim;
mod clouddraw;
mod controls;
mod crash;
mod data;
mod handdraw;
mod hud;
mod inventory;
mod net;
mod particledraw;
mod probe;
mod selection;
mod signdraw;
mod signedit;
mod skydraw;
mod skyview;
mod sound;
mod viewer;
mod world;

// Not used yet, but already linked so the release feature reaches them (DESIGN.md §5.6).
use lcer_protocol as _;
use lcer_server as _;

use citro3d::macros::include_shader;
use citro3d::math::{AspectRatio, ClipPlanes, Matrix4, Projection, StereoDisplacement};
use citro3d::render::{ClearFlags, DepthFormat, ScreenTarget, Target};
use std::collections::HashMap;
use std::time::Instant;

use citro3d::render::effect::CullMode;
use citro3d::texture::{Index as TextureIndex, Texture};
use citro3d::{attrib, buffer, shader, texenv};
use ctru::linear::LinearAllocator;
use ctru::prelude::*;
use ctru::services::gfx::{RawFrameBuffer, Screen, TopScreen3D};
use lcer_core::clock::TickClock;
use lcer_core::mth;
use lcer_core::physics::{Env, Player, Vec3};

use lcer_assets::mixer::Listener;
use viewer::{Mode, Pick, Sheet};

static SHADER: &[u8] = include_shader!("../shaders/model.v.pica");
static SKY_SHADER: &[u8] = include_shader!("../shaders/sky.v.pica");
const SKY: u32 = 0x78_A7_FF_FF;
/// Radians the model turns each frame while spinning.
const SPIN: f32 = 0.012;
/// Radians the C-stick turns the model each frame it's held.
const TURN: f32 = 0.04;
/// Frames per game tick (60 frames, 20 ticks a second), for animations.
const FRAMES_PER_TICK: u32 = 3;
/// The walk speeds ZR steps an entity through (`walkAnimationSpeed`; 1 swings the legs fullest).
const WALK_SPEEDS: [f32; 4] = [0.0, 0.25, 0.5, 1.0];
/// Degrees the C-stick turns an entity's head each frame, with ZL held.
const LOOK: f32 = 2.0;
/// The constant alpha of water's texenv stage, times four the factor its alpha is scaled by:
/// 1.0 (the game's own), 1.5, 2.0 and 2.5; 2.0 is where it starts.
const WATER_OPACITY: [u8; 4] = [0x40, 0x60, 0x80, 0xA0];
/// The texture the player's states name (the mannequin's default skin), which the fetched skin
/// stands in for.
const PLAYER_SKIN: &str = "minecraft:textures/entity/player/slim/alex.png";
/// The name the fetched cape goes by: no file has it, the game's capes being the accounts'.
const PLAYER_CAPE: &str = "lcer:textures/entity/player/cape.png";

fn main() {
    // The New 3DS's full clock (804 MHz instead of 268) and its L2 cache are off until asked for.
    // SAFETY: a plain system call.
    unsafe { ctru_sys::osSetSpeedupEnable(true) };

    let gfx = Gfx::new().expect("no graphics");
    // A crash shows what happened and writes it to crash.txt (once the screens are up to show it).
    crash::install();
    let mut hid = Hid::new().expect("no input");
    let mut apt = Apt::new().expect("no applet services");
    // The bottom screen is the text console, or in the world the HUD, drawn by the GPU; one gives
    // way to the other (the debug readout is the console).
    let mut console = Some(Console::new(gfx.bottom_screen.borrow_mut()));
    let mut bottom: Option<ScreenTarget> = None;
    let mut hud: Option<hud::Hud> = None;

    probe::report(&mut apt);
    println!("\nLoading from {}…", data::root());
    // The GPU's command buffer: libctru drops commands without a word once it is full, and the
    // default 256 KB is not enough for a frame of a few hundred sections drawn twice with the sky,
    // so terrain at the end of the frame came and went.
    let mut gpu = citro3d::Instance::with_cmdbuf_size(CMD_BUFFER).expect("citro3d didn't start");
    let loaded = (|| {
        Ok::<_, String>((
            data::load_models()?,
            data::load_atlas("blocks")?,
            data::load_atlas("items")?,
        ))
    })();
    let (models, mut blocks, items) = match loaded {
        Ok(loaded) => loaded,
        Err(e) => {
            println!(
                "\nCouldn't load the converted data:\n{e}\n\nRun lcer-build, then copy\nassets/{}/romfs/ to\n{}\n\nSTART quits.",
                data::RELEASE,
                data::root()
            );
            while apt.main_loop() {
                hid.scan_input();
                if hid.keys_down().contains(KeyPad::START) {
                    break;
                }
                gfx.wait_for_vblank();
            }
            return;
        }
    };

    // The blocks atlas's animated sprites (water, lava, fire…), played in place in the world mode.
    let mut animator = match anim::Animator::new(&mut blocks) {
        Ok(animator) => animator,
        Err(e) => {
            println!("Animation off: {e}");
            None
        }
    };

    let top = TopScreen3D::from(&gfx.top_screen);
    let (mut left, right) = top.split_mut();
    let RawFrameBuffer { width, height, .. } = left.raw_framebuffer();
    let mut left = gpu
        .render_target(width, height, left, Some(DepthFormat::Depth24Stencil8))
        .expect("no left-eye target");
    let mut right = gpu
        .render_target(width, height, right, Some(DepthFormat::Depth24Stencil8))
        .expect("no right-eye target");

    let library = shader::Library::from_bytes(SHADER).expect("bad shader");
    let program = shader::Program::new(library.get(0).expect("no vertex shader")).unwrap();
    let transform = program.get_vertex_uniform("transform").unwrap();
    let fog_uniform = program.get_vertex_uniform("fogp").unwrap();
    let sky_library = shader::Library::from_bytes(SKY_SHADER).expect("bad sky shader");
    let sky_program =
        shader::Program::new(sky_library.get(0).expect("no sky vertex shader")).unwrap();
    let sky_transform = sky_program.get_vertex_uniform("transform").unwrap();
    let mut attributes = attrib::Info::new();
    attributes
        .add_loader(attrib::Register::V0, attrib::Format::Float, 3)
        .unwrap();
    attributes
        .add_loader(attrib::Register::V1, attrib::Format::Float, 2)
        .unwrap();
    // Red, green, blue and the face's light code (`block * 16 + sky`).
    attributes
        .add_loader(attrib::Register::V2, attrib::Format::Float, 4)
        .unwrap();
    // Texture × the vertex colour (face shading, tint), alpha from the texture.
    let textured = texenv::TexEnv::new()
        .src(
            texenv::Mode::BOTH,
            texenv::Source::Texture0,
            Some(texenv::Source::PrimaryColor),
            None,
        )
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate);

    // Leaves, one layer: the texture's colour faded to a dark constant by its own alpha, and the
    // alpha lifted by three quarters (so a hole is a mostly opaque dark veil, a leaf texel opaque), then
    // times the vertex colour.
    let leaf_fade = texenv::TexEnv::new()
        .src(
            texenv::Mode::RGB,
            texenv::Source::Texture0,
            Some(texenv::Source::Constant),
            Some(texenv::Source::Texture0),
        )
        .op_rgb(
            texenv::RGBOp::SrcColor,
            Some(texenv::RGBOp::SrcColor),
            Some(texenv::RGBOp::SrcAlpha),
        )
        .func(texenv::Mode::RGB, texenv::CombineFunc::Interpolate)
        .src(
            texenv::Mode::ALPHA,
            texenv::Source::Texture0,
            Some(texenv::Source::Constant),
            None,
        )
        .func(texenv::Mode::ALPHA, texenv::CombineFunc::Add)
        .color(0xC0_22_22_22);
    let leaf_tint = texenv::TexEnv::new()
        .src(
            texenv::Mode::BOTH,
            texenv::Source::Previous,
            Some(texenv::Source::PrimaryColor),
            None,
        )
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate);

    // Water's alpha, scaled: the texture's own is about a third, and on the 3DS's screen that reads
    // thin. The constant's alpha times four is the factor; X steps through WATER_OPACITY.
    // The face's light: what is drawn so far times the light table's colour at the face's levels
    // (texture unit 1, its coordinates from the vertex shader); alpha stays.
    let light = texenv::TexEnv::new()
        .src(
            texenv::Mode::RGB,
            texenv::Source::Previous,
            Some(texenv::Source::Texture1),
            None,
        )
        .func(texenv::Mode::RGB, texenv::CombineFunc::Modulate)
        .src(texenv::Mode::ALPHA, texenv::Source::Previous, None, None)
        .func(texenv::Mode::ALPHA, texenv::CombineFunc::Replace);
    // Fog, last: what is drawn so far blended toward the fog colour (this stage's constant) by the
    // fraction the vertex shader chose from the ramp texture on unit 2 (its alpha).
    let fog_blend = texenv::TexEnv::new()
        .src(
            texenv::Mode::RGB,
            texenv::Source::Constant,
            Some(texenv::Source::Previous),
            Some(texenv::Source::Texture2),
        )
        .op_rgb(
            texenv::RGBOp::SrcColor,
            Some(texenv::RGBOp::SrcColor),
            Some(texenv::RGBOp::SrcAlpha),
        )
        .func(texenv::Mode::RGB, texenv::CombineFunc::Interpolate)
        .src(texenv::Mode::ALPHA, texenv::Source::Previous, None, None)
        .func(texenv::Mode::ALPHA, texenv::CombineFunc::Replace);
    let water_alpha = texenv::TexEnv::new()
        .src(
            texenv::Mode::BOTH,
            texenv::Source::Previous,
            Some(texenv::Source::Constant),
            None,
        )
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Modulate)
        .scale(texenv::Mode::ALPHA, texenv::Scale::X4);

    // Debugging the grass sides: SELECT cycles how overlays draw (0 as normal, 1 flat magenta, 2 the
    // whole texture uncut).
    let overlay_marker = texenv::TexEnv::new()
        .src(texenv::Mode::BOTH, texenv::Source::Constant, None, None)
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Replace)
        .color(0xFF_FF_00_FF);

    // The mark on the block aimed at: its own vertex colours (and alpha), nothing else.
    let mark_stage = texenv::TexEnv::new()
        .src(texenv::Mode::BOTH, texenv::Source::PrimaryColor, None, None)
        .func(texenv::Mode::BOTH, texenv::CombineFunc::Replace);

    let mut mode = Mode::Blocks;
    let mut index = 0usize;
    // What each button does when walking: the defaults, or the user's controls.txt.
    let (controls, control_problems) = controls::Controls::load();
    let mut pick = Pick::default();
    let (mut yaw, mut pitch) = (0.6f32, 0.45f32);
    let mut spinning = true;
    // Entities: the walk speed (in `WALK_SPEEDS`), how far they've walked, and where they look.
    let mut walk = 0usize;
    let mut walked = 0.0f32;
    let (mut look_yaw, mut look_pitch) = (0.0f32, 0.0f32);
    let mut frame_count = 0u32;
    // What fraction of the GPU's command buffer the last world frame used.
    let mut cmd_usage = 0.0f32;
    // When the shown animation started, in frames.
    let mut animation_start = 0u32;
    let mut shown_ticks = u32::MAX;
    let mut selection_changed = true;
    // Debugging: X cycles through drawing each atlas page whole, flat, instead of the model.
    let mut page_view: Option<usize> = None;
    let pages = viewer::pages(&blocks, &items);
    // Entity models and the standalone textures' sizes; entity mode is left out without them.
    let entities = data::load_entity_models();
    let texture_sizes = data::load_texture_index();
    let mut entities = match (entities, texture_sizes) {
        (Ok(models), Ok(sizes)) => Some((models, sizes)),
        (Err(e), _) | (_, Err(e)) => {
            println!("No entities: {e}");
            None
        }
    };
    // Standalone textures, loaded when first drawn; and the ones the shown batches name.
    let mut textures: HashMap<String, Texture> = HashMap::new();
    let mut shown_textures: Vec<String> = Vec::new();
    // Atlases other than blocks and items, loaded when an entity first needs one.
    let mut atlases: HashMap<String, data::Atlas> = HashMap::new();
    let mut shown_atlases: Vec<String> = Vec::new();
    let mut batches: Vec<(Sheet, usize, buffer::Info, usize)> = Vec::new();

    // The player's skin and capes, fetched in the background (DESIGN.md §13, 2026-10-25).
    let mut fetching = match net::Account::load() {
        Ok(account) => {
            println!("Fetching {}'s skin…", account.name);
            Some(net::start(account))
        }
        Err(e) => {
            println!("No skin: {e}");
            None
        }
    };
    let mut skin_lines: Vec<String> = Vec::new();
    // The skin's arms are slim (three pixels wide) or wide (four); the default skin's are slim.
    let mut skin_slim = true;

    // The music's volume as the music manager last set it.
    let mut music_gain = 1.0f32;
    let mut sound = match sound::Sound::start() {
        Ok(sound) => Some(sound),
        Err(e) => {
            println!("No sound: {e}");
            None
        }
    };
    let mut test = SoundTest::default();
    let mut voices = EntityVoices::default();
    let mut shown_sound_ticks = u32::MAX;
    // The world mode, when its data is there (`world.rs`): built when first entered.
    let world_assets = match world::load_assets() {
        Ok(assets) => Some(assets),
        Err(e) => {
            println!("No world mode: {e}");
            None
        }
    };
    let mut world_view: Option<WorldView> = None;

    while apt.main_loop() {
        hid.scan_input();
        if let Some(receive) = &fetching
            && let Ok(found) = receive.try_recv()
        {
            fetching = None;
            skin_lines = found.notes;
            match &found.skin {
                Some(page) => match data::page_texture(page) {
                    Ok((texture, _)) => {
                        textures.insert(PLAYER_SKIN.to_owned(), texture);
                        skin_slim = found.slim;
                        skin_lines.insert(
                            0,
                            format!("Skin: {}", if found.slim { "slim" } else { "wide" }),
                        );
                    }
                    Err(e) => skin_lines.push(format!("skin page: {e}")),
                },
                None => skin_lines.insert(0, "No skin".to_owned()),
            }
            // Mojang's cape first, by default (the setting choosing it isn't in yet).
            let cape = found.mojang_cape.as_ref().or(found.optifine_cape.as_ref());
            if let (Some(page), Some((models, sizes))) = (cape, &mut entities) {
                match data::page_texture(page) {
                    Ok((texture, size)) => {
                        textures.insert(PLAYER_CAPE.to_owned(), texture);
                        if let Err(e) = viewer::add_cape(models, sizes, PLAYER_CAPE, size) {
                            skin_lines.push(e);
                        }
                    }
                    Err(e) => skin_lines.push(format!("cape page: {e}")),
                }
            }
            selection_changed = true;
        }
        let down = hid.keys_down();
        // START quits from the viewer; in the world it goes back to the viewer.
        if down.contains(KeyPad::START) && mode != Mode::World {
            break;
        }
        if mode == Mode::World {
            if down.contains(KeyPad::START) || world_assets.is_none() {
                if let Some(animator) = &mut animator {
                    // The viewer's frames count on every sprite showing its first.
                    animator.reset(&blocks);
                }
                mode = Mode::Blocks;
                world_view = None;
                index = 0;
                selection_changed = true;
                // The console back on the bottom screen.
                if console.is_none() {
                    bottom = None;
                    console = Some(Console::new(gfx.bottom_screen.borrow_mut()));
                }
                print!("\x1b[2J");
                continue;
            }
            if world_view.is_none() {
                print!("\x1b[2J");
                let assets = world_assets.as_ref().unwrap();
                // The vertices go to linear memory, which the textures and everything else share: leave
                // what's free less a margin.
                // SAFETY: a plain query.
                let free = unsafe { ctru_sys::linearSpaceFree() } as usize;
                println!("linear memory free: {:.1} MB", free as f64 / 1e6);
                let budget = free.saturating_sub(6_000_000);
                match world::build(&models, assets, &blocks, budget, &mut |line| {
                    println!("{line}")
                }) {
                    Ok(built) => {
                        println!("{}", built.summary);
                        if let Some(animator) = &mut animator {
                            // Out of any frame: the copies in it run and are waited for.
                            animator.activate(&blocks, &built.sprites);
                        }
                        let sections = built
                            .sections
                            .into_iter()
                            .map(|section| section_view(section, &attributes))
                            .collect();
                        println!(
                            "\n{}\nC-stick look  3D slider  Y back  START quit",
                            controls.describe()
                        );
                        for problem in &control_problems {
                            println!("{problem}");
                        }
                        let origin = built.origin;
                        let spawn = Vec3::new(
                            f64::from(origin[0]) + f64::from(built.start[0]),
                            f64::from(built.start[1]),
                            f64::from(origin[1]) + f64::from(built.start[2]),
                        );
                        let yaw = 0.0_f32;
                        let player = Player::new(spawn, 180.0 - yaw.to_degrees());
                        let eye = built.start[1] + player.eye_height();
                        let start = [built.start[0], eye, built.start[2]];
                        let sky = match skyview::SkyView::new(assets.biomes(), controls.brightness)
                        {
                            Ok(sky) => sky,
                            Err(e) => {
                                skin_lines.insert(0, format!("World: {e}"));
                                mode = Mode::Blocks;
                                index = 0;
                                selection_changed = true;
                                continue;
                            }
                        };
                        let render_distance = (built.radius + 1).max(2);
                        let sky_draw = match skydraw::SkyDraw::new(&attributes, sky.sky_fog_end()) {
                            Ok(sky_draw) => sky_draw,
                            Err(e) => {
                                skin_lines.insert(0, format!("World: {e}"));
                                mode = Mode::Blocks;
                                index = 0;
                                selection_changed = true;
                                continue;
                            }
                        };
                        let hotbar = [
                            "minecraft:stone",
                            "minecraft:cobblestone_wall",
                            "minecraft:oak_log",
                            "minecraft:oak_sapling",
                            "minecraft:oak_slab",
                            "minecraft:torch",
                            "minecraft:oak_fence",
                            "minecraft:glass_pane",
                            "minecraft:oak_sign",
                        ]
                        .map(|name| Some(name.to_string()));
                        world_view = Some(WorldView {
                            sections,
                            edit: built.edit,
                            rules: lcer_core::placement::Rules::builtin(),
                            cues: Vec::new(),
                            hand: lcer_pose::hand::Hand::new(Some("minecraft:stone"), 0.0, 0.0),
                            hand_draw: Default::default(),
                            particles: Default::default(),
                            particle_seeds: lcer_core::random::JavaRandom::new(frame_seed()),
                            particle_draw: Default::default(),
                            audio: Vec::new(),
                            music: lcer_core::music::MusicManager::new(frame_seed()),
                            ambience: lcer_core::ambience::Ambience::new(
                                frame_seed() ^ 0x5DEECE66D,
                            ),
                            music_playing: false,
                            steps: Default::default(),
                            hotbar,
                            storage: Default::default(),
                            inventory: None,
                            sign_edit: None,
                            paused: false,
                            leave: false,
                            toast: None,
                            slot: 0,
                            target: None,
                            attack_delay: 0,
                            place_delay: 0,
                            time_hold: 0,
                            outline: controls.outline,
                            mark: selection::Mark::default(),
                            retired: Vec::new(),
                            layer: 0,
                            debug_page: false,
                            hud_shown: None,
                            hud_due: false,
                            render_ms: [0.0; 2],
                            render_shown: [0.0; 2],
                            render_window: Instant::now(),
                            stage_now: [0.0; 6],
                            stage_mark: Instant::now(),
                            stage_worst: [0.0; 6],
                            stage_shown: [0.0; 6],
                            pending: Default::default(),
                            last_light_ms: 0.0,
                            last_mesh_ms: 0.0,
                            last_mesh_sections: 0,
                            pos: start,
                            prev_pos: start,
                            yaw,
                            pitch: -0.4,
                            clock: Clock::new(),
                            debug: 0,
                            water: 2,
                            player,
                            blocks: built.blocks,
                            origin,
                            walking: true,
                            spawn,
                            fov_modifier: 1.0,
                            old_fov_modifier: 1.0,
                            pressed: KeyPad::empty(),
                            sprint_latched: false,
                            sneak_latched: false,
                            walk_dist: 0.0,
                            walk_dist_o: 0.0,
                            bob: 0.0,
                            bob_o: 0.0,
                            sky,
                            sky_draw,
                            clouds: match std::fs::read(format!("{}clouds.bin", data::root()))
                                .map_err(|e| e.to_string())
                                .and_then(|b| {
                                    lcer_core::clouds::CloudGrid::from_bytes(&b)
                                        .map_err(|e| e.to_string())
                                }) {
                                Ok(grid) => Some(clouddraw::CloudDraw::new(grid)),
                                Err(e) => {
                                    println!("No clouds: clouds.bin: {e}");
                                    None
                                }
                            },
                            cloud_range: controls.cloud_range,
                            // The loaded area's edge is a chunk and a half out from the middle of the
                            // middle chunk's: fog that ends a chunk past the radius hides it.
                            render_distance,
                        });
                    }
                    Err(e) => {
                        skin_lines.insert(0, format!("World: {e}"));
                        mode = Mode::Blocks;
                        index = 0;
                        selection_changed = true;
                    }
                }
                continue;
            }
            let held = hid.keys_held();
            let view = world_view.as_mut().unwrap();
            // The rest of the last frame's loop, then the frame that ended is weighed.
            view.stage(5);
            let total: f32 = view.stage_now.iter().sum();
            if total > view.stage_worst.iter().sum::<f32>() {
                view.stage_worst = view.stage_now;
            }
            view.stage_now = [0.0; 6];
            if down.intersects(controls.fly) {
                view.toggle_walking();
            }
            // A tap on the coordinates bar turns the bottom screen to the debug readout; there, a tap
            // in the top third turns it back, anywhere else switches off the next layer.
            // The inventory: Y or the chest button opens it, Y or B closes it; while it is open the
            // buttons and the stylus work it and the world takes no keys. The pause menu likewise.
            let touching = hid.keys_held().contains(KeyPad::TOUCH);
            let lifted = hid.keys_up().contains(KeyPad::TOUCH);
            let (tx, ty) = hid.touch_position();
            let (tx, ty) = (f32::from(tx), f32::from(ty));
            let (held, down) = if let (Some(edit), Some(hud)) = (&mut view.sign_edit, hud.as_ref())
            {
                // The sign screen: the 3DS's keyboard does it all at once; our own screen takes the
                // stylus and the buttons.
                let font = hud.font();
                let mut done = false;
                if controls.sign_editor == controls::SignEditor::System {
                    let mut keyboard = ctru::applets::swkbd::SoftwareKeyboard::new(
                        ctru::applets::swkbd::Kind::Normal,
                        ctru::applets::swkbd::ButtonConfig::LeftRight,
                    );
                    keyboard.set_features(ctru::applets::swkbd::Features::MULTILINE);
                    keyboard.set_initial_text(Some(std::borrow::Cow::Owned(edit.joined())));
                    keyboard.set_max_text_len(4 * 64);
                    if let Ok((text, ctru::applets::swkbd::Button::Right)) =
                        keyboard.launch(&apt, &gfx)
                    {
                        edit.take_joined(font, &text);
                    }
                    done = true;
                } else {
                    if down.contains(KeyPad::TOUCH) {
                        let board = signedit::board(edit.max_width, edit.line_height);
                        if let Some((r, c)) = signedit::key_at(tx, ty) {
                            edit.key = (r, c);
                            done = edit.press(font, edit.highlighted());
                        } else if let Some(line) =
                            signedit::line_at(board, edit.line_height, tx, ty)
                        {
                            edit.line = line;
                        }
                    }
                    for (button, dx, dy) in [
                        (KeyPad::DPAD_LEFT, -1, 0),
                        (KeyPad::DPAD_RIGHT, 1, 0),
                        (KeyPad::DPAD_UP, 0, -1),
                        (KeyPad::DPAD_DOWN, 0, 1),
                    ] {
                        if down.contains(button) {
                            edit.move_highlight(dx, dy);
                        }
                    }
                    if down.contains(KeyPad::A) {
                        done |= edit.press(font, edit.highlighted());
                    }
                    if down.contains(KeyPad::B) {
                        edit.delete();
                    }
                    if down.contains(KeyPad::X) {
                        edit.shift = !edit.shift;
                    }
                    if down.contains(KeyPad::Y) {
                        edit.next_line();
                    }
                    done |= down.contains(KeyPad::START);
                }
                if done && let Some(edit) = view.sign_edit.take() {
                    view.blocks.write_sign(edit.pos, &edit.sign, edit.hanging);
                    view.remesh_block(edit.pos);
                }
                (KeyPad::empty(), KeyPad::empty())
            } else if view.paused {
                if down.intersects(KeyPad::B | KeyPad::START) {
                    view.paused = false;
                } else if down.contains(KeyPad::TOUCH) {
                    match hud::pause_hit(tx, ty) {
                        Some(0) => view.paused = false,
                        Some(1) => view.leave = true,
                        _ => {}
                    }
                }
                (KeyPad::empty(), KeyPad::empty())
            } else {
                match (&mut view.inventory, hud.as_ref()) {
                    (Some(_), _) if down.intersects(KeyPad::Y | KeyPad::B) => {
                        view.inventory = None;
                        (KeyPad::empty(), KeyPad::empty())
                    }
                    (Some(inv), Some(hud)) => {
                        let creative = hud.creative();
                        let max = hud::max_scroll(creative, inv.tab);
                        if down.contains(KeyPad::DPAD_UP) {
                            inv.scroll = inv.scroll.saturating_sub(1);
                        }
                        if down.contains(KeyPad::DPAD_DOWN) {
                            inv.scroll = (inv.scroll + 1).min(max);
                        }
                        let mut slots = inventory::Slots {
                            hotbar: &mut view.hotbar,
                            storage: &mut view.storage,
                            selected: &mut view.slot,
                        };
                        if down.contains(KeyPad::TOUCH) {
                            inventory::down(inv, creative, tx, ty);
                        } else if touching {
                            inventory::moved(inv, creative, &mut slots, tx, ty);
                        }
                        if lifted {
                            inventory::up(inv, creative, &mut slots);
                        }
                        (KeyPad::empty(), KeyPad::empty())
                    }
                    (None, Some(_)) if !view.debug_page => {
                        let inside = |[bx, by, bw, bh]: [f32; 4]| {
                            tx >= bx && tx < bx + bw && ty >= by && ty < by + bh
                        };
                        let tapped = down.contains(KeyPad::TOUCH);
                        if down.contains(KeyPad::Y) || (tapped && inside(hud::BUTTONS[0])) {
                            view.inventory = Some(hud::InventoryState::default());
                            (KeyPad::empty(), KeyPad::empty())
                        } else if tapped && inside(hud::BUTTONS[1]) {
                            view.toast =
                                Some(("Crafting comes with survival".to_string(), Instant::now()));
                            (held, down)
                        } else if tapped && inside(hud::BUTTONS[2]) {
                            view.paused = true;
                            (KeyPad::empty(), KeyPad::empty())
                        } else {
                            if tapped {
                                for i in 0..9 {
                                    let x = hud::slot_x(i);
                                    if inside([x, hud::SLOT_Y, hud::SLOT_SIZE, hud::SLOT_SIZE]) {
                                        view.slot = i;
                                    }
                                }
                            }
                            (held, down)
                        }
                    }
                    _ => (held, down),
                }
            };
            if view.leave {
                if let Some(animator) = &mut animator {
                    animator.reset(&blocks);
                }
                mode = Mode::Blocks;
                world_view = None;
                index = 0;
                selection_changed = true;
                if console.is_none() {
                    bottom = None;
                    console = Some(Console::new(gfx.bottom_screen.borrow_mut()));
                }
                print!("\x1b[2J");
                continue;
            }
            if down.contains(KeyPad::TOUCH) {
                let (_, ty) = hid.touch_position();
                let ty = f32::from(ty);
                if !view.debug_page {
                    if (hud::BAND_Y..hud::BAND_Y + hud::BAND_H).contains(&ty) {
                        view.debug_page = true;
                    }
                } else if ty < hud::HEIGHT / 3.0 {
                    view.debug_page = false;
                } else {
                    view.layer = (view.layer + 1) % LAYERS.len() as u8;
                }
            }
            // The bottom screen as the page wants it, swapped outside any frame.
            if hud.is_none() && !view.debug_page {
                match hud::Hud::new() {
                    Ok(made) => hud = Some(made),
                    Err(e) => {
                        println!("No HUD: {e}");
                        view.debug_page = true;
                    }
                }
            }
            if !view.debug_page && bottom.is_none() {
                console = None;
                let mut screen = gfx.bottom_screen.borrow_mut();
                ctru::services::gfx::Swap::set_double_buffering(&mut *screen, true);
                let RawFrameBuffer { width, height, .. } = screen.raw_framebuffer();
                drop(screen);
                bottom = gpu
                    .render_target(width, height, gfx.bottom_screen.borrow_mut(), None)
                    .ok();
            } else if view.debug_page && console.is_none() {
                bottom = None;
                view.hud_shown = None;
                console = Some(Console::new(gfx.bottom_screen.borrow_mut()));
            }
            view.sky.freeze_light = view.layer == 4;
            let ctx = Ctx {
                models: &models,
                assets: world_assets.as_ref().unwrap(),
                atlas: &blocks,
                attributes: &attributes,
            };
            if let Some(sound) = &sound {
                view.music_playing = sound.held_playing(sound::MUSIC);
            }
            view.stage(0);
            view.advance(held, down, &controls, &ctx);
            view.stage(1);
            if let Some(sound) = &mut sound {
                for action in view.audio.drain(..) {
                    play_audio(sound, action, view.origin, &mut music_gain);
                }
                for cue in view.cues.drain(..) {
                    let pitch = if cue.random_pitch {
                        // `1 + (random - random) * 0.4`, as the game draws it.
                        let random = sound.random();
                        let (a, b) = (random.next_float(), random.next_float());
                        1.0 + (a - b) * 0.4
                    } else {
                        cue.pitch
                    };
                    sound.play(&cue.event, cue.volume, pitch, Some(cue.at));
                }
                let eye = view.eye();
                sound.set_listener(Listener {
                    position: eye,
                    right: [view.yaw.cos(), 0.0, -view.yaw.sin()],
                });
            } else {
                view.cues.clear();
                view.audio.clear();
            }
            // Sections replaced a few frames ago are finished with.
            view.retired.retain_mut(|(age, _)| {
                *age += 1;
                *age <= 4
            });
            // Sections an edit made out of date, a few milliseconds' worth a frame.
            view.mesh_pending(&ctx, 8.0);
            view.update_target(&ctx);
            view.stage(2);
            let eye = view.eye();
            // Each call applies after the one before it (as the viewer's spin then push back
            // relies on): the world moves to the camera, then turns about it.
            let mut camera = Matrix4::identity();
            camera.translate(-eye[0], -eye[1], -eye[2]);
            camera.rotate_y(-view.yaw);
            camera.rotate_x(-view.pitch);
            if controls.view_bobbing && view.walking {
                view.bob_camera(&mut camera);
            }
            let visible: Vec<&SectionView> = view
                .sections
                .iter()
                .filter(|s| view.sees(s.centre))
                .collect();
            let drawn = visible.len();
            frame_count += 1;
            // The readout only where it shows: with the HUD up there is no console to print to.
            if view.debug_page && frame_count % 15 == 0 {
                let quads: usize = view
                    .sections
                    .iter()
                    .flat_map(|s| &s.draws)
                    .map(|d| d.2 / 6)
                    .sum();
                print!(
                    "\x1b[12;1Hpos {:7.1} {:7.1} {:7.1}  \nyaw {:5.2} pitch {:5.2}  \n{} quads, {}/{} sections drawn   \n3D {:.2} (slider)  \nfps {:5.1}  tps {:4.1} (of 20)  slowest {:4.0} ms  \nwater x{:.1}  \n{} (SELECT)  ground {} sprint {} crouch {}  \nanim {}/{} sprites: {} changed, {} copies, {} B, {} us  \ntime {:5} (day {})  fog {:.0}-{:.0} blocks  X time (tap) fast (hold)  \nhotbar {}/9 {:<22} aim {}  \nlast edit: light {:.0} ms, mesh {:.0} ms ({}), {} waiting  \ngpu commands {:.0}% of {} KB  tap bottom screen: {:<22}\ntex check: {:<40}\nslowest frame: in {:.0} tick {:.0} mesh {:.0} prep {:.0} draw {:.0} out {:.0} ms   ",
                    view.pos[0],
                    view.pos[1],
                    view.pos[2],
                    view.yaw,
                    view.pitch,
                    quads,
                    drawn,
                    view.sections.len(),
                    world_spread(),
                    view.clock.fps,
                    view.clock.tps,
                    view.clock.worst_ms,
                    f32::from(WATER_OPACITY[view.water as usize]) / 64.0,
                    if view.walking { "walking" } else { "flying" },
                    u8::from(view.player.on_ground),
                    u8::from(view.player.sprinting),
                    u8::from(view.player.is_crouching()),
                    animator.as_ref().map_or(0, |a| a.counts().0),
                    animator.as_ref().map_or(0, |a| a.counts().1),
                    animator.as_ref().map_or(0, |a| a.last.changed),
                    animator.as_ref().map_or(0, |a| a.last.copies),
                    animator.as_ref().map_or(0, |a| a.last.bytes),
                    animator.as_ref().map_or(0, |a| a.last.micros),
                    view.sky.time.time_of_day(),
                    view.sky.time.days(),
                    view.sky.fog.map_or(0.0, |f| f.render_start),
                    view.sky.fog.map_or(0.0, |f| f.render_end),
                    view.slot + 1,
                    view.hotbar[view.slot]
                        .as_deref()
                        .unwrap_or("(empty)")
                        .to_string(),
                    view.target.map_or_else(
                        || "nothing".to_string(),
                        |h| format!("{},{},{} {:?}", h.block.0, h.block.1, h.block.2, h.face)
                    ),
                    view.last_light_ms,
                    view.last_mesh_ms,
                    view.last_mesh_sections,
                    view.pending.len(),
                    cmd_usage * 100.0,
                    CMD_BUFFER / 1024,
                    LAYERS[usize::from(view.layer)],
                    animator.as_ref().map_or_else(
                        || "no animator".to_string(),
                        |a| match (&a.mismatch, &a.latest) {
                            (Some((first, t0)), Some((now, t1))) => {
                                format!("first t{t0}: {first}\n  now t{t1}: {now}")
                            }
                            _ => format!("ok ({} checks)", a.checks()),
                        }
                    ),
                    view.stage_shown[0],
                    view.stage_shown[1],
                    view.stage_shown[2],
                    view.stage_shown[3],
                    view.stage_shown[4],
                    view.stage_shown[5]
                );
            }
            // The sprites' frames for this tick go to the GPU before the frame begins: inside it,
            // copies are only queued (and the queue panics when full), here each runs and is waited for.
            if let (Some(animator), true) = (&mut animator, view.layer != 6) {
                animator.update(&blocks, view.clock.total);
            }
            // Every second while the debug readout is up, whether the animated pages on the GPU still hold what the
            // animator says they do (hunting what spoils some sprites, 2026-12-02).
            if let Some(animator) = &mut animator
                && view.debug_page
                && view.clock.total % 20 == 0
                && animator.checks() < view.clock.total / 20 + 1
            {
                animator.check(view.clock.total);
            }
            // The light table and the fog for this frame, before it begins: the table is a copy.
            {
                let eye = view.eye();
                let (sin_yaw, cos_yaw) = view.yaw.sin_cos();
                let (sin_pitch, cos_pitch) = view.pitch.sin_cos();
                let camera = skyview::Camera {
                    eye: [
                        f64::from(view.origin[0]) + f64::from(eye[0]),
                        f64::from(eye[1]),
                        f64::from(view.origin[1]) + f64::from(eye[2]),
                    ],
                    forward: [-sin_yaw * cos_pitch, sin_pitch, -cos_yaw * cos_pitch],
                    fov_degrees: view.fov(),
                    eye_in_water: view.walking && view.player.eye_in_water(),
                    render_distance: view.render_distance,
                    chunks: &view.blocks,
                };
                let blocks_table = world_assets.as_ref().unwrap().table();
                // (`sky` is its own field of the view the camera borrows only through `blocks`.)
                let sky = &mut view.sky;
                sky.prepare(&camera, blocks_table);
            }
            // The clouds: where the camera is in their grid, and their faces if it has crossed a cell.
            let cloud =
                view.clouds
                    .as_ref()
                    .zip(view.sky.celestial.as_ref())
                    .map(|(clouds, sky)| {
                        let eye = view.eye();
                        let (x, y, z) = (
                            f64::from(view.origin[0]) + f64::from(eye[0]),
                            eye[1],
                            f64::from(view.origin[1]) + f64::from(eye[2]),
                        );
                        let place =
                            clouds.locate(x, z, view.sky.time.game_time, view.clock.partial());
                        (place, sky.cloud_height - y)
                    });
            if let (Some((place, height)), Some(fog)) = (cloud, view.sky.fog) {
                let reach = (view.cloud_range * 16) as f32;
                let radius = (reach / 12.0).ceil() as i32;
                let end = reach.min(fog.cloud_end);
                if let Some(clouds) = &mut view.clouds {
                    clouds.prepare(&attributes, place, height, radius, end);
                }
            }
            let clear = view.sky.clear_colour();
            // The mark on the block aimed at, in the meshes' coordinates (from the middle chunk's
            // corner), before the frame begins: it is a buffer.
            {
                use lcer_core::physics::Blocks;
                let (eye_world, _) = view.aim();
                let origin = view.origin;
                let eye = [
                    eye_world[0] - f64::from(origin[0]),
                    eye_world[1],
                    eye_world[2] - f64::from(origin[1]),
                ];
                let boxes: Vec<lcer_core::shapes::Box6> = match view.target {
                    Some(hit) => {
                        let (x, y, z) = hit.block;
                        view.blocks
                            .state(x, y, z)
                            .map(|state| {
                                let shifted = [
                                    f64::from(x - origin[0]),
                                    f64::from(y),
                                    f64::from(z - origin[1]),
                                ];
                                world_assets
                                    .as_ref()
                                    .unwrap()
                                    .shapes()
                                    .outline(state, x, z)
                                    .iter()
                                    .map(|b| {
                                        [
                                            b[0] + shifted[0],
                                            b[1] + shifted[1],
                                            b[2] + shifted[2],
                                            b[3] + shifted[0],
                                            b[4] + shifted[1],
                                            b[5] + shifted[2],
                                        ]
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    }
                    None => Vec::new(),
                };
                let vertices = selection::vertices(view.outline, &boxes, eye);
                view.mark.prepare(&vertices, &attributes);
                // The bits of broken blocks, facing the camera.
                let (sy, cy) = view.yaw.sin_cos();
                let (sp, cp) = view.pitch.sin_cos();
                let particle_view = particledraw::View {
                    origin: view.origin,
                    right: [cy, 0.0, -sy],
                    up: [sp * sy, cp, sp * cy],
                    partial: view.clock.partial(),
                };
                let pages = particledraw::vertices(
                    &view.particles.list,
                    &particle_view,
                    world_assets.as_ref().unwrap(),
                    &blocks,
                    &view.blocks,
                    view.edit.light(),
                );
                view.particle_draw.prepare(pages, &attributes);
                // The hand: the held item, or the arm from the skin.
                if !textures.contains_key(PLAYER_SKIN)
                    && let Ok((texture, _)) = data::load_texture(PLAYER_SKIN)
                {
                    textures.insert(PLAYER_SKIN.to_owned(), texture);
                }
                let arm_layer = entities.as_ref().and_then(|(m, _)| {
                    let id = if skin_slim {
                        "minecraft:player_slim#main"
                    } else {
                        "minecraft:player#main"
                    };
                    m.layers.iter().find(|l| l.id == id)
                });
                let eye_world = [
                    (view.pos[0] as f64 + f64::from(view.origin[0])).floor() as i32,
                    (view.pos[1] as f64).floor() as i32,
                    (view.pos[2] as f64 + f64::from(view.origin[1])).floor() as i32,
                ];
                let light = {
                    use lcer_core::physics::Blocks;
                    let l = view.edit.light();
                    let (x, y, z) = (eye_world[0], eye_world[1], eye_world[2]);
                    let sky = l.sky(x, y, z).unwrap_or(15);
                    let glow = view.blocks.state(x, y, z).map_or(0, |s| {
                        world_assets.as_ref().unwrap().table().light_emission(s)
                    });
                    let block = l.block(x, y, z).unwrap_or(0).max(glow);
                    f32::from(block) * 16.0 + f32::from(sky)
                };
                let shown = view.hand.pose(
                    view.clock.partial(),
                    -view.pitch.to_degrees(),
                    180.0 - view.yaw.to_degrees(),
                );
                let tints = |name: &str| {
                    let assets = world_assets.as_ref().unwrap();
                    models
                        .items
                        .iter()
                        .find(|i| i.id == name)
                        .map(|i| item_tints(&i.definition, assets))
                        .unwrap_or_default()
                };
                let runs = handdraw::vertices(&handdraw::Inputs {
                    shown: &shown,
                    models: &models,
                    blocks: &blocks,
                    items: &items,
                    arm: arm_layer,
                    skin_scale: [1.0, 1.0],
                    tints: &tints,
                    light,
                });
                view.hand_draw.prepare(runs, &attributes);
                // The HUD's quads, for the bottom screen.
                view.hud_due = false;
                if let (Some(hud), false) = (hud.as_mut(), view.debug_page) {
                    let feet = view.feet();
                    let state = hud::State {
                        selected: view.slot,
                        hotbar: view.hotbar.clone(),
                        storage: view.storage.clone(),
                        inventory: view.inventory.clone(),
                        sign_edit: view.sign_edit.clone().map(|e| {
                            let colour = sign_colour(world_assets.as_ref(), &e);
                            (e, colour)
                        }),
                        paused: view.paused,
                        toast: view
                            .toast
                            .as_ref()
                            .filter(|(_, at)| at.elapsed().as_secs_f32() < 2.5)
                            .map(|(text, _)| text.clone()),
                        position: feet.map(|c| c.floor() as i32),
                    };
                    // Only when something on it changed: an untouched screen keeps its picture.
                    if view.hud_shown.as_ref() != Some(&state) {
                        let mut painter = hud.painter();
                        // Each item's first model, as an icon two GUI pixels to one of the game's.
                        let icon = |name: &str| {
                            let item = models.items.iter().find(|i| i.id == name)?;
                            let model = models.models.get(item.models.first()?.1 as usize)?;
                            let tints = item_tints(&item.definition, world_assets.as_ref()?);
                            Some((lcer_assets::icon::icon(model, 32.0), tints))
                        };
                        let icons = hud::Icons {
                            creative: hud.creative(),
                            icon: &icon,
                            blocks: &blocks,
                            items: &items,
                        };
                        hud::paint(&mut painter, &state, &icons);
                        let quads = painter.finish();
                        hud.prepare(quads, &attributes);
                        view.hud_shown = Some(state);
                        view.hud_due = true;
                    }
                }
            }
            let (left_eye, right_eye) = world_eyes(view.fov());
            let (left_hand, right_hand) = hand_eyes(view.walking && view.player.eye_in_water());
            // The hand bobs as the view does.
            let mut hand_bob = Matrix4::identity();
            if controls.view_bobbing && view.walking {
                view.bob_camera(&mut hand_bob);
            }
            let (left_sky, right_sky) = sky_eyes(view.fov());
            let (yaw, pitch) = (view.yaw, view.pitch);
            let fog_colour = view.sky.fog.map_or([0.5, 0.7, 1.0], |f| f.colour);
            let fog = fog_blend.clone().color(view.sky.fog_constant());
            let [fog_start, fog_slope, fog_render_start, fog_render_slope] =
                view.sky.fog_params(view.layer == 5);
            // (Field by field: the visible sections still borrow the view.)
            {
                let now = Instant::now();
                view.stage_now[3] += now.duration_since(view.stage_mark).as_secs_f32() * 1000.0;
                view.stage_mark = now;
            }
            let render_started = Instant::now();
            gpu.render_frame_with(|mut frame| {
                frame.bind_program(&program);
                frame.set_attr_info(&attributes);
                frame.set_texenvs(&[textured.clone()]);
                // SAFETY: plain state calls within the frame, as the viewer's.
                unsafe {
                    citro3d_sys::C3D_DepthTest(true, ctru_sys::GPU_GEQUAL, ctru_sys::GPU_WRITE_ALL)
                };
                for (target, eye, sky_eye, hand_eye) in [
                    (&mut left, &left_eye, &left_sky, &left_hand),
                    (&mut right, &right_eye, &right_sky, &right_hand),
                ] {
                    target.clear(ClearFlags::ALL, clear, 0);
                    frame.select_render_target(target).unwrap();
                    // The sky first, behind everything: no depth, no fog, its own shader.
                    if let (Some(celestial), true) = (&view.sky.celestial, view.layer != 3) {
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                false,
                                ctru_sys::GPU_ALWAYS,
                                ctru_sys::GPU_WRITE_COLOR,
                            )
                        };
                        frame.bind_program(&sky_program);
                        frame.set_attr_info(&attributes);
                        view.sky_draw.draw(
                            &mut frame,
                            sky_transform,
                            sky_eye,
                            |m| {
                                m.rotate_y(-yaw);
                                m.rotate_x(-pitch);
                            },
                            celestial,
                            fog_colour,
                        );
                        if let (Some(clouds), Some((place, height)), true) =
                            (&view.clouds, cloud, view.layer != 2)
                        {
                            clouds.draw(
                                &mut frame,
                                sky_transform,
                                sky_eye,
                                |m| {
                                    m.rotate_y(-yaw);
                                    m.rotate_x(-pitch);
                                },
                                place,
                                height,
                                celestial.cloud_colour,
                            );
                        }
                        // Back to the world's own state.
                        frame.bind_program(&program);
                        frame.set_attr_info(&attributes);
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_ALL,
                            )
                        };
                    }
                    frame.bind_texture(TextureIndex::Texture1, view.sky.lightmap());
                    frame.bind_texture(TextureIndex::Texture2, view.sky.fog_ramp());
                    frame.bind_vertex_uniform(transform, eye * camera);
                    frame.bind_vertex_uniform(
                        fog_uniform,
                        citro3d::math::FVec4::new(
                            fog_start,
                            fog_slope,
                            fog_render_start,
                            fog_render_slope,
                        ),
                    );
                    frame.set_cull_face(CullMode::BackCounterClockwise);
                    // Everything opaque first, then the cutouts, the leaves' veil, and the translucent
                    // last; each kind over the sections in view.
                    for wanted in [
                        world::Kind::Opaque,
                        world::Kind::Overlay,
                        world::Kind::Cutout,
                        world::Kind::Leaves,
                        world::Kind::Translucent,
                        world::Kind::Water,
                    ] {
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            match wanted {
                                // Blended: translucent by its alpha, the leaves' holes by theirs.
                                world::Kind::Translucent
                                | world::Kind::Water
                                | world::Kind::Leaves => {
                                    citro3d_sys::C3D_AlphaTest(true, ctru_sys::GPU_GREATER, 0);
                                    citro3d_sys::C3D_AlphaBlend(
                                        ctru_sys::GPU_BLEND_ADD,
                                        ctru_sys::GPU_BLEND_ADD,
                                        ctru_sys::GPU_SRC_ALPHA,
                                        ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                                        ctru_sys::GPU_SRC_ALPHA,
                                        ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                                    );
                                }
                                // Replacing what is behind, cut at half alpha (an overlay too, lifted off its base): no halo
                                // from the half-clear edge pixels.
                                _ => {
                                    citro3d_sys::C3D_AlphaTest(true, ctru_sys::GPU_GREATER, 127);
                                    citro3d_sys::C3D_AlphaBlend(
                                        ctru_sys::GPU_BLEND_ADD,
                                        ctru_sys::GPU_BLEND_ADD,
                                        ctru_sys::GPU_ONE,
                                        ctru_sys::GPU_ZERO,
                                        ctru_sys::GPU_ONE,
                                        ctru_sys::GPU_ZERO,
                                    );
                                }
                            }
                        }
                        if wanted == world::Kind::Leaves {
                            frame.set_texenvs(&[
                                leaf_fade.clone(),
                                leaf_tint.clone(),
                                light.clone(),
                                fog.clone(),
                            ]);
                        } else if wanted == world::Kind::Water {
                            let alpha = water_alpha.clone().color(
                                u32::from(WATER_OPACITY[view.water as usize]) << 24 | 0xFF_FFFF,
                            );
                            frame.set_texenvs(&[
                                textured.clone(),
                                alpha,
                                light.clone(),
                                fog.clone(),
                            ]);
                        } else if wanted == world::Kind::Overlay && view.debug == 1 {
                            frame.set_texenvs(&[overlay_marker.clone()]);
                        } else {
                            frame.set_texenvs(&[textured.clone(), light.clone(), fog.clone()]);
                        }
                        if wanted == world::Kind::Overlay && view.debug != 0 {
                            // No cut and nothing blended: whatever the overlay draws, in full.
                            // SAFETY: plain state calls within the frame.
                            unsafe {
                                citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
                                citro3d_sys::C3D_AlphaBlend(
                                    ctru_sys::GPU_BLEND_ADD,
                                    ctru_sys::GPU_BLEND_ADD,
                                    ctru_sys::GPU_ONE,
                                    ctru_sys::GPU_ZERO,
                                    ctru_sys::GPU_ONE,
                                    ctru_sys::GPU_ZERO,
                                );
                            }
                        }
                        for section in &visible {
                            for (tex, info, _, kind) in &section.draws {
                                if *kind != wanted {
                                    continue;
                                }
                                let Some(texture) = world_assets
                                    .as_ref()
                                    .and_then(|a| a.entity_textures.get(&blocks, *tex))
                                else {
                                    continue;
                                };
                                frame.bind_texture(TextureIndex::Texture0, texture);
                                frame
                                    .draw_arrays(buffer::Primitive::Triangles, info, None)
                                    .unwrap();
                            }
                        }
                    }
                    // The bits of broken blocks: cut out, lit and fogged as the terrain, both sides.
                    if !view.particle_draw.current().is_empty() {
                        frame.set_texenvs(&[textured.clone(), light.clone(), fog.clone()]);
                        frame.set_cull_face(CullMode::None);
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_ALL,
                            );
                            citro3d_sys::C3D_AlphaTest(true, ctru_sys::GPU_GREATER, 127);
                            citro3d_sys::C3D_AlphaBlend(
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_ONE,
                                ctru_sys::GPU_ZERO,
                                ctru_sys::GPU_ONE,
                                ctru_sys::GPU_ZERO,
                            );
                        }
                        for (page, info) in view.particle_draw.current() {
                            frame.bind_texture(TextureIndex::Texture0, &blocks.pages[*page]);
                            frame
                                .draw_arrays(buffer::Primitive::Triangles, info, None)
                                .unwrap();
                        }
                    }
                    // The mark on the block aimed at, over everything, tested against the terrain.
                    if let (Some(info), true) = (view.mark.current(), view.layer != 1) {
                        frame.bind_program(&sky_program);
                        frame.set_attr_info(&attributes);
                        frame.set_texenvs(&[mark_stage.clone()]);
                        frame.set_cull_face(CullMode::None);
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_COLOR,
                            );
                            citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
                            let dst = match view.outline {
                                controls::Outline::Dark => ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                                controls::Outline::White => ctru_sys::GPU_ONE,
                            };
                            citro3d_sys::C3D_AlphaBlend(
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_SRC_ALPHA,
                                dst,
                                ctru_sys::GPU_ONE,
                                ctru_sys::GPU_ZERO,
                            );
                        }
                        frame.bind_vertex_uniform(sky_transform, eye * camera);
                        frame
                            .draw_arrays(buffer::Primitive::Triangles, info, None)
                            .unwrap();
                        frame.bind_program(&program);
                        frame.set_attr_info(&attributes);
                        // SAFETY: a plain state call within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_ALL,
                            )
                        };
                    }
                    // The hand, over everything: its own projection, no depth, back to front.
                    if !view.hand_draw.current().is_empty() && view.layer != 1 {
                        frame.bind_program(&program);
                        frame.set_attr_info(&attributes);
                        frame.bind_vertex_uniform(transform, *hand_eye * hand_bob);
                        frame.bind_vertex_uniform(
                            fog_uniform,
                            citro3d::math::FVec4::new(1.0e9, 0.0, 1.0e9, 0.0),
                        );
                        frame.set_texenvs(&[textured.clone(), light.clone()]);
                        frame.set_cull_face(CullMode::None);
                        // First the depth behind the hand set far, nothing drawn. The alpha test
                        // goes off for it: the square's alpha is whatever texel it samples (clear
                        // on the blocks page), and the water pass leaves the test on, which threw
                        // the whole square away unless the block outline had turned it off.
                        if let Some(reset) = view.hand_draw.reset() {
                            // SAFETY: plain state calls within the frame.
                            unsafe {
                                citro3d_sys::C3D_DepthTest(
                                    true,
                                    ctru_sys::GPU_ALWAYS,
                                    ctru_sys::GPU_WRITE_DEPTH,
                                );
                                citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
                            }
                            frame.bind_texture(TextureIndex::Texture0, &blocks.pages[0]);
                            frame
                                .draw_arrays(buffer::Primitive::Triangles, reset, None)
                                .unwrap();
                        }
                        // SAFETY: plain state calls within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_ALL,
                            );
                            citro3d_sys::C3D_AlphaTest(true, ctru_sys::GPU_GREATER, 0);
                            citro3d_sys::C3D_AlphaBlend(
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_BLEND_ADD,
                                ctru_sys::GPU_SRC_ALPHA,
                                ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                                ctru_sys::GPU_ONE,
                                ctru_sys::GPU_ZERO,
                            );
                        }
                        for (tex, info) in view.hand_draw.current() {
                            let texture = match tex {
                                handdraw::HandTex::Blocks(page) => blocks.pages.get(*page),
                                handdraw::HandTex::Items(page) => items.pages.get(*page),
                                handdraw::HandTex::Skin => textures.get(PLAYER_SKIN),
                            };
                            if let Some(texture) = texture {
                                frame.bind_texture(TextureIndex::Texture0, texture);
                                frame
                                    .draw_arrays(buffer::Primitive::Triangles, info, None)
                                    .unwrap();
                            }
                        }
                        frame.bind_vertex_uniform(transform, eye * camera);
                        frame.bind_vertex_uniform(
                            fog_uniform,
                            citro3d::math::FVec4::new(
                                fog_start,
                                fog_slope,
                                fog_render_start,
                                fog_render_slope,
                            ),
                        );
                        // SAFETY: a plain state call within the frame.
                        unsafe {
                            citro3d_sys::C3D_DepthTest(
                                true,
                                ctru_sys::GPU_GEQUAL,
                                ctru_sys::GPU_WRITE_ALL,
                            )
                        };
                    }
                }
                // The bottom screen's HUD, flat, in its own pixels.
                if let (Some(target), Some(hud), true) =
                    (bottom.as_mut(), hud.as_ref(), view.hud_due)
                {
                    target.clear(ClearFlags::ALL, 0x8B8B_8BFF, 0);
                    frame.select_render_target(target).unwrap();
                    frame.bind_program(&program);
                    frame.set_attr_info(&attributes);
                    frame.bind_vertex_uniform(transform, hud_projection());
                    frame.bind_vertex_uniform(
                        fog_uniform,
                        citro3d::math::FVec4::new(1.0e9, 0.0, 1.0e9, 0.0),
                    );
                    frame.set_texenvs(&[textured.clone()]);
                    frame.set_cull_face(CullMode::None);
                    // SAFETY: plain state calls within the frame.
                    unsafe {
                        citro3d_sys::C3D_DepthTest(
                            false,
                            ctru_sys::GPU_ALWAYS,
                            ctru_sys::GPU_WRITE_COLOR,
                        );
                        citro3d_sys::C3D_AlphaTest(false, ctru_sys::GPU_GREATER, 0);
                        citro3d_sys::C3D_AlphaBlend(
                            ctru_sys::GPU_BLEND_ADD,
                            ctru_sys::GPU_BLEND_ADD,
                            ctru_sys::GPU_SRC_ALPHA,
                            ctru_sys::GPU_ONE_MINUS_SRC_ALPHA,
                            ctru_sys::GPU_ONE,
                            ctru_sys::GPU_ZERO,
                        );
                    }
                    for (texture, info) in hud.draws(&blocks, &items) {
                        frame.bind_texture(TextureIndex::Texture0, texture);
                        frame
                            .draw_arrays(buffer::Primitive::Triangles, info, None)
                            .unwrap();
                    }
                }
                // How much of the command buffer this frame took, for the readout.
                // SAFETY: a plain query.
                cmd_usage = unsafe { citro3d_sys::C3D_GetCmdBufUsage() };
                frame
            });
            // How long the render call took, by whether it drew the bottom screen.
            // (Field by field: the visible sections still borrow the view.)
            {
                let now = Instant::now();
                view.stage_now[4] += now.duration_since(view.stage_mark).as_secs_f32() * 1000.0;
                view.stage_mark = now;
            }
            let took = render_started.elapsed().as_secs_f32() * 1000.0;
            let which = usize::from(!view.hud_due);
            view.render_ms[which] = view.render_ms[which].max(took);
            if view.render_window.elapsed().as_secs_f32() >= 1.0 {
                view.render_shown = view.render_ms;
                view.stage_shown = view.stage_worst;
                view.stage_worst = [0.0; 6];
                view.render_ms = [0.0; 2];
                view.render_window = Instant::now();
            }
            continue;
        }
        let total = match (&entities, mode) {
            _ if mode == Mode::Sounds => {
                sound.as_ref().map_or(0, |sound| sound.bank().events.len())
            }
            (Some((e, _)), _) => viewer::count(&models, e, mode),
            (None, Mode::Entities) => 0,
            (None, _) => viewer::count(&models, &Default::default(), mode),
        };
        let step = |by: isize, index: usize| {
            (index as isize + by).rem_euclid(total.max(1) as isize) as usize
        };
        let before = index;
        if down.contains(KeyPad::DPAD_RIGHT) {
            index = step(1, index);
        }
        if down.contains(KeyPad::DPAD_LEFT) {
            index = step(-1, index);
        }
        if down.contains(KeyPad::R) {
            index = step(50, index);
        }
        if down.contains(KeyPad::L) {
            index = step(-50, index);
        }
        if index != before {
            // A new block starts at its first state; Java's pick stays on if it was.
            pick = Pick {
                at: pick.at,
                ..Pick::default()
            };
            selection_changed = true;
        }
        if mode == Mode::Sounds {
            if down.contains(KeyPad::DPAD_UP) {
                test.pitch = (test.pitch + 0.1).min(2.0);
                selection_changed = true;
            }
            if down.contains(KeyPad::DPAD_DOWN) {
                test.pitch = (test.pitch - 0.1).max(0.5);
                selection_changed = true;
            }
            if down.contains(KeyPad::ZR) {
                test.turning = !test.turning;
                selection_changed = true;
            }
            if let Some(sound) = &mut sound {
                let name = sound.bank().events[index].name.clone();
                if down.contains(KeyPad::A) {
                    sound.play(&name, 1.0, test.pitch, Some(SOUND_TEST_AT));
                }
                if down.contains(KeyPad::X) {
                    // Past the DSP's channels, into the software mix.
                    for _ in 0..40 {
                        sound.play(&name, 1.0, test.pitch, Some(SOUND_TEST_AT));
                    }
                }
                if down.contains(KeyPad::B) {
                    sound.stop_all();
                }
                test.angle = if test.turning { test.angle + SPIN } else { 0.0 };
                sound.set_listener(Listener {
                    position: [0.0; 3],
                    right: [test.angle.cos(), 0.0, test.angle.sin()],
                });
            }
            // The counters on the bottom screen, once a second.
            selection_changed |= frame_count.is_multiple_of(60);
        } else {
            if down.contains(KeyPad::DPAD_UP) {
                pick.state = pick.state.wrapping_add(1);
                selection_changed = true;
            }
            if down.contains(KeyPad::DPAD_DOWN) {
                pick.state = pick.state.wrapping_sub(1);
                selection_changed = true;
            }
        }
        if down.contains(KeyPad::B) && mode != Mode::Sounds {
            // Blocks: the next weighted choice; entities: the next animation (or none).
            pick.choice = pick.choice.wrapping_add(1);
            animation_start = frame_count;
            selection_changed = true;
        }
        if down.contains(KeyPad::SELECT) {
            pick.at = match pick.at {
                None => Some([0, 64, 0]),
                Some(_) => None,
            };
            selection_changed = true;
        }
        if mode == Mode::Entities {
            if down.contains(KeyPad::ZR) {
                walk = (walk + 1) % WALK_SPEEDS.len();
                selection_changed = true;
            }
        } else if let Some(at) = &mut pick.at {
            if down.contains(KeyPad::ZR) {
                at[0] += 1;
                selection_changed = true;
            }
            if down.contains(KeyPad::ZL) {
                at[0] -= 1;
                selection_changed = true;
            }
        }
        if down.contains(KeyPad::Y) {
            mode = match mode {
                Mode::Blocks => Mode::Items,
                Mode::Items if entities.is_some() => Mode::Entities,
                Mode::Items | Mode::Entities if sound.is_some() => Mode::Sounds,
                Mode::Items | Mode::Entities | Mode::Sounds if world_assets.is_some() => {
                    Mode::World
                }
                _ => Mode::Blocks,
            };
            if mode != Mode::Sounds
                && let Some(sound) = &sound
            {
                sound.set_listener(Listener::default());
            }
            index = 0;
            pick = Pick {
                at: pick.at,
                ..Pick::default()
            };
            selection_changed = true;
            if mode == Mode::World {
                // The world is built next frame, by the branch above the viewer's.
                selection_changed = false;
                continue;
            }
        }
        if down.contains(KeyPad::X) && mode != Mode::Sounds {
            page_view = match page_view {
                None => Some(0),
                Some(p) if p + 1 < pages.len() => Some(p + 1),
                Some(_) => None,
            };
            selection_changed = true;
        }
        if down.contains(KeyPad::A) && mode != Mode::Sounds {
            spinning = !spinning;
        }
        // The C-stick turns the model, or with ZL held an entity's head. Not the circle pad: on the
        // user's 3DS the D-pad drives it too, so stepping would turn the model as well.
        let held = hid.keys_held();
        let looking = mode == Mode::Entities && held.contains(KeyPad::ZL);
        if looking {
            if held.contains(KeyPad::CSTICK_RIGHT) {
                look_yaw = (look_yaw - LOOK).max(-90.0);
            }
            if held.contains(KeyPad::CSTICK_LEFT) {
                look_yaw = (look_yaw + LOOK).min(90.0);
            }
            if held.contains(KeyPad::CSTICK_UP) {
                look_pitch = (look_pitch - LOOK).max(-90.0);
            }
            if held.contains(KeyPad::CSTICK_DOWN) {
                look_pitch = (look_pitch + LOOK).min(90.0);
            }
        } else if held.contains(KeyPad::CSTICK_RIGHT) {
            yaw += TURN;
        }
        if held.contains(KeyPad::CSTICK_LEFT) {
            yaw -= TURN;
        }
        if held.contains(KeyPad::CSTICK_UP) {
            pitch = (pitch - TURN).max(-1.5);
        }
        if held.contains(KeyPad::CSTICK_DOWN) {
            pitch = (pitch + TURN).min(1.5);
        }
        if spinning {
            yaw += SPIN;
        }

        // Rebuild the batches when the selection or an animation frame changes.
        frame_count = frame_count.wrapping_add(1);
        // Walked a tick's worth at this speed each tick, a third of it each frame.
        walked += WALK_SPEEDS[walk] / FRAMES_PER_TICK as f32;
        let ticks = frame_count / FRAMES_PER_TICK;
        if let (Mode::Entities, Some((models, _)), Some(sound)) = (mode, &entities, &mut sound)
            && ticks != shown_sound_ticks
        {
            shown_sound_ticks = ticks;
            let state = &models.states[index];
            voices.tick(sound, &state.entity, state.state == "baby", walked);
        }
        // An entity's keyframe animation, chosen with B: none, then each its layers have.
        let playing = match (&entities, mode) {
            (Some((models, _)), Mode::Entities) => {
                let choices = viewer::animations_for(models, index);
                let pick_one = pick.choice % (choices.len() + 1);
                (pick_one > 0).then(|| {
                    // Frames at 60 a second, as milliseconds.
                    let millis = i64::from(frame_count.wrapping_sub(animation_start)) * 1000 / 60;
                    (choices[pick_one - 1], millis)
                })
            }
            _ => None,
        };
        // A still entity only needs a new selection to rebuild; an animated one, every frame.
        let animating = mode != Mode::Entities || page_view.is_some() || playing.is_some();
        let moving = mode == Mode::Entities && (walk > 0 || looking);
        if selection_changed || playing.is_some() || moving || (animating && ticks != shown_ticks) {
            if let (Mode::Entities, Some((models, _))) = (mode, &entities) {
                for sprite in models.states[index]
                    .draws
                    .iter()
                    .filter_map(|d| d.atlas.as_ref())
                {
                    if !atlases.contains_key(&sprite.atlas) {
                        match data::load_atlas(&sprite.atlas) {
                            Ok(atlas) => {
                                atlases.insert(sprite.atlas.clone(), atlas);
                            }
                            Err(e) => println!("{e}"),
                        }
                    }
                }
            }
            let (shown, built) = match (page_view, mode, &entities) {
                (_, Mode::Sounds, _) => (test.shown(sound.as_ref(), index), Vec::new()),
                (Some(p), ..) => viewer::page(pages[p]),
                (None, Mode::Entities, Some((models, sizes))) => {
                    let mut state = lcer_pose::state::State::default();
                    state.living.walk_animation_pos = walked;
                    state.living.walk_animation_speed = WALK_SPEEDS[walk];
                    state.living.y_rot = look_yaw;
                    state.living.x_rot = look_pitch;
                    viewer::build_entity(models, sizes, &atlases, index, playing, &state)
                }
                _ => viewer::build(&models, &blocks, &items, mode, index, pick, ticks),
            };
            for id in &shown.textures {
                if !textures.contains_key(id) {
                    match data::load_texture(id) {
                        Ok((texture, _)) => {
                            textures.insert(id.clone(), texture);
                        }
                        Err(e) => println!("{e}"),
                    }
                }
            }
            shown_textures = shown.textures.clone();
            shown_atlases = shown.atlases.clone();
            batches = built
                .into_iter()
                .filter(|b| !b.vertices.is_empty())
                .map(|b| {
                    let count = b.vertices.len();
                    let mut linear = Vec::with_capacity_in(count, LinearAllocator);
                    linear.extend_from_slice(&b.vertices);
                    let mut info = buffer::Info::new();
                    info.add(
                        buffer::Buffer::new_in_linear(linear),
                        attributes.permutation(),
                    )
                    .unwrap();
                    (b.sheet, b.page, info, count)
                })
                .collect();
            if selection_changed {
                let kind = match mode {
                    Mode::Blocks => "Block",
                    Mode::Items => "Item",
                    Mode::Entities => "Entity state",
                    Mode::Sounds => "Sound event",
                    Mode::World => "World",
                };
                print!("\x1b[2J");
                println!("{kind} {}/{}", index + 1, total);
                println!("{}", shown.name);
                println!("{}", shown.detail);
                if mode != Mode::Sounds {
                    println!("{} quads", shown.quads);
                }
                if let Some(first) = &shown.first {
                    println!("first: {first}");
                }
                println!("\n◀▶ block  L/R ±50  ▲▼ state");
                println!("B choice (entities: animation)");
                println!("SELECT Java's pick  ZL/ZR its x");
                println!("Entities: ZR walk ({})", WALK_SPEEDS[walk]);
                println!("  ZL + C-stick look");
                println!("Y blocks/items/entities/sounds  X page view");
                println!("A spin");
                println!("Sounds: A play  X play 40  B stop");
                println!("  ▲▼ pitch  ZR turn your head");
                println!("C-stick turn  START quit");
                for line in skin_lines.iter().take(4) {
                    println!("{}", line.chars().take(76).collect::<String>());
                }
            }
            shown_ticks = ticks;
            selection_changed = false;
        }

        let mut model = Matrix4::identity();
        if page_view.is_none() {
            model.rotate_y(yaw);
            model.rotate_x(pitch);
        }
        model.translate(0.0, 0.0, -1.8);
        let (left_eye, right_eye) = eyes();

        gpu.render_frame_with(|mut frame| {
            frame.bind_program(&program);
            frame.set_attr_info(&attributes);
            frame.set_texenvs(&[textured]);
            // The viewers show models as they are: no fog stage in their texture chain.
            // Cutout: drop fully transparent texels (translucent ones still blend).
            // SAFETY: a plain state call within the frame.
            unsafe { citro3d_sys::C3D_AlphaTest(true, ctru_sys::GPU_GREATER, 0) };
            // Java's depth test passes equal depths (LEQUAL; GEQUAL in citro3d's reversed depth),
            // so a coplanar overlay drawn after its face shows. citro3d's default is GREATER.
            // SAFETY: as above.
            unsafe {
                citro3d_sys::C3D_DepthTest(true, ctru_sys::GPU_GEQUAL, ctru_sys::GPU_WRITE_ALL)
            };
            for (target, eye) in [(&mut left, &left_eye), (&mut right, &right_eye)] {
                target.clear(ClearFlags::ALL, SKY, 0);
                frame.select_render_target(target).unwrap();
                frame.bind_vertex_uniform(transform, eye * model);
                // Most entity render types draw both sides (`entity_cutout_no_cull`).
                frame.set_cull_face(if mode == Mode::Entities && page_view.is_none() {
                    CullMode::None
                } else {
                    CullMode::BackCounterClockwise
                });
                for (sheet, page, info, _) in &batches {
                    let texture = match sheet {
                        Sheet::Blocks => &blocks.pages[*page],
                        Sheet::Items => &items.pages[*page],
                        Sheet::Atlas(slot) => match shown_atlases
                            .get(*slot as usize)
                            .and_then(|name| atlases.get(name))
                        {
                            Some(atlas) => &atlas.pages[*page],
                            None => continue,
                        },
                        Sheet::Texture(slot) => match shown_textures
                            .get(*slot as usize)
                            .and_then(|id| textures.get(id))
                        {
                            Some(texture) => texture,
                            None => continue,
                        },
                    };
                    frame.bind_texture(TextureIndex::Texture0, texture);
                    frame
                        .draw_arrays(buffer::Primitive::Triangles, info, None)
                        .unwrap();
                }
            }
            frame
        });
    }
    drop(console);
}

/// The sound test's source: straight ahead, far enough to hear the distance.
const SOUND_TEST_AT: [f32; 3] = [0.0, 0.0, -4.0];

/// The sound test's own settings.
struct SoundTest {
    pitch: f32,
    /// The listener turning on the spot, so a sound goes round your head.
    turning: bool,
    angle: f32,
}

impl Default for SoundTest {
    fn default() -> Self {
        Self {
            pitch: 1.0,
            turning: false,
            angle: 0.0,
        }
    }
}

impl SoundTest {
    /// The bottom screen's lines.
    fn shown(&self, sound: Option<&sound::Sound>, index: usize) -> viewer::Shown {
        let (name, detail) = match sound {
            Some(sound) => {
                let event = &sound.bank().events[index];
                let report = sound.report();
                (
                    event.name.clone(),
                    format!(
                        "pitch {:.1}{}  {} choices\nDSP {}  mixed {}  streams {}  dropped {}\ncore {}.{}%  {} KB cached  underruns {}",
                        self.pitch,
                        if self.turning { "  turning" } else { "" },
                        event.choices.len(),
                        report.effects,
                        report.mixed,
                        report.streams,
                        report.dropped,
                        report.load / 10,
                        report.load % 10,
                        report.cached_kb,
                        report.underruns,
                    ),
                )
            }
            None => ("No sound".to_owned(), String::new()),
        };
        viewer::Shown {
            name,
            detail,
            quads: 0,
            first: None,
            textures: Vec::new(),
            atlases: Vec::new(),
        }
    }
}

/// How often the entity shown makes its noises, by `Mob`'s rule: a chance each tick that rises
/// the longer it's been quiet. Steps are the viewer's guess until `core` has real movement.
struct EntityVoices {
    ambient_time: i32,
    last_step: f32,
}

impl Default for EntityVoices {
    fn default() -> Self {
        Self {
            ambient_time: -AMBIENT_INTERVAL,
            last_step: 0.0,
        }
    }
}

/// `Mob.getAmbientSoundInterval`, as most mobs keep it.
const AMBIENT_INTERVAL: i32 = 80;
/// Where the viewer's entity is heard from.
const ENTITY_AT: [f32; 3] = [0.0, 0.0, -3.0];
/// The usual `playStepSound` volume.
const STEP_VOLUME: f32 = 0.15;

impl EntityVoices {
    /// One game tick. Events are `entity.<id>.…`; a mob that names them otherwise stays quiet.
    fn tick(&mut self, sound: &mut sound::Sound, entity: &str, baby: bool, walked: f32) {
        let id = entity.strip_prefix("minecraft:").unwrap_or(entity);
        let random = sound.random();
        let quiet = random.next_int_bounded(1000) >= self.ambient_time;
        self.ambient_time += 1;
        if !quiet {
            self.ambient_time = -AMBIENT_INTERVAL;
            // `getVoicePitch`.
            let spread = (random.next_float() - random.next_float()) * 0.2;
            let pitch = spread + if baby { 1.5 } else { 1.0 };
            sound.play(
                &format!("minecraft:entity.{id}.ambient"),
                1.0,
                pitch,
                Some(ENTITY_AT),
            );
        }
        if walked.floor() > self.last_step.floor() {
            sound.play(
                &format!("minecraft:entity.{id}.step"),
                STEP_VOLUME,
                1.0,
                Some(ENTITY_AT),
            );
        }
        self.last_step = walked;
    }
}

/// Each eye's projection, the eyes spread by the 3D slider (zero when it's down).
/// One chunk section's draws: page, vertices, their count, and how each is drawn.
struct SectionView {
    /// Which section: its chunk's x and z and its height in sections.
    key: (i32, i32, i8),
    centre: [f32; 3],
    draws: Vec<(world::DrawTex, buffer::Info, usize, world::Kind)>,
}

/// A section's draws as buffers on the GPU.
fn section_view(section: world::SectionDraws, attributes: &attrib::Info) -> SectionView {
    SectionView {
        key: section.key,
        centre: section.centre,
        draws: section
            .draws
            .into_iter()
            .map(|d| {
                let count = d.vertices.len();
                let mut linear = Vec::with_capacity_in(count, LinearAllocator);
                linear.extend_from_slice(&d.vertices);
                let mut info = buffer::Info::new();
                info.add(
                    buffer::Buffer::new_in_linear(linear),
                    attributes.permutation(),
                )
                .unwrap();
                (d.tex, info, count, d.kind)
            })
            .collect(),
    }
}

/// What a tap of the bottom screen switches off, one at a time, to tell where a glitch comes from.
const LAYERS: [&str; 7] = [
    "everything on",
    "no selection mark",
    "no clouds",
    "no sky at all",
    "light table frozen",
    "no fog",
    "no sprite animation",
];

/// What the world mode reads when it changes a block.
/// What the music manager and the ambience asked of the sound engine.
enum AudioAction {
    Music(lcer_core::music::Action),
    Ambient(lcer_core::ambience::Action),
}

/// Does what the music manager or the ambience asked. `music_gain` is the music's volume as the
/// manager last set it, which a new song starts at.
fn play_audio(
    sound: &mut sound::Sound,
    action: AudioAction,
    origin: [i32; 2],
    music_gain: &mut f32,
) {
    use lcer_core::ambience::Action as Ambient;
    use lcer_core::music::Action as Music;
    match action {
        AudioAction::Music(Music::Play(event)) => {
            sound.play_held(sound::MUSIC, &event, *music_gain, 1.0, false);
        }
        AudioAction::Music(Music::Stop) => sound.stop_held(sound::MUSIC),
        AudioAction::Music(Music::Gain(gain)) => {
            *music_gain = gain;
            sound.set_held_volume(sound::MUSIC, gain);
        }
        AudioAction::Ambient(Ambient::Play { sound: event, at }) => {
            let at = at.map(|p| {
                [
                    (p[0] - f64::from(origin[0])) as f32,
                    p[1] as f32,
                    (p[2] - f64::from(origin[1])) as f32,
                ]
            });
            sound.play(&event, 1.0, 1.0, at);
        }
        AudioAction::Ambient(Ambient::Hold {
            slot,
            sound: event,
            looping,
            volume,
        }) => sound.play_held(slot, &event, volume, 1.0, looping),
        AudioAction::Ambient(Ambient::Volume { slot, volume }) => {
            sound.set_held_volume(slot, volume)
        }
        AudioAction::Ambient(Ambient::Stop { slot }) => sound.stop_held(slot),
    }
}

/// The colour of each tint index of an item, from its definition's tints (the grass colour map
/// for grass).
fn item_tints(definition: &str, assets: &world::Assets) -> Vec<[f32; 3]> {
    use lcer_assets::icon::TintSource;
    let rgb = |argb: u32| [16, 8, 0].map(|s| ((argb >> s) & 0xFF) as f32 / 255.0);
    let maps = assets.colormaps();
    lcer_assets::icon::first_model_tints(definition)
        .into_iter()
        .map(|source| match source {
            TintSource::Constant(c) | TintSource::Default(c) => rgb(c),
            TintSource::Grass {
                temperature,
                downfall,
            } => rgb(lcer_mesh::Colormaps::look_up(
                &maps.grass,
                temperature,
                downfall,
            )),
        })
        .collect()
}

/// The colour a sign's side being edited is shown in (0xRRGGBB): as it is drawn on the sign.
fn sign_colour(assets: Option<&world::Assets>, edit: &signedit::SignEdit) -> u32 {
    let side = if edit.front {
        &edit.sign.front
    } else {
        &edit.sign.back
    };
    let dye = assets
        .and_then(world::Assets::block_entities)
        .and_then(|t| t.dyes.iter().find(|d| d.name == side.colour))
        .map_or(0xFF00_0000, |d| d.text);
    lcer_core::sign::text_colours(dye, side.glowing, side.colour == "black").0 & 0xFF_FFFF
}

/// The eyes for the hand: the game's 70 degrees (narrower in water), near enough for the hand.
fn hand_eyes(in_fluid: bool) -> (Matrix4, Matrix4) {
    let spread = world_spread();
    let (left, right) = StereoDisplacement::new(spread, SCREEN_PLANE);
    let fov = if in_fluid { 70.0 * 0.857_142_87 } else { 70.0 };
    Projection::perspective(
        f32::to_radians(fov),
        AspectRatio::TopScreen,
        ClipPlanes {
            near: 0.05,
            far: 50.0,
        },
    )
    .stereo_matrices(left, right)
}

/// A seed from the clock, as the game's unseeded randoms take.
fn frame_seed() -> i64 {
    // SAFETY: a plain system call.
    unsafe { ctru_sys::osGetTime() as i64 }
}

/// A sound a frame made, for the main loop to play.
struct Cue {
    event: String,
    volume: f32,
    pitch: f32,
    /// The game draws the pitch itself (swimming, splashing); the main loop does.
    random_pitch: bool,
    /// In the view's coordinates (the world less its origin).
    at: [f32; 3],
}

struct Ctx<'a> {
    models: &'a lcer_assets::modeldata::ModelData,
    assets: &'a world::Assets,
    atlas: &'a data::Atlas,
    attributes: &'a attrib::Info,
}

/// The size of the GPU's command buffer, in bytes (the default is 0x40000).
const CMD_BUFFER: usize = 0x10_0000;

/// How far the player reaches, in blocks (creative's).
const REACH: f64 = 5.0;

/// A built world and the camera flying through it.
struct WorldView {
    sections: Vec<SectionView>,
    /// Where the camera is at the latest tick, and at the one before (the picture is drawn between).
    pos: [f32; 3],
    prev_pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    clock: Clock,
    /// How overlays draw, for debugging (SELECT changes it).
    debug: u8,
    /// Which of `WATER_OPACITY` water is drawn with (X changes it).
    water: u8,
    /// The player walking the world (L switches to flying and back), in the world's own
    /// coordinates; the meshes are relative to `origin`, the middle chunk's corner.
    player: Player,
    blocks: world::ChunkBlocks,
    origin: [i32; 2],
    walking: bool,
    /// Where the player starts, and starts again after falling out of the world.
    spawn: Vec3,
    /// How much the field of view is widened (1.15 sprinting): this tick's and the last's, which the
    /// picture is drawn between, as the game's renderer keeps them.
    fov_modifier: f32,
    old_fov_modifier: f32,
    /// Buttons pressed since the last tick (a tap between ticks still counts), and the sprint and
    /// sneak the toggle options hold on.
    pressed: KeyPad,
    sprint_latched: bool,
    sneak_latched: bool,
    /// What the camera bobs by: the walked distance and the bob's strength, last tick's and this one's.
    walk_dist: f32,
    walk_dist_o: f32,
    bob: f32,
    bob_o: f32,
    /// The time of day, the light table and the fog.
    sky: skyview::SkyView,
    sky_draw: skydraw::SkyDraw,
    /// What changing a block needs (the light, where the meshes are built round).
    edit: world::Edit,
    /// The nine blocks that can be placed, and which is held.
    hotbar: [Option<String>; 9],
    /// The rest of the inventory, three rows of nine.
    storage: [Option<String>; 27],
    /// The inventory screen, when it is open.
    inventory: Option<hud::InventoryState>,
    /// A sign being written; the world takes no keys meanwhile.
    sign_edit: Option<signedit::SignEdit>,
    /// The pause menu is up (the game waits), and its choice to leave the world.
    paused: bool,
    leave: bool,
    /// A message on the bottom screen for a few seconds.
    toast: Option<(String, Instant)>,
    /// How block items place (the game's rules, found from its own placement).
    rules: lcer_core::placement::Rules,
    /// Sounds made this frame, for the main loop to play: event, volume, pitch, where.
    cues: Vec<Cue>,
    /// The first-person hand, and its buffers.
    hand: lcer_pose::hand::Hand,
    hand_draw: handdraw::HandDraw,
    /// The bits of broken blocks, what their randoms are seeded from, and their buffers.
    particles: lcer_core::particles::Particles,
    particle_seeds: lcer_core::random::JavaRandom,
    particle_draw: particledraw::ParticleDraw,
    /// What the music and the ambience asked for this frame, for the main loop.
    audio: Vec<AudioAction>,
    music: lcer_core::music::MusicManager,
    ambience: lcer_core::ambience::Ambience,
    /// Whether the song asked for is still playing (the main loop says, each frame).
    music_playing: bool,
    /// How far the walk has gone towards its next footstep.
    steps: lcer_core::stepsound::StepSounds,
    slot: usize,
    /// What the player is pointing at, as of the last frame.
    target: Option<lcer_core::raycast::Hit>,
    /// Ticks until the next block can be broken or placed while the button is held.
    attack_delay: i32,
    place_delay: i32,
    /// How long the time button has been held, in ticks: a tap steps the time of day, a hold runs it.
    time_hold: u32,
    /// How the block aimed at is marked, and its buffer.
    outline: controls::Outline,
    mark: selection::Mark,
    /// Sections replaced by an edit, kept a few frames while the GPU may still be drawing them.
    retired: Vec<(u32, SectionView)>,
    /// Which layer is switched off to find what a glitch comes from (a tap of the bottom screen
    /// steps it): see `LAYERS`.
    layer: u8,
    /// The bottom screen shows the debug readout instead of the HUD.
    debug_page: bool,
    /// What the bottom screen shows now, if drawn: it is drawn again only when this changes.
    hud_shown: Option<hud::State>,
    /// This frame draws the bottom screen.
    hud_due: bool,
    /// The slowest render calls of this second and the last, with and without the bottom screen.
    render_ms: [f32; 2],
    render_shown: [f32; 2],
    render_window: Instant,
    /// This frame's parts so far (ms), when the last part ended, and the slowest frame's parts of
    /// this second and the last.
    stage_now: [f32; 6],
    stage_mark: Instant,
    stage_worst: [f32; 6],
    stage_shown: [f32; 6],
    /// Sections an edit made out of date, to mesh again, and what the last edit cost.
    pending: std::collections::VecDeque<(i32, i32, i8)>,
    last_light_ms: f32,
    last_mesh_ms: f32,
    last_mesh_sections: usize,
    /// The clouds, if their grid loaded.
    clouds: Option<clouddraw::CloudDraw>,
    /// How far they reach, in chunks.
    cloud_range: u32,
    /// The render distance the fog is set by, in chunks.
    render_distance: i32,
}

/// The game ticks 20 times a second whatever the framerate (DESIGN.md §5.1): real time is banked and
/// spent in whole ticks, and what is left over is how far between ticks the picture is drawn. A
/// frame that took too long is spent in at most a few ticks (the game slows rather than the loop
/// spiralling), as Java's does. Also what the framerate and tick rate actually are.
struct Clock {
    last: Instant,
    ticker: TickClock,
    window: Instant,
    frames: u32,
    ticks: u32,
    /// Every tick since the clock began, for what plays over time.
    total: u32,
    worst: f32,
    /// The last whole second's: frames, ticks, and the slowest frame (ms).
    fps: f32,
    tps: f32,
    worst_ms: f32,
}

impl Clock {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            last: now,
            ticker: TickClock::new(),
            window: now,
            frames: 0,
            ticks: 0,
            total: 0,
            worst: 0.0,
            fps: 0.0,
            tps: 0.0,
            worst_ms: 0.0,
        }
    }

    /// Time since the last frame, in seconds; banks it, and keeps the once-a-second measurements.
    fn frame(&mut self) -> f32 {
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        self.ticker.add(f64::from(dt));
        self.frames += 1;
        self.worst = self.worst.max(dt);
        let span = now.duration_since(self.window).as_secs_f32();
        if span >= 1.0 {
            self.fps = self.frames as f32 / span;
            self.tps = self.ticks as f32 / span;
            self.worst_ms = self.worst * 1000.0;
            self.frames = 0;
            self.ticks = 0;
            self.worst = 0.0;
            self.window = now;
        }
        dt
    }

    /// Spends the banked time in whole ticks, returning how many.
    fn ticks_due(&mut self) -> u32 {
        let n = self.ticker.take_ticks();
        self.ticks += n;
        self.total = self.total.wrapping_add(n);
        n
    }

    /// How far between the last tick and the next the picture is, 0 to 1.
    fn partial(&self) -> f32 {
        self.ticker.partial()
    }
}

impl WorldView {
    /// Whether a section (its centre; it reaches 15 blocks out) is anywhere near the view, tested
    /// against a cone wider than the screen's and its stereo shift, so nothing pops in at the edge.
    fn sees(&self, centre: [f32; 3]) -> bool {
        let eye = self.eye();
        let (sin_y, cos_y) = self.yaw.sin_cos();
        let (sin_p, cos_p) = self.pitch.sin_cos();
        let forward = [-cos_p * sin_y, sin_p, -cos_p * cos_y];
        let right = [cos_y, 0.0, -sin_y];
        let up = [
            right[1] * forward[2] - right[2] * forward[1],
            right[2] * forward[0] - right[0] * forward[2],
            right[0] * forward[1] - right[1] * forward[0],
        ];
        let d = [centre[0] - eye[0], centre[1] - eye[1], centre[2] - eye[2]];
        let dot = |a: [f32; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
        let (z, x, y) = (dot(forward), dot(right), dot(up));
        const REACH: f32 = 16.0;
        // Vertical field 70 degrees, the screen 400 x 240: half-width tan is about 1.17 of the
        // distance; a margin on both.
        z > -REACH && x.abs() < z.max(0.0) * 1.5 + REACH && y.abs() < z.max(0.0) * 1.0 + REACH
    }

    /// Ends part `i` of this frame's timing.
    fn stage(&mut self, i: usize) {
        let now = Instant::now();
        self.stage_now[i] += now.duration_since(self.stage_mark).as_secs_f32() * 1000.0;
        self.stage_mark = now;
    }

    /// Where the player's feet are, in world coordinates.
    fn feet(&self) -> [f64; 3] {
        if self.walking {
            let p = self.player.position;
            [p.x, p.y, p.z]
        } else {
            [
                f64::from(self.pos[0]) + f64::from(self.origin[0]),
                f64::from(self.pos[1]) - 1.62,
                f64::from(self.pos[2]) + f64::from(self.origin[1]),
            ]
        }
    }

    /// Where the camera is drawn: between the last two ticks.
    fn eye(&self) -> [f32; 3] {
        let t = self.clock.partial();
        [0, 1, 2].map(|i| self.prev_pos[i] + (self.pos[i] - self.prev_pos[i]) * t)
    }

    /// A frame: the look, which follows real time, then the ticks the time banked pays for.
    fn advance(&mut self, held: KeyPad, down: KeyPad, controls: &controls::Controls, ctx: &Ctx) {
        self.pressed |= down;
        // The hotbar steps a slot on a press.
        if down.intersects(controls.hotbar_next) {
            self.slot = (self.slot + 1) % self.hotbar.len();
        }
        if down.intersects(controls.hotbar_previous) {
            self.slot = (self.slot + self.hotbar.len() - 1) % self.hotbar.len();
        }
        let dt = self.clock.frame();
        // A very long frame (a stall) doesn't whip the view round.
        self.look(held, dt.min(0.25));
        let due = self.clock.ticks_due();
        // Paused, the time that passes is let go: the game waits.
        let due = if self.paused { 0 } else { due };
        for _ in 0..due {
            self.prev_pos = self.pos;
            if self.walking {
                self.walk(held, controls, ctx);
            } else {
                self.tick(held, controls);
            }
            self.pressed = KeyPad::empty();
            self.tick_fov();
            // The time button: a tap steps the time of day, a hold runs it fast.
            let fast = if held.intersects(controls.time) {
                self.time_hold += 1;
                self.time_hold > 10
            } else {
                if (1..=10).contains(&self.time_hold) {
                    self.sky.next_preset();
                }
                self.time_hold = 0;
                false
            };
            self.sky
                .tick(fast, self.walking && self.player.eye_in_water());
            self.tick_audio();
            // The hand follows the view and what is held.
            let (pitch, yaw) = (-self.pitch.to_degrees(), 180.0 - self.yaw.to_degrees());
            self.hand
                .tick(self.hotbar[self.slot].as_deref(), pitch, yaw);
            self.particles.tick(&Env {
                table: ctx.assets.table(),
                blocks: &self.blocks,
            });
            self.interact(held, controls, ctx);
        }
    }

    /// The eye in world coordinates, between the last tick and this one, and the unit vector it
    /// looks along.
    fn aim(&self) -> ([f64; 3], [f64; 3]) {
        let eye = self.eye();
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        (
            [
                f64::from(self.origin[0]) + f64::from(eye[0]),
                f64::from(eye[1]),
                f64::from(self.origin[1]) + f64::from(eye[2]),
            ],
            [
                f64::from(-sin_yaw * cos_pitch),
                f64::from(sin_pitch),
                f64::from(-cos_yaw * cos_pitch),
            ],
        )
    }

    /// What the player is pointing at: the first block along the view within reach (5 blocks in
    /// creative).
    fn update_target(&mut self, ctx: &Ctx) {
        let (eye, look) = self.aim();
        let end = [0, 1, 2].map(|i| eye[i] + look[i] * REACH);
        let blocks = &self.blocks;
        self.target = lcer_core::raycast::clip(
            eye,
            end,
            |x, y, z| lcer_core::physics::Blocks::state(blocks, x, y, z),
            ctx.assets.shapes(),
        );
    }

    /// One tick of breaking and placing: the held buttons act at once and then every few ticks (the
    /// game's delays of 5 and 4).
    fn interact(&mut self, held: KeyPad, controls: &controls::Controls, ctx: &Ctx) {
        use lcer_core::physics::Blocks;
        self.attack_delay = (self.attack_delay - 1).max(0);
        self.place_delay = (self.place_delay - 1).max(0);
        if !held.intersects(controls.attack) {
            self.attack_delay = 0;
        }
        if !held.intersects(controls.place) {
            self.place_delay = 0;
        }
        let Some(hit) = self.target else { return };
        if held.intersects(controls.attack) && self.attack_delay == 0 {
            self.attack_delay = 5;
            let air = ctx.assets.table().default_state(
                ctx.assets
                    .table()
                    .block_by_name("minecraft:air")
                    .expect("air"),
            );
            if let Some(old) = self.blocks.state(hit.block.0, hit.block.1, hit.block.2)
                && !ctx
                    .assets
                    .table()
                    .has_flag(old, lcer_core::block::flags::AIR)
            {
                self.hand.swing();
                let cue = ctx.assets.block_sounds().broken(old);
                self.cue(cue, hit.block);
                // The bits it breaks into, over its outline (level event 2001).
                let (x, y, z) = hit.block;
                let boxes = ctx.assets.shapes().outline(old, x, z);
                let tint = self.edit.particle_tint(
                    &self.blocks,
                    ctx.models,
                    ctx.assets,
                    ctx.atlas,
                    old,
                    hit.block,
                );
                let mut bits = Vec::new();
                lcer_core::particles::destroy(
                    &boxes,
                    old,
                    (x, y, z),
                    tint,
                    &mut self.particle_seeds,
                    &mut bits,
                );
                self.particles.add(bits);
            }
            self.edit_block(ctx, hit.block, air);
        }
        if held.intersects(controls.place) && self.place_delay == 0 {
            self.place_delay = 4;
            self.place(ctx, &hit, held.intersects(controls.sneak));
        }
    }

    /// Queues the section holding a block to be meshed again first.
    fn remesh_block(&mut self, (x, y, z): (i32, i32, i32)) {
        let key = (x >> 4, z >> 4, (y >> 4) as i8);
        self.pending.retain(|k| *k != key);
        self.pending.push_front(key);
    }

    /// Uses the sign at the block hit, as the game's sign does: applies the held dye, ink or wax
    /// if that changes it, else opens the side the player faces to edit (or, waxed, only sounds).
    /// False if there is no sign there.
    fn use_sign(&mut self, ctx: &Ctx, hit: &lcer_core::raycast::Hit) -> bool {
        use lcer_core::physics::Blocks;
        use lcer_core::sign::{Sign, Use, faces_front, use_sign};
        let table = ctx.assets.table();
        let pos = hit.block;
        let Some(state) = self.blocks.state(pos.0, pos.1, pos.2) else {
            return false;
        };
        let Some(sign_box) = ctx
            .assets
            .block_entities()
            .and_then(|t| t.shape(state.0))
            .and_then(|s| s.sign_box)
        else {
            return false;
        };
        let hanging = table.name(table.block_of(state)).contains("hanging_sign");
        let sign = self
            .blocks
            .sign(pos.0, pos.1, pos.2)
            .unwrap_or_else(Sign::blank);
        let feet = self.feet();
        let front = faces_front(table, ctx.assets.shapes(), state, pos, (feet[0], feet[2]));
        let held = self.hotbar[self.slot].as_deref();
        let event = match use_sign(&sign, front, held) {
            Use::Apply(changed, sound) => {
                self.blocks.write_sign(pos, &changed, hanging);
                self.remesh_block(pos);
                sound
            }
            Use::Edit { front } => {
                self.sign_edit = Some(signedit::SignEdit::new(pos, front, sign, sign_box, hanging));
                self.hand.swing();
                return true;
            }
            Use::Waxed if hanging => "minecraft:block.hanging_sign.waxed_interact_fail",
            Use::Waxed => "minecraft:block.sign.waxed_interact_fail",
        };
        self.hand.swing();
        self.cue(
            lcer_core::blocksound::Cue {
                event,
                volume: 1.0,
                pitch: 1.0,
            },
            pos,
        );
        true
    }

    /// Builds the held block against the face that was hit (or in the block itself if it can be
    /// built over), unless something stands in the way. A sign is used instead, unless sneaking
    /// with something in hand (the game's secondary use).
    fn place(&mut self, ctx: &Ctx, hit: &lcer_core::raycast::Hit, sneaking: bool) {
        use lcer_core::physics::Blocks;
        if (!sneaking || self.hotbar[self.slot].is_none()) && self.use_sign(ctx, hit) {
            return;
        }
        let (table, shapes) = (ctx.assets.table(), ctx.assets.shapes());
        let (x, y, z) = hit.block;
        let Some(clicked) = self.blocks.state(x, y, z) else {
            return;
        };
        let at = if shapes.replaceable(clicked) {
            hit.block
        } else {
            let (dx, dy, dz) = hit.face.offset();
            (x + dx, y + dy, z + dz)
        };
        let Some(there) = self.blocks.state(at.0, at.1, at.2) else {
            return;
        };
        if !shapes.replaceable(there) {
            return;
        }
        // What the game would place there for this click, by the rules found from its own placement.
        let (cx, cy, cz) = hit.block;
        let context = lcer_core::placement::Context {
            face: hit.face,
            click: [
                (hit.location[0] - f64::from(cx)) as f32,
                (hit.location[1] - f64::from(cy)) as f32,
                (hit.location[2] - f64::from(cz)) as f32,
            ],
            // The game's yaw and pitch (the view's are the other way about).
            yaw: 180.0 - self.yaw.to_degrees(),
            pitch: -self.pitch.to_degrees(),
            sneaking,
        };
        let surroundings = self.surroundings(ctx, at);
        let Some(item) = self.hotbar[self.slot].as_deref() else {
            return;
        };
        let Some(state) = self.rules.place(table, item, &context, &surroundings) else {
            return;
        };
        // A chest joins a lone chest beside it.
        let state = lcer_core::chest::place(table, state, &context, at, &self.blocks);
        // Not where it couldn't stay (a torch in the air, a sapling on stone).
        let near = |face: lcer_core::block::Face| {
            let (dx, dy, dz) = face.offset();
            self.blocks.state(at.0 + dx, at.1 + dy, at.2 + dz)
        };
        if !ctx.assets.support().stays(state, &near) {
            return;
        }
        // Not where the player stands.
        if self.walking {
            let body = self.player.bounds();
            let hits = table.physics(state).boxes.iter().any(|b| {
                (0..3).all(|i| {
                    let origin = [at.0, at.1, at.2][i] as f64;
                    b[i] + origin < body.max[i] && b[i + 3] + origin > body.min[i]
                })
            });
            if hits {
                return;
            }
        }
        self.edit_block(ctx, at, state);
        self.hand.swing();
        let cue = ctx.assets.block_sounds().placed(state);
        self.cue(cue, at);
        // A sign just placed opens its front to write on.
        if let Some(sign_box) = ctx
            .assets
            .block_entities()
            .and_then(|t| t.shape(state.0))
            .and_then(|s| s.sign_box)
        {
            let hanging = table.name(table.block_of(state)).contains("hanging_sign");
            let sign = lcer_core::sign::Sign::blank();
            self.blocks.write_sign(at, &sign, hanging);
            self.sign_edit = Some(signedit::SignEdit::new(at, true, sign, sign_box, hanging));
        }
    }

    /// The music and the ambience for a tick: what the place round the player plays.
    fn tick_audio(&mut self) {
        let world = |v: [f32; 3]| {
            [
                f64::from(v[0]) + f64::from(self.origin[0]),
                f64::from(v[1]),
                f64::from(v[2]) + f64::from(self.origin[1]),
            ]
        };
        let eye = world(self.pos);
        let (feet, underwater) = if self.walking {
            let p = self.player.position;
            ([p.x, p.y, p.z], self.player.eye_in_water())
        } else {
            ([eye[0], eye[1] - 1.62, eye[2]], false)
        };
        // The music is the camera's, the ambience the player's.
        let (background, volume, _) = self.sky.audio(eye, &self.blocks);
        let (_, _, ambient) = self.sky.audio(feet, &self.blocks);
        // This world is creative.
        let music = background.select(true, underwater);
        for action in self.music.tick(music, volume, self.music_playing) {
            if let lcer_core::music::Action::Play(_) = action {
                self.music_playing = true;
            }
            self.audio.push(AudioAction::Music(action));
        }
        let light = self.edit.light();
        let here = lcer_core::ambience::Here {
            sounds: &ambient,
            position: feet,
            eye_y: eye[1],
            underwater,
            sky_light: &|x, y, z| light.sky(x, y, z),
            block_light: &|x, y, z| light.block(x, y, z),
        };
        for action in self.ambience.tick(&here) {
            self.audio.push(AudioAction::Ambient(action));
        }
    }

    /// Queues a sound at the middle of a block.
    fn cue(&mut self, cue: lcer_core::blocksound::Cue, at: (i32, i32, i32)) {
        self.cues.push(Cue {
            event: cue.event.to_string(),
            volume: cue.volume,
            pitch: cue.pitch,
            random_pitch: false,
            at: [
                (at.0 - self.origin[0]) as f32 + 0.5,
                at.1 as f32 + 0.5,
                (at.2 - self.origin[1]) as f32 + 0.5,
            ],
        });
    }

    /// What the place `at` is like for a block being put there: water in it, and which neighbours
    /// hold a full face toward it.
    fn surroundings(&self, ctx: &Ctx, at: (i32, i32, i32)) -> lcer_core::placement::Surroundings {
        use lcer_core::block::{Face, FluidKind};
        use lcer_core::physics::Blocks;
        let table = ctx.assets.table();
        let water = self
            .blocks
            .state(at.0, at.1, at.2)
            .and_then(|s| table.fluid(s))
            .is_some_and(|f| f.kind == FluidKind::Water && f.amount == 8 && !f.falling);
        let mut sturdy = [false; 6];
        for face in Face::ALL {
            let (dx, dy, dz) = face.offset();
            sturdy[face as usize] = self
                .blocks
                .state(at.0 + dx, at.1 + dy, at.2 + dz)
                .is_some_and(|s| ctx.assets.shapes().sturdy(s, face.opposite()));
        }
        lcer_core::placement::Surroundings { water, sturdy }
    }

    /// Puts a block in a place the way the game does: it takes the shape its neighbours give it, and
    /// each neighbour reacts to it (stairs turning their corners...), and what they change makes
    /// theirs react in turn. Breaking is putting air.
    fn edit_block(&mut self, ctx: &Ctx, at: (i32, i32, i32), state: lcer_core::block::StateId) {
        use lcer_core::neighbours::{UPDATE_ORDER, settle, update_shape};
        use lcer_core::physics::Blocks;
        let table = ctx.assets.table();
        // A chest's placement already chose its half; its partner answers it below.
        let settled = if lcer_core::chest::is_chest(table, state) {
            state
        } else {
            settle(
                table,
                ctx.assets.shapes(),
                ctx.assets.support(),
                state,
                at,
                &self.blocks,
            )
        };
        self.set_block(ctx, at, settled);
        let mut queue = std::collections::VecDeque::from([at]);
        let mut changes = 0;
        while let Some(p) = queue.pop_front() {
            for dir in UPDATE_ORDER {
                let (dx, dy, dz) = dir.offset();
                let n = (p.0 + dx, p.1 + dy, p.2 + dz);
                let Some(current) = self.blocks.state(n.0, n.1, n.2) else {
                    continue;
                };
                let new = update_shape(
                    table,
                    ctx.assets.shapes(),
                    ctx.assets.support(),
                    current,
                    n,
                    dir.opposite(),
                    &self.blocks,
                );
                // A chain of changes ends; the game stops it at a depth too.
                if new != current && changes < 256 {
                    changes += 1;
                    self.set_block(ctx, n, new);
                    queue.push_back(n);
                }
            }
        }
    }

    /// Sets a block and relights; the sections it makes out of date are meshed again over the next
    /// frames (`mesh_pending`), the block's own first.
    fn set_block(&mut self, ctx: &Ctx, at: (i32, i32, i32), state: lcer_core::block::StateId) {
        let started = Instant::now();
        let Some(dirty) = self.edit.set_block(&mut self.blocks, ctx.assets, at, state) else {
            return;
        };
        self.last_light_ms = started.elapsed().as_secs_f32() * 1000.0;
        for key in dirty {
            if !self.pending.contains(&key) {
                self.pending.push_back(key);
            }
        }
    }

    /// Meshes sections again from the queue, as many as fit in `budget_ms` (at least one), and
    /// swaps them in, keeping the ones they replace a few frames.
    fn mesh_pending(&mut self, ctx: &Ctx, budget_ms: f32) {
        let started = Instant::now();
        let mut done = 0;
        while let Some(key) = self.pending.pop_front() {
            let Some(r) = self
                .edit
                .remesh(&self.blocks, ctx.models, ctx.assets, ctx.atlas, key)
            else {
                continue;
            };
            let old = self.sections.iter().position(|s| s.key == r.key);
            match (old, r.draws) {
                (Some(i), Some(draws)) => {
                    let old = std::mem::replace(
                        &mut self.sections[i],
                        section_view(draws, ctx.attributes),
                    );
                    self.retired.push((0, old));
                }
                (Some(i), None) => {
                    let old = self.sections.swap_remove(i);
                    self.retired.push((0, old));
                }
                (None, Some(draws)) => self.sections.push(section_view(draws, ctx.attributes)),
                (None, None) => {}
            }
            done += 1;
            if started.elapsed().as_secs_f32() * 1000.0 > budget_ms {
                break;
            }
        }
        if done > 0 {
            self.last_mesh_ms = started.elapsed().as_secs_f32() * 1000.0;
            self.last_mesh_sections = done;
        }
    }

    /// `GameRenderer.bobView`: the camera sways with the steps, in eye space after the look.
    fn bob_camera(&self, camera: &mut Matrix4) {
        use std::f32::consts::PI;
        let t = self.clock.partial();
        let g = -(self.walk_dist + (self.walk_dist - self.walk_dist_o) * t);
        let h = mth::lerp(t, self.bob_o, self.bob);
        let (sin, cos) = ((g * PI).sin(), (g * PI).cos());
        camera.translate(sin * h * 0.5, -(cos * h).abs(), 0.0);
        camera.rotate_z((sin * h * 3.0).to_radians());
        camera.rotate_x((((g * PI - 0.2).cos() * h).abs() * 5.0).to_radians());
    }

    /// `GameRenderer.tickFov`: the modifier goes halfway to what the player asks each tick.
    fn tick_fov(&mut self) {
        let target = if self.walking {
            self.player.fov_modifier()
        } else {
            1.0
        };
        self.old_fov_modifier = self.fov_modifier;
        self.fov_modifier += (target - self.fov_modifier) * 0.5;
        self.fov_modifier = self.fov_modifier.clamp(0.1, 1.5);
    }

    /// The vertical field of view to draw with, in degrees: the game's 70, widened as the player's
    /// speed asks, between the last tick's and this one's.
    fn fov(&self) -> f32 {
        70.0 * mth::lerp(
            self.clock.partial(),
            self.old_fov_modifier,
            self.fov_modifier,
        )
    }

    /// L: from the walking player to the flying camera where its eyes are, or from the camera
    /// down to a player standing there, at rest.
    fn toggle_walking(&mut self) {
        if self.walking {
            self.walking = false;
            self.bob = 0.0;
            self.bob_o = 0.0;
        } else {
            let at = Vec3::new(
                f64::from(self.origin[0]) + f64::from(self.pos[0]),
                f64::from(self.pos[1]),
                f64::from(self.origin[1]) + f64::from(self.pos[2]),
            );
            let feet = Vec3::new(at.x, at.y - f64::from(self.player.eye_height()), at.z);
            self.player = Player::new(feet, 180.0 - self.yaw.to_degrees());
            self.walking = true;
        }
    }

    /// One game tick of walking: the buttons as key presses, the player moved by the physics, the
    /// camera put at its eyes.
    fn walk(&mut self, held: KeyPad, controls: &controls::Controls, ctx: &Ctx) {
        let table = ctx.assets.table();
        // Minecraft's yaw is 0 facing +z; the view's is 0 facing -z.
        self.player.yaw = 180.0 - self.yaw.to_degrees();
        // The view's pitch is positive looking up; the game's is positive looking down.
        self.player.pitch = -self.pitch.to_degrees();
        self.player.auto_jump = controls.auto_jump;
        let env = Env {
            table,
            blocks: &self.blocks,
        };
        let mut keys = controls.input(held);
        // The toggle options: a press flips the action, which then stays on until the next press.
        if controls.toggle_sneak {
            self.sneak_latched ^= self.pressed.intersects(controls.sneak);
            keys.shift = self.sneak_latched;
        }
        if controls.toggle_sprint {
            self.sprint_latched ^= self.pressed.intersects(controls.sprint);
            keys.sprint = self.sprint_latched;
        }
        self.walk_dist_o = self.walk_dist;
        self.player.tick(&env, keys);
        self.walk_dist += self.player.walked;
        // The sounds of the steps, a splash, a landing; the world is creative here, so no fall hurts.
        let world = lcer_core::stepsound::World {
            table,
            blocks: &self.blocks,
            sounds: ctx.assets.block_sounds(),
        };
        let at = self.player.position;
        let heard = self.steps.play(&world, &self.player.events, false);
        for sound in heard {
            self.cues.push(Cue {
                event: sound.event,
                volume: sound.volume,
                pitch: sound.pitch,
                random_pitch: sound.random_pitch,
                at: [
                    (at.x - f64::from(self.origin[0])) as f32,
                    at.y as f32,
                    (at.z - f64::from(self.origin[1])) as f32,
                ],
            });
        }
        self.bob_o = self.bob;
        self.bob += (self.player.bob_target - self.bob) * 0.4;
        if self.player.position.y < -80.0 {
            // Out of the world: back to the start.
            self.player = Player::new(self.spawn, self.player.yaw);
        }
        let at = self.player.position;
        self.pos = [
            (at.x - f64::from(self.origin[0])) as f32,
            at.y as f32 + self.player.eye_height(),
            (at.z - f64::from(self.origin[1])) as f32,
        ];
    }

    /// The C-stick turns the view, in radians a second (so not by the frame).
    fn look(&mut self, held: KeyPad, dt: f32) {
        if held.contains(KeyPad::CSTICK_RIGHT) {
            self.yaw -= 2.4 * dt;
        }
        if held.contains(KeyPad::CSTICK_LEFT) {
            self.yaw += 2.4 * dt;
        }
        if held.contains(KeyPad::CSTICK_UP) {
            self.pitch = (self.pitch + 1.8 * dt).min(1.5);
        }
        if held.contains(KeyPad::CSTICK_DOWN) {
            self.pitch = (self.pitch - 1.8 * dt).max(-1.5);
        }
    }

    /// One game tick of movement: the D-pad on the level (the circle pad is left out: the user's
    /// D-pad drives it too), A and B up and down, R quickens. Blocks a tick, 20 ticks a second.
    fn tick(&mut self, held: KeyPad, controls: &controls::Controls) {
        // Flying is faster than walking, and faster still with the sprint button if there is one.
        let speed = if held.intersects(controls.sprint) {
            2.4
        } else {
            1.0
        };
        let forward = [-self.yaw.sin(), -self.yaw.cos()];
        let right = [self.yaw.cos(), -self.yaw.sin()];
        let mut by = |along: [f32; 2], sign: f32| {
            self.pos[0] += along[0] * speed * sign;
            self.pos[2] += along[1] * speed * sign;
        };
        if held.contains(KeyPad::DPAD_UP) {
            by(forward, 1.0);
        }
        if held.contains(KeyPad::DPAD_DOWN) {
            by(forward, -1.0);
        }
        if held.contains(KeyPad::DPAD_RIGHT) {
            by(right, 1.0);
        }
        if held.contains(KeyPad::DPAD_LEFT) {
            by(right, -1.0);
        }
        if held.contains(KeyPad::A) {
            self.pos[1] += speed;
        }
        if held.contains(KeyPad::B) {
            self.pos[1] -= speed;
        }
    }
}

/// How far off the screen plane is, in blocks, for the world, the sky and the hand alike: the
/// world lies behind the screen from a block away, as through a window, and the hand, nearer, just
/// in front of it, so the two always agree (DESIGN.md §13, 2026-12-02).
const SCREEN_PLANE: f32 = 1.0;

/// The eye separation the 3D slider asks for: 0 at the bottom, 1/16 block at the top (the far
/// field as deep as the earlier 0.5 blocks with the screen plane 8 blocks off).
fn world_spread() -> f32 {
    ctru::os::current_3d_slider_state() * 0.0625
}

/// The bottom screen's pixels, y down, for the HUD.
fn hud_projection() -> Matrix4 {
    Projection::orthographic(
        0.0..hud::WIDTH,
        hud::HEIGHT..0.0,
        ClipPlanes {
            near: -1.0,
            far: 1.0,
        },
    )
    .into()
}

fn world_eyes(fov_degrees: f32) -> (Matrix4, Matrix4) {
    // The slider sets how far apart the eyes are, 0 to 0.5 blocks.
    let spread = world_spread();
    let (left, right) = StereoDisplacement::new(spread, SCREEN_PLANE);
    Projection::perspective(
        fov_degrees.to_radians(),
        AspectRatio::TopScreen,
        ClipPlanes {
            near: 0.1,
            far: 200.0,
        },
    )
    .stereo_matrices(left, right)
}

/// The eyes for the sky: as the world's, but reaching far enough for the disc (512 blocks).
fn sky_eyes(fov_degrees: f32) -> (Matrix4, Matrix4) {
    let spread = world_spread();
    let (left, right) = StereoDisplacement::new(spread, SCREEN_PLANE);
    Projection::perspective(
        fov_degrees.to_radians(),
        AspectRatio::TopScreen,
        ClipPlanes {
            near: 0.1,
            far: 700.0,
        },
    )
    .stereo_matrices(left, right)
}

fn eyes() -> (Matrix4, Matrix4) {
    let spread = ctru::os::current_3d_slider_state() / 2.0;
    let (left, right) = StereoDisplacement::new(spread, 2.0);
    Projection::perspective(
        60.0_f32.to_radians(),
        AspectRatio::TopScreen,
        ClipPlanes {
            near: 0.05,
            far: 100.0,
        },
    )
    .stereo_matrices(left, right)
}
