package io.github.pomsky2011.lcer;

import com.mojang.authlib.GameProfile;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.UUID;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.InteractionHand;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.BlockHitResult;
import net.minecraft.world.phys.Vec3;

/**
 * The game's own placement of every block item, recorded (DESIGN.md §13, 2026-12-02): {@code
 * BlockItem.getPlacementState} (which is the block's {@code getStateForPlacement}, the item's choice
 * of another block such as a wall torch, and whether the state can survive there) with a player in
 * {@link PlaceLevel} clicking a face of the one block of stone there, from every direction the rules
 * can tell apart. Output, in the file given: {@code contexts} and the lists of what varies, then for
 * each item {@code item <name>} and a row {@code face <n> click <n> <values>} for each of 6 faces
 * and 3 click places, the values being the placed state's Java id, {@code -} if it can't be placed,
 * {@code E} if the game threw, each as {@code value*count} runs over the order wet (2), sneaking (2),
 * pitch (5), yaw (16), yaw fastest.
 * Development only; Mojang-derived, so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew placementVectors
 */
public final class PlacementVectors {
	private PlacementVectors() {}

	static final float[] PITCHES = {-80.0F, -30.0F, 0.0F, 30.0F, 80.0F};
	static final int YAWS = 16;
	static final Direction[] FACES = {Direction.DOWN, Direction.UP, Direction.NORTH, Direction.SOUTH, Direction.WEST, Direction.EAST};
	static final double[] CLICKS = {0.25, 0.5, 0.75};

	/** A player that sneaks when told to, and looks where it is told. */
	static final class Placer extends Player {
		boolean sneaking;

		Placer(Level level) {
			super(level, new GameProfile(UUID.fromString("00000000-0000-0000-0000-00000000c0de"), "Placer"));
		}

		@Override
		public boolean isShiftKeyDown() {
			return sneaking;
		}

		@Override
		public boolean isSecondaryUseActive() {
			return sneaking;
		}

		@Override
		public GameType gameMode() {
			return GameType.CREATIVE;
		}

		@Override
		public boolean isCreative() {
			return true;
		}

		@Override
		public boolean isSpectator() {
			return false;
		}
	}

	/** Where on the face of the block at the origin a click is: the cell (0 to 1) of the face. */
	static Vec3 hitAt(Direction face, double click) {
		return switch (face) {
			case DOWN -> new Vec3(click, 0, 0.5);
			case UP -> new Vec3(click, 1, 0.5);
			case NORTH -> new Vec3(0.5, click, 0);
			case SOUTH -> new Vec3(0.5, click, 1);
			case WEST -> new Vec3(0, click, 0.5);
			case EAST -> new Vec3(1, click, 0.5);
		};
	}

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		RegistryAccess registries = EntityRenders.registries();
		var dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
		PlaceLevel[] worlds = {new PlaceLevel(registries, dimension, false), new PlaceLevel(registries, dimension, true)};
		Placer[] players = {new Placer(worlds[0]), new Placer(worlds[1])};
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			w.println("contexts wet 2 sneak 2 pitch -80 -30 0 30 80 yaw 16 (22.5 degrees from 0, which looks south) faces down up north south west east clicks 0.25 0.5 0.75");
			int blocks = 0;
			long contexts = 0;
			java.lang.reflect.Method placement = BlockItem.class.getDeclaredMethod("getPlacementState", BlockPlaceContext.class);
			placement.setAccessible(true);
			for (Item item : BuiltInRegistries.ITEM) {
				if (!(item instanceof BlockItem blockItem)) {
					continue;
				}
				w.println("item " + BuiltInRegistries.ITEM.getKey(item));
				ItemStack stack = new ItemStack(item);
				for (int f = 0; f < 6; f++) {
					for (int c = 0; c < 3; c++) {
						Direction face = FACES[f];
						BlockHitResult hit = new BlockHitResult(hitAt(face, CLICKS[c]), face, BlockPos.ZERO, false);
						BlockPos at = BlockPos.ZERO.relative(face);
						StringBuilder row = new StringBuilder("face " + f + " click " + c);
						String last = null;
						int run = 0;
						for (int wet = 0; wet < 2; wet++) {
							PlaceLevel level = worlds[wet];
							Placer player = players[wet];
							player.setPos(0.5, 1.0, 4.5);
							for (int sneak = 0; sneak < 2; sneak++) {
								player.sneaking = sneak == 1;
								for (float pitch : PITCHES) {
									for (int y = 0; y < YAWS; y++) {
										player.setYRot(y * 22.5F);
										// The view's yaw is the head's, which the body's doesn't set.
										player.setYHeadRot(y * 22.5F);
										player.setXRot(pitch);
										String value;
										try {
											BlockState state = (BlockState) placement.invoke(blockItem, new BlockPlaceContext(level, player, InteractionHand.MAIN_HAND, stack, hit));
											value = state == null ? "-" : Integer.toString(Block.BLOCK_STATE_REGISTRY.getId(state));
										} catch (Throwable t) {
											value = "E";
										}
										contexts++;
										if (value.equals(last)) {
											run++;
										} else {
											if (last != null) {
												row.append(' ').append(last).append('*').append(run);
											}
											last = value;
											run = 1;
										}
									}
								}
							}
						}
						row.append(' ').append(last).append('*').append(run);
						w.println(row);
					}
				}
				blocks++;
			}
			System.out.println("lcer: " + blocks + " items, " + contexts + " placements");
		}
	}
}
