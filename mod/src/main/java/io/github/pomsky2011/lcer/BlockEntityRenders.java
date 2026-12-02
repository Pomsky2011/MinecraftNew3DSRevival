package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.lang.reflect.ParameterizedType;
import java.util.concurrent.CompletableFuture;
import com.mojang.authlib.minecraft.UserApiService;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Font;
import net.minecraft.client.gui.GlyphSource;
import net.minecraft.client.gui.font.glyphs.EffectGlyph;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.PartPose;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.renderer.OrderedSubmitNodeCollector;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.block.MovingBlockRenderState;
import net.minecraft.client.renderer.block.model.BakedQuad;
import net.minecraft.client.renderer.block.model.BlockStateModel;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderDispatcher;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderer;
import net.minecraft.client.renderer.blockentity.BlockEntityRendererProvider;
import net.minecraft.client.renderer.blockentity.BlockEntityRenderers;
import net.minecraft.client.renderer.blockentity.state.BlockEntityRenderState;
import net.minecraft.client.renderer.entity.EntityRenderDispatcher;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.client.renderer.feature.ModelFeatureRenderer;
import net.minecraft.client.renderer.item.ItemModelResolver;
import net.minecraft.client.renderer.item.ItemStackRenderState;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.client.renderer.state.CameraRenderState;
import net.minecraft.client.renderer.texture.TextureAtlas;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;
import net.minecraft.client.resources.model.AtlasManager;
import net.minecraft.client.resources.model.MaterialSet;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.FontDescription;
import net.minecraft.resources.Identifier;
import net.minecraft.util.FormattedCharSequence;
import net.minecraft.world.item.ItemDisplayContext;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.entity.SignBlockEntity;
import net.minecraft.world.item.DyeColor;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.Vec3;
import org.joml.Matrix3f;
import org.joml.Matrix4f;
import org.joml.Quaternionf;

/**
 * How each block state's block entity draws, asked of the game's own block entity renderers
 * (DESIGN.md §3.8): built as {@link EntityRenders} builds entity renderers (the real model set,
 * stand-ins for the rest), each block entity made at the origin of a {@link StubLevel} for every
 * state of its block, its render state taken as the game takes it and its renderer's
 * {@code submit} run into a collector that notes, with the pose stack's matrix, every model, part
 * and line of text it would draw.
 *
 * Output, one record a line: {@code renderer <block entity type> <layer>...} (the layers it bakes,
 * or {@code failed <type> renderer <exception>}); {@code state <block state>}, then for each draw:
 * <ul>
 * <li>{@code model <layer> <part path or -> <render type> <texture> <atlas> <sprite> <colour>
 * <matrix>}: a model (or one part of one) drawn with the sprite of an atlas, named by its
 * definition ({@code minecraft:chests}), or {@code - -}, the render type's texture whole, then a {@code pose <layer> <part path> <x y z xRot yRot zRot xScale
 * yScale zScale> <visible> <skipDraw>} line for each of its parts its {@code setupAnim} left off
 * its baked pose or hidden;</li>
 * <li>{@code text <x> <y> <colour> <light> <outline colour> <matrix>}: a line of text (signs; the
 * text itself is the world's, laid out by the 3DS);</li>
 * <li>{@code other <what>} for anything else (items, blocks, custom geometry).</li>
 * </ul>
 * A sign's state has a {@code sign <max line width> <line height>} line first (its text's box, in
 * text pixels). Before the states, {@code dye <name> <text colour> <texture colour>} for each dye.
 * Floats are raw bits in hex, colours ARGB in hex; a {@code <matrix>} is the pose: JOML's sixteen
 * fields in their own order ({@code m00 m01 m02 m03 m10 ... m33}, column by column), its property
 * flags in hex, the normal matrix's nine and whether its normals are trusted. With
 * {@code -Dlcer.vertices}, each model draw is followed by the vertices the game makes of it,
 * {@code v <x y z u v nx ny nz>}. {@code failed <state> <exception>} where
 * the game couldn't be asked.
 */
public final class BlockEntityRenders {
	private BlockEntityRenders() {}

	/** Sprites that are only names, the atlas they're in and their own. */
	static final MaterialSet NO_MATERIALS = material -> {
		EntityRenders.NoSprites atlas = EntityRenders.allocate(EntityRenders.NoSprites.class);
		try {
			EntityRenders.field(TextureAtlas.class, Identifier.class).set(atlas, material.atlasLocation());
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
		return atlas.getSprite(material.texture());
	};

	/** A font that has no glyphs: enough for signs' empty lines, which is all that's asked. */
	static Font noFont() {
		return new Font(new Font.Provider() {
			@Override
			public GlyphSource glyphs(FontDescription font) {
				throw new UnsupportedOperationException("no glyphs here");
			}

			@Override
			public EffectGlyph effect() {
				throw new UnsupportedOperationException("no glyphs here");
			}
		});
	}

	/** Every block entity type's renderer provider, as `BlockEntityRenderers` registers them. */
	@SuppressWarnings("unchecked")
	static Map<BlockEntityType<?>, BlockEntityRendererProvider<?, ?>> providers() throws IllegalAccessException {
		return (Map<BlockEntityType<?>, BlockEntityRendererProvider<?, ?>>) EntityRenders.staticField(BlockEntityRenderers.class, Map.class).get(null);
	}

	@SuppressWarnings({"unchecked", "rawtypes"})
	public static void write(Map<ModelLayerLocation, LayerDefinition> roots, PrintWriter out) throws ReflectiveOperationException {
		EntityRenders.RecordingModelSet models = new EntityRenders.RecordingModelSet(roots);
		BlockEntityRendererProvider.Context context = new BlockEntityRendererProvider.Context(
			EntityRenders.allocate(BlockEntityRenderDispatcher.class), EntityRenders.allocate(EntityRenders.NoBlockModels.class),
			new ItemModelResolver(EntityRenders.allocate(EntityRenders.NoItemModels.class)), null,
			EntityRenders.allocate(EntityRenderDispatcher.class), models, noFont(), NO_MATERIALS, null);
		Map<BlockEntityType<?>, BlockEntityRenderer> renderers = new LinkedHashMap<>();
		for (Map.Entry<BlockEntityType<?>, BlockEntityRendererProvider<?, ?>> entry : providers().entrySet()) {
			String id = BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(entry.getKey()).toString();
			models.baked.clear();
			try {
				renderers.put(entry.getKey(), entry.getValue().create(context));
				out.println("renderer " + id + " " + String.join(" ", models.baked));
			} catch (Throwable e) {
				out.println("failed " + id + " renderer " + e);
				EntityGeometry.progress("No block entity renderer for " + id + ": " + e);
			}
		}
		Map<ModelPart, String> partOf = new IdentityHashMap<>();
		// Signs ask the game whether text is filtered: an offline player's properties, which say no.
		Minecraft game = Minecraft.getInstance();
		for (Field field : Minecraft.class.getDeclaredFields()) {
			if (field.getType() == CompletableFuture.class && field.getGenericType() instanceof ParameterizedType type
				&& type.getActualTypeArguments()[0] == UserApiService.UserProperties.class) {
				field.setAccessible(true);
				field.set(game, CompletableFuture.completedFuture(UserApiService.OFFLINE_PROPERTIES));
			}
		}

		// Each dye's colours: what sign text and banner patterns are tinted by.
		for (DyeColor dye : DyeColor.values()) {
			out.println("dye " + dye.getName() + " " + Integer.toHexString(dye.getTextColor()) + " " + Integer.toHexString(dye.getTextureDiffuseColor()));
		}
		var registries = EntityRenders.registries();
		StubLevel level = new StubLevel(registries,
			registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
		int states = 0;
		for (Block block : BuiltInRegistries.BLOCK) {
			if (!(block instanceof EntityBlock maker)) {
				continue;
			}
			for (BlockState state : block.getStateDefinition().getPossibleStates()) {
				String name = EntityRenders.name(state);
				BlockEntity entity;
				try {
					entity = maker.newBlockEntity(BlockPos.ZERO, state);
				} catch (Throwable e) {
					out.println("failed " + name + " entity " + e);
					continue;
				}
				if (entity == null) {
					continue;
				}
				BlockEntityRenderer renderer = renderers.get(entity.getType());
				if (renderer == null) {
					continue;
				}
				List<String> draws = new ArrayList<>();
				try {
					entity.setLevel(level);
					BlockEntityRenderState render = renderer.createRenderState();
					renderer.extractRenderState(entity, render, 0.0F, Vec3.ZERO, null);
					renderer.submit(render, new PoseStack(), new Recorder(draws, partOf, models), new CameraRenderState());
				} catch (Throwable e) {
					out.println("failed " + name + " " + e);
					if (System.getProperty("lcer.trace") != null) e.printStackTrace();
					continue;
				}
				out.println("state " + name);
				if (entity instanceof SignBlockEntity sign) {
					out.println("sign " + sign.getMaxTextLineWidth() + " " + sign.getTextLineHeight());
				}
				draws.forEach(out::println);
				states++;
			}
		}
		EntityGeometry.progress("Asked " + renderers.size() + " block entity renderers how " + states + " block states draw");
	}

	/** {@code PoseStack.Pose}'s one boolean: whether its normals need no normalising. */
	static final Field TRUSTED = EntityRenders.field(PoseStack.Pose.class, boolean.class);
	/** Set (the {@code vectors} task sets it) to note the vertices each draw makes, for the parity test. */
	static final boolean VERTICES = System.getProperty("lcer.vertices") != null;

	/**
	 * Where a draw goes: the pose matrix and its JOML property flags (which pick JOML's arithmetic
	 * paths), the normal matrix ({@code m00 m01 m02 m10 ... m22}) and whether its normals are trusted.
	 */
	static String matrix(PoseStack pose) {
		Matrix4f m = pose.last().pose();
		Matrix3f n = pose.last().normal();
		try {
			return EntityGeometry.bits(m.m00(), m.m01(), m.m02(), m.m03(), m.m10(), m.m11(), m.m12(), m.m13(), m.m20(), m.m21(), m.m22(), m.m23(),
				m.m30(), m.m31(), m.m32(), m.m33()) + " " + Integer.toHexString(m.properties()) + " "
				+ EntityGeometry.bits(n.m00(), n.m01(), n.m02(), n.m10(), n.m11(), n.m12(), n.m20(), n.m21(), n.m22()) + " "
				+ TRUSTED.getBoolean(pose.last());
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
	}

	/** Notes each vertex, {@code v <x y z u v nx ny nz>}, as the model makes them (before any sprite's own UVs). */
	record Vertices(List<String> draws) implements VertexConsumer {
		@Override
		public void addVertex(float x, float y, float z, int colour, float u, float v, int overlay, int light, float nx, float ny, float nz) {
			draws.add("v " + EntityGeometry.bits(x, y, z, u, v, nx, ny, nz));
		}

		@Override
		public VertexConsumer addVertex(float x, float y, float z) {
			throw new UnsupportedOperationException();
		}

		@Override
		public VertexConsumer setColor(int r, int g, int b, int a) {
			return this;
		}

		@Override
		public VertexConsumer setColor(int colour) {
			return this;
		}

		@Override
		public VertexConsumer setUv(float u, float v) {
			return this;
		}

		@Override
		public VertexConsumer setUv1(int u, int v) {
			return this;
		}

		@Override
		public VertexConsumer setUv2(int u, int v) {
			return this;
		}

		@Override
		public VertexConsumer setNormal(float x, float y, float z) {
			return this;
		}

		@Override
		public VertexConsumer setLineWidth(float width) {
			return this;
		}
	}

	/** A copy of where `pose` is now, as the game's submit storage keeps it. */
	static PoseStack at(PoseStack pose) {
		PoseStack copy = new PoseStack();
		copy.last().set(pose.last());
		return copy;
	}

	/** A sprite as {@code <atlas> <sprite>}, the atlas by its definition's id ({@code minecraft:chests}), as lcer-build names atlases. */
	static String sprite(TextureAtlasSprite sprite) {
		if (sprite == null) {
			return "- -";
		}
		String atlas = sprite.atlasLocation().toString();
		try {
			for (Object config : (List<?>) EntityRenders.staticField(AtlasManager.class, List.class).get(null)) {
				AtlasManager.AtlasConfig known = (AtlasManager.AtlasConfig) config;
				if (known.textureId().equals(sprite.atlasLocation())) {
					atlas = known.definitionLocation().toString();
				}
			}
		} catch (IllegalAccessException e) {
			throw new IllegalStateException(e);
		}
		return atlas + " " + sprite.contents().name();
	}

	/** Notes what a renderer submits, with where, instead of drawing it. */
	record Recorder(List<String> draws, Map<ModelPart, String> partOf, EntityRenders.RecordingModelSet models) implements SubmitNodeCollector {
		@Override
		public OrderedSubmitNodeCollector order(int order) {
			return this;
		}

		/** A part's name; roots some renderers bake only when first asked for (skulls) named then. */
		String named(ModelPart part) {
			if (!partOf.containsKey(part)) {
				for (Map.Entry<ModelPart, String> root : models.layerOf.entrySet()) {
					if (!partOf.containsKey(root.getKey())) {
						EntityRenders.name(partOf, root.getKey(), root.getValue() + " -");
					}
				}
			}
			return partOf.getOrDefault(part, "? -");
		}

		@Override
		@SuppressWarnings({"unchecked", "rawtypes"})
		public <S> void submitModel(Model<? super S> model, S state, PoseStack pose, RenderType type, int light, int overlay, int colour,
			TextureAtlasSprite sprite, int outline, ModelFeatureRenderer.CrumblingOverlay crumbling) {
			draws.add("model " + named(model.root()) + " " + EntityRenders.describe(type) + " " + sprite(sprite) + " "
				+ Integer.toHexString(colour) + " " + matrix(pose));
			// Posed as the game poses it when it draws.
			((Model) model).setupAnim(state);
			model.allParts().forEach(this::pose);
			if (VERTICES) {
				model.renderToBuffer(at(pose), new Vertices(draws), light, overlay, colour);
			}
		}

		/** A `pose` line for a part moved off its baked pose or hidden. */
		void pose(ModelPart part) {
			PartPose at = part.getInitialPose();
			boolean moved = part.x != at.x() || part.y != at.y() || part.z != at.z() || part.xRot != at.xRot() || part.yRot != at.yRot()
				|| part.zRot != at.zRot() || part.xScale != at.xScale() || part.yScale != at.yScale() || part.zScale != at.zScale();
			if (moved || !part.visible || part.skipDraw) {
				draws.add("pose " + named(part) + " "
					+ EntityGeometry.bits(part.x, part.y, part.z, part.xRot, part.yRot, part.zRot, part.xScale, part.yScale, part.zScale) + " "
					+ part.visible + " " + part.skipDraw);
			}
		}

		@Override
		public void submitModelPart(ModelPart part, PoseStack pose, RenderType type, int light, int overlay, TextureAtlasSprite sprite,
			boolean sheeted, boolean foil, int colour, ModelFeatureRenderer.CrumblingOverlay crumbling, int outline) {
			draws.add("model " + named(part) + " " + EntityRenders.describe(type) + " " + sprite(sprite) + " "
				+ Integer.toHexString(colour) + " " + matrix(pose));
			part.getAllParts().forEach(this::pose);
			if (VERTICES) {
				part.render(at(pose), new Vertices(draws), light, overlay, colour);
			}
		}

		@Override
		public void submitItem(PoseStack pose, ItemDisplayContext context, int light, int overlay, int outline, int[] tints, List<BakedQuad> quads,
			RenderType type, ItemStackRenderState.FoilType foil) {
			draws.add("other item");
		}

		@Override
		public void submitBlock(PoseStack pose, BlockState state, int light, int overlay, int outline) {
			draws.add("other block " + EntityRenders.name(state));
		}

		@Override
		public void submitBlockModel(PoseStack pose, RenderType type, BlockStateModel model, float r, float g, float b, int light, int overlay,
			int outline) {
			draws.add("other block_model " + (model instanceof EntityRenders.NamedBlock named ? EntityRenders.name(named.state()) : "?"));
		}

		@Override
		public void submitMovingBlock(PoseStack pose, MovingBlockRenderState state) {
			draws.add("other moving_block");
		}

		@Override
		public void submitCustomGeometry(PoseStack pose, RenderType type, SubmitNodeCollector.CustomGeometryRenderer renderer) {
			draws.add("other custom " + EntityRenders.describe(type));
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
		public void submitNameTag(PoseStack pose, Vec3 at, int light, Component name, boolean seeThrough, int colour, double distance,
			CameraRenderState camera) {}

		@Override
		public void submitText(PoseStack pose, float x, float y, FormattedCharSequence text, boolean shadow, Font.DisplayMode mode, int colour,
			int background, int light, int outline) {
			draws.add("text " + EntityGeometry.bits(x, y) + " " + Integer.toHexString(colour) + " " + Integer.toHexString(light) + " "
				+ Integer.toHexString(outline) + " " + matrix(pose));
		}

		@Override
		public void submitShadow(PoseStack pose, float radius, List<EntityRenderState.ShadowPiece> pieces) {}

		@Override
		public void submitParticleGroup(SubmitNodeCollector.ParticleGroupRenderer renderer) {
			draws.add("other particles");
		}
	}
}
