//! The bottom screen's HUD (DESIGN.md §13, 2026-12-02): the New Nintendo 3DS Edition's layout,
//! drawn with the Java jar's own GUI sprites and font. Across the top the hotbar, the selected slot
//! outlined; under it a bar with the player's coordinates; then the map panel at the left and three
//! big buttons down the right (inventory, crafting, pause). A painter collects flat quads by texture,
//! made into buffers before the frame and drawn in it with the world's own program under an
//! orthographic projection, unlit and unfogged.

use std::collections::{BTreeMap, HashMap, VecDeque};

use citro3d::attrib;
use citro3d::buffer;
use citro3d::texture::{ColorFormat, Face, Mode, Texture, TextureParameters};
use ctru::linear::LinearAllocator;
use lcer_assets::creative::{Creative, Tab};
use lcer_assets::font::{Font, Shape};
use lcer_assets::icon::IconQuad;
use lcer_assets::modeldata::SpriteRef;

use crate::data::{self, Atlas};
use crate::viewer::Vertex;

/// The bottom screen, in pixels.
pub const WIDTH: f32 = 320.0;
pub const HEIGHT: f32 = 240.0;

/// The colours of the 3DS Edition's bottom screen, as 0xRRGGBB.
const BACKGROUND: u32 = 0x8B_8B8B;
const STRIP: u32 = 0x1C_1C1C;
const STRIP_EDGE: u32 = 0x16_1616;
const SLOT: u32 = 0x11_1111;
const SLOT_LINE: u32 = 0x4D_4D4D;
const SELECTED: u32 = 0x7E_E863;
const SELECTED_SHADE: u32 = 0x58_8334;
const BAND: u32 = 0x38_3838;
const PANEL: u32 = 0x16_1616;
const PANEL_EDGE: u32 = 0x21_2121;
const BUTTON_LIGHT: u32 = 0x6D_6D6D;
const BUTTON_DARK: u32 = 0x55_5555;
const WHITE: u32 = 0xFF_FFFF;
/// The sign screen's board: a planks brown, its edge, and the line being written.
const BOARD: u32 = 0xB8_945F;
const BOARD_EDGE: u32 = 0x5E_4426;
const BOARD_LINE: u32 = 0xCB_A971;

/// Where things are, in pixels: the hotbar's slots (left edge of the first, pitch, size), the band,
/// the map panel and the buttons.
pub const SLOT_X: f32 = 6.0;
pub const SLOT_PITCH: f32 = 34.25;
pub const SLOT_SIZE: f32 = 33.0;
pub const SLOT_Y: f32 = 3.0;
pub const BAND_Y: f32 = 52.0;
pub const BAND_H: f32 = 26.0;
pub const MAP: [f32; 4] = [30.0, 86.0, 148.0, 138.0];
pub const BUTTONS: [[f32; 4]; 3] = [
    [208.0, 82.0, 96.0, 44.0],
    [208.0, 134.0, 96.0, 44.0],
    [208.0, 186.0, 96.0, 44.0],
];

/// What a quad is textured with.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tex {
    /// Plain colour (a white texel).
    Flat,
    // The item icons and the inventory screens draw GUI sprites next.
    #[allow(dead_code)]
    Gui(usize),
    Font(usize),
    /// A page of the blocks or the items atlas (item icons).
    Blocks(usize),
    Items(usize),
}

pub struct Hud {
    gui: Atlas,
    #[allow(dead_code)]
    gui_index: HashMap<String, usize>,
    font: Font,
    /// The font's textures, by its index (none if one isn't on the card).
    font_pages: Vec<Option<(Texture, (u32, u32))>>,
    flat: Texture,
    ring: VecDeque<Vec<(Tex, buffer::Info)>>,
    creative: Creative,
}

/// One frame's quads, by texture.
pub struct Painter<'a> {
    hud: &'a Hud,
    quads: BTreeMap<TexKey, Vec<Vertex>>,
    layer: u8,
}

fn rgb(colour: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| ((colour >> s) & 0xFF) as f32 / 255.0)
}

impl Hud {
    pub fn new() -> Result<Hud, String> {
        let gui = data::load_atlas("gui")?;
        let gui_index = gui
            .sprites
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        let path = format!("{}font.bin", data::root());
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let font = Font::from_bytes(&bytes).map_err(|e| format!("font.bin: {e}"))?;
        // Only the sheets that are one texture (the tall ones come in strips, not drawn yet).
        let font_pages = font
            .textures
            .iter()
            .map(|id| {
                let (namespace, path) = id.split_once(':')?;
                data::load_texture(&format!("{namespace}:textures/{path}.png")).ok()
            })
            .collect();
        let mut flat = Texture::new(TextureParameters {
            width: 8,
            height: 8,
            max_level: 0,
            format: ColorFormat::Rgba8,
            mode: Mode::Tex2D,
            on_vram: false,
        })
        .map_err(|e| format!("flat texture: {e:?}"))?;
        flat.load_image_at_mipmap_level(&[0xFF; 8 * 8 * 4], Face::default(), 0)
            .map_err(|e| format!("flat texture: {e:?}"))?;
        data::flush_texture(&flat);
        let path = format!("{}creative.bin", data::root());
        let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
        let creative = Creative::from_bytes(&bytes).map_err(|e| format!("creative.bin: {e}"))?;
        Ok(Hud {
            creative,
            gui,
            gui_index,
            font,
            font_pages,
            flat,
            ring: VecDeque::new(),
        })
    }

    /// The creative tabs and item names.
    pub fn font(&self) -> &Font {
        &self.font
    }

    pub fn creative(&self) -> &Creative {
        &self.creative
    }

    pub fn painter(&self) -> Painter<'_> {
        Painter {
            hud: self,
            quads: BTreeMap::new(),
            layer: 0,
        }
    }

    /// Makes this frame's buffers; not within a frame.
    pub fn prepare(&mut self, painter: BTreeMap<TexKey, Vec<Vertex>>, attributes: &attrib::Info) {
        let mut frame = Vec::new();
        for (TexKey(_, tex), vertices) in painter {
            if vertices.is_empty() {
                continue;
            }
            let mut linear = Vec::with_capacity_in(vertices.len(), LinearAllocator);
            linear.extend_from_slice(&vertices);
            let mut info = buffer::Info::new();
            if info
                .add(
                    buffer::Buffer::new_in_linear(linear),
                    attributes.permutation(),
                )
                .is_ok()
            {
                frame.push((tex, info));
            }
        }
        self.ring.push_back(frame);
        while self.ring.len() > 3 {
            self.ring.pop_front();
        }
    }

    /// This frame's draws: each texture and its buffer.
    pub fn draws<'a>(
        &'a self,
        blocks: &'a Atlas,
        items: &'a Atlas,
    ) -> impl Iterator<Item = (&'a Texture, &'a buffer::Info)> {
        self.ring
            .back()
            .into_iter()
            .flatten()
            .filter_map(move |(tex, info)| {
                let texture = match tex {
                    Tex::Flat => &self.flat,
                    Tex::Gui(page) => self.gui.pages.get(*page)?,
                    Tex::Font(i) => &self.font_pages.get(*i)?.as_ref()?.0,
                    Tex::Blocks(page) => blocks.pages.get(*page)?,
                    Tex::Items(page) => items.pages.get(*page)?,
                };
                Some((texture, info))
            })
    }
}

/// A painter's layer and texture, opaque to the caller: layers draw in order, so what is painted
/// in a later one lies over what came before.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TexKey(u8, Tex);

impl<'a> Painter<'a> {
    pub fn finish(self) -> BTreeMap<TexKey, Vec<Vertex>> {
        self.quads
    }

    /// What is painted from now on lies over what was painted before.
    pub fn next_layer(&mut self) {
        self.layer += 1;
    }

    /// An item's icon (`icon`, already in screen pixels about its middle) centred at `at` (on a
    /// whole pixel, so each texel covers whole pixels): its quads back to front, those facing away
    /// left out, each tint index coloured as `tints` says (white past its end).
    pub fn icon(
        &mut self,
        quads: &[IconQuad],
        tints: &[[f32; 3]],
        at: (f32, f32),
        blocks: &Atlas,
        items: &Atlas,
    ) {
        let (x, y) = (at.0.round(), at.1.round());
        let mut order: Vec<&IconQuad> = quads.iter().collect();
        let depth = |q: &IconQuad| q.positions.iter().map(|p| p[2]).sum::<f32>();
        order.sort_by(|a, b| depth(a).total_cmp(&depth(b)));
        for q in order {
            // Facing away: the corners turn the other way round on the screen.
            let [a, b, c] = [q.positions[0], q.positions[1], q.positions[2]];
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            if cross > 0.0 {
                continue;
            }
            let (atlas, sprite, is_block) = match q.sprite {
                SpriteRef::Blocks(i) => (blocks, usize::from(i), true),
                SpriteRef::Items(i) => (items, usize::from(i), false),
                SpriteRef::Missing => (blocks, 0, true),
            };
            let Some(s) = atlas.sprites.get(sprite) else {
                continue;
            };
            let tex = if is_block {
                Tex::Blocks(s.page)
            } else {
                Tex::Items(s.page)
            };
            let (pw, ph) = atlas.sizes[s.page];
            let [sx, sy] = s.frames.first().map_or([0, 0], |f| f.1);
            let tint = usize::try_from(q.tint)
                .ok()
                .and_then(|i| tints.get(i).copied())
                .unwrap_or([1.0; 3]);
            let colour = tint.map(|c| c * q.shade);
            let corner = |i: usize| Vertex {
                position: [x + q.positions[i][0], y + q.positions[i][1], 0.0],
                uv: [
                    (sx as f32 + q.uvs[i][0] * s.width as f32) / pw as f32,
                    1.0 - (sy as f32 + q.uvs[i][1] * s.height as f32) / ph as f32,
                ],
                colour: [colour[0], colour[1], colour[2], 255.0],
            };
            let v = [0, 1, 2, 3].map(corner);
            self.quads
                .entry(TexKey(self.layer, tex))
                .or_default()
                .extend([v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
    }

    /// A quad from (`x`, `y`) to (`x1`, `y1`) with texture coordinates `uv` (u0, v0, u1, v1, already
    /// on the page, v up), two triangles.
    fn quad(
        &mut self,
        tex: Tex,
        [x0, y0, x1, y1]: [f32; 4],
        [u0, v0, u1, v1]: [f32; 4],
        colour: u32,
    ) {
        let [r, g, b] = rgb(colour);
        let v = |x: f32, y: f32, u: f32, w: f32| Vertex {
            position: [x, y, 0.0],
            uv: [u, w],
            colour: [r, g, b, 255.0],
        };
        let (a, b2, c, d) = (
            v(x0, y0, u0, v0),
            v(x1, y0, u1, v0),
            v(x1, y1, u1, v1),
            v(x0, y1, u0, v1),
        );
        self.quads
            .entry(TexKey(self.layer, tex))
            .or_default()
            .extend([a, b2, c, a, c, d]);
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: u32) {
        self.quad(
            Tex::Flat,
            [x, y, x + w, y + h],
            [0.0, 0.0, 1.0, 1.0],
            colour,
        );
    }

    /// A rectangle's outline, `t` thick, inside its edge.
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, t: f32, colour: u32) {
        self.rect(x, y, w, t, colour);
        self.rect(x, y + h - t, w, t, colour);
        self.rect(x, y + t, t, h - 2.0 * t, colour);
        self.rect(x + w - t, y + t, t, h - 2.0 * t, colour);
    }

    /// A GUI sprite stretched over the rectangle, tinted (white: as it is). False if there's no
    /// such sprite.
    #[allow(dead_code)]
    pub fn sprite(&mut self, id: &str, x: f32, y: f32, w: f32, h: f32, tint: u32) -> bool {
        let Some(&i) = self.hud.gui_index.get(id) else {
            return false;
        };
        let s = &self.hud.gui.sprites[i];
        let (pw, ph) = self.hud.gui.sizes[s.page];
        let [sx, sy] = s.frames.first().map_or([0, 0], |f| f.1);
        let u0 = sx as f32 / pw as f32;
        let u1 = (sx + s.width) as f32 / pw as f32;
        let v0 = 1.0 - sy as f32 / ph as f32;
        let v1 = 1.0 - (sy + s.height) as f32 / ph as f32;
        self.quad(
            Tex::Gui(s.page),
            [x, y, x + w, y + h],
            [u0, v0, u1, v1],
            tint,
        );
        true
    }

    /// Text in the game's font, its top left at (`x`, `y`), each font pixel `scale` screen pixels,
    /// with the game's shadow (a quarter as bright, a pixel down and right) if asked.
    pub fn text(&mut self, text: &str, x: f32, y: f32, scale: f32, colour: u32, shadow: bool) {
        if shadow {
            let dark = (colour & 0xFC_FCFC) >> 2;
            self.glyphs(text, x + scale, y + scale, scale, dark);
        }
        self.glyphs(text, x, y, scale, colour);
    }

    fn glyphs(&mut self, text: &str, x: f32, y: f32, scale: f32, colour: u32) {
        let font = &self.hud.font;
        let mut at = x;
        for c in text.chars() {
            match font.get(c) {
                Some(Shape::Gap(a)) => at += a * scale,
                Some(Shape::Picture(g)) => {
                    let page = usize::from(g.texture);
                    if let Some(Some((_, (pw, ph)))) = self.hud.font_pages.get(page) {
                        let (pw, ph) = (*pw as f32, *ph as f32);
                        let (w, h) = (
                            f32::from(g.width) * g.scale * scale,
                            f32::from(g.height) * g.scale * scale,
                        );
                        let top = y + (7.0 - f32::from(g.ascent)) * scale;
                        let (gx, gy) = (f32::from(g.x), f32::from(g.y));
                        let uv = [
                            gx / pw,
                            1.0 - gy / ph,
                            (gx + f32::from(g.width)) / pw,
                            1.0 - (gy + f32::from(g.height)) / ph,
                        ];
                        self.quad(Tex::Font(page), [at, top, at + w, top + h], uv, colour);
                    }
                    at += g.advance * scale;
                }
                None => {}
            }
        }
    }

    /// How wide `text` is at `scale`.
    pub fn text_width(&self, text: &str, scale: f32) -> f32 {
        self.hud.font.width(text) * scale
    }
}

/// What the HUD shows this frame; it is only drawn again when this changes.
#[derive(Clone, PartialEq)]
pub struct State {
    pub selected: usize,
    /// The hotbar's items and the rest of the inventory, by name.
    pub hotbar: [Option<String>; 9],
    pub storage: [Option<String>; 27],
    /// The player's block position.
    pub position: [i32; 3],
    /// The inventory screen, if open.
    pub inventory: Option<InventoryState>,
    /// The pause menu is up.
    pub paused: bool,
    /// A message for a moment.
    pub toast: Option<String>,
    /// A sign being edited, and the colour its text is shown in (0xRRGGBB).
    pub sign_edit: Option<(crate::signedit::SignEdit, u32)>,
}

/// The pause menu's buttons: back to the game, back to the viewer.
const PAUSE_BUTTONS: [([f32; 4], &str); 2] = [
    ([40.0, 80.0, 240.0, 40.0], "Back to Game"),
    ([40.0, 132.0, 240.0, 40.0], "Quit to Viewer"),
];

/// Which pause button (by index) is at (`x`, `y`).
pub fn pause_hit(x: f32, y: f32) -> Option<usize> {
    PAUSE_BUTTONS
        .iter()
        .position(|([bx, by, bw, bh], _)| x >= *bx && x < bx + bw && y >= *by && y < by + bh)
}

fn paint_pause(painter: &mut Painter) {
    painter.rect(0.0, 42.0, WIDTH, HEIGHT - 42.0, BAND);
    let title = "Game Menu";
    let w = painter.text_width(title, 2.0);
    painter.text(title, ((WIDTH - w) / 2.0).round(), 52.0, 2.0, WHITE, false);
    for (rect, label) in PAUSE_BUTTONS {
        button(painter, rect, false);
        let w = painter.text_width(label, 2.0);
        let [bx, by, bw, bh] = rect;
        painter.text(
            label,
            (bx + (bw - w) / 2.0).round(),
            by + (bh - 16.0) / 2.0,
            2.0,
            WHITE,
            true,
        );
    }
}

/// The creative inventory screen: the tab shown, how far down it is scrolled (rows), and the item
/// picked up, drawn where the stylus last was.
#[derive(Clone, Default, PartialEq)]
pub struct InventoryState {
    pub tab: usize,
    pub scroll: usize,
    pub held: Option<String>,
    pub held_at: (f32, f32),
    /// The stylus's press in progress.
    pub press: Option<crate::inventory::Press>,
}

/// The inventory screen's places, in pixels.
pub const TITLE_Y: f32 = 48.0;
pub const GRID_Y: f32 = 72.0;
pub const GRID_ROWS: usize = 3;
pub const SCROLL_X: f32 = 284.0;
pub const SCROLL_W: f32 = 30.0;
pub const TABS_Y: f32 = 176.0;
pub const TAB_H: f32 = 32.0;
pub const TAB_COLUMNS: usize = 7;

/// How many columns a tab's grid has: nine for the inventory, eight for the item tabs (the
/// scrollbar beside them).
pub fn grid_columns(tab: &Tab) -> usize {
    if tab.kind == "INVENTORY" { 9 } else { 8 }
}

/// What a tab lists: its items, or for the search tab (no query yet) every category tab's, once.
pub fn tab_items(creative: &Creative, tab: usize) -> Vec<&str> {
    let t = &creative.tabs[tab];
    if t.kind == "SEARCH" && t.items.is_empty() {
        let mut seen = std::collections::HashSet::new();
        return creative
            .tabs
            .iter()
            .filter(|t| t.kind == "CATEGORY")
            .flat_map(|t| t.items.iter())
            .filter(|i| seen.insert(i.as_str()))
            .map(String::as_str)
            .collect();
    }
    t.items.iter().map(String::as_str).collect()
}

/// How far a tab scrolls, in rows.
pub fn max_scroll(creative: &Creative, tab: usize) -> usize {
    let t = &creative.tabs[tab];
    if t.kind == "INVENTORY" {
        return 0;
    }
    let rows = tab_items(creative, tab).len().div_ceil(grid_columns(t));
    rows.saturating_sub(GRID_ROWS)
}

fn tab_rect(tab: &Tab) -> [f32; 4] {
    let w = WIDTH / TAB_COLUMNS as f32;
    [
        (w * f32::from(tab.column)).round() + 1.0,
        TABS_Y + TAB_H * f32::from(tab.row),
        w.floor() - 2.0,
        TAB_H - 1.0,
    ]
}

fn grid_slot(column: usize, row: usize) -> [f32; 2] {
    [slot_x(column), GRID_Y + (SLOT_PITCH * row as f32).round()]
}

/// What a tap on the inventory screen is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Hotbar(usize),
    /// A grid slot, counted from the top left of what is shown.
    Grid(usize),
    Up,
    Down,
    Tab(usize),
    Nothing,
}

pub fn inventory_hit(x: f32, y: f32, creative: &Creative, state: &InventoryState) -> Hit {
    let inside = |[rx, ry, rw, rh]: [f32; 4]| x >= rx && x < rx + rw && y >= ry && y < ry + rh;
    for i in 0..9 {
        if inside([slot_x(i), SLOT_Y, SLOT_SIZE, SLOT_SIZE]) {
            return Hit::Hotbar(i);
        }
    }
    for (i, tab) in creative.tabs.iter().enumerate() {
        if inside(tab_rect(tab)) {
            return Hit::Tab(i);
        }
    }
    let tab = &creative.tabs[state.tab];
    let columns = grid_columns(tab);
    for row in 0..GRID_ROWS {
        for column in 0..columns {
            let [gx, gy] = grid_slot(column, row);
            if inside([gx, gy, SLOT_SIZE, SLOT_SIZE]) {
                return Hit::Grid(row * columns + column);
            }
        }
    }
    if columns == 8 {
        if inside([SCROLL_X, GRID_Y, SCROLL_W, SLOT_SIZE]) {
            return Hit::Up;
        }
        let [_, last] = grid_slot(0, GRID_ROWS - 1);
        if inside([SCROLL_X, last, SCROLL_W, SLOT_SIZE]) {
            return Hit::Down;
        }
    }
    Hit::Nothing
}

/// The left edge of hotbar slot `i`.
pub fn slot_x(i: usize) -> f32 {
    (SLOT_X + SLOT_PITCH * i as f32).round()
}

/// What the HUD draws item icons from.
pub struct Icons<'a> {
    pub creative: &'a Creative,
    /// An item's icon at the slot size, by name (none: no model).
    /// The colour of each tint index comes with it.
    pub icon: &'a dyn Fn(&str) -> Option<(Vec<IconQuad>, Vec<[f32; 3]>)>,
    pub blocks: &'a Atlas,
    pub items: &'a Atlas,
}

/// A slot: its edge and its well.
fn slot(painter: &mut Painter, x: f32, y: f32) {
    painter.rect(
        x - 1.0,
        y - 1.0,
        SLOT_SIZE + 2.0,
        SLOT_SIZE + 2.0,
        SLOT_LINE,
    );
    painter.rect(x, y, SLOT_SIZE, SLOT_SIZE, SLOT);
}

/// A raised button (light on the top and left, dark on the bottom and right), or pressed in.
/// The sign screen: the side being edited on a board, the line being written marked, and the
/// keyboard, the key the buttons are on outlined.
fn paint_sign_edit(painter: &mut Painter, edit: &crate::signedit::SignEdit, colour: u32) {
    use crate::signedit::{SCALE, board, layout, line_top};
    let [bx, by, bw, bh] = board(edit.max_width, edit.line_height);
    painter.rect(bx - 2.0, by - 2.0, bw + 4.0, bh + 4.0, BOARD_EDGE);
    painter.rect(bx, by, bw, bh, BOARD);
    let top = line_top([bx, by, bw, bh], edit.line_height, edit.line);
    painter.rect(
        bx + 2.0,
        top - 1.0,
        bw - 4.0,
        edit.line_height * SCALE,
        BOARD_LINE,
    );
    for (i, line) in edit.lines().iter().enumerate() {
        let shown = if i == edit.line {
            format!("{line}_")
        } else {
            line.clone()
        };
        // Centred as on the sign: the caret hangs off the end.
        let w = painter.text_width(line, SCALE);
        let x = (bx + (bw - w) / 2.0).round();
        let y = line_top([bx, by, bw, bh], edit.line_height, i);
        painter.text(&shown, x, y, SCALE, colour, false);
    }
    let side = if edit.front { "Front" } else { "Back" };
    painter.text(side, 4.0, by + bh + 2.0, 1.0, WHITE, true);
    for (r, row) in layout().iter().enumerate() {
        for (c, (key, rect)) in row.iter().enumerate() {
            let on = matches!(key, crate::signedit::Key::Shift) && edit.shift;
            button(painter, *rect, on);
            let label = key.label(edit.shift);
            let [kx, ky, kw, kh] = *rect;
            let w = painter.text_width(&label, 1.0);
            painter.text(
                &label,
                (kx + (kw - w) / 2.0).round(),
                (ky + (kh - 8.0) / 2.0).round(),
                1.0,
                WHITE,
                true,
            );
            if (r, c) == edit.key {
                painter.frame(kx - 1.0, ky - 1.0, kw + 2.0, kh + 2.0, 2.0, SELECTED);
            }
        }
    }
}

fn button(painter: &mut Painter, [x, y, w, h]: [f32; 4], pressed: bool) {
    let (top, bottom) = if pressed {
        (BUTTON_DARK, BUTTON_LIGHT)
    } else {
        (BUTTON_LIGHT, BUTTON_DARK)
    };
    painter.rect(x, y, w, h, bottom);
    painter.rect(x, y, w - 2.0, h - 2.0, top);
    painter.rect(
        x + 2.0,
        y + 2.0,
        w - 4.0,
        h - 4.0,
        if pressed {
            STRIP_EDGE + 0x30_3030
        } else {
            BACKGROUND
        },
    );
}

/// An item's icon centred on (`x`, `y`) at `size` (32 in a slot), if it has a model.
fn item_icon(painter: &mut Painter, icons: &Icons, name: &str, x: f32, y: f32, size: f32) {
    if let Some((quads, tints)) = (icons.icon)(name) {
        let scale = size / 32.0;
        let quads: Vec<IconQuad> = quads
            .into_iter()
            .map(|mut q| {
                for p in &mut q.positions {
                    *p = p.map(|c| c * scale);
                }
                q
            })
            .collect();
        painter.icon(&quads, &tints, (x, y), icons.blocks, icons.items);
    }
}

/// Lays the 3DS Edition's bottom screen out: the hotbar, then the HUD or the inventory screen.
pub fn paint(painter: &mut Painter, state: &State, icons: &Icons) {
    painter.rect(0.0, 0.0, WIDTH, HEIGHT, BACKGROUND);
    if let Some((edit, colour)) = &state.sign_edit {
        paint_sign_edit(painter, edit, *colour);
        return;
    }
    // The hotbar strip.
    painter.rect(0.0, 0.0, WIDTH, 40.0, STRIP);
    painter.rect(0.0, 40.0, WIDTH, 2.0, STRIP_EDGE);
    for i in 0..9 {
        slot(painter, slot_x(i), SLOT_Y);
    }
    let x = slot_x(state.selected);
    let edge = [x - 1.0, SLOT_Y - 1.0, SLOT_SIZE + 2.0, SLOT_SIZE + 2.0];
    painter.frame(edge[0], edge[1], edge[2], edge[3], 2.0, SELECTED_SHADE);
    painter.frame(edge[0], edge[1], edge[2], edge[3], 1.0, SELECTED);
    match &state.inventory {
        _ if state.paused => {
            paint_pause(painter);
            painter.next_layer();
            paint_hotbar_items(painter, state, icons);
        }
        Some(inventory) => paint_inventory(painter, state, inventory, icons),
        None => paint_hud(painter, state, icons),
    }
    if let Some(toast) = &state.toast {
        painter.next_layer();
        let w = painter.text_width(toast, 1.0);
        let x = ((WIDTH - w) / 2.0).round();
        painter.rect(x - 4.0, HEIGHT - 16.0, w + 8.0, 13.0, STRIP);
        painter.text(toast, x, HEIGHT - 14.0, 1.0, WHITE, false);
    }
}

fn paint_hotbar_items(painter: &mut Painter, state: &State, icons: &Icons) {
    for (i, item) in state.hotbar.iter().enumerate() {
        if let Some(name) = item {
            let centre = slot_x(i) + SLOT_SIZE / 2.0;
            item_icon(painter, icons, name, centre, SLOT_Y + SLOT_SIZE / 2.0, 32.0);
        }
    }
}

fn paint_hud(painter: &mut Painter, state: &State, icons: &Icons) {
    // The coordinates.
    painter.rect(0.0, BAND_Y, WIDTH, BAND_H, BAND);
    let [px, py, pz] = state.position;
    let line = format!("X: {px}, Y: {py}, Z: {pz}");
    let scale = 2.0;
    let w = painter.text_width(&line, scale);
    painter.text(
        &line,
        ((WIDTH - w) / 2.0).round(),
        BAND_Y + 5.0,
        scale,
        WHITE,
        false,
    );

    // The map panel (empty until the map is drawn).
    let [mx, my, mw, mh] = MAP;
    painter.rect(mx, my, mw, mh, PANEL_EDGE);
    painter.rect(mx + 3.0, my + 3.0, mw - 6.0, mh - 6.0, PANEL);

    for rect in BUTTONS {
        button(painter, rect, false);
    }
    // The items in the hotbar, and the chest and crafting table on the buttons.
    painter.next_layer();
    paint_hotbar_items(painter, state, icons);
    for (rect, name) in BUTTONS
        .iter()
        .zip(["minecraft:chest", "minecraft:crafting_table"])
    {
        let [bx, by, bw, bh] = *rect;
        item_icon(painter, icons, name, bx + bw / 2.0, by + bh / 2.0, 32.0);
    }
    painter.next_layer();
    // The pause button's bars.
    let [bx, by, bw, bh] = BUTTONS[2];
    let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
    for dx in [-8.0, 3.0] {
        painter.rect(cx + dx - 1.0, cy - 11.0, 7.0, 22.0, PANEL);
        painter.rect(cx + dx, cy - 10.0, 5.0, 20.0, WHITE);
    }
}

fn paint_inventory(painter: &mut Painter, state: &State, inv: &InventoryState, icons: &Icons) {
    let creative = icons.creative;
    let tab = &creative.tabs[inv.tab];
    painter.rect(0.0, 42.0, WIDTH, TABS_Y - 44.0, BAND);
    painter.text(&tab.name, 8.0, TITLE_Y, 2.0, WHITE, false);
    let columns = grid_columns(tab);
    for row in 0..GRID_ROWS {
        for column in 0..columns {
            let [gx, gy] = grid_slot(column, row);
            slot(painter, gx, gy);
        }
    }
    let items = tab_items(creative, inv.tab);
    if columns == 8 {
        // The scrollbar: arrows at either end, the track between with where the view is.
        let [_, last] = grid_slot(0, GRID_ROWS - 1);
        button(painter, [SCROLL_X, GRID_Y, SCROLL_W, SLOT_SIZE], false);
        button(painter, [SCROLL_X, last, SCROLL_W, SLOT_SIZE], false);
        let track_y = GRID_Y + SLOT_SIZE + 2.0;
        let track_h = last - 2.0 - track_y;
        painter.rect(SCROLL_X, track_y, SCROLL_W, track_h, PANEL);
        let max = max_scroll(creative, inv.tab);
        if max > 0 {
            let thumb_y = track_y + (track_h - 8.0) * inv.scroll as f32 / max as f32;
            painter.rect(SCROLL_X + 2.0, thumb_y, SCROLL_W - 4.0, 8.0, BUTTON_LIGHT);
        }
        // Arrows as text, in the game's font.
        let cx = SCROLL_X + SCROLL_W / 2.0 - 3.0;
        painter.text("^", cx, GRID_Y + 9.0, 2.0, WHITE, false);
        painter.text("v", cx, last + 6.0, 2.0, WHITE, false);
    }
    for (i, t) in creative.tabs.iter().enumerate() {
        button(painter, tab_rect(t), i == inv.tab);
    }

    painter.next_layer();
    paint_hotbar_items(painter, state, icons);
    for row in 0..GRID_ROWS {
        for column in 0..columns {
            let index = row * columns + column;
            let name = if tab.kind == "INVENTORY" {
                state.storage.get(index).and_then(|s| s.as_deref())
            } else {
                items.get((inv.scroll + row) * columns + column).copied()
            };
            if let Some(name) = name {
                let [gx, gy] = grid_slot(column, row);
                item_icon(
                    painter,
                    icons,
                    name,
                    gx + SLOT_SIZE / 2.0,
                    gy + SLOT_SIZE / 2.0,
                    32.0,
                );
            }
        }
    }
    for t in &creative.tabs {
        let [tx, ty, tw, th] = tab_rect(t);
        item_icon(painter, icons, &t.icon, tx + tw / 2.0, ty + th / 2.0, 16.0);
    }

    // What is held, over everything, and its name.
    painter.next_layer();
    if let Some(name) = &inv.held {
        let (hx, hy) = inv.held_at;
        item_icon(painter, icons, name, hx, hy, 32.0);
        let label = creative.name(name);
        let w = painter.text_width(label, 1.0);
        painter.text(label, WIDTH - w - 6.0, TITLE_Y + 4.0, 1.0, WHITE, true);
    }
}
