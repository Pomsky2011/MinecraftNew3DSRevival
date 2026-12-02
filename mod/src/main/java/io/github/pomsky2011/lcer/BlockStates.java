package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.lang.reflect.Proxy;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.client.color.block.BlockColors;
import net.minecraft.client.renderer.BiomeColors;
import net.minecraft.client.renderer.ItemBlockRenderTypes;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.tags.BlockTags;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.BlockAndTintGetter;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.ColorResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * The blocks and their states, which the game has only as code (DESIGN.md §13, 2026-11-01): run by
 * lcer-build on a JVM, outside Fabric, against Fabric's intermediary copy of the game. Walks the
 * block registry in id order and writes, for each block, its properties and every state's Java
 * global id, property values and the attributes the world code asks without a position.
 *
 * Output, one record a line: {@code block <name> <states> <default id>}; {@code prop <name>
 * <value>...} for each property, values in the game's order; and {@code state <id> <value
 * index>... | <light> <occludes> <air> <fluid> <random tick> <replaceable> <light block> <shape occludes light> <full faces> <skips same> <solid> <render layer name>} for each state, indices
 * into that property's values, in the order of the block's own state list.
 *
 * After each state, one {@code phys <friction> <speed factor> <jump factor> <offset> <climbable>
 * <boxes> <box>...} line for what moving through it asks (DESIGN.md §14 step 4): the three factors as
 * the bits of the floats, whether the block's position shifts its shape, whether it is in the
 * {@code climbable} tag, and its collision shape as the game caches
 * it (an empty block getter at the origin) as boxes of six doubles each (minX minY minZ maxX maxY
 * maxZ, as hex bits), each box a word.
 */
public final class BlockStates {
	private BlockStates() {}

	public static void main(String[] args) throws Exception {
		EntityGeometry.progress("Starting the game's code (registries, its built-in data) on Java " + System.getProperty("java.version"));
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		// The tags (which blocks climb) are data the game loads with a world's: load them as it does.
		EntityRenders.registries();
		int blocks = 0;
		int states = 0;
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			for (Block block : BuiltInRegistries.BLOCK) {
				var definition = block.getStateDefinition();
				List<BlockState> all = definition.getPossibleStates();
				List<Property<?>> properties = new ArrayList<>(definition.getProperties());
				out.println("block " + BuiltInRegistries.BLOCK.getKey(block) + ' ' + all.size() + ' '
					+ Block.BLOCK_STATE_REGISTRY.getId(block.defaultBlockState()));
				for (Property<?> property : properties) {
					out.println("prop " + property.getName() + values(property));
				}
				for (BlockState state : all) {
					StringBuilder line = new StringBuilder("state " + Block.BLOCK_STATE_REGISTRY.getId(state));
					for (Property<?> property : properties) {
						line.append(' ').append(index(state, property));
					}
					line.append(" | ").append(state.getLightEmission())
						.append(' ').append(state.canOcclude() ? 1 : 0)
						.append(' ').append(state.isAir() ? 1 : 0)
						.append(' ').append(state.getFluidState().isEmpty() ? 0 : 1)
						.append(' ').append(state.isRandomlyTicking() ? 1 : 0)
						.append(' ').append(state.canBeReplaced() ? 1 : 0)
						.append(' ').append(state.getLightBlock())
						.append(' ').append(state.useShapeForLightOcclusion() ? 1 : 0)
						.append(' ').append(faceFull(state))
						.append(' ').append(skipsSame(state))
						.append(' ').append(state.isSolid() ? 1 : 0)
						.append(' ').append(ItemBlockRenderTypes.getChunkRenderType(state).name());
					out.println(line);
					out.println(physics(state));
					states++;
				}
				blocks++;
			}
		}
		EntityGeometry.progress("Asking the block colour providers what each state is tinted by");
		int tints = 0;
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0]), java.nio.file.StandardOpenOption.APPEND))) {
			tints = writeTints(out);
		}
		EntityGeometry.progress("Wrote " + blocks + " blocks and " + states + " states (" + tints + " tinted) to " + args[0]);
	}

	/** The {@code phys} line of a state. */
	private static String physics(BlockState state) {
		Block block = state.getBlock();
		VoxelShape shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
		List<AABB> boxes = shape.toAabbs();
		StringBuilder line = new StringBuilder("phys ")
			.append(Float.floatToRawIntBits(block.getFriction())).append(' ')
			.append(Float.floatToRawIntBits(block.getSpeedFactor())).append(' ')
			.append(Float.floatToRawIntBits(block.getJumpFactor())).append(' ')
			.append(state.hasOffsetFunction() ? 1 : 0).append(' ')
			.append(state.is(BlockTags.CLIMBABLE) ? 1 : 0).append(' ')
			.append(boxes.size());
		for (AABB box : boxes) {
			for (double c : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) {
				line.append(' ').append(Long.toHexString(Double.doubleToRawLongBits(c)));
			}
		}
		return line.toString();
	}

	/** Bit d set when the state's face toward Direction d (in the game's order) is a full square. */
	private static int faceFull(BlockState state) {
		int mask = 0;
		for (Direction d : Direction.values()) {
			if (Block.isFaceFull(state.getFaceOcclusionShape(d), d)) {
				mask |= 1 << d.ordinal();
			}
		}
		return mask;
	}

	/** Bit d set when a state of its own kind next to it in direction d hides the face (glass). */
	private static int skipsSame(BlockState state) {
		int mask = 0;
		for (Direction d : Direction.values()) {
			if (state.skipRendering(state, d)) {
				mask |= 1 << d.ordinal();
			}
		}
		return mask;
	}

	/**
	 * The tints, one record each: {@code tint <state id> <index mask> grass|foliage|dry_foliage|water}
	 * (the mask's bit i set for tint index i) for a colour the biome decides, or {@code ... fixed <rgb>} for one the state decides. Found by
	 * running the game's own providers against a level that answers the biome colour question with
	 * a marker and notes which resolver asked, since the providers are code.
	 */
	private static int writeTints(PrintWriter out) {
		BlockColors colors = BlockColors.createDefault();
		ColorResolver[] resolvers = {BiomeColors.GRASS_COLOR_RESOLVER, BiomeColors.FOLIAGE_COLOR_RESOLVER,
			BiomeColors.DRY_FOLIAGE_COLOR_RESOLVER, BiomeColors.WATER_COLOR_RESOLVER};
		String[] names = {"grass", "foliage", "dry_foliage", "water"};
		final int marker = 0x010203;
		int[] asked = {-1};
		BlockAndTintGetter level = (BlockAndTintGetter) Proxy.newProxyInstance(
			BlockStates.class.getClassLoader(), new Class<?>[] {BlockAndTintGetter.class}, (proxy, method, a) -> {
				// getBlockTint(pos, resolver), found by its shape: lcer-build runs this against Fabric's
				// intermediary names, which rename the method.
				if (method.getParameterCount() == 2 && method.getParameterTypes()[1] == ColorResolver.class) {
					for (int i = 0; i < resolvers.length; i++) {
						if (a[1] == resolvers[i]) {
							asked[0] = i;
						}
					}
					return marker;
				}
				Class<?> type = method.getReturnType();
				if (type == boolean.class) return false;
				if (type == int.class) return 0;
				if (type == float.class) return 0f;
				if (type == double.class) return 0d;
				if (type == long.class) return 0L;
				return null;
			});
		int count = 0;
		for (Block block : BuiltInRegistries.BLOCK) {
			for (BlockState state : block.getStateDefinition().getPossibleStates()) {
				String[] results = new String[4];
				for (int index = 0; index < 4; index++) {
					asked[0] = -1;
					int colour;
					try {
						colour = colors.getColor(state, level, BlockPos.ZERO, index);
					} catch (Throwable t) {
						continue;
					}
					if (colour != -1) {
						results[index] = asked[0] >= 0 ? names[asked[0]] : "fixed " + (colour & 0xFFFFFF);
					}
				}
				// One record per distinct result, with the tint indices that get it as a bit mask.
				for (int index = 0; index < 4; index++) {
					if (results[index] == null) {
						continue;
					}
					int mask = 0;
					for (int other = index; other < 4; other++) {
						if (results[index].equals(results[other])) {
							mask |= 1 << other;
							if (other > index) {
								results[other] = null;
							}
						}
					}
					out.println("tint " + Block.BLOCK_STATE_REGISTRY.getId(state) + ' ' + mask + ' ' + results[index]);
					count++;
				}
			}
		}
		return count;
	}

	private static <T extends Comparable<T>> String values(Property<T> property) {
		StringBuilder names = new StringBuilder();
		for (T value : property.getPossibleValues()) {
			names.append(' ').append(property.getName(value));
		}
		return names.toString();
	}

	private static <T extends Comparable<T>> int index(BlockState state, Property<T> property) {
		return new ArrayList<>(property.getPossibleValues()).indexOf(state.getValue(property));
	}
}
