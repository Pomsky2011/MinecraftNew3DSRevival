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
| A sneezing panda's head never lifts back up after dipping (the lift's step, `(sneezeTime - 15) / 5`, is integer division, so 0 through ticks 15–19) | none found | 1.14– (to confirm) | Divided as a float: the head rises a fifth a tick (`lcer-pose`, `quadruped.rs`); `pose_vanilla.rs` skips the head's pitch in just those samples |

## Limits of the hardware

| Behaviour | Java | Releases | Why |
| --- | --- | --- | --- |
| Three streamed sounds at once (music, the underwater loop, a biome's loop, discs); a fourth is dropped | 8 | 1.13– | Each is a Vorbis decode on an 804 MHz core; to revisit once measured on hardware |
| Audio above about 16 kHz is lost | Device's rate | 1.13– | The DSP mixes at 32.7 kHz, so effects are stored at that rate |
| A file that any event streams is always streamed | Per entry | 1.13– | Each file is stored one way only |
| The world is 8192 by 8192 blocks in every dimension with a hard edge (the Nether and the End as wide as the Overworld) | Unbounded in x and z (30 million out) | 1.13– | Storage and generation on the SD card and the 3DS; the world-generation milestone (`DESIGN.md` §13, 2026-12-02) | 
| World generation: an LCE-style generator that does not give Java's blocks from a seed | Per seed, exact | 1.13– | The looser milestone; a world type, the data-driven generator being the other |
| Fog fades by depth in front of the camera, not by straight-line distance (the haze, water and lava) and distance across the ground (the render distance) | Both distances | 1.13– | The vertex shader works fog out from each vertex's depth in front of the eye (the PICA200's own fog unit was crude and glitched); the game's two fades are blended as the larger of the two (`lcer-core::fog`), interpolated across each face, so the edge of the screen is a little foggier than the game's |
| The fog's render distance is the loaded chunks' radius plus one, in chunks | The render distance option | 1.13– | Only a 3 by 3 or so chunk area is loaded for now, so the fog ends a chunk past it to hide its edge; goes when the world streams chunks |
| The sky's own fade to the fog colour (the disc and the dark disc under the horizon) reaches the sky fog attribute's 512 blocks, not the render distance | The render distance, if less | 1.13– | Only a few chunks are loaded, so the game's rule would turn the whole dome fog-coloured within about 32 blocks; goes when the world streams chunks |
| Under the camera is a mirror of the sky disc (the sky carried on below the horizon), always drawn, not the game's black dark disc that shows only below y = 63 | The dark disc | 1.13– | The world ends at the loaded chunks, so the lower half would be plain fog colour past them; goes when the world streams chunks |
| The clouds reach `cloud_range` chunks (16 by default), fade by distance across the ground, not in three dimensions, and are drawn behind the terrain with the sky (no depth test against it), so terrain above the cloud layer never sits inside one | 128 chunks | 1.13– | Building and drawing a 128-chunk layer is far beyond the 3DS; the game's `cloudRange` default would be about 90 thousand cells |
| At most 2048 particles at once (the oldest go first) | 16384 a kind | 1.13– | Each is a quad rebuilt every frame; a block breaks into 64, so this is 32 broken blocks' worth at once |
