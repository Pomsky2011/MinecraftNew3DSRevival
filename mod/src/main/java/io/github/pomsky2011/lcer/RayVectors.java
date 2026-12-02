package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Random;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ClipContext;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.phys.shapes.CollisionContext;

/**
 * Parity vectors for lcer-core's ray cast (DESIGN.md §13, 2026-12-02): the game's own {@code
 * Level.clip} (outline shapes, no fluids) on thousands of rays through {@link RayLevel}, a made-up
 * mix of block states of varied shapes. First the states the level picks from ({@code states <java
 * ids>}), then {@code ray <from x y z> <to x y z>} (hex bits of the doubles) each followed by {@code
 * miss} or {@code hit <x> <y> <z> <face> <location x y z bits> <inside>}. Development only;
 * Mojang-derived, so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew rayVectors
 */
public final class RayVectors {
	private RayVectors() {}

	/** The blocks whose shapes are worth aiming at: every state of each. */
	static final String[] BLOCKS = {
		"stone", "oak_stairs", "stone_stairs", "oak_slab", "stone_slab", "oak_fence", "oak_fence_gate", "cobblestone_wall",
		"glass_pane", "iron_bars", "oak_trapdoor", "oak_door", "oak_button", "lever", "stone_pressure_plate", "oak_sign",
		"oak_wall_sign", "torch", "wall_torch", "lantern", "ladder", "vine", "white_carpet", "snow", "poppy", "dandelion",
		"short_grass", "tall_grass", "fern", "bamboo", "bamboo_sapling", "pointed_dripstone", "cauldron", "water_cauldron",
		"composter", "hopper", "chest", "ender_chest", "white_bed", "anvil", "lectern", "enchanting_table", "brewing_stand",
		"flower_pot", "cake", "end_rod", "candle", "sea_pickle", "cocoa", "sweet_berry_bush", "wheat", "dragon_egg",
		"lightning_rod", "iron_chain", "grindstone", "bell", "stonecutter", "campfire", "skeleton_skull", "mangrove_propagule",
		"azalea", "big_dripleaf", "small_dripleaf", "scaffolding", "tripwire_hook", "repeater", "comparator", "rail",
		"farmland", "dirt_path", "soul_sand", "mud", "powder_snow", "twisting_vines", "weeping_vines", "kelp", "cactus",
	};

	static String bits(double d) {
		return Long.toHexString(Double.doubleToRawLongBits(d));
	}

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		RegistryAccess registries = EntityRenders.registries();
		List<BlockState> states = new ArrayList<>();
		for (String name : BLOCKS) {
			Block block = BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name));
			if (block == net.minecraft.world.level.block.Blocks.AIR) {
				throw new IllegalStateException("no block " + name);
			}
			states.addAll(block.getStateDefinition().getPossibleStates());
		}
		states.sort(Comparator.comparingInt(Block.BLOCK_STATE_REGISTRY::getId));
		RayLevel level = new RayLevel(registries, registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD), states);
		Random random = new Random(12345);
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			StringBuilder ids = new StringBuilder("states");
			for (BlockState state : states) {
				ids.append(' ').append(Block.BLOCK_STATE_REGISTRY.getId(state));
			}
			w.println(ids);
			int hits = 0;
			for (int i = 0; i < 6000; i++) {
				// From inside the built area, along any direction, a short way (reach is about 5 blocks).
				double x = random.nextDouble() * 24 - 12;
				double y = random.nextDouble() * 10 + 1;
				double z = random.nextDouble() * 24 - 12;
				double yaw = random.nextDouble() * Math.PI * 2;
				double pitch = Math.asin(random.nextDouble() * 2 - 1);
				double length = random.nextDouble() * 6 + 0.2;
				Vec3 from = new Vec3(x, y, z);
				Vec3 to = from.add(Math.cos(pitch) * Math.cos(yaw) * length, Math.sin(pitch) * length, Math.cos(pitch) * Math.sin(yaw) * length);
				// Every so often, aligned to an axis from a block's face, where rounding matters.
				if (i % 7 == 0) {
					from = new Vec3(Math.floor(x) + 0.5, Math.floor(y) + (i % 2 == 0 ? 0.0 : 0.5), Math.floor(z) + 0.5);
					to = from.add(i % 3 == 0 ? length : 0, i % 3 == 1 ? length : 0, i % 3 == 2 ? -length : 0);
				}
				w.println("ray " + bits(from.x) + " " + bits(from.y) + " " + bits(from.z) + " " + bits(to.x) + " " + bits(to.y) + " " + bits(to.z));
				BlockHitResult hit = level.clip(new ClipContext(from, to, ClipContext.Block.OUTLINE, ClipContext.Fluid.NONE, CollisionContext.empty()));
				if (hit.getType() == net.minecraft.world.phys.HitResult.Type.MISS) {
					w.println("miss");
				} else {
					hits++;
					w.println("hit " + hit.getBlockPos().getX() + " " + hit.getBlockPos().getY() + " " + hit.getBlockPos().getZ() + " "
						+ hit.getDirection().getName() + " " + bits(hit.getLocation().x) + " " + bits(hit.getLocation().y) + " " + bits(hit.getLocation().z)
						+ " " + (hit.isInside() ? 1 : 0));
				}
			}
			System.out.println("lcer: " + hits + " of 6000 rays hit");
		}
	}
}
