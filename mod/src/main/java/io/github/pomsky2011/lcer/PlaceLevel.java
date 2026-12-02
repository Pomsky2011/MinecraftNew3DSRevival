package io.github.pomsky2011.lcer;

import java.util.HashMap;
import java.util.List;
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
 * A level for recording how blocks are placed (DESIGN.md §13, 2026-12-02): one block of stone at the
 * origin to place against, and everything else air, or, if {@code wet}, a still water source in
 * every other cell of a box round it (so a block placed there is placed in water).
 */
final class PlaceLevel extends StubLevel {
	/** The wet box, half-widths and heights. */
	static final int HALF = 8;
	static final int LOW = -4;
	static final int HIGH = 6;

	private final boolean wet;
	private final Map<Long, LevelChunk> loaded = new HashMap<>();
	private final Chunks source = new Chunks() {
		@Override
		public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
			return loaded.computeIfAbsent(ChunkPos.asLong(x, z), key -> build(x, z));
		}
	};

	PlaceLevel(RegistryAccess registries, Holder<DimensionType> dimension, boolean wet) {
		super(registries, dimension);
		this.wet = wet;
	}

	BlockState stateAt(int x, int y, int z) {
		if (x == 0 && y == 0 && z == 0) {
			return Blocks.STONE.defaultBlockState();
		}
		if (wet && x >= -HALF && x < HALF && z >= -HALF && z < HALF && y >= LOW && y < HIGH) {
			return Blocks.WATER.defaultBlockState();
		}
		return Blocks.AIR.defaultBlockState();
	}

	private LevelChunk build(int chunkX, int chunkZ) {
		LevelChunk chunk = new LevelChunk(this, new ChunkPos(chunkX, chunkZ));
		for (int dx = 0; dx < 16; dx++) {
			for (int dz = 0; dz < 16; dz++) {
				for (int y = LOW; y < HIGH; y++) {
					BlockState state = stateAt(chunkX * 16 + dx, y, chunkZ * 16 + dz);
					if (!state.isAir()) {
						chunk.setBlockState(new BlockPos(chunkX * 16 + dx, y, chunkZ * 16 + dz), state, 0);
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
