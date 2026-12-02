package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;

/**
 * How blocks settle against their neighbours (DESIGN.md §13, 2026-12-02): for each family, a level
 * of a made-up mix of that family's states and some others, and for every block in a region of it,
 * what the game's own {@code Block.updateFromNeighbourShapes} turns its state into. Output, one file
 * per family ({@code settle_<family>.txt} in the directory given): {@code salt <n> air <percent>},
 * {@code states <java ids>} (what the level picks from, as {@link RayLevel}'s arrangement), then
 * {@code cell <x> <y> <z> <before> <after>} (Java state ids) for each block that isn't air.
 * Development only; Mojang-derived, so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew settleVectors
 */
public final class SettleVectors {
	private SettleVectors() {}

	/** The families: a file name, the blocks whose every state is in the mix, and blocks that fill it out. */
	record Family(String name, String[] blocks, String[] others, int salt, int air) {}

	static final Family[] FAMILIES = {
		new Family("stairs",
			new String[] {"oak_stairs", "stone_stairs"},
			new String[] {"stone", "stone", "oak_slab"}, 1234, 25),
		new Family("fences",
			new String[] {"oak_fence", "nether_brick_fence", "oak_fence_gate"},
			new String[] {"stone", "oak_slab", "oak_leaves", "pumpkin", "glass", "oak_stairs", "oak_planks", "iron_bars", "cobblestone_wall", "hopper", "chest"}, 77, 35),
		new Family("walls",
			new String[] {"cobblestone_wall", "mossy_stone_brick_wall"},
			new String[] {"stone", "oak_slab", "oak_leaves", "pumpkin", "glass", "oak_fence", "oak_fence_gate", "glass_pane", "iron_bars", "oak_stairs", "torch", "lantern", "oak_pressure_plate", "oak_sign", "white_banner", "hopper", "stone_button", "chain", "end_rod", "oak_trapdoor", "lightning_rod", "snow", "scaffolding", "barrier", "light"}, 99, 45),
		new Family("support",
			new String[] {"torch", "wall_torch", "soul_torch", "redstone_torch", "redstone_wall_torch", "lantern", "oak_sign", "oak_wall_sign", "rail",
				"powered_rail", "white_carpet", "stone_pressure_plate", "lever", "stone_button", "oak_sapling", "dandelion", "short_grass", "dead_bush",
				"cactus", "sugar_cane", "wheat", "redstone_wire", "repeater", "comparator", "snow", "vine", "kelp", "seagrass", "lily_pad", "oak_hanging_sign",
				"ladder", "bamboo", "brown_mushroom", "tall_grass", "oak_door", "white_bed", "sweet_berry_bush", "oak_pressure_plate", "tripwire_hook", "end_rod"},
			new String[] {"stone", "glass", "dirt", "grass_block", "sand", "farmland", "oak_fence", "oak_slab", "oak_stairs", "water", "hopper", "oak_leaves", "chest",
				"soul_sand", "mud", "podzol", "oak_planks", "oak_log", "ice", "oak_trapdoor"}, 31337, 40),
		new Family("panes",
			new String[] {"glass_pane", "iron_bars", "copper_bars", "oak_fence_gate"},
			new String[] {"stone", "oak_slab", "oak_leaves", "pumpkin", "glass", "oak_fence", "oak_planks", "cobblestone_wall", "barrier", "red_shulker_box", "hopper"}, 4242, 35),
		new Family("chests",
			new String[] {"chest", "trapped_chest", "copper_chest", "exposed_copper_chest", "waxed_copper_chest", "waxed_oxidized_copper_chest"},
			new String[] {"stone", "stone", "ender_chest", "barrel"}, 1357, 30),
	};

	/** The inner region that is recorded, so what is beside every cell is inside the level. */
	static final int HALF = 10;

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		RegistryAccess registries = EntityRenders.registries();
		var dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
		for (Family family : FAMILIES) {
			List<BlockState> states = new ArrayList<>();
			for (String name : family.blocks()) {
				states.addAll(BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name)).getStateDefinition().getPossibleStates());
			}
			for (String name : family.others()) {
				states.add(BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name)).defaultBlockState());
			}
			states.sort(Comparator.comparingInt(Block.BLOCK_STATE_REGISTRY::getId));
			RayLevel level = new RayLevel(registries, dimension, states, family.salt(), family.air());
			try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Path.of(args[0], "settle_" + family.name() + ".txt")))) {
				w.println("salt " + family.salt() + " air " + family.air());
				StringBuilder ids = new StringBuilder("states");
				for (BlockState state : states) {
					ids.append(' ').append(Block.BLOCK_STATE_REGISTRY.getId(state));
				}
				w.println(ids);
				int cells = 0, changed = 0;
				for (int x = -HALF; x < HALF; x++) {
					for (int y = RayLevel.LOW + 1; y < RayLevel.HIGH - 1; y++) {
						for (int z = -HALF; z < HALF; z++) {
							BlockPos pos = new BlockPos(x, y, z);
							BlockState before = level.getBlockState(pos);
							if (before.isAir() || !java.util.Arrays.asList(family.blocks()).contains(BuiltInRegistries.BLOCK.getKey(before.getBlock()).getPath())) {
								continue;
							}
							BlockState after = Block.updateFromNeighbourShapes(before, level, pos);
							w.println("cell " + x + " " + y + " " + z + " " + Block.BLOCK_STATE_REGISTRY.getId(before) + " " + Block.BLOCK_STATE_REGISTRY.getId(after));
							cells++;
							if (before != after) {
								changed++;
							}
						}
					}
				}
				System.out.println("lcer: " + family.name() + ": " + cells + " cells, " + changed + " changed by their neighbours");
			}
		}
	}
}
