package io.github.pomsky2011.lcer;

import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.util.AbortableIterationConsumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.block.Blocks;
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
 * y = -60); lane k, centred on z = 8k, differs from the others at x = 4 and beyond.
 */
final class MovementLevel extends StubLevel {
	/** The y of the floor's top face. */
	static final int SURFACE = -60;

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
		int lane = lane(z);
		if (y == -64) {
			return Blocks.BEDROCK.defaultBlockState();
		}
		if (y == -63 || y == -62) {
			return Blocks.DIRT.defaultBlockState();
		}
		if (y == -61) {
			// Lane 4's floor is ice from x = 0 on, for what a slippery block does.
			return lane == 4 && x >= 0 ? Blocks.ICE.defaultBlockState() : Blocks.GRASS_BLOCK.defaultBlockState();
		}
		if (x == 4 && y >= SURFACE) {
			switch (lane) {
				case 1:
					return y == SURFACE ? Blocks.STONE_SLAB.defaultBlockState() : Blocks.AIR.defaultBlockState();
				case 2:
					return y == SURFACE ? Blocks.STONE.defaultBlockState() : Blocks.AIR.defaultBlockState();
				case 3:
					return y <= SURFACE + 2 ? Blocks.STONE.defaultBlockState() : Blocks.AIR.defaultBlockState();
				default:
					break;
			}
		}
		return Blocks.AIR.defaultBlockState();
	}

	private LevelChunk build(int chunkX, int chunkZ) {
		LevelChunk chunk = new LevelChunk(this, new ChunkPos(chunkX, chunkZ));
		for (int dx = 0; dx < 16; dx++) {
			for (int dz = 0; dz < 16; dz++) {
				int x = chunkX * 16 + dx;
				int z = chunkZ * 16 + dz;
				for (int y = -64; y <= SURFACE + 3; y++) {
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
