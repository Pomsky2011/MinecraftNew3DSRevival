package io.github.pomsky2011.n3dsr.vectors;

import io.github.pomsky2011.n3dsr.EntityAnimations;
import io.github.pomsky2011.n3dsr.EntityGeometry;
import io.github.pomsky2011.n3dsr.EntityRenders;
import java.io.PrintWriter;
import java.io.Writer;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import net.minecraft.SharedConstants;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.renderer.entity.EntityRenderer;
import net.minecraft.client.renderer.entity.EntityRenderers;
import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.entity.AnimationState;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.component.KineticWeapon;
import net.minecraft.core.Rotations;
import net.minecraft.world.entity.boss.enderdragon.DragonFlightHistory;
import net.minecraft.world.phys.Vec3;
import net.minecraft.client.renderer.item.ItemStackRenderState;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import java.util.IdentityHashMap;
import net.minecraft.client.renderer.entity.state.EntityRenderState;
import net.minecraft.server.Bootstrap;

/**
 * Parity vectors for procedural animation in n3dsr-pose (DESIGN.md §3.8, §11.2): every entity
 * model the renderers build (their main and baby models, and their render layers'), each posed
 * by its own {@code setupAnim} on 128 sampled render states, every part's pose afterwards; the
 * player's too (both arm widths), whose renderers the game keeps apart. A render state is the
 * renderer's own kind, its {@code float}, {@code double}, {@code int}, {@code boolean} and enum
 * fields set from a {@link Random} seeded by the sample's number (sample 0 leaves them as made),
 * and its animation states started in the last 6 seconds of its age, or stopped. Floats as raw bits.
 * Development only; the output is Mojang-derived, so it goes in the gitignored assets/ folder.
 *
 * Output: {@code model <layer> <root part path, or -> <model class> <state class>}, then for each sample
 * {@code sample <n>}, a {@code set <field> <bits|integer|true|false|constant|start tick|stopped>}
 * line for each field (by name), and a {@code pose <bits…> <shown>} line for each part from the model's root down, in the
 * helper's order; or {@code failed <n> <exception>}.
 *
 * Run from mod/: ./gradlew poseVectors
 */
public final class PoseVectors {
	static final int SAMPLES = 128;
	/** What a hand may hold: nothing, or an item models read (a spear's kinetic weapon). */
	static List<ItemStack> held;

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		held = new ArrayList<>(List.of(ItemStack.EMPTY));
		for (Item item : BuiltInRegistries.ITEM) {
			if (item.components().has(DataComponents.KINETIC_WEAPON)) {
				held.add(new ItemStack(item));
			}
		}
		Map<ModelLayerLocation, LayerDefinition> roots = LayerDefinitions.createRoots();
		EntityRenders.Built built = EntityRenders.build(roots, new PrintWriter(Writer.nullWriter()));
		try (PrintWriter geometry = new PrintWriter(Files.newBufferedWriter(out.resolve("geometry.txt")));
			PrintWriter poses = new PrintWriter(Files.newBufferedWriter(out.resolve("poses.txt")))) {
			for (Map.Entry<ModelLayerLocation, LayerDefinition> layer : roots.entrySet()) {
				geometry.println("layer " + layer.getKey());
				EntityGeometry.write(geometry, "", layer.getValue().bakeRoot());
			}
			// The keyframe animations the models play, as the helper writes them.
			try (PrintWriter animations = new PrintWriter(Files.newBufferedWriter(out.resolve("animations.txt")))) {
				List<String> notes = new ArrayList<>();
				EntityAnimations.write(animations, EntityAnimations.layers(built, notes), notes);
			}
			// Each model once, with the first renderer found using it (whose state it's given).
			Set<String> seen = new LinkedHashSet<>();
			for (EntityRenderer<?, ?> renderer : built.renderers().values()) {
				for (EntityModel<?> model : EntityRenders.models(renderer)) {
					String part = built.partOf().get(model.root());
					if (part != null && seen.add(part + " " + model.getClass().getName())) {
						pose(poses, part, model, renderer);
					}
				}
			}
			// The player's renderers (wide and slim arms), made as the game makes them, apart.
			EntityRenders.RecordingModelSet avatarModels = new EntityRenders.RecordingModelSet(roots);
			@SuppressWarnings({"unchecked", "rawtypes"})
			Map<?, EntityRenderer<?, ?>> avatars = (Map) EntityRenderers.createAvatarRenderers(EntityRenders.context(avatarModels));
			Map<ModelPart, String> avatarParts = new IdentityHashMap<>();
			for (Map.Entry<ModelPart, String> root : avatarModels.layerOf.entrySet()) {
				EntityRenders.name(avatarParts, root.getKey(), root.getValue() + " -");
			}
			for (EntityRenderer<?, ?> renderer : avatars.values()) {
				for (EntityModel<?> model : EntityRenders.models(renderer)) {
					String part = avatarParts.get(model.root());
					if (part != null && seen.add(part + " " + model.getClass().getName())) {
						pose(poses, part, model, renderer);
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
				List<Field> animations = new ArrayList<>();
				for (Field field : fields) {
					if (field.getType() == AnimationState.class) {
						animations.add(field);
					} else if (field.getType() == ItemStackRenderState.class) {
						// A hand's item as drawn: models only ask whether there is one.
						ItemStackRenderState item = (ItemStackRenderState) field.get(state);
						boolean held = random.nextBoolean();
						if (held) {
							item.newLayer();
						}
						sets.add("set " + name(field, fields) + " " + (held ? "held" : "empty"));
					} else if (field.getType() == DragonFlightHistory.class) {
						// Replayed: n recorded samples (the game's ring buffer of 64), each a height and a turn.
						DragonFlightHistory history = (DragonFlightHistory) field.get(state);
						int n = random.nextInt(80);
						StringBuilder records = new StringBuilder(" " + n);
						for (int k = 0; k < n; k++) {
							double y = random.nextDouble() * 40.0 - 20.0;
							float turn = random.nextFloat() * 720.0F - 360.0F;
							history.record(y, turn);
							records.append(' ').append(Long.toHexString(Double.doubleToRawLongBits(y))).append(' ').append(EntityGeometry.bits(turn));
						}
						sets.add("set " + name(field, fields) + records);
					} else if (field.getType() == float[].class) {
						// A few angles in a row (the wither's heads), each as the number fields are.
						float[] value = (float[]) field.get(state);
						for (int k = 0; k < value.length; k++) {
							value[k] = random.nextFloat() * 360.0F - 180.0F;
						}
						StringBuilder bits = new StringBuilder();
						for (float v : value) {
							bits.append(' ').append(EntityGeometry.bits(v));
						}
						sets.add("set " + name(field, fields) + bits);
					} else if (field.getType() == Vec3.class) {
						// A position or direction (a guardian's eye and target), in doubles; or none,
						// where the field starts out as none (so may be).
						boolean nullable = field.get(state) == null;
						Vec3 value = nullable && random.nextInt(4) == 0 ? null
							: new Vec3(random.nextDouble() * 20.0 - 10.0, random.nextDouble() * 20.0 - 10.0, random.nextDouble() * 20.0 - 10.0);
						field.set(state, value);
						sets.add("set " + name(field, fields) + " " + (value == null ? "null"
							: Long.toHexString(Double.doubleToRawLongBits(value.x)) + " " + Long.toHexString(Double.doubleToRawLongBits(value.y)) + " "
								+ Long.toHexString(Double.doubleToRawLongBits(value.z))));
					} else if (field.getType() == Rotations.class) {
						// An armor stand's limb: three angles in degrees.
						Rotations value = new Rotations(random.nextFloat() * 360.0F - 180.0F, random.nextFloat() * 360.0F - 180.0F,
							random.nextFloat() * 360.0F - 180.0F);
						field.set(state, value);
						sets.add("set " + name(field, fields) + " " + EntityGeometry.bits(value.x(), value.y(), value.z()));
					} else if (field.getType() == BlockState.class) {
						// A block carried (an enderman's), or none: models only ask whether there is one.
						BlockState value = random.nextBoolean() ? Blocks.GRASS_BLOCK.defaultBlockState() : null;
						field.set(state, value);
						sets.add("set " + name(field, fields) + " " + (value != null));
					} else if (field.getType() == ItemStack.class) {
						// Written as what models read of it: its kinetic weapon's numbers.
						ItemStack stack = held.get(random.nextInt(held.size()));
						field.set(state, stack);
						KineticWeapon kinetic = stack.get(DataComponents.KINETIC_WEAPON);
						sets.add("set " + name(field, fields) + " " + (stack.isEmpty() ? "empty" : kinetic == null ? "-" : kinetic.delayTicks() + " "
							+ ticks(kinetic.dismountConditions()) + " " + ticks(kinetic.knockbackConditions()) + " "
							+ ticks(kinetic.damageConditions()) + " " + EntityGeometry.bits(kinetic.forwardMovement())));
					} else if (field.getType().isEnum()) {
						Object[] constants = field.getType().getEnumConstants();
						Enum<?> value = (Enum<?>) constants[random.nextInt(constants.length)];
						field.set(state, value);
						sets.add("set " + name(field, fields) + " " + value.name());
					} else if (field.getType() == double.class) {
						double value = switch (sample % 3) {
							case 0 -> random.nextDouble() * 2.0 - 1.0;
							case 1 -> random.nextDouble() * 360.0 - 180.0;
							default -> random.nextDouble() * 10000.0;
						};
						field.setDouble(state, value);
						sets.add("set " + name(field, fields) + " " + Long.toHexString(Double.doubleToRawLongBits(value)));
					} else if (field.getType() == boolean.class) {
						boolean value = random.nextBoolean();
						field.setBoolean(state, value);
						sets.add("set " + name(field, fields) + " " + value);
					} else if (field.getType() == int.class) {
						// Counters and timers mostly (a panda's sneeze), so small ones.
						int value = random.nextInt(40) - 5;
						field.setInt(state, value);
						sets.add("set " + name(field, fields) + " " + value);
					} else {
						// Small, angle-sized and tick-sized numbers in turn.
						float value = switch (sample % 3) {
							case 0 -> random.nextFloat() * 2.0F - 1.0F;
							case 1 -> random.nextFloat() * 360.0F - 180.0F;
							default -> random.nextFloat() * 10000.0F;
						};
						field.setFloat(state, value);
						sets.add("set " + name(field, fields) + " " + EntityGeometry.bits(value));
					}
				}
				// Started within the last 120 ticks of the entity's age, so the samples fall inside
				// the animations (a third stopped).
				for (Field field : animations) {
					AnimationState animation = (AnimationState) field.get(state);
					if (random.nextInt(3) == 0) {
						animation.stop();
						sets.add("set " + name(field, fields) + " stopped");
					} else {
						int start = (int) state.ageInTicks - random.nextInt(120);
						animation.start(start);
						sets.add("set " + name(field, fields) + " " + start);
					}
				}
				sets.sort(Comparator.naturalOrder());
			}
			// The model's own running counters (a fox's leg motion), as they stand before this call.
			for (Class<?> c = model.getClass(); c != Object.class; c = c.getSuperclass()) {
				for (Field own : c.getDeclaredFields()) {
					if (own.getType() == float.class && !Modifier.isStatic(own.getModifiers()) && !Modifier.isFinal(own.getModifiers())) {
						own.setAccessible(true);
						sets.add("set @" + own.getName() + " " + EntityGeometry.bits(own.getFloat(model)));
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

	/**
	 * A field's name, or {@code <class>.<name>} where a subclass's field hides one of the same name
	 * (an armor stand's {@code yRot} and limb poses hide the living entity's).
	 */
	static String name(Field field, List<Field> fields) {
		long same = fields.stream().filter(f -> f.getName().equals(field.getName())).count();
		return same > 1 ? field.getDeclaringClass().getSimpleName() + "." + field.getName() : field.getName();
	}

	/** A condition's longest duration, or {@code -} for none. */
	static String ticks(java.util.Optional<KineticWeapon.Condition> condition) {
		return condition.map(c -> Integer.toString(c.maxDurationTicks())).orElse("-");
	}

	/** The state's public numbers, flags, enums and held items, and its animation states, from its class up, by name. */
	static List<Field> inputs(Class<?> stateClass) {
		List<Field> fields = new ArrayList<>();
		for (Class<?> c = stateClass; c != Object.class; c = c.getSuperclass()) {
			for (Field field : c.getDeclaredFields()) {
				int modifiers = field.getModifiers();
				Class<?> type = field.getType();
				if (!Modifier.isPublic(modifiers) || Modifier.isStatic(modifiers)) {
					continue;
				}
				boolean value = type == float.class || type == double.class || type == int.class || type == boolean.class || type.isEnum()
					|| type == ItemStack.class || type == Rotations.class || type == BlockState.class || type == Vec3.class || type == float[].class;
				if ((value && !Modifier.isFinal(modifiers)) || type == AnimationState.class || type == ItemStackRenderState.class
					|| type == DragonFlightHistory.class) {
					fields.add(field);
				}
			}
		}
		fields.sort(Comparator.comparing(Field::getName));
		return fields;
	}
}
