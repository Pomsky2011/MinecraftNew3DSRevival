//! The stylus on the inventory screen: a press, then moves, then the release. A press that doesn't
//! move is a tap (pick an item up, put it down); dragging up and down over the item grid scrolls it;
//! dragging an item out of the grid, or from a slot, carries it to wherever it is let go.

use lcer_assets::creative::Creative;

use crate::hud::{self, Hit, InventoryState};

/// How far the stylus moves before a press is a drag, in pixels.
const SLOP: f32 = 6.0;

/// Where a carried item came from, to go back to if it is let go nowhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    /// A tab's grid: the item is a copy, and going back is going away.
    Tab,
    Hotbar(usize),
    Storage(usize),
}

/// A press of the stylus in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    start: (f32, f32),
    last: (f32, f32),
    start_scroll: usize,
    hit: Hit,
    moved: bool,
    carrying: Option<Origin>,
}

/// The player's slots and which hotbar slot is selected.
pub struct Slots<'a> {
    pub hotbar: &'a mut [Option<String>; 9],
    pub storage: &'a mut [Option<String>; 27],
    pub selected: &'a mut usize,
}

impl Slots<'_> {
    fn slot(&mut self, origin: Origin) -> Option<&mut Option<String>> {
        match origin {
            Origin::Tab => None,
            Origin::Hotbar(i) => self.hotbar.get_mut(i),
            Origin::Storage(i) => self.storage.get_mut(i),
        }
    }
}

fn is_inventory_tab(creative: &Creative, inv: &InventoryState) -> bool {
    creative.tabs[inv.tab].kind == "INVENTORY"
}

/// The stylus touches down at (`x`, `y`).
pub fn down(inv: &mut InventoryState, creative: &Creative, x: f32, y: f32) {
    inv.held_at = (x, y);
    inv.press = Some(Press {
        start: (x, y),
        last: (x, y),
        start_scroll: inv.scroll,
        hit: hud::inventory_hit(x, y, creative, inv),
        moved: false,
        carrying: None,
    });
}

/// The stylus, still down, is at (`x`, `y`).
pub fn moved(inv: &mut InventoryState, creative: &Creative, slots: &mut Slots, x: f32, y: f32) {
    let Some(mut press) = inv.press.take() else {
        return;
    };
    press.last = (x, y);
    let (dx, dy) = (x - press.start.0, y - press.start.1);
    if !press.moved && (dx.abs() > SLOP || dy.abs() > SLOP) {
        press.moved = true;
    }
    if press.moved {
        if press.carrying.is_some() {
            inv.held_at = (x, y);
        } else if inv.held.is_none() {
            // Out of the grid (up towards the hotbar), or off a slot: the item goes with the stylus.
            let leaving_grid = matches!(press.hit, Hit::Grid(_)) && y < hud::GRID_Y - 4.0;
            let off_slot = matches!(press.hit, Hit::Hotbar(_));
            if leaving_grid || off_slot {
                let origin = match press.hit {
                    Hit::Hotbar(i) => Some(Origin::Hotbar(i)),
                    Hit::Grid(i) if is_inventory_tab(creative, inv) => Some(Origin::Storage(i)),
                    Hit::Grid(_) => Some(Origin::Tab),
                    _ => None,
                };
                let item = match (origin, press.hit) {
                    (Some(Origin::Tab), Hit::Grid(i)) => {
                        let tab = &creative.tabs[inv.tab];
                        let at = press.start_scroll * hud::grid_columns(tab) + i;
                        hud::tab_items(creative, inv.tab)
                            .get(at)
                            .map(|s| s.to_string())
                    }
                    (Some(o), _) => slots.slot(o).and_then(Option::take),
                    _ => None,
                };
                if let (Some(origin), Some(item)) = (origin, item) {
                    inv.scroll = press.start_scroll;
                    inv.held = Some(item);
                    inv.held_at = (x, y);
                    press.carrying = Some(origin);
                }
            }
            // Up and down over an item tab's grid: scroll, a row a slot's height.
            if press.carrying.is_none()
                && matches!(press.hit, Hit::Grid(_))
                && !is_inventory_tab(creative, inv)
            {
                let rows = (-dy / hud::SLOT_PITCH).round() as isize;
                let max = hud::max_scroll(creative, inv.tab) as isize;
                inv.scroll = (press.start_scroll as isize + rows).clamp(0, max) as usize;
            }
        }
    }
    inv.press = Some(press);
}

/// The stylus lifts (where it last was).
pub fn up(inv: &mut InventoryState, creative: &Creative, slots: &mut Slots) {
    let Some(press) = inv.press.take() else {
        return;
    };
    let (x, y) = press.last;
    if let Some(origin) = press.carrying {
        let target = hud::inventory_hit(x, y, creative, inv);
        let into = match target {
            Hit::Hotbar(j) => {
                *slots.selected = j;
                Some(Origin::Hotbar(j))
            }
            Hit::Grid(j) if is_inventory_tab(creative, inv) => Some(Origin::Storage(j)),
            // Onto an item tab's grid: put back, gone.
            Hit::Grid(_) => {
                inv.held = None;
                return;
            }
            _ => None,
        };
        let carried = inv.held.take();
        match into.and_then(|o| slots.slot(o)) {
            Some(slot) => {
                // What was there goes where the carried item came from.
                let displaced = std::mem::replace(slot, carried);
                if let Some(back) = slots.slot(origin) {
                    *back = displaced;
                }
            }
            None => {
                if let Some(back) = slots.slot(origin) {
                    *back = carried;
                }
            }
        }
        return;
    }
    if !press.moved {
        tap(inv, creative, slots, press.hit);
    }
}

/// A tap: on a slot, the held item and the slot's swap; on an item tab's grid, take an item (or
/// put the held one back); on the arrows, scroll; on a tab, go to it.
fn tap(inv: &mut InventoryState, creative: &Creative, slots: &mut Slots, hit: Hit) {
    let max = hud::max_scroll(creative, inv.tab);
    match hit {
        Hit::Hotbar(i) => {
            *slots.selected = i;
            std::mem::swap(&mut inv.held, &mut slots.hotbar[i]);
        }
        Hit::Grid(i) if is_inventory_tab(creative, inv) => {
            if let Some(slot) = slots.storage.get_mut(i) {
                std::mem::swap(&mut inv.held, slot);
            }
        }
        Hit::Grid(i) => {
            if inv.held.is_some() {
                inv.held = None;
            } else {
                let tab = &creative.tabs[inv.tab];
                let at = inv.scroll * hud::grid_columns(tab) + i;
                inv.held = hud::tab_items(creative, inv.tab)
                    .get(at)
                    .map(|s| s.to_string());
            }
        }
        Hit::Up => inv.scroll = inv.scroll.saturating_sub(1),
        Hit::Down => inv.scroll = (inv.scroll + 1).min(max),
        Hit::Tab(t) => {
            inv.tab = t;
            inv.scroll = 0;
        }
        Hit::Nothing => {}
    }
}
