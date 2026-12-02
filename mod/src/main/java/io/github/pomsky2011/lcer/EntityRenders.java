package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Set;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Consumer;
import com.mojang.blaze3d.platform.Window;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.Camera;
import net.minecraft.client.Minecraft;
import net.minecraft.client.OptionInstance;
import net.minecraft.client.Options;
import net.minecraft.client.gui.Font;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.geom.EntityModelSet;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.renderer.OrderedSubmitNodeCollector;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.block.BlockRenderDispatcher;
import net.minecraft.client.resources.model.BlockStateDefinitions;
import net.minecraft.client.renderer.block.MovingBlockRenderState;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.block.model.BlockModelPart;
import net.minecraft.client.renderer.block.model.BlockStateModel;
import net.minecraft.client.renderer.entity.DisplayRenderer;
import net.minecraft.client.renderer.entity.EntityRenderDispatcher;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.client.renderer.feature.ModelFeatureRenderer;
import net.minecraft.client.renderer.item.ClientItem;
import net.minecraft.client.renderer.item.ItemModel;
import net.minecraft.client.renderer.item.ItemModelResolver;
import net.minecraft.client.renderer.item.ItemStackRenderState;
import net.minecraft.client.renderer.rendertype.RenderSetup;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.client.renderer.special.SpecialModelRenderer;
import net.minecraft.client.renderer.state.CameraRenderState;
import net.minecraft.client.renderer.texture.SpriteContents;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.EntityRenderers;
import net.minecraft.client.entity.ClientMannequin;
import net.minecraft.world.entity.player.PlayerModelType;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.texture.TextureAtlas;
import net.minecraft.client.resources.model.AtlasManager;
import net.minecraft.client.resources.model.EquipmentAssetManager;
import net.minecraft.client.resources.model.ModelManager;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.LayeredRegistryAccess;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.server.packs.resources.ResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.FormattedCharSequence;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.Vec3;
import org.joml.Quaternionf;
import org.joml.Vector3fc;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.EntityType;
import sun.misc.Unsafe;

/**
 * Which model layers and textures each entity's renderer uses, asked of the game's own renderers
 * (DESIGN.md §3.8): built here without a GPU, from a context holding the real model set and
 * stand-ins for what only a running game has. Each entity is made in a {@link StubLevel} holding
 * the vanilla data pack's registries, its render state taken as the game takes it, and the
 * renderer's own {@code submit} run into a collector that notes every model it would draw: the
 * layer (or part of one), the render type and its texture.
 *
 * Output, one record a line: {@code renderer <entity> <layer>...} (the layers its renderer bakes);
 * {@code state <entity> <adult|baby>}, then a {@code model <layer> <part path or -> <render type>
 * <texture or -> <colour>} line for each model it draws (colour ARGB in hex, ffffffff untinted) and {@code other <what>} for anything else
 * ({@code item <item model> <display context>}, {@code block <state>}, {@code block_model <state> <render type> <texture>},
 * {@code custom <render type> <texture>}, text, …); {@code failed <entity> <what> <exception>} where the game couldn't be
 * asked.
 */
public final class EntityRenders {
	static final Unsafe UNSAFE = unsafe();
	static final Field DISPATCHER = field(EntityRenderer.class, EntityRenderDispatcher.class);
	static final Camera CAMERA = new Camera();

	/** The model set the renderers bake from, noting each layer they bake and the part it gave. */
	public static final class RecordingModelSet extends EntityModelSet {
		final List<String> baked = new ArrayList<>();
		public final Map<ModelPart, String> layerOf = new IdentityHashMap<>();

		public RecordingModelSet(Map<ModelLayerLocation, LayerDefinition> roots) {
			super(roots);
		}

		@Override
		public ModelPart bakeLayer(ModelLayerLocation location) {
			ModelPart root = super.bakeLayer(location);
			baked.add(location.toString());
			layerOf.put(root, location.toString());
			return root;
		}
	}

	/** Atlases without textures, each named as the game names it. */
	static final class NoAtlases extends AtlasManager {
		NoAtlases() {
			super(null, 0);
		}

		@Override
		public TextureAtlas getAtlasOrThrow(Identifier id) {
			try {
				for (Object config : (List<?>) staticField(AtlasManager.class, List.class).get(null)) {
					AtlasManager.AtlasConfig known = (AtlasManager.AtlasConfig) config;
					if (known.definitionLocation().equals(id)) {
						NoSprites atlas = allocate(NoSprites.class);
						field(TextureAtlas.class, Identifier.class).set(atlas, known.textureId());
						return atlas;
					}
				}
			} catch (IllegalAccessException e) {
				throw new IllegalStateException(e);
			}
			throw new IllegalArgumentException("no atlas " + id);
		}
	}

	/** An atlas whose sprites are only names: the atlas they're in, and their own. */
	static final class NoSprites extends TextureAtlas {
		NoSprites() {
			super(null);
		}

		@Override
		public TextureAtlasSprite getSprite(Identifier id) {
			try {
				SpriteContents contents = allocate(SpriteContents.class);
				field(SpriteContents.class, Identifier.class).set(contents, id);
				TextureAtlasSprite sprite = allocate(TextureAtlasSprite.class);
				field(TextureAtlasSprite.class, Identifier.class).set(sprite, location());
				field(TextureAtlasSprite.class, SpriteContents.class).set(sprite, contents);
				return sprite;
			} catch (IllegalAccessException e) {
				throw new IllegalStateException(e);
			}
		}
	}

	/** Item models that draw nothing but their own name, through {@link #NAMED_ITEM}. */
	static final class NoItemModels extends ModelManager {
		NoItemModels() {
			super(null, null, null);
		}

		@Override
		public ItemModel getItemModel(Identifier id) {
			return (state, stack, resolver, context, level, owner, seed) -> state.newLayer().setupSpecialModel(NAMED_ITEM, id);
		}

		@Override
		public ClientItem.Properties getItemProperties(Identifier id) {
			return ClientItem.Properties.DEFAULT;
		}
	}

	/** Notes the item model it stands in for, with the display context it's drawn in. */
	static final SpecialModelRenderer<Identifier> NAMED_ITEM = new SpecialModelRenderer<>() {
		@Override
		public void submit(Identifier model, ItemDisplayContext context, PoseStack pose, SubmitNodeCollector collector, int light, int overlay, boolean foil,
			int outline) {
			((Recorder) collector).draws().add("other item " + model + " " + context.getSerializedName());
		}

		@Override
		public void getExtents(Consumer<Vector3fc> extents) {}

		@Override
		public Identifier extractArgument(ItemStack stack) {
			return null;
		}
	};

	/** Block models that are only the state they stand for. */
	static final class NoBlockModels extends BlockRenderDispatcher {
		NoBlockModels() {
			super(null, null, null);
		}

		@Override
		public BlockStateModel getBlockModel(BlockState state) {
			return new NamedBlock(state);
		}
	}

	record NamedBlock(BlockState state) implements BlockStateModel {
		@Override
		public void collectParts(RandomSource random, List<BlockModelPart> parts) {}

		@Override
		public TextureAtlasSprite particleIcon() {
			return null;
		}
	}

	private EntityRenders() {}

	/** What renderers are built from: the real model set, and stand-ins for the rest. */
	public static EntityRendererProvider.Context context(RecordingModelSet models) {
		return new EntityRendererProvider.Context(
			// A dispatcher with no GPU behind it (and no camera but for displays, below). Item and
			// block models that are only their names (the 3DS has its own, baked from the same jar).
			// The jar's own assets, for what renderers read from them (villager hats' metadata).
			allocate(EntityRenderDispatcher.class), new ItemModelResolver(allocate(NoItemModels.class)), null, allocate(NoBlockModels.class),
			new MultiPackResourceManager(PackType.CLIENT_RESOURCES, List.of(ServerPacksSource.createVanillaPackSource())), models, new EquipmentAssetManager(),
			allocate(NoAtlases.class), null, null);
	}

	/** Every entity type's renderer provider, as `EntityRenderers` registers them. */
	@SuppressWarnings("unchecked")
	public static Map<EntityType<?>, EntityRendererProvider<?>> providers() throws IllegalAccessException {
		return (Map<EntityType<?>, EntityRendererProvider<?>>) staticField(EntityRenderers.class, Map.class).get(null);
	}

	/**
	 * Every entity type's renderer, as built from the real model set; and every part of every root
	 * they baked, named {@code <layer> <path or ->}, with the root it's under.
	 */
	public record Built(Map<EntityType<?>, EntityRenderer<?, ?>> renderers, Map<String, EntityRenderer<?, ?>> avatars,
		Map<ModelPart, String> partOf, Map<ModelPart, ModelPart> rootOf) {
		/** The layer a part was baked in. */
		public String layer(ModelPart part) {
			String name = partOf.get(part);
			return name == null ? null : name.substring(0, name.indexOf(' '));
		}
	}

	/** Builds every renderer, noting {@code renderer <entity> <layers>} (or why not) in `out`. */
	public static Built build(Map<ModelLayerLocation, LayerDefinition> roots, PrintWriter out) throws ReflectiveOperationException {
		RecordingModelSet models = new RecordingModelSet(roots);
		EntityRendererProvider.Context context = context(models);
		Map<EntityType<?>, EntityRenderer<?, ?>> renderers = new java.util.LinkedHashMap<>();
		for (Map.Entry<EntityType<?>, EntityRendererProvider<?>> entry : providers().entrySet()) {
			String id = id(entry.getKey());
			models.baked.clear();
			try {
				renderers.put(entry.getKey(), entry.getValue().create(context));
				out.println("renderer " + id + " " + String.join(" ", models.baked));
			} catch (Throwable e) {
				out.println("failed " + id + " renderer " + e);
				EntityGeometry.progress("No renderer for " + id + ": " + e);
			}
		}
		// The player's renderers (wide and slim arms) aren't among the providers: the game makes them apart.
		Map<String, EntityRenderer<?, ?>> avatars = new java.util.LinkedHashMap<>();
		models.baked.clear();
		@SuppressWarnings({"unchecked", "rawtypes"})
		Map<PlayerModelType, EntityRenderer<?, ?>> made = (Map) EntityRenderers.createAvatarRenderers(context);
		avatars.put("wide", made.get(PlayerModelType.WIDE));
		avatars.put("slim", made.get(PlayerModelType.SLIM));
		out.println("renderer minecraft:player " + String.join(" ", models.baked));
		// Every part of every baked root, so a part a renderer draws alone can be named.
		Map<ModelPart, String> partOf = new IdentityHashMap<>();
		Map<ModelPart, ModelPart> rootOf = new IdentityHashMap<>();
		for (Map.Entry<ModelPart, String> root : models.layerOf.entrySet()) {
			name(partOf, root.getKey(), root.getValue() + " -");
		}
		for (ModelPart root : models.layerOf.keySet()) {
			under(rootOf, root, root);
		}
		return new Built(renderers, avatars, partOf, rootOf);
	}

	@SuppressWarnings("unchecked")
	static void under(Map<ModelPart, ModelPart> rootOf, ModelPart root, ModelPart part) throws IllegalAccessException {
		rootOf.putIfAbsent(part, root);
		for (ModelPart child : ((Map<String, ModelPart>) EntityGeometry.CHILDREN.get(part)).values()) {
			under(rootOf, root, child);
		}
	}

	/** The entity models a renderer holds: in its own fields, its render layers', and records'. */
	public static List<EntityModel<?>> models(EntityRenderer<?, ?> renderer) throws IllegalAccessException {
		Set<Object> found = Collections.newSetFromMap(new IdentityHashMap<>());
		List<EntityModel<?>> models = new ArrayList<>();
		collect(renderer, found, models, true);
		return models;
	}

	static void collect(Object holder, Set<Object> found, List<EntityModel<?>> models, boolean layers) throws IllegalAccessException {
		for (Class<?> c = holder.getClass(); c != Object.class; c = c.getSuperclass()) {
			for (Field field : c.getDeclaredFields()) {
				if (Modifier.isStatic(field.getModifiers()) || field.getType().isPrimitive()) {
					continue;
				}
				field.setAccessible(true);
				Object value = field.get(holder);
				List<Object> values = new ArrayList<>();
				if (value instanceof Iterable<?> items) {
					items.forEach(values::add);
				} else if (value instanceof Map<?, ?> map) {
					values.addAll(map.values());
				} else {
					values.add(value);
				}
				for (Object item : values) {
					if (item instanceof EntityModel<?> model && found.add(model)) {
						models.add(model);
					} else if (layers && item instanceof RenderLayer<?, ?> layer && found.add(layer)) {
						collect(layer, found, models, false);
					} else if (item instanceof Record pair && found.add(pair)) {
						// Variants' models, kept in records (`AdultAndBabyModelPair`).
						collect(pair, found, models, layers);
					}
				}
			}
		}
	}

	static void write(PrintWriter out, Built built) throws ReflectiveOperationException {
		Map<EntityType<?>, EntityRenderer<?, ?>> renderers = built.renderers();
		Map<ModelPart, String> partOf = built.partOf();

		// Taking a render state asks the game a few things (its options, its player); a game that
		// never ran, with default options and no player, answers them.
		Minecraft game = allocate(Minecraft.class);
		staticField(Minecraft.class, Minecraft.class).set(null, game);
		// Options proper bind keys through GLFW; this one only has its settings, every one off
		// (entity shadows, which would read the blocks the stub level hasn't, among them).
		Options options = allocate(Options.class);
		for (Field setting : Options.class.getDeclaredFields()) {
			if (setting.getType() == OptionInstance.class && !Modifier.isStatic(setting.getModifiers())) {
				setting.setAccessible(true);
				setting.set(options, OptionInstance.createBoolean(setting.getName(), false));
			}
		}
		field(Minecraft.class, Options.class).set(game, options);
		// A window never opened, 0×0, for what's sized by it (the fishing line's width).
		field(Minecraft.class, Window.class).set(game, allocate(Window.class));

		EntityGeometry.progress("Loading the vanilla data pack's registries, for a stub level to make entities in");
		RegistryAccess registries = registries();
		StubLevel level = new StubLevel(registries,
			registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
		int asked = 0;
		for (Map.Entry<EntityType<?>, EntityRenderer<?, ?>> entry : renderers.entrySet()) {
			String id = id(entry.getKey());
			EntityGeometry.progress("Entity " + ++asked + "/" + renderers.size() + ": " + id);
			Entity entity;
			try {
				entity = entry.getKey().create(level, EntitySpawnReason.LOAD);
			} catch (Throwable e) {
				out.println("failed " + id + " entity " + e);
				continue;
			}
			if (entity == null) {
				out.println("failed " + id + " entity none");
				continue;
			}
			ask(out, id, "adult", entry.getValue(), entity, partOf);
			if (entity instanceof Mob mob && !mob.isBaby()) {
				try {
					mob.setBaby(true);
				} catch (Throwable e) {
					continue;
				}
				if (mob.isBaby()) {
					ask(out, id, "baby", entry.getValue(), entity, partOf);
				}
			}
		}
		askAvatars(out, built, level);
	}

	/** The player, drawn by each of its renderers, on a mannequin that wears the default skin. */
	static void askAvatars(PrintWriter out, Built built, StubLevel level) throws IllegalAccessException {
		for (Map.Entry<String, EntityRenderer<?, ?>> entry : built.avatars().entrySet()) {
			ask(out, "minecraft:player", entry.getKey(), entry.getValue(), new ClientMannequin(level, null) {
				// No name tags: nothing here has a camera to place one by.
				@Override
				public net.minecraft.network.chat.Component belowNameDisplay() {
					return null;
				}
			}, built.partOf());
		}
	}

	/** One state's draws: the renderer's own render state for the entity, submitted. */
	@SuppressWarnings({"unchecked", "rawtypes"})
	static void ask(PrintWriter out, String id, String label, EntityRenderer renderer, Entity entity, Map<ModelPart, String> partOf)
		throws IllegalAccessException {
		List<String> draws = new ArrayList<>();
		// Displays turn to face the camera, so they need one, at the origin looking south. Other
		// renderers ask for it only to place a name tag, which a new entity hasn't, and with a
		// camera would go on to ask the player (there is none) whether they can see it.
		EntityRenderDispatcher dispatcher = (EntityRenderDispatcher) DISPATCHER.get(renderer);
		dispatcher.camera = renderer instanceof DisplayRenderer ? CAMERA : null;
		try {
			EntityRenderState state = renderer.createRenderState(entity, 1.0F);
			renderer.submit(state, new PoseStack(), new Recorder(draws, partOf), new CameraRenderState());
		} catch (Throwable e) {
			out.println("failed " + id + " " + label + " " + e);
			if (System.getProperty("lcer.trace") != null) e.printStackTrace();
			EntityGeometry.progress("  " + label + " failed: " + e);
			return;
		}
		out.println("state " + id + " " + label);
		draws.forEach(out::println);
	}

	/** Names `part` and everything under it, `<layer> <path>`. */
	@SuppressWarnings("unchecked")
	public static void name(Map<ModelPart, String> partOf, ModelPart part, String name) {
		partOf.putIfAbsent(part, name);
		try {
			String prefix = name.endsWith(" -") ? name.substring(0, name.length() - 1) : name;
			for (Map.Entry<String, ModelPart> child : ((Map<String, ModelPart>) EntityGeometry.CHILDREN.get(part)).entrySet()) {
				name(partOf, child.getValue(), prefix + "/" + child.getKey());
			}
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
	}

	/** The vanilla data pack's registries, loaded as the game loads a world's (`WorldLoader`). */
	public static RegistryAccess registries() {
		ResourceManager data = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(ServerPacksSource.createVanillaPackSource()));
		LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
		List<Registry.PendingTags<?>> tags = TagLoader.loadTagsForExistingRegistries(data, layers.getLayer(RegistryLayer.STATIC));
		List<HolderLookup.RegistryLookup<?>> lookups =
			TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLDGEN), tags);
		RegistryAccess.Frozen worldgen = RegistryDataLoader.load(data, lookups, RegistryDataLoader.WORLDGEN_REGISTRIES);
		List<HolderLookup.RegistryLookup<?>> withWorldgen = java.util.stream.Stream.concat(lookups.stream(), worldgen.listRegistries()).toList();
		RegistryAccess.Frozen dimensions = RegistryDataLoader.load(data, withWorldgen, RegistryDataLoader.DIMENSION_REGISTRIES);
		LayeredRegistryAccess<RegistryLayer> loaded = layers.replaceFrom(RegistryLayer.WORLDGEN, worldgen, dimensions);
		tags.forEach(Registry.PendingTags::apply);
		return loaded.compositeAccess();
	}

	static String id(EntityType<?> type) {
		return BuiltInRegistries.ENTITY_TYPE.getKey(type).toString();
	}

	/** A render type's name and its first texture, read by type (remapping renames the fields). */
	static String describe(RenderType type) {
		try {
			Object setup = field(RenderType.class, RenderSetup.class).get(type);
			String name = (String) field(RenderType.class, String.class).get(type);
			Map<?, ?> textures = (Map<?, ?>) field(RenderSetup.class, Map.class).get(setup);
			String texture = "-";
			for (Object binding : textures.values()) {
				texture = field(binding.getClass(), Identifier.class).get(binding).toString();
				break;
			}
			return name + " " + texture;
		} catch (ReflectiveOperationException e) {
			throw new IllegalStateException(e);
		}
	}

	/** The class's one declared instance field of this type, opened for reading. */
	static Field field(Class<?> owner, Class<?> type) {
		Field found = null;
		for (Field field : owner.getDeclaredFields()) {
			if (field.getType() == type && !Modifier.isStatic(field.getModifiers())) {
				if (found != null) {
					throw new IllegalStateException(owner.getSimpleName() + " has more than one " + type.getSimpleName());
				}
				found = field;
			}
		}
		if (found == null) {
			throw new IllegalStateException(owner.getSimpleName() + " has no " + type.getSimpleName());
		}
		found.setAccessible(true);
		return found;
	}

	/** Notes what a renderer submits instead of drawing it. */
	record Recorder(List<String> draws, Map<ModelPart, String> partOf) implements SubmitNodeCollector {
		@Override
		public OrderedSubmitNodeCollector order(int order) {
			return this;
		}

		@Override
		public <S> void submitModel(Model<? super S> model, S state, PoseStack pose, RenderType type, int light, int overlay, int colour,
			TextureAtlasSprite sprite, int outline, ModelFeatureRenderer.CrumblingOverlay crumbling) {
			draws.add("model " + partOf.getOrDefault(model.root(), "? -") + " " + describe(type) + " " + Integer.toHexString(colour));
		}

		@Override
		public void submitModelPart(ModelPart part, PoseStack pose, RenderType type, int light, int overlay, TextureAtlasSprite sprite,
			boolean sheeted, boolean foil, int colour, ModelFeatureRenderer.CrumblingOverlay crumbling, int outline) {
			draws.add("model " + partOf.getOrDefault(part, "? -") + " " + describe(type) + " " + Integer.toHexString(colour));
		}

		@Override
		public void submitItem(PoseStack pose, ItemDisplayContext context, int light, int overlay, int outline, int[] tints, List<BakedQuad> quads,
			RenderType type, ItemStackRenderState.FoilType foil) {
			draws.add("other item");
		}

		@Override
		public void submitBlock(PoseStack pose, BlockState state, int light, int overlay, int outline) {
			draws.add("other block " + name(state));
		}

		@Override
		public void submitBlockModel(PoseStack pose, RenderType type, BlockStateModel model, float r, float g, float b, int light, int overlay, int outline) {
			draws.add("other block_model " + (model instanceof NamedBlock named ? name(named.state()) : "?") + " " + describe(type));
		}

		@Override
		public void submitMovingBlock(PoseStack pose, MovingBlockRenderState state) {
			draws.add("other moving_block");
		}

		@Override
		public void submitCustomGeometry(PoseStack pose, RenderType type, SubmitNodeCollector.CustomGeometryRenderer renderer) {
			draws.add("other custom " + describe(type));
		}

		@Override
		public void submitFlame(PoseStack pose, EntityRenderState state, Quaternionf rotation) {
			draws.add("other flame");
		}

		@Override
		public void submitLeash(PoseStack pose, EntityRenderState.LeashState leash) {
			draws.add("other leash");
		}

		@Override
		public void submitNameTag(PoseStack pose, Vec3 at, int light, Component name, boolean seeThrough, int colour, double distance, CameraRenderState camera) {}

		@Override
		public void submitText(PoseStack pose, float x, float y, FormattedCharSequence text, boolean shadow, Font.DisplayMode mode, int colour, int background,
			int light, int outline) {
			draws.add("other text");
		}

		@Override
		public void submitShadow(PoseStack pose, float radius, List<EntityRenderState.ShadowPiece> pieces) {}

		@Override
		public void submitParticleGroup(SubmitNodeCollector.ParticleGroupRenderer renderer) {
			draws.add("other particles");
		}
	}

	/** A block state as its blockstate file names it, `minecraft:hopper[enabled=true,facing=down]`. */
	static String name(BlockState state) {
		String id = BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString();
		// Item frames are drawn as fake states, owned by air, of blockstate files of their own.
		for (boolean glow : new boolean[] {false, true}) {
			for (boolean map : new boolean[] {false, true}) {
				if (state == BlockStateDefinitions.getItemFrameFakeState(glow, map)) {
					id = glow ? "minecraft:glow_item_frame" : "minecraft:item_frame";
				}
			}
		}
		return id + state.toString().substring(state.getBlock().toString().length());
	}

	/** The class's one static field of this type, opened for reading. */
	static Field staticField(Class<?> owner, Class<?> type) {
		Field found = null;
		for (Field field : owner.getDeclaredFields()) {
			if (field.getType() == type && Modifier.isStatic(field.getModifiers())) {
				if (found != null) {
					throw new IllegalStateException(owner.getSimpleName() + " has more than one static " + type.getSimpleName());
				}
				found = field;
			}
		}
		if (found == null) {
			throw new IllegalStateException(owner.getSimpleName() + " has no static " + type.getSimpleName());
		}
		found.setAccessible(true);
		return found;
	}

	/** An instance whose constructors never ran: for classes that would reach for the GPU. */
	@SuppressWarnings("unchecked")
	static <T> T allocate(Class<T> type) {
		try {
			return (T) UNSAFE.allocateInstance(type);
		} catch (InstantiationException e) {
			throw new IllegalStateException(e);
		}
	}

	static Unsafe unsafe() {
		try {
			Field field = Unsafe.class.getDeclaredField("theUnsafe");
			field.setAccessible(true);
			return (Unsafe) field.get(null);
		} catch (ReflectiveOperationException e) {
			throw new IllegalStateException(e);
		}
	}
}
