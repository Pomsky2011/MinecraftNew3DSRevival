package io.github.pomsky2011.n3dsr.vectors;

import io.github.pomsky2011.n3dsr.EntityGeometry;
import io.github.pomsky2011.n3dsr.EntityRenders;
import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.IdentityHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import net.minecraft.SharedConstants;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.EntityType;

/**
 * Parity vectors for procedural animation in n3dsr-pose (DESIGN.md §3.8, §11.2): every entity
 * model the renderers build (their main and baby models, and their render layers'), each posed
 * by its own {@code setupAnim} on 128 sampled render states, every part's pose afterwards. A render
 * state is the renderer's own kind, its {@code float}, {@code int} and {@code boolean} fields set from a
 * {@link Random} seeded by the sample's number (sample 0 leaves them as made). Floats as raw bits.
 * Development only; the output is Mojang-derived, so it goes in the gitignored assets/ folder.
 *
 * Output: {@code model <layer> <root part path, or -> <model class> <state class>}, then for each sample
 * {@code sample <n>}, a {@code set <field> <bits|integer|true|false>} line for each field (by
 * name), and a {@code pose <bits…> <shown>} line for each part from the model's root down, in the
 * helper's order; or {@code failed <n> <exception>}.
 *
 * Run from mod/: ./gradlew poseVectors
 */
public final class PoseVectors {
	static final int SAMPLES = 128;

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		Map<ModelLayerLocation, LayerDefinition> roots = LayerDefinitions.createRoots();
		EntityRenders.RecordingModelSet models = new EntityRenders.RecordingModelSet(roots);
		EntityRendererProvider.Context context = EntityRenders.context(models);
		try (PrintWriter geometry = new PrintWriter(Files.newBufferedWriter(out.resolve("geometry.txt")));
			PrintWriter poses = new PrintWriter(Files.newBufferedWriter(out.resolve("poses.txt")))) {
			for (Map.Entry<ModelLayerLocation, LayerDefinition> layer : roots.entrySet()) {
				geometry.println("layer " + layer.getKey());
				EntityGeometry.write(geometry, "", layer.getValue().bakeRoot());
			}
			// Every part of every baked layer, by name: some models are rooted below the layer's root.
			Map<ModelPart, String> partOf = new IdentityHashMap<>();
			// Each model once, with the first renderer found using it (whose state it's given).
			Set<String> seen = new LinkedHashSet<>();
			for (Map.Entry<EntityType<?>, EntityRendererProvider<?>> entry : EntityRenders.providers().entrySet()) {
				EntityRenderer<?, ?> renderer;
				try {
					renderer = entry.getValue().create(context);
				} catch (Throwable e) {
					continue;
				}
				for (Map.Entry<ModelPart, String> root : models.layerOf.entrySet()) {
					EntityRenders.name(partOf, root.getKey(), root.getValue() + " -");
				}
				for (EntityModel<?> model : models(renderer)) {
					String layer = partOf.get(model.root());
					String key = layer + " " + model.getClass().getName();
					if (layer != null && seen.add(key)) {
						pose(poses, layer, model, renderer);
					}
				}
			}
		}
	}

	@SuppressWarnings({"unchecked", "rawtypes"})
	static void pose(PrintWriter out, String layer, EntityModel model, EntityRenderer renderer) throws ReflectiveOperationException {
		Class<?> stateClass = renderer.createRenderState().getClass();
		out.println("model " + layer + " " + model.getClass().getSimpleName() + " " + stateClass.getSimpleName());
		List<Field> fields = inputs(stateClass);
		for (int sample = 0; sample < SAMPLES; sample++) {
			EntityRenderState state = renderer.createRenderState();
			List<String> sets = new ArrayList<>();
			if (sample > 0) {
				Random random = new Random(sample);
				for (Field field : fields) {
					if (field.getType() == boolean.class) {
						boolean value = random.nextBoolean();
						field.setBoolean(state, value);
						sets.add("set " + field.getName() + " " + value);
					} else if (field.getType() == int.class) {
						// Counters and timers mostly (a panda's sneeze), so small ones.
						int value = random.nextInt(40) - 5;
						field.setInt(state, value);
						sets.add("set " + field.getName() + " " + value);
					} else {
						// Small, angle-sized and tick-sized numbers in turn.
						float value = switch (sample % 3) {
							case 0 -> random.nextFloat() * 2.0F - 1.0F;
							case 1 -> random.nextFloat() * 360.0F - 180.0F;
							default -> random.nextFloat() * 10000.0F;
						};
						field.setFloat(state, value);
						sets.add("set " + field.getName() + " " + EntityGeometry.bits(value));
					}
				}
			}
			try {
				model.setupAnim(state);
			} catch (Throwable e) {
				out.println("failed " + sample + " " + e);
				continue;
			}
			out.println("sample " + sample);
			sets.forEach(out::println);
			AnimationVectors.write(out, model.root());
		}
	}

	/** The state's public float, int and boolean fields, from its class up, by name. */
	static List<Field> inputs(Class<?> stateClass) {
		List<Field> fields = new ArrayList<>();
		for (Class<?> c = stateClass; c != Object.class; c = c.getSuperclass()) {
			for (Field field : c.getDeclaredFields()) {
				int modifiers = field.getModifiers();
				if (Modifier.isPublic(modifiers) && !Modifier.isStatic(modifiers) && !Modifier.isFinal(modifiers)
					&& (field.getType() == float.class || field.getType() == int.class || field.getType() == boolean.class)) {
					fields.add(field);
				}
			}
		}
		fields.sort(Comparator.comparing(Field::getName));
		return fields;
	}

	/** The entity models a renderer holds: in its own fields, and in its render layers'. */
	static List<EntityModel<?>> models(EntityRenderer<?, ?> renderer) throws IllegalAccessException {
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
}
