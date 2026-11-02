package io.github.pomsky2011.n3dsr;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * The blocks and their states, which the game has only as code (DESIGN.md §13, 2026-11-01): run by
 * n3dsr-build on a JVM, outside Fabric, against Fabric's intermediary copy of the game. Walks the
 * block registry in id order and writes, for each block, its properties and every state's Java
 * global id, property values and the attributes the world code asks without a position.
 *
 * Output, one record a line: {@code block <name> <states> <default id>}; {@code prop <name>
 * <value>...} for each property, values in the game's order; and {@code state <id> <value
 * index>... | <light> <occludes> <air> <fluid> <random tick> <replaceable> <light block> <shape occludes light>} for each state, indices
 * into that property's values, in the order of the block's own state list.
 */
public final class BlockStates {
	private BlockStates() {}

	public static void main(String[] args) throws Exception {
		EntityGeometry.progress("Starting the game's code (registries, its built-in data) on Java " + System.getProperty("java.version"));
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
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
						.append(' ').append(state.useShapeForLightOcclusion() ? 1 : 0);
					out.println(line);
					states++;
				}
				blocks++;
			}
		}
		EntityGeometry.progress("Wrote " + blocks + " blocks and " + states + " states to " + args[0]);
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
