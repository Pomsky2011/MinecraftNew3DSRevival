package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * How chests are placed beside other chests (DESIGN.md §13, 2026-12-02): a level of a made-up mix of
 * chest states ({@link RayLevel}'s arrangement), and for every empty place in a region of it with a
 * block below or beside to click, each chest item placed there by the game's own
 * {@code getStateForPlacement}, clicking each such face, sneaking or not, looking each of 8 ways.
 * Output to the file given: {@code salt <n> air <percent>}, {@code states <java ids>}, then
 * {@code place <item> <x> <y> <z> <clicked face> <sneaking 0|1> <yaw> <java id>}. Development only;
 * Mojang-derived, so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew chestVectors
 */
public final class ChestVectors {
	private ChestVectors() {}

	/** Every state of these is in the mix. */
	static final String[] CHESTS = {"chest", "trapped_chest", "copper_chest", "exposed_copper_chest", "waxed_copper_chest", "waxed_oxidized_copper_chest"};
	/** These fill it out. */
	static final String[] OTHERS = {"stone", "stone", "ender_chest"};
	/** What is placed. */
	static final String[] ITEMS = {"chest", "trapped_chest", "copper_chest", "exposed_copper_chest", "waxed_weathered_copper_chest", "oxidized_copper_chest"};
	/** The faces clicked: each side, and the top of the block below. */
	static final Direction[] FACES = {Direction.UP, Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST};
	static final int SALT = 2468;
	static final int AIR = 50;
	static final int HALF = 10;

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		RegistryAccess registries = EntityRenders.registries();
		var dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
		List<BlockState> states = new ArrayList<>();
		for (String name : CHESTS) {
			states.addAll(block(name).getStateDefinition().getPossibleStates());
		}
		for (String name : OTHERS) {
			states.add(block(name).defaultBlockState());
		}
		states.sort(Comparator.comparingInt(Block.BLOCK_STATE_REGISTRY::getId));
		RayLevel level = new RayLevel(registries, dimension, states, SALT, AIR);
		PlacementVectors.Placer player = new PlacementVectors.Placer(level);
		java.lang.reflect.Method placement = BlockItem.class.getDeclaredMethod("getPlacementState", BlockPlaceContext.class);
		placement.setAccessible(true);
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			w.println("salt " + SALT + " air " + AIR);
			StringBuilder ids = new StringBuilder("states");
			for (BlockState state : states) {
				ids.append(' ').append(Block.BLOCK_STATE_REGISTRY.getId(state));
			}
			w.println(ids);
			int places = 0;
			for (int x = -HALF; x < HALF; x++) {
				for (int y = RayLevel.LOW + 1; y < RayLevel.HIGH - 1; y++) {
					for (int z = -HALF; z < HALF; z++) {
						BlockPos pos = new BlockPos(x, y, z);
						if (!level.getBlockState(pos).isAir()) {
							continue;
						}
						for (Direction face : FACES) {
							BlockPos clicked = pos.relative(face.getOpposite());
							if (level.getBlockState(clicked).isAir()) {
								continue;
							}
							Vec3 at = Vec3.atCenterOf(clicked).add(face.getStepX() * 0.5, face.getStepY() * 0.5, face.getStepZ() * 0.5);
							BlockHitResult hit = new BlockHitResult(at, face, clicked, false);
							player.setPos(x + 0.5, y, z + 0.5);
							for (String item : ITEMS) {
								ItemStack stack = new ItemStack(BuiltInRegistries.ITEM.getValue(Identifier.withDefaultNamespace(item)));
								BlockItem blockItem = (BlockItem) stack.getItem();
								for (int sneak = 0; sneak < 2; sneak++) {
									player.sneaking = sneak == 1;
									for (int turn = 0; turn < 8; turn++) {
										float yaw = turn * 45.0F + 10.0F;
										player.setYRot(yaw);
										player.setYHeadRot(yaw);
										player.setXRot(0.0F);
										String value;
										try {
											BlockState state = (BlockState) placement.invoke(blockItem, new BlockPlaceContext(level, player, InteractionHand.MAIN_HAND, stack, hit));
											value = state == null ? "-" : Integer.toString(Block.BLOCK_STATE_REGISTRY.getId(state));
										} catch (Throwable t) {
											value = "E";
										}
										w.println("place " + item + " " + x + " " + y + " " + z + " " + face.getName() + " " + sneak + " " + (int) yaw + " " + value);
										places++;
									}
								}
							}
						}
					}
				}
			}
			System.out.println("lcer: " + places + " chest placements");
		}
	}

	static Block block(String name) {
		return BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name));
	}
}
