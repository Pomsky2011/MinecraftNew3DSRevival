//! The first-person hand (DESIGN.md §13, 2026-12-02): what the game's `ItemInHandRenderer` shows in
//! the corner of the view. The held item (in its model's first-person pose) or, with nothing held,
//! the player's right arm; a swing when the player breaks or places (six ticks), a dip as a new item
//! comes up, and a little lag behind the view as it turns. This keeps that state, ticked with the
//! game, and gives the transform from the item's or the arm's own space to the view's.

use std::f32::consts::PI;

/// A 4 by 4 transform, row-major, applied to column vectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [[f32; 4]; 4]);

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]);

    pub fn mul(&self, o: &Mat4) -> Mat4 {
        let mut out = [[0.0; 4]; 4];
        for (r, row) in out.iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell = (0..4).map(|k| self.0[r][k] * o.0[k][c]).sum();
            }
        }
        Mat4(out)
    }

    pub fn translate(x: f32, y: f32, z: f32) -> Mat4 {
        let mut m = Self::IDENTITY;
        m.0[0][3] = x;
        m.0[1][3] = y;
        m.0[2][3] = z;
        m
    }

    pub fn scale(x: f32, y: f32, z: f32) -> Mat4 {
        let mut m = Self::IDENTITY;
        m.0[0][0] = x;
        m.0[1][1] = y;
        m.0[2][2] = z;
        m
    }

    /// About x, y or z (0, 1, 2), by `degrees`.
    pub fn rotate(axis: usize, degrees: f32) -> Mat4 {
        let (s, c) = degrees.to_radians().sin_cos();
        let mut m = Self::IDENTITY;
        let (a, b) = match axis {
            0 => (1, 2),
            1 => (2, 0),
            _ => (0, 1),
        };
        m.0[a][a] = c;
        m.0[a][b] = -s;
        m.0[b][a] = s;
        m.0[b][b] = c;
        m
    }

    pub fn point(&self, p: [f32; 3]) -> [f32; 3] {
        [0, 1, 2]
            .map(|r| self.0[r][0] * p[0] + self.0[r][1] * p[1] + self.0[r][2] * p[2] + self.0[r][3])
    }

    /// A direction, unmoved and not normalised.
    pub fn direction(&self, d: [f32; 3]) -> [f32; 3] {
        [0, 1, 2].map(|r| self.0[r][0] * d[0] + self.0[r][1] * d[1] + self.0[r][2] * d[2])
    }
}

/// A chain of transforms, each applied inside the ones before (as a pose stack's).
struct Chain(Mat4);

impl Chain {
    fn then(&mut self, m: Mat4) -> &mut Self {
        self.0 = self.0.mul(&m);
        self
    }
}

/// How long a swing takes, in ticks (an item's swing animation's default).
const SWING_TICKS: i32 = 6;

/// The game's sine for these poses (`Mth.sin`, a table; close enough for drawing).
fn sin(x: f32) -> f32 {
    x.sin()
}

/// What the hand shows this frame: the item (none: the arm) and its transform into the view.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub item: Option<String>,
    pub transform: Mat4,
}

#[derive(Clone, Debug, Default)]
pub struct Hand {
    /// The item shown, which lags the one held while the hand dips to change it.
    shown: Option<String>,
    height: f32,
    old_height: f32,
    swinging: bool,
    swing_time: i32,
    attack: f32,
    old_attack: f32,
    /// The view's pitch and yaw the hand follows, half way each tick (`xBob`, `yBob`).
    bob: [f32; 2],
    old_bob: [f32; 2],
    /// Ticks since the held item changed (the attack strength ticker), for how far the hand rises.
    strength: i32,
    held_before: Option<String>,
}

impl Hand {
    pub fn new(held: Option<&str>, pitch: f32, yaw: f32) -> Hand {
        Hand {
            shown: held.map(str::to_string),
            height: 1.0,
            old_height: 1.0,
            bob: [pitch, yaw],
            old_bob: [pitch, yaw],
            strength: 100,
            held_before: held.map(str::to_string),
            ..Hand::default()
        }
    }

    /// The player swings the held item or the arm (breaking, placing).
    pub fn swing(&mut self) {
        if !self.swinging || self.swing_time >= SWING_TICKS / 2 || self.swing_time < 0 {
            self.swing_time = -1;
            self.swinging = true;
        }
    }

    /// One game tick: the swing goes on, the view's turn is followed half way, and the hand dips to
    /// change what it shows and rises again (`ItemInHandRenderer.tick`).
    pub fn tick(&mut self, held: Option<&str>, pitch: f32, yaw: f32) {
        // `LivingEntity.updateSwingTime`.
        self.old_attack = self.attack;
        if self.swinging {
            self.swing_time += 1;
            if self.swing_time >= SWING_TICKS {
                self.swing_time = 0;
                self.swinging = false;
            }
        } else {
            self.swing_time = 0;
        }
        self.attack = self.swing_time as f32 / SWING_TICKS as f32;

        // `LocalPlayer.aiStep`'s bob.
        self.old_bob = self.bob;
        self.bob[0] += (pitch - self.bob[0]) * 0.5;
        self.bob[1] += (yaw - self.bob[1]) * 0.5;

        // A change of item restarts the attack strength; it rises over five ticks (a hand's speed).
        if held != self.held_before.as_deref() {
            self.strength = 0;
            self.held_before = held.map(str::to_string);
        } else {
            self.strength += 1;
        }
        self.old_height = self.height;
        let swap = (self.strength as f32 / 5.0).clamp(0.0, 1.0);
        let target = if self.shown.as_deref() != held {
            0.0
        } else {
            swap * swap * swap
        };
        self.height += (target - self.height).clamp(-0.4, 0.4);
        if self.height < 0.1 {
            self.shown = held.map(str::to_string);
        }
    }

    /// The hand's pose between the last two ticks (`partial`), for a view of pitch and yaw
    /// (degrees, the game's): the transform from the shown item's model space (0 to 1, before its
    /// own first-person transform, which the caller adds) or the arm's to the view's.
    pub fn pose(&self, partial: f32, pitch: f32, yaw: f32) -> Shown {
        let lerp = |a: f32, b: f32| a + (b - a) * partial;
        let mut attack = self.attack - self.old_attack;
        if attack < 0.0 {
            attack += 1.0;
        }
        let swing = self.old_attack + attack * partial;
        let bob = [
            lerp(self.old_bob[0], self.bob[0]),
            lerp(self.old_bob[1], self.bob[1]),
        ];
        let equip = 1.0 - lerp(self.old_height, self.height);

        let mut chain = Chain(Mat4::IDENTITY);
        // The hand lags the view's turn a little.
        chain
            .then(Mat4::rotate(0, (pitch - bob[0]) * 0.1))
            .then(Mat4::rotate(1, (yaw - bob[1]) * 0.1));
        let root = swing.sqrt();
        match &self.shown {
            Some(_) => {
                // `applyItemArmTransform`, then the swing (`swingArm`).
                chain.then(Mat4::translate(0.56, -0.52 + equip * -0.6, -0.72));
                chain.then(Mat4::translate(
                    -0.4 * sin(root * PI),
                    0.2 * sin(root * PI * 2.0),
                    -0.2 * sin(swing * PI),
                ));
                let g = sin(swing * swing * PI);
                let h = sin(root * PI);
                chain
                    .then(Mat4::rotate(1, 45.0 + g * -20.0))
                    .then(Mat4::rotate(2, h * -20.0))
                    .then(Mat4::rotate(0, h * -80.0))
                    .then(Mat4::rotate(1, -45.0));
            }
            None => {
                // `renderPlayerArm`, the right arm.
                let k = -0.3 * sin(root * PI);
                let l = 0.4 * sin(root * PI * 2.0);
                let m = -0.4 * sin(swing * PI);
                chain.then(Mat4::translate(
                    k + 0.640_000_05,
                    l - 0.6 + equip * -0.6,
                    m - 0.719_999_97,
                ));
                chain.then(Mat4::rotate(1, 45.0));
                let n = sin(swing * swing * PI);
                let o = sin(root * PI);
                chain
                    .then(Mat4::rotate(1, o * 70.0))
                    .then(Mat4::rotate(2, n * -20.0))
                    .then(Mat4::translate(-1.0, 3.6, 3.5))
                    .then(Mat4::rotate(2, 120.0))
                    .then(Mat4::rotate(0, 200.0))
                    .then(Mat4::rotate(1, -135.0))
                    .then(Mat4::translate(5.6, 0.0, 0.0));
            }
        }
        Shown {
            item: self.shown.clone(),
            transform: chain.0,
        }
    }
}

/// An item model's display transform as a matrix (`ItemTransform.apply`): moved, rotated about x
/// then y then z, scaled; then the model's middle put at the origin.
pub fn display(translation: [f32; 3], rotation: [f32; 3], scale: [f32; 3]) -> Mat4 {
    Mat4::translate(translation[0], translation[1], translation[2])
        .mul(&Mat4::rotate(0, rotation[0]))
        .mul(&Mat4::rotate(1, rotation[1]))
        .mul(&Mat4::rotate(2, rotation[2]))
        .mul(&Mat4::scale(scale[0], scale[1], scale[2]))
        .mul(&Mat4::translate(-0.5, -0.5, -0.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4)
    }

    #[test]
    fn a_held_item_rests_in_the_lower_right() {
        let hand = Hand::new(Some("minecraft:stone"), 10.0, 30.0);
        let shown = hand.pose(0.0, 10.0, 30.0);
        // At rest: the item's origin at (0.56, -0.52, -0.72), turned 45 and back.
        assert!(close(shown.transform.point([0.0; 3]), [0.56, -0.52, -0.72]));
    }

    #[test]
    fn a_swing_lasts_six_ticks_and_moves_the_item() {
        let mut hand = Hand::new(Some("minecraft:stone"), 0.0, 0.0);
        hand.swing();
        let rest = hand.pose(0.0, 0.0, 0.0).transform.point([0.0; 3]);
        let mut moved = false;
        for _ in 0..6 {
            hand.tick(Some("minecraft:stone"), 0.0, 0.0);
            moved |= !close(hand.pose(1.0, 0.0, 0.0).transform.point([0.0; 3]), rest);
        }
        assert!(moved);
        hand.tick(Some("minecraft:stone"), 0.0, 0.0);
        assert!(close(
            hand.pose(1.0, 0.0, 0.0).transform.point([0.0; 3]),
            rest
        ));
    }

    #[test]
    fn a_new_item_dips_the_hand_and_comes_up() {
        let mut hand = Hand::new(Some("minecraft:stone"), 0.0, 0.0);
        let mut lowest = 0.0f32;
        for tick in 0..12 {
            hand.tick(Some("minecraft:torch"), 0.0, 0.0);
            let y = hand.pose(1.0, 0.0, 0.0).transform.point([0.0; 3])[1];
            lowest = lowest.min(y);
            if tick == 2 {
                assert_eq!(hand.shown.as_deref(), Some("minecraft:torch"));
            }
        }
        assert!(lowest < -0.9, "{lowest}");
        let y = hand.pose(1.0, 0.0, 0.0).transform.point([0.0; 3])[1];
        assert!((y + 0.52).abs() < 1e-3, "{y}");
    }
}
