package io.github.pomsky2011.lcer;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BedBlock;
import net.minecraft.world.level.block.LadderBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.StairBlock;
import net.minecraft.world.level.block.VineBlock;
import net.minecraft.world.level.block.state.properties.BedPart;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.phys.AABB;

/**
 * A flat world for a player to walk on, with a lane of obstacles every eight blocks along z
 * (DESIGN.md §14 step 4, the reference movement traces): the stub level, with chunks that hold
 * blocks and no entities. The floor is the superflat's (bedrock, two dirt, grass: the surface is
 * y = -60). Lane k covers z from 8k - 4 to 8k + 3, centred on 8k; each has its own floor from x = 0
 * on (the grass the others have, or ice, soul sand...) and blocks placed at an x and y across the
 * whole lane. {@link MovementTrace} writes the lanes into the trace, which is all a replay needs.
 */
final class MovementLevel extends StubLevel {
	/** The sounds played since they were last taken: id, volume and pitch bits, and where (hex doubles). */
	final List<String> sounds = new ArrayList<>();

	@Override
	public void playSeededSound(Entity entity, double x, double y, double z, Holder<SoundEvent> sound, SoundSource source, float volume, float pitch, long seed) {
		sounds.add(BuiltInRegistries.SOUND_EVENT.getKey(sound.value()) + " " + String.format("%08x %08x %016x %016x %016x",
			Float.floatToRawIntBits(volume), Float.floatToRawIntBits(pitch),
			Double.doubleToRawLongBits(x), Double.doubleToRawLongBits(y), Double.doubleToRawLongBits(z)));
	}

	/** The y of the floor's top face. */
	static final int SURFACE = -60;

	/** A block placed across a whole lane at one x and y. */
	record Placement(int x, int y, BlockState state) {}

	/** What a lane has beyond the common floor: its floor from x = 0 (may be null) and its placements. */
	record Lane(BlockState floor, List<Placement> placements) {}

	static final Map<Integer, Lane> LANES = lanes();

	private static Lane lane(BlockState floor, Placement... placements) {
		return new Lane(floor, List.of(placements));
	}

	private static Placement at(int x, int y, BlockState state) {
		return new Placement(x, y, state);
	}

	/** A pool of one fluid, x from 4 to 12, three deep: down through the floor to the bedrock's. */
	private static Lane pool(BlockState fluid) {
		List<Placement> cells = new ArrayList<>();
		for (int x = 4; x <= 12; x++) {
			for (int y = -62; y <= SURFACE; y++) {
				cells.add(at(x, y, fluid));
			}
		}
		return new Lane(null, cells);
	}

	/** A tall stone wall at x = 6 with something climbable on its west face at x = 5, 20 blocks high. */
	private static Lane wall(BlockState climbable) {
		List<Placement> cells = new ArrayList<>();
		for (int y = SURFACE; y < SURFACE + 20; y++) {
			cells.add(at(6, y, Blocks.STONE.defaultBlockState()));
			cells.add(at(5, y, climbable));
		}
		return new Lane(null, cells);
	}

	/** A tall column of honey at x = 4, to slide down the side of. */
	private static Lane honeyColumn() {
		List<Placement> cells = new ArrayList<>();
		for (int y = SURFACE; y < SURFACE + 20; y++) {
			cells.add(at(4, y, Blocks.HONEY_BLOCK.defaultBlockState()));
		}
		return new Lane(null, cells);
	}

	/** Powder snow, x from 4 to 12, three deep like the pool. */
	private static Lane snow() {
		List<Placement> cells = new ArrayList<>();
		for (int x = 4; x <= 12; x++) {
			for (int y = -62; y <= SURFACE; y++) {
				cells.add(at(x, y, Blocks.POWDER_SNOW.defaultBlockState()));
			}
		}
		return new Lane(null, cells);
	}

	/** Water at floor level from x = 4: a source, then each block a level lower, to the seventh. */
	private static Lane stream() {
		List<Placement> cells = new ArrayList<>();
		for (int level = 0; level <= 7; level++) {
			cells.add(at(4 + level, SURFACE, Blocks.WATER.defaultBlockState().setValue(LiquidBlock.LEVEL, level)));
		}
		return new Lane(null, cells);
	}

	private static Map<Integer, Lane> lanes() {
		Map<Integer, Lane> lanes = new HashMap<>();
		BlockState stone = Blocks.STONE.defaultBlockState();
		lanes.put(1, lane(null, at(4, SURFACE, Blocks.STONE_SLAB.defaultBlockState())));
		lanes.put(2, lane(null, at(4, SURFACE, stone)));
		lanes.put(3, lane(null, at(4, SURFACE, stone), at(4, SURFACE + 1, stone), at(4, SURFACE + 2, stone)));
		lanes.put(4, lane(Blocks.ICE.defaultBlockState()));
		lanes.put(5, lane(null, at(4, SURFACE, Blocks.STONE_STAIRS.defaultBlockState().setValue(StairBlock.FACING, Direction.EAST))));
		lanes.put(6, lane(null, at(4, SURFACE, Blocks.OAK_FENCE.defaultBlockState())));
		lanes.put(7, lane(null, at(4, SURFACE, Blocks.COBBLESTONE_WALL.defaultBlockState())));
		lanes.put(8, lane(null, at(4, SURFACE, Blocks.OAK_TRAPDOOR.defaultBlockState())));
		lanes.put(9, lane(null, at(4, SURFACE, Blocks.WHITE_CARPET.defaultBlockState())));
		lanes.put(10, pool(Blocks.WATER.defaultBlockState()));
		lanes.put(11, pool(Blocks.LAVA.defaultBlockState()));
		lanes.put(12, stream());
		lanes.put(13, wall(Blocks.LADDER.defaultBlockState().setValue(LadderBlock.FACING, Direction.WEST)));
		lanes.put(14, wall(Blocks.VINE.defaultBlockState().setValue(VineBlock.EAST, true)));
		lanes.put(15, lane(Blocks.SOUL_SAND.defaultBlockState()));
		lanes.put(16, lane(Blocks.HONEY_BLOCK.defaultBlockState()));
		lanes.put(17, honeyColumn());
		lanes.put(18, lane(Blocks.SLIME_BLOCK.defaultBlockState()));
		BlockState web = Blocks.COBWEB.defaultBlockState();
		lanes.put(19, lane(null, at(4, SURFACE, web), at(4, SURFACE + 1, web)));
		lanes.put(20, lane(null, at(4, SURFACE, Blocks.SWEET_BERRY_BUSH.defaultBlockState())));
		lanes.put(21, snow());
		lanes.put(22, lane(null,
			at(4, SURFACE, Blocks.WHITE_BED.defaultBlockState().setValue(BedBlock.FACING, Direction.EAST).setValue(BedBlock.PART, BedPart.FOOT)),
			at(5, SURFACE, Blocks.WHITE_BED.defaultBlockState().setValue(BedBlock.FACING, Direction.EAST).setValue(BedBlock.PART, BedPart.HEAD))));
		return lanes;
	}

	private final Map<Long, LevelChunk> loaded = new HashMap<>();
	private final Chunks source = new Chunks() {
		@Override
		public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
			return loaded.computeIfAbsent(ChunkPos.asLong(x, z), key -> build(x, z));
		}
	};

	MovementLevel(RegistryAccess registries, Holder<DimensionType> dimension) {
		super(registries, dimension);
	}

	/** The lane a z belongs to: lane k covers z from 8k - 4 up to 8k + 4. */
	static int lane(int z) {
		return Math.floorDiv(z + 4, 8);
	}

	/** What stands at a position. */
	static BlockState stateAt(int x, int y, int z) {
		Lane lane = LANES.get(lane(z));
		if (lane != null) {
			for (Placement placement : lane.placements()) {
				if (placement.x() == x && placement.y() == y) {
					return placement.state();
				}
			}
		}
		if (y == -64) {
			return Blocks.BEDROCK.defaultBlockState();
		}
		if (y == -63 || y == -62) {
			return Blocks.DIRT.defaultBlockState();
		}
		if (y == -61) {
			return lane != null && lane.floor() != null && x >= 0 ? lane.floor() : Blocks.GRASS_BLOCK.defaultBlockState();
		}
		return Blocks.AIR.defaultBlockState();
	}

	private LevelChunk build(int chunkX, int chunkZ) {
		LevelChunk chunk = new LevelChunk(this, new ChunkPos(chunkX, chunkZ));
		for (int dx = 0; dx < 16; dx++) {
			for (int dz = 0; dz < 16; dz++) {
				int x = chunkX * 16 + dx;
				int z = chunkZ * 16 + dz;
				// Tall enough for the walls and columns the lanes raise.
				for (int y = -64; y <= SURFACE + 24; y++) {
					BlockState state = stateAt(x, y, z);
					if (!state.isAir()) {
						chunk.setBlockState(new BlockPos(x, y, z), state, 0);
					}
				}
			}
		}
		return chunk;
	}

	@Override
	public Chunks getChunkSource() {
		return source;
	}

	/** No entities, so nothing is collided with or pushed by. */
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
				return java.util.List.of();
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
