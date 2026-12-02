//! Which side of a sign a player faces, against the game's own `isFacingFrontText`:
//! `./gradlew signVectors` (in `mod/`) asks it for every state of each kind of sign, a player at
//! each point of a grid round the sign. The recordings, `blocks.bin` and `shapes.bin` are
//! Mojang-derived and gitignored; without them the test says so and passes.

use std::fs;

use lcer_core::block::BlockTable;
use lcer_core::shapes::ShapeTable;
use lcer_core::sign::faces_front;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/1.21.11");

#[test]
fn players_face_the_side_the_game_says() {
    let (Ok(blocks), Ok(shapes), Ok(text)) = (
        fs::read(format!("{ROOT}/romfs/blocks.bin")),
        fs::read(format!("{ROOT}/romfs/shapes.bin")),
        fs::read_to_string(format!("{ROOT}/vectors/sign_facing.txt")),
    ) else {
        eprintln!(
            "note: blocks.bin, shapes.bin or vectors/sign_facing.txt is absent (signVectors)"
        );
        return;
    };
    let table = BlockTable::from_bytes(&blocks).unwrap();
    let shapes = ShapeTable::from_bytes(&shapes).unwrap();
    let mut lines = text.lines();
    let at: Vec<i32> = lines.next().unwrap()[3..]
        .split(' ')
        .map(|v| v.parse().unwrap())
        .collect();
    let grid: Vec<i32> = lines.next().unwrap()[5..]
        .split(' ')
        .map(|v| v.parse().unwrap())
        .collect();
    let steps: Vec<i32> = (grid[0]..=grid[1]).step_by(grid[2] as usize).collect();
    let (mut asked, mut wrong) = (0, Vec::new());
    for line in lines {
        let (id, row) = line["state ".len()..].split_once(' ').unwrap();
        let state = table.from_java_id(id.parse().unwrap()).unwrap();
        let mut answers = row.chars();
        for &x in &steps {
            for &z in &steps {
                let theirs = answers.next().unwrap() == '1';
                let player = (
                    f64::from(at[0]) + f64::from(x) / 8.0,
                    f64::from(at[2]) + f64::from(z) / 8.0,
                );
                let ours = faces_front(&table, &shapes, state, (at[0], at[1], at[2]), player);
                asked += 1;
                if ours != theirs && wrong.len() < 10 {
                    wrong.push(format!(
                        "{} at {player:?}: ours {ours}, the game's {theirs}",
                        table.name(table.block_of(state))
                    ));
                }
            }
        }
    }
    eprintln!("{asked} facings; {} wrong", wrong.len());
    for w in &wrong {
        eprintln!("  {w}");
    }
    assert!(wrong.is_empty());
}
