package io.github.pomsky2011.lcer;

import java.io.IOException;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.BitSet;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.phys.AABB;

/**
 * What each block needs beside it to stay (DESIGN.md §13, 2026-12-02): for every state, the game's
 * {@code BlockState.canSurvive} with nothing round it, and with some state on one side; and which
 * sides' updates take it away when nothing is round it (the sides whose {@code updateShape} asks).
 * States that behave alike on a palette of neighbours are one class; for each class and each side,
 * every state of the registry is tried as that neighbour. Written to {@code support.txt} as {@code
 * class <n> <trigger sides, a bit mask> <1 if it stays with nothing round it> <block>}, {@code
 * differs <n> <side> <from>-<to>...} (Java state ids of the neighbours that change whether it
 * stays) and {@code state <java id> <n>} for each state that isn't class 0 (always stays). lcer-build
 * reads it.
 */
final class SupportProbe {
	private SupportProbe() {}

	private static final Direction[] SIDES = Direction.values();

	/** Development: just {@code support.txt}, into the directory given. */
	public static void main(String[] args) throws Exception {
		net.minecraft.SharedConstants.tryDetectVersion();
		net.minecraft.server.Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		Files.createDirectories(out);
		write(out, EntityRenders.registries());
	}

	/** One chunk of air that a centre block and its six neighbours are set into. */
	private static final class Poke extends StubLevel {
		private LevelChunk chunk;
		private final Chunks source = new Chunks() {
			@Override
			public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
				return chunk;
			}
		};

		Poke(RegistryAccess registries, Holder<DimensionType> dimension) {
			super(registries, dimension);
			chunk = new LevelChunk(this, new ChunkPos(0, 0));
		}

		void put(BlockPos pos, BlockState state) {
			chunk.setBlockState(pos, state, 0);
		}

		@Override
		public Chunks getChunkSource() {
			return source;
		}

		@Override
		protected LevelEntityGetter<Entity> getEntities() {
			return new LevelEntityGetter<>() {
				@Override
				public Entity get(int id) {
					return null;
				}

				@Override
				public Entity get(UUID id) {
					return null;
				}

				@Override
				public Iterable<Entity> getAll() {
					return List.of();
				}

				@Override
				public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AbortableIterationConsumer<U> consumer) {}

				@Override
				public void get(AABB box, Consumer<Entity> consumer) {}

				@Override
				public <U extends Entity> void get(EntityTypeTest<Entity, U> test, AABB box, AbortableIterationConsumer<U> consumer) {}
			};
		}
	}

	/** The neighbours tried for every state: a spread of what blocks are made of. */
	private static final String[] PALETTE = {
		"air", "water", "lava", "stone", "glass", "dirt", "grass_block", "sand", "red_sand", "farmland", "mud", "podzol", "moss_block",
		"clay", "gravel", "soul_sand", "soul_soil", "netherrack", "crimson_nylium", "end_stone", "oak_leaves", "oak_log", "oak_planks",
		"oak_fence", "cobblestone_wall", "iron_bars", "glass_pane", "hopper", "chest", "lantern", "torch", "cactus", "sugar_cane",
		"snow", "snow_block", "ice", "packed_ice", "ladder", "oak_trapdoor", "oak_door", "rail", "redstone_wire", "pointed_dripstone",
		"amethyst_cluster", "scaffolding", "honey_block", "slime_block", "bamboo", "composter", "cauldron", "flower_pot", "lily_pad",
		"chorus_plant", "chorus_flower", "kelp", "seagrass", "vine", "oak_sapling", "short_grass", "dandelion", "oak_sign", "white_carpet",
		"stone_pressure_plate", "stone_button", "lever", "bell", "end_rod", "chain", "campfire", "anvil", "oak_slab", "oak_stairs",
		"stone_slab", "glowstone", "tnt", "dripstone_block", "mycelium", "coarse_dirt", "rooted_dirt", "magma_block", "bedrock", "barrier",
		"sea_pickle", "turtle_egg", "big_dripleaf", "small_dripleaf", "azalea", "spore_blossom", "hanging_roots", "cave_vines",
		"weeping_vines", "twisting_vines", "crimson_fungus", "warped_wart_block", "nether_wart", "wheat", "beetroots", "pumpkin",
		"melon", "leaf_litter", "cactus_flower", "dead_bush", "fern", "tall_grass", "sunflower", "jack_o_lantern"
	};

	static void write(Path out, RegistryAccess registries) throws IOException {
		var dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD);
		Poke level = new Poke(registries, dimension);
		List<BlockState> all = new ArrayList<>();
		for (Block block : BuiltInRegistries.BLOCK) {
			all.addAll(block.getStateDefinition().getPossibleStates());
		}
		all.sort(java.util.Comparator.comparingInt(Block.BLOCK_STATE_REGISTRY::getId));
		// The palette: the states of the named blocks that vary by shape (slabs, stairs, a few more), the
		// defaults of the rest.
		List<BlockState> palette = new ArrayList<>();
		for (String name : PALETTE) {
			Block block = BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace(name));
			if (name.equals("oak_slab") || name.equals("oak_stairs") || name.equals("oak_trapdoor") || name.equals("snow")) {
				palette.addAll(block.getStateDefinition().getPossibleStates());
			} else {
				palette.add(block.defaultBlockState());
			}
		}
		BlockPos centre = new BlockPos(8, 5, 8);
		BlockState air = Blocks.AIR.defaultBlockState();
		Map<String, Integer> classes = new LinkedHashMap<>();
		List<Integer> representative = new ArrayList<>();
		List<Integer> triggersOf = new ArrayList<>();
		List<Boolean> staysOnAir = new ArrayList<>();
		int[] classOf = new int[all.size()];
		int errors = 0;
		for (int i = 0; i < all.size(); i++) {
			BlockState state = all.get(i);
			level.put(centre, state);
			// Which sides' updates ask whether it can stay: those that take it away when nothing is round it.
			int triggers = 0;
			for (int d = 0; d < 6; d++) {
				BlockPos beside = centre.relative(SIDES[d]);
				try {
					if (state.updateShape(level, level, centre, SIDES[d], beside, air, level.getRandom()).isAir() && !state.isAir()) {
						triggers |= 1 << d;
					}
				} catch (Throwable e) {
					errors++;
				}
			}
			boolean onAir = canStay(state, level, centre);
			// How it stays with each palette state beside it, one side at a time.
			BitSet signature = new BitSet();
			for (int d = 0; d < 6; d++) {
				BlockPos beside = centre.relative(SIDES[d]);
				for (int p = 0; p < palette.size(); p++) {
					level.put(beside, palette.get(p));
					if (canStay(state, level, centre) != onAir) {
						signature.set(d * palette.size() + p);
					}
				}
				level.put(beside, air);
			}
			level.put(centre, air);
			if (onAir && signature.isEmpty()) {
				classOf[i] = 0;
				continue;
			}
			String key = triggers + (onAir ? "y" : "n") + java.util.Base64.getEncoder().encodeToString(signature.toByteArray());
			Integer known = classes.get(key);
			if (known == null) {
				known = classes.size() + 1;
				classes.put(key, known);
				representative.add(i);
				triggersOf.add(triggers);
				staysOnAir.add(onAir);
			}
			classOf[i] = known;
		}
		System.out.println("lcer: support: " + classes.size() + " classes among " + all.size() + " states (" + errors + " errors)");
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("support.txt")))) {
			for (int c = 1; c <= classes.size(); c++) {
				BlockState state = all.get(representative.get(c - 1));
				w.println("class " + c + " " + triggersOf.get(c - 1) + " " + (staysOnAir.get(c - 1) ? 1 : 0) + " "
					+ BuiltInRegistries.BLOCK.getKey(state.getBlock()).getPath());
				level.put(centre, state);
				boolean onAir = staysOnAir.get(c - 1);
				for (int d = 0; d < 6; d++) {
					BlockPos beside = centre.relative(SIDES[d]);
					StringBuilder line = new StringBuilder("differs " + c + " " + SIDES[d].getName());
					int from = -1, last = -1;
					for (int n = 0; n < all.size(); n++) {
						BlockState neighbour = all.get(n);
						level.put(beside, neighbour);
						boolean differs = canStay(state, level, centre) != onAir;
						int id = Block.BLOCK_STATE_REGISTRY.getId(neighbour);
						if (differs) {
							if (from < 0) {
								from = id;
							}
							last = id;
						} else if (from >= 0) {
							line.append(' ').append(from).append('-').append(last);
							from = -1;
						}
					}
					if (from >= 0) {
						line.append(' ').append(from).append('-').append(last);
					}
					level.put(beside, air);
					w.println(line);
				}
				level.put(centre, air);
			}
			for (int i = 0; i < all.size(); i++) {
				if (classOf[i] != 0) {
					w.println("state " + Block.BLOCK_STATE_REGISTRY.getId(all.get(i)) + " " + classOf[i]);
				}
			}
		}
	}

	private static boolean canStay(BlockState state, Poke level, BlockPos pos) {
		try {
			return state.canSurvive(level, pos);
		} catch (Throwable e) {
			return true;
		}
	}
}
