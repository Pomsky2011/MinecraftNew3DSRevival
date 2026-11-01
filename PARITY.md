# Parity list

Where this game's behaviour knowingly differs from Java Edition's, or matches a Java bug on purpose
(`DESIGN.md` §1.2). A Java bug not listed here is fixed. Each entry: the behaviour, Mojang's bug
number where there is one, the build bases it applies to (a bug may exist only in some releases,
`DESIGN.md` §1.1.1), and whether it is **kept** or **fixed**.

Releases are written as ranges: `1.13–` (1.13 onward), `1.13–1.17.1`, `1.20.5`. A range ends where
Mojang fixed or introduced the bug; the build base decides whether an entry applies.

## Kept

| Behaviour | Java bug | Releases | Why |
| --- | --- | --- | --- |
| Breaking bedrock (headless pistons, TNT and piston methods) | | 1.13– (to confirm) | Players build on it; Mojang treats it as a feature |
| TNT duplication | | 1.13– (to confirm) | Technical farms depend on it |
| Quasi-connectivity (pistons, droppers and dispensers powered as if one block higher) | MC-108 | 1.13– | Redstone designs depend on it; Mojang kept it |

## Fixed

| Behaviour | Java bug | Releases | How |
| --- | --- | --- | --- |
| A sneezing panda's head never lifts back up after dipping (the lift's step, `(sneezeTime - 15) / 5`, is integer division, so 0 through ticks 15–19) | none found | 1.14– (to confirm) | Divided as a float: the head rises a fifth a tick (`n3dsr-pose`, `quadruped.rs`); `pose_vanilla.rs` skips the head's pitch in just those samples |

## Limits of the hardware

| Behaviour | Java | Releases | Why |
| --- | --- | --- | --- |
| Two streamed sounds at once (music, discs); a third is dropped | 8 | 1.13– | Each is a Vorbis decode on an 804 MHz core; to revisit once measured on hardware |
| Audio above about 16 kHz is lost | Device's rate | 1.13– | The DSP mixes at 32.7 kHz, so effects are stored at that rate |
| A file that any event streams is always streamed | Per entry | 1.13– | Each file is stored one way only |
