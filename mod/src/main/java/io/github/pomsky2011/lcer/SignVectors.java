package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;

/**
 * Which side of a sign a player faces (DESIGN.md §13, 2026-12-02): for every state of each kind of
 * sign, standing at a place of the block grid {@link #AT}, the game's own
 * {@code SignBlockEntity.isFacingFrontText} for a player at each point of a grid round it (x and z
 * from -3 to 3 blocks off the block's corner in eighths). Output to the file given:
 * {@code at <x> <y> <z>}, {@code grid <from> <to> <step>} (in eighths), then
 * {@code state <java id> <0|1 for each point, x outer, z inner>}. Development only; Mojang-derived,
 * so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew signVectors
 */
public final class SignVectors {
	private SignVectors() {}

	static final String[] SIGNS = {"oak_sign", "oak_wall_sign", "oak_hanging_sign", "oak_wall_hanging_sign", "crimson_wall_sign"};
	static final BlockPos AT = new BlockPos(3, 5, -2);
	static final int FROM = -24;
	static final int TO = 32;
	static final int STEP = 3;

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		RegistryAccess registries = EntityRenders.registries();
		var dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
		StubLevel level = new StubLevel(registries, dimension);
		PlacementVectors.Placer player = new PlacementVectors.Placer(level);
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			w.println("at " + AT.getX() + " " + AT.getY() + " " + AT.getZ());
			w.println("grid " + FROM + " " + TO + " " + STEP);
			int asked = 0;
			for (String name : SIGNS) {
				Block block = BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name));
				for (BlockState state : block.getStateDefinition().getPossibleStates()) {
					SignBlockEntity sign = (SignBlockEntity) ((net.minecraft.world.level.block.EntityBlock) block).newBlockEntity(AT, state);
					StringBuilder row = new StringBuilder("state " + Block.BLOCK_STATE_REGISTRY.getId(state) + " ");
					for (int x = FROM; x <= TO; x += STEP) {
						for (int z = FROM; z <= TO; z += STEP) {
							player.setPos(AT.getX() + x / 8.0, AT.getY(), AT.getZ() + z / 8.0);
							row.append(sign.isFacingFrontText(player) ? '1' : '0');
							asked++;
						}
					}
					w.println(row);
				}
			}
			System.out.println("lcer: " + asked + " sign facings");
		}
	}
}
