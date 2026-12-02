//! The walking controls (DESIGN.md §14 step 4): which button does what, from `controls.txt` in the
//! data folder over defaults that leave the circle pad alone (the user's is disconnected and their
//! D-pad drives it too). The file has a line per action, `jump = A`, `# comments` and blank lines
//! allowed; an action it doesn't name keeps its default, and a line it can't read is reported.
//!
//! Actions: forward, back, left, right, jump, sneak, sprint (held, or toggled; unset by default, a
//! double tap of forward sprints as in the game), break (held, repeating; R), place (L), previous and
//! next (ZL and ZR step the hotbar), fly (SELECT; toggles walking and flying), time (X: a tap steps the
//! time of day, a hold runs it fast; a debug dial). `none` leaves an action without a button.
//! Options, `on` or
//! `off`: toggle_sprint and toggle_sneak (a press flips the action and a second press ends it, as
//! the game's options of the same names), view_bobbing (the camera's sway while walking; on, as the
//! game has it), brightness (a number, 0 to 1, how far dim light is lifted; 0.5 as in the game), cloud_range (chunks the clouds reach, 1 to 32; 16), auto_jump (hop onto a block a step high without pressing jump; off, as in the game).
//! Buttons: A B X Y L R ZL ZR
//! START SELECT, DUP DDOWN DLEFT DRIGHT, CPADUP CPADDOWN CPADLEFT CPADRIGHT, and CSTICKUP CSTICKDOWN
//! CSTICKLEFT CSTICKRIGHT. Looking is the C-stick; Y (back to the viewer) and START (quit) keep their
//! jobs in the world. Outline: `dark` (the game's thin outline round the block's shape) or `white`
//! (the shape tinted white), as `outline = dark`.

use ctru::prelude::KeyPad;
use lcer_core::physics::Input;

use crate::data;

/// How the block aimed at is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outline {
    /// A thin dark outline round its shape, as the game has it.
    Dark,
    /// Its shape tinted white.
    White,
}

/// How a sign's text is typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignEditor {
    /// The sign screen on the bottom screen, with its own keyboard (stylus or buttons).
    Own,
    /// The 3DS's own keyboard.
    System,
}

/// The buttons that do each action.
#[derive(Clone, Copy, Debug)]
pub struct Controls {
    pub forward: KeyPad,
    pub back: KeyPad,
    pub left: KeyPad,
    pub right: KeyPad,
    pub jump: KeyPad,
    pub sneak: KeyPad,
    pub sprint: KeyPad,
    pub attack: KeyPad,
    pub place: KeyPad,
    pub hotbar_previous: KeyPad,
    pub hotbar_next: KeyPad,
    pub fly: KeyPad,
    pub time: KeyPad,
    /// How the block aimed at is marked.
    pub outline: Outline,
    pub toggle_sprint: bool,
    pub toggle_sneak: bool,
    pub view_bobbing: bool,
    pub auto_jump: bool,
    /// The game's Brightness option, 0 (moody) to 1 (bright): how far dim light is lifted.
    pub brightness: f32,
    /// How far the clouds reach, in chunks (the game's Cloud Distance option; its default is 128, far
    /// more than a 3DS can build).
    pub cloud_range: u32,
    pub sign_editor: SignEditor,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            forward: KeyPad::DPAD_UP,
            back: KeyPad::DPAD_DOWN,
            left: KeyPad::DPAD_LEFT,
            right: KeyPad::DPAD_RIGHT,
            jump: KeyPad::A,
            sneak: KeyPad::B,
            // Sprinting is a double tap of forward, as in the game.
            sprint: KeyPad::empty(),
            attack: KeyPad::R,
            place: KeyPad::L,
            hotbar_previous: KeyPad::ZL,
            hotbar_next: KeyPad::ZR,
            fly: KeyPad::SELECT,
            time: KeyPad::X,
            outline: Outline::Dark,
            toggle_sprint: false,
            toggle_sneak: false,
            view_bobbing: true,
            auto_jump: false,
            brightness: 0.5,
            cloud_range: 16,
            sign_editor: SignEditor::Own,
        }
    }
}

fn button(name: &str) -> Option<KeyPad> {
    Some(match name.to_ascii_uppercase().as_str() {
        "NONE" => KeyPad::empty(),
        "A" => KeyPad::A,
        "B" => KeyPad::B,
        "X" => KeyPad::X,
        "Y" => KeyPad::Y,
        "L" => KeyPad::L,
        "R" => KeyPad::R,
        "ZL" => KeyPad::ZL,
        "ZR" => KeyPad::ZR,
        "START" => KeyPad::START,
        "SELECT" => KeyPad::SELECT,
        "DUP" => KeyPad::DPAD_UP,
        "DDOWN" => KeyPad::DPAD_DOWN,
        "DLEFT" => KeyPad::DPAD_LEFT,
        "DRIGHT" => KeyPad::DPAD_RIGHT,
        "CPADUP" => KeyPad::CPAD_UP,
        "CPADDOWN" => KeyPad::CPAD_DOWN,
        "CPADLEFT" => KeyPad::CPAD_LEFT,
        "CPADRIGHT" => KeyPad::CPAD_RIGHT,
        "CSTICKUP" => KeyPad::CSTICK_UP,
        "CSTICKDOWN" => KeyPad::CSTICK_DOWN,
        "CSTICKLEFT" => KeyPad::CSTICK_LEFT,
        "CSTICKRIGHT" => KeyPad::CSTICK_RIGHT,
        _ => return None,
    })
}

impl Controls {
    /// The defaults with what `controls.txt` says over them, and a line for each thing in it that
    /// couldn't be used.
    pub fn load() -> (Self, Vec<String>) {
        let path = format!("{}controls.txt", data::root());
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            // No file is the usual case.
            Err(_) => (Self::default(), Vec::new()),
        }
    }

    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut controls = Self::default();
        let mut problems = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((action, name)) = line.split_once('=') else {
                problems.push(format!("controls.txt line {}: no '='", n + 1));
                continue;
            };
            let (action, name) = (action.trim().to_ascii_lowercase(), name.trim());
            if action == "outline" {
                match name.to_ascii_lowercase().as_str() {
                    "dark" => controls.outline = Outline::Dark,
                    "white" => controls.outline = Outline::White,
                    _ => problems.push(format!(
                        "controls.txt line {}: outline is dark or white",
                        n + 1
                    )),
                }
                continue;
            }
            if action == "sign_editor" {
                match name.to_ascii_lowercase().as_str() {
                    "own" => controls.sign_editor = SignEditor::Own,
                    "system" => controls.sign_editor = SignEditor::System,
                    _ => problems.push(format!(
                        "controls.txt line {}: sign_editor is own or system",
                        n + 1
                    )),
                }
                continue;
            }
            if action == "cloud_range" {
                match name.parse::<u32>() {
                    Ok(v) if (1..=32).contains(&v) => controls.cloud_range = v,
                    _ => problems.push(format!(
                        "controls.txt line {}: cloud_range is a number of chunks from 1 to 32",
                        n + 1
                    )),
                }
                continue;
            }
            if action == "brightness" {
                match name.parse::<f32>() {
                    Ok(v) if (0.0..=1.0).contains(&v) => controls.brightness = v,
                    _ => problems.push(format!(
                        "controls.txt line {}: brightness is a number from 0 to 1",
                        n + 1
                    )),
                }
                continue;
            }
            if let Some(option) = match action.as_str() {
                "toggle_sprint" => Some(&mut controls.toggle_sprint),
                "toggle_sneak" => Some(&mut controls.toggle_sneak),
                "view_bobbing" => Some(&mut controls.view_bobbing),
                "auto_jump" => Some(&mut controls.auto_jump),
                _ => None,
            } {
                match name.to_ascii_lowercase().as_str() {
                    "on" | "true" | "yes" | "1" => *option = true,
                    "off" | "false" | "no" | "0" => *option = false,
                    _ => problems.push(format!(
                        "controls.txt line {}: {action} is on or off",
                        n + 1
                    )),
                }
                continue;
            }
            let Some(key) = button(name) else {
                problems.push(format!("controls.txt line {}: no button {name}", n + 1));
                continue;
            };
            match action.as_str() {
                "forward" => controls.forward = key,
                "back" => controls.back = key,
                "left" => controls.left = key,
                "right" => controls.right = key,
                "jump" => controls.jump = key,
                "sneak" => controls.sneak = key,
                "sprint" => controls.sprint = key,
                "break" | "attack" => controls.attack = key,
                "place" => controls.place = key,
                "previous" => controls.hotbar_previous = key,
                "next" => controls.hotbar_next = key,
                "fly" => controls.fly = key,
                "time" => controls.time = key,
                _ => problems.push(format!("controls.txt line {}: no action {action}", n + 1)),
            }
        }
        (controls, problems)
    }

    /// The keys the player is pressing, from the buttons held.
    pub fn input(&self, held: KeyPad) -> Input {
        Input {
            forward: held.intersects(self.forward),
            backward: held.intersects(self.back),
            left: held.intersects(self.left),
            right: held.intersects(self.right),
            jump: held.intersects(self.jump),
            shift: held.intersects(self.sneak),
            sprint: held.intersects(self.sprint),
        }
    }

    /// One line for the screen.
    pub fn describe(&self) -> String {
        let name = |k: KeyPad| {
            [
                (KeyPad::DPAD_UP, "Up"),
                (KeyPad::DPAD_DOWN, "Down"),
                (KeyPad::DPAD_LEFT, "Left"),
                (KeyPad::DPAD_RIGHT, "Right"),
                (KeyPad::A, "A"),
                (KeyPad::B, "B"),
                (KeyPad::X, "X"),
                (KeyPad::Y, "Y"),
                (KeyPad::L, "L"),
                (KeyPad::R, "R"),
                (KeyPad::ZL, "ZL"),
                (KeyPad::ZR, "ZR"),
                (KeyPad::START, "START"),
                (KeyPad::SELECT, "SELECT"),
            ]
            .iter()
            .find(|(pad, _)| *pad == k)
            .map_or("?", |(_, n)| *n)
        };
        let named = |k: KeyPad| {
            if k.is_empty() { "none" } else { name(k) }
        };
        format!(
            "move {}{}{}{}  jump {}  sneak {}  sprint {}  break {}  place {}  hotbar {}{}  fly {}  time {}",
            name(self.forward),
            name(self.back),
            name(self.left),
            name(self.right),
            name(self.jump),
            name(self.sneak),
            if self.sprint.is_empty() {
                "double-tap forward"
            } else {
                named(self.sprint)
            },
            named(self.attack),
            named(self.place),
            named(self.hotbar_previous),
            named(self.hotbar_next),
            named(self.fly),
            named(self.time)
        )
    }
}
