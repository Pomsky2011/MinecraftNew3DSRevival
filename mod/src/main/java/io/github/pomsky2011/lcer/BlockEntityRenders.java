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
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.Vec3;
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
 * <matrix>}: a model (or one part of one) drawn with the sprite of an atlas (or {@code - -}, the
 * render type's texture whole), then a {@code pose <layer> <part path> <x y z xRot yRot zRot xScale
 * yScale zScale> <visible> <skipDraw>} line for each of its parts its {@code setupAnim} left off
 * its baked pose or hidden;</li>
 * <li>{@code text <x> <y> <colour> <light> <outline colour> <matrix>}: a line of text (signs; the
 * text itself is the world's, laid out by the 3DS);</li>
 * <li>{@code other <what>} for anything else (items, blocks, custom geometry).</li>
 * </ul>
 * Floats are raw bits in hex, colours ARGB in hex, matrices JOML's sixteen fields in their own order
 * ({@code m00 m01 m02 m03 m10 ... m33}, column by column). {@code failed <state> <exception>} where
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
				draws.forEach(out::println);
				states++;
			}
		}
		EntityGeometry.progress("Asked " + renderers.size() + " block entity renderers how " + states + " block states draw");
	}

	static String matrix(PoseStack pose) {
		Matrix4f m = pose.last().pose();
		return EntityGeometry.bits(m.m00(), m.m01(), m.m02(), m.m03(), m.m10(), m.m11(), m.m12(), m.m13(), m.m20(), m.m21(), m.m22(), m.m23(),
			m.m30(), m.m31(), m.m32(), m.m33());
	}

	static String sprite(TextureAtlasSprite sprite) {
		return sprite == null ? "- -" : sprite.atlasLocation() + " " + sprite.contents().name();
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
			for (ModelPart part : model.allParts()) {
				PartPose at = part.getInitialPose();
				boolean moved = part.x != at.x() || part.y != at.y() || part.z != at.z() || part.xRot != at.xRot() || part.yRot != at.yRot()
					|| part.zRot != at.zRot() || part.xScale != at.xScale() || part.yScale != at.yScale() || part.zScale != at.zScale();
				if (moved || !part.visible || part.skipDraw) {
					draws.add("pose " + named(part) + " "
						+ EntityGeometry.bits(part.x, part.y, part.z, part.xRot, part.yRot, part.zRot, part.xScale, part.yScale, part.zScale) + " "
						+ part.visible + " " + part.skipDraw);
				}
			}
		}

		@Override
		public void submitModelPart(ModelPart part, PoseStack pose, RenderType type, int light, int overlay, TextureAtlasSprite sprite,
			boolean sheeted, boolean foil, int colour, ModelFeatureRenderer.CrumblingOverlay crumbling, int outline) {
			draws.add("model " + named(part) + " " + EntityRenders.describe(type) + " " + sprite(sprite) + " "
				+ Integer.toHexString(colour) + " " + matrix(pose));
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
