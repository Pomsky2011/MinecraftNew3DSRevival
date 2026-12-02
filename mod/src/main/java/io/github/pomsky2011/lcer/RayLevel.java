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
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.LevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.entity.EntityTypeTest;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.phys.AABB;

/**
 * A level of a made-up mix of block states for pointing rays at (DESIGN.md §13, 2026-12-02): the
 * stub level with a state at each place chosen by a hash of it, half air and the rest any of a
 * list of states. {@link RayVectors} writes the list, and lcer-core's test builds the same world
 * from it with the same arithmetic.
 */
final class RayLevel extends StubLevel {
	/** The lowest and highest layers that are built, and the half-width in blocks. */
	static final int LOW = 0;
	static final int HIGH = 12;
	static final int HALF = 24;

	private final List<BlockState> states;
	private final int salt;
	private final Map<Long, LevelChunk> loaded = new HashMap<>();
	private final Chunks source = new Chunks() {
		@Override
		public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
			return loaded.computeIfAbsent(ChunkPos.asLong(x, z), key -> build(x, z));
		}
	};

	RayLevel(RegistryAccess registries, Holder<DimensionType> dimension, List<BlockState> states) {
		this(registries, dimension, states, 0, 55);
	}

	/** With a salt mixed into the arrangement, and how many in a hundred places are air. */
	RayLevel(RegistryAccess registries, Holder<DimensionType> dimension, List<BlockState> states, int salt, int airPercent) {
		super(registries, dimension);
		this.states = states;
		this.salt = salt;
		this.airPercent = airPercent;
	}

	private final int airPercent;

	/** The state at a place: the same arithmetic as lcer-core's test. */
	BlockState stateAt(int x, int y, int z) {
		if (x < -HALF || x >= HALF || z < -HALF || z >= HALF || y < LOW || y >= HIGH) {
			return net.minecraft.world.level.block.Blocks.AIR.defaultBlockState();
		}
		int hash = (x * 73856093) ^ (y * 19349663) ^ (z * 83492791) ^ salt;
		if (Math.floorMod(hash, 100) < airPercent) {
			return net.minecraft.world.level.block.Blocks.AIR.defaultBlockState();
		}
		return states.get(Math.floorMod(hash / 100, states.size()));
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

	/** No entities. */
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
