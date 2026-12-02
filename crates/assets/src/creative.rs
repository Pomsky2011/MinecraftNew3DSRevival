//! The creative inventory as the game fills it (DESIGN.md §13, 2026-12-02): its tabs in the game's
//! two rows, each with its icon, its name and the items it lists in order, and every item's name.
//! `lcer-build` writes `creative.bin` from the game-data helper's dump of the tabs and items and the
//! language files of the pack stack (English for now).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    /// `minecraft:building_blocks`.
    pub id: String,
    /// The game's kind: `CATEGORY`, `HOTBAR`, `SEARCH` or `INVENTORY`.
    pub kind: String,
    /// The game's row (0 top, 1 bottom) and column in it.
    pub row: u8,
    pub column: u8,
    pub name: String,
    /// The item whose icon the tab shows.
    pub icon: String,
    /// What it lists, in order, by item id.
    pub items: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Creative {
    pub tabs: Vec<Tab>,
    /// Every item: id, name, and how many make a stack; sorted by id.
    pub items: Vec<(String, String, u8)>,
}

impl Creative {
    pub fn from_bytes(bytes: &[u8]) -> Result<Creative, postcard::Error> {
        postcard::from_bytes(bytes)
    }

    /// An item's name, or its id if it has none.
    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.items
            .binary_search_by(|(i, _, _)| i.as_str().cmp(id))
            .map_or(id, |at| self.items[at].1.as_str())
    }
}
