package io.github.pomsky2011.n3dsr;

import java.util.Collection;
import java.util.List;
import java.util.function.BooleanSupplier;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.particles.ExplosionParticleInfo;
import net.minecraft.core.particles.ParticleOptions;
import net.minecraft.core.registries.Registries;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.sounds.SoundSource;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.Difficulty;
import net.minecraft.world.TickRateManager;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.damagesource.DamageSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.boss.enderdragon.EnderDragonPart;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.flag.FeatureFlagSet;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.alchemy.PotionBrewing;
import net.minecraft.world.item.crafting.RecipeAccess;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.ExplosionDamageCalculator;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.entity.FuelValues;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkSource;
import net.minecraft.world.level.chunk.EmptyLevelChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.level.entity.LevelEntityGetter;
import net.minecraft.world.level.gameevent.GameEvent;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.saveddata.maps.MapId;
import net.minecraft.world.level.saveddata.maps.MapItemSavedData;
import net.minecraft.world.level.storage.LevelData;
import net.minecraft.world.phys.Vec3;
import net.minecraft.world.scores.Scoreboard;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.world.ticks.LevelTickAccess;

/**
 * A level for entities to be made in, outside a game, so their renderers can be asked how they
 * draw (DESIGN.md §3.8): it holds the data-driven registries entities read their variants from,
 * every feature enabled, plains everywhere, air without light, and nothing else. Whatever an entity asks beyond that
 * gets nothing (and that entity's renderer goes unasked).
 */
final class StubLevel extends Level {
	private final Scoreboard scoreboard = new Scoreboard();
	private final WorldBorder border = new WorldBorder();
	private final TickRateManager ticks = new TickRateManager();
	private final Chunks chunks = new Chunks();
	private EnvironmentAttributeSystem attributes;

	/** Chunks of air with no light: what a render state's light and block lookups get. */
	final class Chunks extends ChunkSource {
		private final LevelLightEngine light = new LevelLightEngine(this, false, false);

		@Override
		public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
			return new EmptyLevelChunk(StubLevel.this, new ChunkPos(x, z), getUncachedNoiseBiome(0, 0, 0));
		}

		@Override
		public BlockGetter getLevel() {
			return StubLevel.this;
		}

		@Override
		public LevelLightEngine getLightEngine() {
			return light;
		}

		@Override
		public int getLoadedChunksCount() {
			return 0;
		}

		@Override
		public String gatherStats() {
			return "";
		}

		@Override
		public void tick(BooleanSupplier running, boolean entities) {}
	}

	StubLevel(RegistryAccess registries, Holder<DimensionType> dimension) {
		super(new ClientLevel.ClientLevelData(Difficulty.NORMAL, false, false), Level.OVERWORLD, registries, dimension, true, false, 0, 0);
	}

	@Override
	public FeatureFlagSet enabledFeatures() {
		return FeatureFlags.REGISTRY.allFlags();
	}

	@Override
	public Holder<Biome> getUncachedNoiseBiome(int x, int y, int z) {
		return registryAccess().lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS);
	}

	@Override
	public int getSeaLevel() {
		return 63;
	}

	@Override
	public float getShade(Direction direction, boolean shade) {
		return 1.0F;
	}

	@Override
	public WorldBorder getWorldBorder() {
		return border;
	}

	@Override
	public Scoreboard getScoreboard() {
		return scoreboard;
	}

	@Override
	public TickRateManager tickRateManager() {
		return ticks;
	}

	@Override
	public List<? extends Player> players() {
		return List.of();
	}

	@Override
	public Collection<EnderDragonPart> dragonParts() {
		return List.of();
	}

	@Override
	public LevelTickAccess<Block> getBlockTicks() {
		return BlackholeTickAccess.emptyLevelList();
	}

	@Override
	public LevelTickAccess<Fluid> getFluidTicks() {
		return BlackholeTickAccess.emptyLevelList();
	}

	@Override
	public Entity getEntity(int id) {
		return null;
	}

	@Override
	protected LevelEntityGetter<Entity> getEntities() {
		return null;
	}

	@Override
	public ChunkSource getChunkSource() {
		return chunks;
	}

	@Override
	public MapItemSavedData getMapData(MapId id) {
		return null;
	}

	@Override
	public LevelData.RespawnData getRespawnData() {
		return null;
	}

	@Override
	public RecipeAccess recipeAccess() {
		return null;
	}

	@Override
	public PotionBrewing potionBrewing() {
		return null;
	}

	@Override
	public FuelValues fuelValues() {
		return null;
	}

	@Override
	public EnvironmentAttributeSystem environmentAttributes() {
		// As a server level makes its own: the dimension's and the biomes' attributes.
		if (attributes == null) {
			attributes = EnvironmentAttributeSystem.builder().addDefaultLayers(this).build();
		}
		return attributes;
	}

	@Override
	public String gatherChunkSourceStats() {
		return "";
	}

	@Override
	public void setRespawnData(LevelData.RespawnData data) {}

	@Override
	public void sendBlockUpdated(BlockPos pos, BlockState from, BlockState to, int flags) {}

	@Override
	public void destroyBlockProgress(int id, BlockPos pos, int progress) {}

	@Override
	public void levelEvent(Entity entity, int event, BlockPos pos, int data) {}

	@Override
	public void gameEvent(Holder<GameEvent> event, Vec3 at, GameEvent.Context context) {}

	@Override
	public void playSeededSound(Entity entity, double x, double y, double z, Holder<SoundEvent> sound, SoundSource source, float volume, float pitch, long seed) {}

	@Override
	public void playSeededSound(Entity entity, Entity at, Holder<SoundEvent> sound, SoundSource source, float volume, float pitch, long seed) {}

	@Override
	public void explode(Entity entity, DamageSource damage, ExplosionDamageCalculator calculator, double x, double y, double z, float radius, boolean fire,
		Level.ExplosionInteraction interaction, ParticleOptions small, ParticleOptions large, WeightedList<ExplosionParticleInfo> particles,
		Holder<SoundEvent> sound) {}
}
