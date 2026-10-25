package io.github.pomsky2011.n3dsr;

import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.IdentityHashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.client.animation.KeyframeAnimation;
import net.minecraft.client.animation.AnimationChannel;
import net.minecraft.client.animation.AnimationDefinition;
import net.minecraft.client.animation.Keyframe;
import net.minecraft.client.animation.definitions.ArmadilloAnimation;
import net.minecraft.client.animation.definitions.BatAnimation;
import net.minecraft.client.animation.definitions.BreezeAnimation;
import net.minecraft.client.animation.definitions.CamelAnimation;
import net.minecraft.client.animation.definitions.CopperGolemAnimation;
import net.minecraft.client.animation.definitions.CreakingAnimation;
import net.minecraft.client.animation.definitions.FrogAnimation;
import net.minecraft.client.animation.definitions.NautilusAnimation;
import net.minecraft.client.animation.definitions.SnifferAnimation;
import net.minecraft.client.animation.definitions.WardenAnimation;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.renderer.entity.EntityRenderer;
import org.joml.Vector3fc;

/**
 * The keyframe animations (DESIGN.md §3.8): data the game builds in code, each named here by a
 * label of ours (which the game's own names, remapped at runtime, can't give). The layers each
 * plays on are the game's: every model the renderers build is searched for the animations it
 * baked. How they're played is reimplemented; only the keyframes come from the game.
 *
 * Output, one record a line, floats as raw bits in hex: {@code animation <label> <length in
 * seconds> <looping>}; {@code on <layer>} for each layer it plays on; for each of its channels
 * {@code channel <bone> <position|rotation|scale>}; and the channel's {@code keyframe <time> <pre
 * x y z> <post x y z> <linear|catmullrom>}. Vectors are as the game stores them: positions with y
 * flipped, rotations in radians, scales less one. And {@code note <text>} for what doesn't fit:
 * an animation a model bakes that isn't listed here, one listed that no model bakes, or one baked
 * on a part below its layer's root (whose bones our player would look up from the wrong part).
 */
public final class EntityAnimations {
	private EntityAnimations() {}

	public record Named(String label, AnimationDefinition definition) {}

	/** Each listed animation's layers, in list order, as the built models bake them. */
	public static Map<Named, List<String>> layers(EntityRenders.Built built, List<String> notes) throws ReflectiveOperationException {
		Map<Named, List<String>> layers = new LinkedHashMap<>();
		Map<AnimationDefinition, Named> named = new IdentityHashMap<>();
		for (Named animation : all()) {
			layers.put(animation, new ArrayList<>());
			named.put(animation.definition(), animation);
		}
		Field definitionOf = EntityRenders.field(KeyframeAnimation.class, AnimationDefinition.class);
		Field entriesOf = EntityRenders.field(KeyframeAnimation.class, List.class);
		for (EntityRenderer<?, ?> renderer : built.renderers().values()) {
			for (EntityModel<?> model : EntityRenders.models(renderer)) {
				String layer = built.layer(model.root());
				if (layer == null) {
					continue;
				}
				for (Class<?> c = model.getClass(); c != Object.class; c = c.getSuperclass()) {
					for (Field field : c.getDeclaredFields()) {
						if (field.getType() != KeyframeAnimation.class || Modifier.isStatic(field.getModifiers())) {
							continue;
						}
						field.setAccessible(true);
						KeyframeAnimation baked = (KeyframeAnimation) field.get(model);
						AnimationDefinition definition = (AnimationDefinition) definitionOf.get(baked);
						Named animation = named.get(definition);
						if (animation == null) {
							notes.add(layer + " bakes an animation not listed (" + model.getClass().getSimpleName() + "." + field.getName() + ")");
							continue;
						}
						// Our player looks bones up from the layer's root: the game's parts must be those.
						List<?> theirs = (List<?>) entriesOf.get(baked);
						List<?> ours = (List<?>) entriesOf.get(definition.bake(built.rootOf().get(model.root())));
						if (!sameParts(theirs, ours)) {
							notes.add(animation.label() + " is baked below " + layer + "'s root; left off it");
						} else if (!layers.get(animation).contains(layer)) {
							layers.get(animation).add(layer);
						}
					}
				}
			}
		}
		layers.forEach((animation, on) -> {
			if (on.isEmpty()) {
				notes.add(animation.label() + " is baked by no model");
			}
		});
		return layers;
	}

	static boolean sameParts(List<?> theirs, List<?> ours) throws IllegalAccessException {
		if (theirs.size() != ours.size()) {
			return false;
		}
		for (int i = 0; i < theirs.size(); i++) {
			Field part = EntityRenders.field(theirs.get(i).getClass(), ModelPart.class);
			if (part.get(theirs.get(i)) != part.get(ours.get(i))) {
				return false;
			}
		}
		return true;
	}

	public static List<Named> all() {
		return List.of(
			new Named("armadillo.roll_up", ArmadilloAnimation.ARMADILLO_ROLL_UP),
			new Named("armadillo.walk", ArmadilloAnimation.ARMADILLO_WALK),
			new Named("armadillo.peek", ArmadilloAnimation.ARMADILLO_PEEK),
			new Named("armadillo.roll_out", ArmadilloAnimation.ARMADILLO_ROLL_OUT),
			new Named("bat.resting", BatAnimation.BAT_RESTING),
			new Named("bat.flying", BatAnimation.BAT_FLYING),
			new Named("breeze.idle", BreezeAnimation.IDLE),
			new Named("breeze.shoot", BreezeAnimation.SHOOT),
			new Named("breeze.jump", BreezeAnimation.JUMP),
			new Named("breeze.inhale", BreezeAnimation.INHALE),
			new Named("breeze.slide", BreezeAnimation.SLIDE),
			new Named("breeze.slide_back", BreezeAnimation.SLIDE_BACK),
			new Named("camel.walk", CamelAnimation.CAMEL_WALK),
			new Named("camel.sit", CamelAnimation.CAMEL_SIT),
			new Named("camel.sit_pose", CamelAnimation.CAMEL_SIT_POSE),
			new Named("camel.standup", CamelAnimation.CAMEL_STANDUP),
			new Named("camel.dash", CamelAnimation.CAMEL_DASH),
			new Named("camel.idle", CamelAnimation.CAMEL_IDLE),
			new Named("copper_golem.walk", CopperGolemAnimation.COPPER_GOLEM_WALK),
			new Named("copper_golem.idle", CopperGolemAnimation.COPPER_GOLEM_IDLE),
			new Named("copper_golem.walk_item", CopperGolemAnimation.COPPER_GOLEM_WALK_ITEM),
			new Named("copper_golem.chest_item_drop", CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_ITEM_DROP),
			new Named("copper_golem.chest_item_nodrop", CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_ITEM_NODROP),
			new Named("copper_golem.chest_noitem_get", CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_NOITEM_GET),
			new Named("copper_golem.chest_noitem_noget", CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_NOITEM_NOGET),
			new Named("creaking.walk", CreakingAnimation.CREAKING_WALK),
			new Named("creaking.attack", CreakingAnimation.CREAKING_ATTACK),
			new Named("creaking.invulnerable", CreakingAnimation.CREAKING_INVULNERABLE),
			new Named("creaking.death", CreakingAnimation.CREAKING_DEATH),
			new Named("frog.croak", FrogAnimation.FROG_CROAK),
			new Named("frog.walk", FrogAnimation.FROG_WALK),
			new Named("frog.jump", FrogAnimation.FROG_JUMP),
			new Named("frog.tongue", FrogAnimation.FROG_TONGUE),
			new Named("frog.swim", FrogAnimation.FROG_SWIM),
			new Named("frog.idle_water", FrogAnimation.FROG_IDLE_WATER),
			new Named("nautilus.swimming", NautilusAnimation.SWIMMING),
			new Named("sniffer.baby_transform", SnifferAnimation.BABY_TRANSFORM),
			new Named("sniffer.sniffsniff", SnifferAnimation.SNIFFER_SNIFFSNIFF),
			new Named("sniffer.longsniff", SnifferAnimation.SNIFFER_LONGSNIFF),
			new Named("sniffer.walk", SnifferAnimation.SNIFFER_WALK),
			new Named("sniffer.sniff_search", SnifferAnimation.SNIFFER_SNIFF_SEARCH),
			new Named("sniffer.dig", SnifferAnimation.SNIFFER_DIG),
			new Named("sniffer.stand_up", SnifferAnimation.SNIFFER_STAND_UP),
			// SnifferAnimation.SNIFFER_BABY_FALL is defined, but no model bakes it (1.21.11).
			new Named("sniffer.happy", SnifferAnimation.SNIFFER_HAPPY),
			new Named("warden.emerge", WardenAnimation.WARDEN_EMERGE),
			new Named("warden.dig", WardenAnimation.WARDEN_DIG),
			new Named("warden.roar", WardenAnimation.WARDEN_ROAR),
			new Named("warden.sniff", WardenAnimation.WARDEN_SNIFF),
			new Named("warden.attack", WardenAnimation.WARDEN_ATTACK),
			new Named("warden.sonic_boom", WardenAnimation.WARDEN_SONIC_BOOM));
	}

	public static void write(PrintWriter out, Map<Named, List<String>> layers, List<String> notes) {
		notes.forEach(note -> out.println("note " + note));
		for (Map.Entry<Named, List<String>> entry : layers.entrySet()) {
			Named named = entry.getKey();
			AnimationDefinition definition = named.definition();
			out.println("animation " + named.label() + " " + EntityGeometry.bits(definition.lengthInSeconds()) + " " + definition.looping());
			entry.getValue().forEach(layer -> out.println("on " + layer));
			for (Map.Entry<String, List<AnimationChannel>> bone : definition.boneAnimations().entrySet()) {
				for (AnimationChannel channel : bone.getValue()) {
					out.println("channel " + bone.getKey() + " " + target(channel.target()));
					for (Keyframe keyframe : channel.keyframes()) {
						out.println("keyframe " + EntityGeometry.bits(keyframe.timestamp()) + " " + vector(keyframe.preTarget()) + " "
							+ vector(keyframe.postTarget()) + " " + interpolation(keyframe.interpolation()));
					}
				}
			}
		}
	}

	static String vector(Vector3fc v) {
		return EntityGeometry.bits(v.x(), v.y(), v.z());
	}

	static String target(AnimationChannel.Target target) {
		if (target == AnimationChannel.Targets.POSITION) {
			return "position";
		} else if (target == AnimationChannel.Targets.ROTATION) {
			return "rotation";
		} else if (target == AnimationChannel.Targets.SCALE) {
			return "scale";
		}
		throw new IllegalStateException("an animation target the game doesn't define");
	}

	static String interpolation(AnimationChannel.Interpolation interpolation) {
		if (interpolation == AnimationChannel.Interpolations.LINEAR) {
			return "linear";
		} else if (interpolation == AnimationChannel.Interpolations.CATMULLROM) {
			return "catmullrom";
		}
		throw new IllegalStateException("an interpolation the game doesn't define");
	}
}
