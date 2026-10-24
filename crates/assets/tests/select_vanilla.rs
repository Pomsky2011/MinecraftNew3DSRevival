//! Our model selection against the game's own (DESIGN.md §3.7, §11.2): for every vanilla block's
//! every state, the variant key or multipart parts it takes, and at a few positions the weighted
//! choices it draws. Vectors written by `mod/`'s `./gradlew modelSelectVectors` from the player's
//! client jar into the gitignored `assets/`. Without them there's nothing to compare, and the test
//! says so.

use std::fs::{self, File};
use std::io::Read;

use n3dsr_assets::model::BlockState;
use n3dsr_assets::modeldata::{BlockStateData, Choice};
use n3dsr_core::random::{JavaRandom, position_seed};

const VECTORS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/1.21.11/vectors/model_select.txt"
);

/// The harness's positions, in its order.
const POSITIONS: [[i32; 3]; 4] = [
    [0, 0, 0],
    [1, 64, -3],
    [123456, -60, -987654],
    [-30000000, 320, 29999999],
];

/// The blockstate file as `BlockStateData`, each "model" naming its place instead: the variant's
/// or part's index in the high 16 bits, the choice's in the low.
fn indexed(file: &BlockState) -> BlockStateData {
    let choices = |list: &[n3dsr_assets::model::Weighted], at: usize| -> Vec<Choice> {
        list.iter()
            .enumerate()
            .map(|(i, w)| Choice {
                model: (at as u32) << 16 | i as u32,
                weight: w.weight,
            })
            .collect()
    };
    BlockStateData {
        id: String::new(),
        variants: file
            .variants
            .iter()
            .enumerate()
            .map(|(i, (key, list))| (key.clone(), choices(list, i)))
            .collect(),
        multipart: file
            .multipart
            .iter()
            .enumerate()
            .map(|(i, part)| (part.when.clone(), choices(&part.apply, i)))
            .collect(),
    }
}

#[test]
fn matches_the_game_s_selection() {
    let Ok(text) = fs::read_to_string(VECTORS) else {
        eprintln!("no vectors at {VECTORS}: run `./gradlew modelSelectVectors` in mod/ to compare");
        return;
    };
    let mut lines = text.lines();
    let jar = lines.next().unwrap().strip_prefix("jar ").unwrap();
    let mut zip = zip::ZipArchive::new(File::open(jar).unwrap()).unwrap();

    let mut current: Option<(String, BlockStateData)> = None;
    let (mut states, mut failures) = (0, Vec::new());
    for line in lines {
        let mut fields = line.split(' ');
        let id = fields.next().unwrap();
        let properties = fields.next().unwrap();
        let expected: Vec<&str> = fields.collect();
        if current.as_ref().is_none_or(|(c, _)| c != id) {
            let (namespace, path) = id.split_once(':').unwrap();
            let mut json = Vec::new();
            zip.by_name(&format!("assets/{namespace}/blockstates/{path}.json"))
                .unwrap()
                .read_to_end(&mut json)
                .unwrap();
            current = Some((id.to_owned(), indexed(&BlockState::parse(&json).unwrap())));
        }
        let data = &current.as_ref().unwrap().1;

        let pairs: Vec<(&str, &str)> = if properties == "-" {
            Vec::new()
        } else {
            properties
                .split(',')
                .map(|p| p.split_once('=').unwrap())
                .collect()
        };
        let value = |name: &str| pairs.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);

        states += 1;
        for (position, want) in POSITIONS.iter().zip(&expected) {
            let mut random = JavaRandom::new(0);
            random.set_seed(position_seed(position[0], position[1], position[2]));
            let models = data.models(&value, &mut random);
            let got = if data
                .variants
                .iter()
                .any(|(key, _)| n3dsr_assets::modeldata::variant_matches(key, &value))
            {
                let m = models[0];
                format!("v={}:{}", data.variants[(m >> 16) as usize].0, m & 0xFFFF)
            } else {
                let parts: Vec<String> = models
                    .iter()
                    .map(|m| format!("{}:{}", m >> 16, m & 0xFFFF))
                    .collect();
                format!("m={}", parts.join(","))
            };
            if got != *want {
                failures.push(format!(
                    "{id} {properties} at {position:?}: game {want}, ours {got}"
                ));
            }
        }
    }
    assert!(states > 0, "no states in the vectors");
    assert!(
        failures.is_empty(),
        "{} of {states} states' selections differ, e.g.:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
    eprintln!("{states} states select as the game does");
}
