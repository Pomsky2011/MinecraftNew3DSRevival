package io.github.pomsky2011.lcer;

import com.google.gson.JsonElement;
import com.mojang.serialization.JsonOps;
import java.io.IOException;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.component.DataComponentMap;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.resources.RegistryOps;
import net.minecraft.server.Bootstrap;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.ProtocolInfo;
import net.minecraft.network.protocol.configuration.ConfigurationProtocols;
import net.minecraft.network.protocol.game.GameProtocols;
import net.minecraft.network.protocol.handshake.HandshakeProtocols;
import net.minecraft.network.protocol.login.LoginProtocols;
import net.minecraft.network.protocol.status.StatusProtocols;
import net.minecraft.world.effect.MobEffect;
import net.minecraft.world.effect.MobEffectInstance;
import net.minecraft.world.entity.EntityDimensions;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.entity.ai.attributes.Attribute;
import net.minecraft.world.entity.ai.attributes.AttributeSupplier;
import net.minecraft.world.entity.ai.attributes.DefaultAttributes;
import net.minecraft.world.entity.ai.attributes.RangedAttribute;
import net.minecraft.world.item.alchemy.Potion;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.level.gamerules.GameRule;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.material.LavaFluid;
import net.minecraft.world.level.material.WaterFluid;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.CreativeModeTab;
import net.minecraft.world.item.CreativeModeTabs;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.SoundType;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.VoxelShape;

/**
 * Everything that only exists in the game's code, written as raw dumps for {@code lcer-build} to
 * convert (DESIGN.md §3.3, §14 step 2i): one file each, one record a line, text, and read again by
 * later versions of the build tool without running this. Run by {@code lcer-build} on a JVM against
 * Fabric's intermediary copy of the game, so nothing here finds a game class, field or method by its
 * name: only by referring to it in code, which remapping follows.
 *
 * <p>Files, in the directory given: {@code registries.txt}, {@code items.txt}, {@code
 * creative_tabs.txt}, {@code block_info.txt}, {@code sound_types.txt}, {@code entities.txt}, {@code
 * attributes.txt}, {@code effects.txt}, {@code potions.txt}, {@code fluids.txt}, {@code game_rules.txt},
 * {@code packets.txt} (see each method's comment).
 */
public final class GameData {
	private GameData() {}

	private static String bits(double d) {
		return Long.toHexString(Double.doubleToRawLongBits(d));
	}

	private static String bits(float f) {
		return Integer.toHexString(Float.floatToRawIntBits(f));
	}

	private static String boxes(VoxelShape shape) {
		List<AABB> list = shape.toAabbs();
		StringBuilder out = new StringBuilder().append(list.size());
		for (AABB box : list) {
			for (double c : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) {
				out.append(' ').append(bits(c));
			}
		}
		return out.toString();
	}

	/**
	 * {@code registries.txt}: {@code registry <name> <entries>} for each built-in registry, then {@code
	 * <id> <name>} for each entry in id order: the numeric ids the network and the saves use.
	 */
	private static void registries(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("registries.txt")))) {
			for (Registry<?> registry : BuiltInRegistries.REGISTRY) {
				dump(w, registry);
			}
		}
	}

	private static <T> void dump(PrintWriter w, Registry<T> registry) {
		@SuppressWarnings("unchecked")
		Registry<Object> all = (Registry<Object>) (Registry<?>) BuiltInRegistries.REGISTRY;
		w.println("registry " + all.getKey(registry) + ' ' + registry.size());
		List<T> entries = new ArrayList<>();
		for (T entry : registry) {
			entries.add(entry);
		}
		entries.sort((a, b) -> Integer.compare(registry.getId(a), registry.getId(b)));
		for (T entry : entries) {
			w.println(registry.getId(entry) + " " + registry.getKey(entry));
		}
	}

	private static JsonElement json(RegistryOps<JsonElement> ops, DataComponentMap components) {
		return DataComponentMap.CODEC.encodeStart(ops, components).getOrThrow();
	}

	/**
	 * {@code items.txt}: for each item in id order, {@code item <id> <name> <kind> <block or -> <json>}
	 * with its default data components as the game writes them (food, tool, durability, stack size,
	 * attribute modifiers, name and lore...), {@code kind} being {@code block} for an item that places
	 * one and {@code item} otherwise.
	 */
	private static void items(Path out, RegistryOps<JsonElement> ops) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("items.txt")))) {
			for (Item item : BuiltInRegistries.ITEM) {
				String block = item instanceof BlockItem placing ? BuiltInRegistries.BLOCK.getKey(placing.getBlock()).toString() : "-";
				w.println("item " + BuiltInRegistries.ITEM.getId(item) + ' ' + BuiltInRegistries.ITEM.getKey(item) + ' '
					+ (item instanceof BlockItem ? "block" : "item") + ' ' + block + ' ' + json(ops, item.components()));
			}
		}
	}

	private static String stack(RegistryOps<JsonElement> ops, ItemStack stack) {
		return ItemStack.CODEC.encodeStart(ops, stack).getOrThrow().toString();
	}

	private static String key(Component name) {
		return name.getContents() instanceof TranslatableContents translatable ? translatable.getKey() : "-";
	}

	/**
	 * {@code creative_tabs.txt}: for each tab in registry order, {@code tab <name> <type> <row> <column>
	 * <aligned right> <shows title> <can scroll> <translation key> <background> <icon json>}, then
	 * {@code in <stack json>} for each stack of its own page and {@code search <stack json>} for each in
	 * the search (the game's operator permissions on, every feature enabled).
	 */
	private static void creativeTabs(Path out, RegistryAccess registries, RegistryOps<JsonElement> ops) throws IOException {
		CreativeModeTabs.tryRebuildTabContents(FeatureFlags.REGISTRY.allFlags(), true, registries);
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("creative_tabs.txt")))) {
			for (CreativeModeTab tab : CreativeModeTabs.allTabs()) {
				w.println("tab " + BuiltInRegistries.CREATIVE_MODE_TAB.getKey(tab) + ' ' + tab.getType() + ' ' + tab.row() + ' ' + tab.column()
					+ ' ' + tab.isAlignedRight() + ' ' + tab.showTitle() + ' ' + tab.canScroll() + ' ' + key(tab.getDisplayName()) + ' '
					+ tab.getBackgroundTexture() + ' ' + stack(ops, tab.getIconItem()));
				for (ItemStack shown : tab.getDisplayItems()) {
					w.println("in " + stack(ops, shown));
				}
				Collection<ItemStack> search = tab.getSearchTabDisplayItems();
				for (ItemStack shown : search) {
					w.println("search " + stack(ops, shown));
				}
			}
		}
	}

	/**
	 * {@code block_info.txt}: for each block state in the game's order (the same as {@code blocks.txt}),
	 * {@code state <java id> <sound type> <destroy time bits> <explosion resistance bits> <needs the
	 * right tool> <push reaction> <map colour> <solid render> <has a block entity> <ignited by lava>
	 * <walkable on land> <in water> <in air>}, then {@code offset <x bits> <y bits> <z bits> <moves shape> <replaceable>}
	 * (how far the block's position shifts it, as at the origin; whether its outline really moves with
	 * that shift, which only some blocks do (flowers, bamboo), the shapes below being as at the
	 * origin, shift and all, when it does; and whether another block may be placed in its place), then {@code outline}, {@code
	 * interaction} and {@code support} lines for the shapes a player points at, clicks and stands a thing on. The sound types
	 * are numbered in the order met, and listed in {@code sound_types.txt}.
	 */
	private static void blockInfo(Path out) throws IOException {
		Map<SoundType, Integer> sounds = new IdentityHashMap<>();
		List<SoundType> order = new ArrayList<>();
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("block_info.txt")))) {
			for (Block block : BuiltInRegistries.BLOCK) {
				w.println("block " + BuiltInRegistries.BLOCK.getKey(block) + ' '
					+ block.getLootTable().map(table -> table.identifier().toString()).orElse("-"));
				for (BlockState state : block.getStateDefinition().getPossibleStates()) {
					SoundType type = state.getSoundType();
					int sound = sounds.computeIfAbsent(type, t -> {
						order.add(t);
						return order.size() - 1;
					});
					w.println("state " + Block.BLOCK_STATE_REGISTRY.getId(state) + ' ' + sound + ' '
						+ bits(state.getDestroySpeed(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) + ' ' + bits(block.getExplosionResistance()) + ' '
						+ flag(state.requiresCorrectToolForDrops()) + ' ' + state.getPistonPushReaction() + ' '
						+ state.getMapColor(EmptyBlockGetter.INSTANCE, BlockPos.ZERO).id + ' ' + flag(state.isSolidRender()) + ' '
						+ flag(state.hasBlockEntity()) + ' ' + flag(state.ignitedByLava()) + ' '
						+ flag(state.isPathfindable(PathComputationType.LAND)) + ' ' + flag(state.isPathfindable(PathComputationType.WATER)) + ' '
						+ flag(state.isPathfindable(PathComputationType.AIR)));
					net.minecraft.world.phys.Vec3 offset = state.getOffset(BlockPos.ZERO);
					// Does the outline follow the offset? Compare it at the origin and a place the offset
					// differs at.
					BlockPos probe = new BlockPos(1, 0, 0);
					String outline = boxes(state.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
					boolean moves = state.hasOffsetFunction() && !outline.equals(boxes(state.getShape(EmptyBlockGetter.INSTANCE, probe)));
					w.println("offset " + bits(offset.x) + ' ' + bits(offset.y) + ' ' + bits(offset.z) + ' ' + flag(moves) + ' ' + flag(state.canBeReplaced()));
					w.println("outline " + outline);
					w.println("interaction " + boxes(state.getInteractionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
					w.println("support " + boxes(state.getBlockSupportShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
				}
			}
		}
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("sound_types.txt")))) {
			for (int i = 0; i < order.size(); i++) {
				SoundType t = order.get(i);
				w.println("soundtype " + i + ' ' + bits(t.getVolume()) + ' ' + bits(t.getPitch()) + ' ' + id(t.getBreakSound()) + ' '
					+ id(t.getStepSound()) + ' ' + id(t.getPlaceSound()) + ' ' + id(t.getHitSound()) + ' ' + id(t.getFallSound()));
			}
		}
	}

	/**
	 * {@code entities.txt}: for each entity type in id order, {@code entity <name> <category> <width
	 * bits> <height bits> <eye height bits> <fixed size> <fire immune> <can summon> <spawns far from
	 * players> <allowed in peaceful> <client tracking range> <update interval> <track deltas>}, then one
	 * {@code attr <attribute> <base bits>} for each default attribute of a living one.
	 */
	@SuppressWarnings("unchecked")
	private static void entities(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("entities.txt")))) {
			for (EntityType<?> type : BuiltInRegistries.ENTITY_TYPE) {
				EntityDimensions size = type.getDimensions();
				w.println("entity " + BuiltInRegistries.ENTITY_TYPE.getKey(type) + ' ' + type.getCategory() + ' ' + bits(size.width()) + ' '
					+ bits(size.height()) + ' ' + bits(size.eyeHeight()) + ' ' + flag(size.fixed()) + ' ' + flag(type.fireImmune()) + ' '
					+ flag(type.canSummon()) + ' ' + flag(type.canSpawnFarFromPlayer()) + ' ' + flag(type.isAllowedInPeaceful()) + ' '
					+ type.clientTrackingRange() + ' ' + type.updateInterval() + ' ' + flag(type.trackDeltas()));
				if (DefaultAttributes.hasSupplier(type)) {
					AttributeSupplier supplier = DefaultAttributes.getSupplier((EntityType<? extends LivingEntity>) type);
					for (Attribute attribute : BuiltInRegistries.ATTRIBUTE) {
						Holder<Attribute> holder = BuiltInRegistries.ATTRIBUTE.wrapAsHolder(attribute);
						if (supplier.hasAttribute(holder)) {
							w.println("attr " + BuiltInRegistries.ATTRIBUTE.getKey(attribute) + ' ' + bits(supplier.getBaseValue(holder)));
						}
					}
				}
			}
		}
	}

	/**
	 * {@code attributes.txt}: {@code attribute <name> <default bits> <min bits> <max bits> <syncable>}
	 * in id order; a plain (unranged) attribute has the full range of a double.
	 */
	private static void attributes(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("attributes.txt")))) {
			for (Attribute attribute : BuiltInRegistries.ATTRIBUTE) {
				boolean ranged = attribute instanceof RangedAttribute;
				double min = ranged ? ((RangedAttribute) attribute).getMinValue() : Double.NEGATIVE_INFINITY;
				double max = ranged ? ((RangedAttribute) attribute).getMaxValue() : Double.POSITIVE_INFINITY;
				w.println("attribute " + BuiltInRegistries.ATTRIBUTE.getKey(attribute) + ' ' + bits(attribute.getDefaultValue()) + ' ' + bits(min)
					+ ' ' + bits(max) + ' ' + flag(attribute.isClientSyncable()));
			}
		}
	}

	/**
	 * {@code effects.txt}: {@code effect <name> <category> <colour> <instant> <beneficial>}, then {@code
	 * mod <attribute> <modifier id> <amount at level 0 bits> <operation>} for each attribute modifier
	 * it makes (the amount scales with the level in the game's own way).
	 */
	private static void effects(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("effects.txt")))) {
			for (MobEffect effect : BuiltInRegistries.MOB_EFFECT) {
				w.println("effect " + BuiltInRegistries.MOB_EFFECT.getKey(effect) + ' ' + effect.getCategory() + ' ' + effect.getColor() + ' '
					+ flag(effect.isInstantenous()) + ' ' + flag(effect.isBeneficial()));
				effect.createModifiers(0, (attribute, modifier) -> w.println("mod " + attribute.getRegisteredName() + ' ' + modifier.id() + ' '
					+ bits(modifier.amount()) + ' ' + modifier.operation()));
			}
		}
	}

	/** {@code potions.txt}: {@code potion <name>}, then {@code effect <effect> <duration> <amplifier>} for each. */
	private static void potions(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("potions.txt")))) {
			for (Potion potion : BuiltInRegistries.POTION) {
				w.println("potion " + BuiltInRegistries.POTION.getKey(potion));
				for (MobEffectInstance instance : potion.getEffects()) {
					w.println("effect " + instance.getEffect().getRegisteredName() + ' ' + instance.getDuration() + ' ' + instance.getAmplifier());
				}
			}
		}
	}

	/**
	 * {@code fluids.txt}: {@code fluid <name> <tick delay> <drop off> <slope distance>}, the water and lava the game flows and, since lava flows by the dimension, a
	 * line of lava for the Nether too (named {@code minecraft:lava@nether}).
	 */
	private static void fluids(Path out, RegistryAccess registries) throws IOException {
		StubLevel overworld = new StubLevel(registries, registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
		StubLevel nether = new StubLevel(registries, registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.NETHER));
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("fluids.txt")))) {
			for (Fluid fluid : BuiltInRegistries.FLUID) {
				String name = BuiltInRegistries.FLUID.getKey(fluid).toString();
				if (fluid instanceof WaterFluid water) {
					w.println("fluid " + name + ' ' + water.getTickDelay(overworld) + ' ' + water.getDropOff(overworld) + ' '
						+ water.getSlopeFindDistance(overworld));
				} else if (fluid instanceof LavaFluid lava) {
					w.println("fluid " + name + ' ' + lava.getTickDelay(overworld) + ' ' + lava.getDropOff(overworld) + ' '
						+ lava.getSlopeFindDistance(overworld));
					w.println("fluid " + name + "@nether " + lava.getTickDelay(nether) + ' ' + lava.getDropOff(nether) + ' '
						+ lava.getSlopeFindDistance(nether));
				} else {
					w.println("fluid " + name + " 0 0 0");
				}
			}
		}
	}

	/** {@code game_rules.txt}: {@code rule <name> <category> <type> <default>}. */
	private static void gameRules(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("game_rules.txt")))) {
			for (GameRule<?> rule : BuiltInRegistries.GAME_RULE) {
				w.println("rule " + BuiltInRegistries.GAME_RULE.getKey(rule) + ' ' + rule.category().id() + ' ' + rule.gameRuleType() + ' '
					+ rule.defaultValue());
			}
		}
	}

	/**
	 * {@code packets.txt}: {@code packet <phase> <flow> <id> <name>} for every packet of each protocol
	 * phase and direction, as Java Edition 1.21.11 numbers them.
	 */
	private static void packets(Path out) throws IOException {
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("packets.txt")))) {
			for (ProtocolInfo.Details details : List.of(
					HandshakeProtocols.SERVERBOUND_TEMPLATE.details(),
					StatusProtocols.SERVERBOUND_TEMPLATE.details(), StatusProtocols.CLIENTBOUND_TEMPLATE.details(),
					LoginProtocols.SERVERBOUND_TEMPLATE.details(), LoginProtocols.CLIENTBOUND_TEMPLATE.details(),
					ConfigurationProtocols.SERVERBOUND_TEMPLATE.details(), ConfigurationProtocols.CLIENTBOUND_TEMPLATE.details(),
					GameProtocols.SERVERBOUND_TEMPLATE.details(), GameProtocols.CLIENTBOUND_TEMPLATE.details())) {
				details.listPackets((type, id) -> w.println("packet " + details.id() + ' ' + details.flow() + ' ' + id + ' ' + type.id()));
			}
		}
	}

	private static String id(net.minecraft.sounds.SoundEvent sound) {
		return BuiltInRegistries.SOUND_EVENT.getKey(sound).toString();
	}

	private static int flag(boolean b) {
		return b ? 1 : 0;
	}

	/** The game's code, started as the other helpers start it, and what it is asked for written. */
	public static void main(String[] args) throws Exception {
		Path out = Path.of(args[0]);
		Files.createDirectories(out);
		EntityGeometry.progress("Starting the game's code (registries, its built-in data) on Java " + System.getProperty("java.version"));
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		EntityGeometry.progress("Loading the vanilla data pack's registries");
		RegistryAccess registries = EntityRenders.registries();
		RegistryOps<JsonElement> ops = RegistryOps.create(JsonOps.INSTANCE, registries);
		EntityGeometry.progress("Registries");
		registries(out);
		EntityGeometry.progress("Items");
		items(out, ops);
		EntityGeometry.progress("Creative tabs");
		creativeTabs(out, registries, ops);
		EntityGeometry.progress("Blocks' sounds, hardness and shapes");
		blockInfo(out);
		EntityGeometry.progress("What each block needs beside it to stay");
		SupportProbe.write(out, registries);
		EntityGeometry.progress("Entities, attributes, effects, potions");
		entities(out);
		attributes(out);
		effects(out);
		potions(out);
		EntityGeometry.progress("Fluids, game rules, packet ids");
		fluids(out, registries);
		gameRules(out);
		packets(out);
		EntityGeometry.progress("Wrote the game's data to " + out);
	}
}
