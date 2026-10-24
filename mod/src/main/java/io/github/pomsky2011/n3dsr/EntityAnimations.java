package io.github.pomsky2011.n3dsr;

import java.io.PrintWriter;
import java.util.List;
import java.util.Map;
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
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelLayers;
import org.joml.Vector3fc;

/**
 * The keyframe animations (DESIGN.md §3.8): data the game builds in code, each named here by a
 * label of ours (which the game's own names, remapped at runtime, can't give) with the model layer
 * it animates. How they're played is reimplemented; only the keyframes come from the game.
 *
 * Output, one record a line, floats as raw bits in hex: {@code animation <label> <layer> <length in
 * seconds> <looping>}; for each of its channels {@code channel <bone> <position|rotation|scale>};
 * and the channel's {@code keyframe <time> <pre x y z> <post x y z> <linear|catmullrom>}. Vectors
 * are as the game stores them: positions with y flipped, rotations in radians, scales less one.
 */
public final class EntityAnimations {
	private EntityAnimations() {}

	public record Named(String label, ModelLayerLocation layer, AnimationDefinition definition) {}

	public static List<Named> all() {
		return List.of(
			new Named("armadillo.roll_up", ModelLayers.ARMADILLO, ArmadilloAnimation.ARMADILLO_ROLL_UP),
			new Named("armadillo.walk", ModelLayers.ARMADILLO, ArmadilloAnimation.ARMADILLO_WALK),
			new Named("armadillo.peek", ModelLayers.ARMADILLO, ArmadilloAnimation.ARMADILLO_PEEK),
			new Named("armadillo.roll_out", ModelLayers.ARMADILLO, ArmadilloAnimation.ARMADILLO_ROLL_OUT),
			new Named("bat.resting", ModelLayers.BAT, BatAnimation.BAT_RESTING),
			new Named("bat.flying", ModelLayers.BAT, BatAnimation.BAT_FLYING),
			new Named("breeze.idle", ModelLayers.BREEZE, BreezeAnimation.IDLE),
			new Named("breeze.shoot", ModelLayers.BREEZE, BreezeAnimation.SHOOT),
			new Named("breeze.jump", ModelLayers.BREEZE, BreezeAnimation.JUMP),
			new Named("breeze.inhale", ModelLayers.BREEZE, BreezeAnimation.INHALE),
			new Named("breeze.slide", ModelLayers.BREEZE, BreezeAnimation.SLIDE),
			new Named("breeze.slide_back", ModelLayers.BREEZE, BreezeAnimation.SLIDE_BACK),
			new Named("camel.walk", ModelLayers.CAMEL, CamelAnimation.CAMEL_WALK),
			new Named("camel.sit", ModelLayers.CAMEL, CamelAnimation.CAMEL_SIT),
			new Named("camel.sit_pose", ModelLayers.CAMEL, CamelAnimation.CAMEL_SIT_POSE),
			new Named("camel.standup", ModelLayers.CAMEL, CamelAnimation.CAMEL_STANDUP),
			new Named("camel.dash", ModelLayers.CAMEL, CamelAnimation.CAMEL_DASH),
			new Named("camel.idle", ModelLayers.CAMEL, CamelAnimation.CAMEL_IDLE),
			new Named("copper_golem.walk", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_WALK),
			new Named("copper_golem.idle", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_IDLE),
			new Named("copper_golem.walk_item", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_WALK_ITEM),
			new Named("copper_golem.chest_item_drop", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_ITEM_DROP),
			new Named("copper_golem.chest_item_nodrop", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_ITEM_NODROP),
			new Named("copper_golem.chest_noitem_get", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_NOITEM_GET),
			new Named("copper_golem.chest_noitem_noget", ModelLayers.COPPER_GOLEM, CopperGolemAnimation.COPPER_GOLEM_CHEST_INTERACTION_NOITEM_NOGET),
			new Named("creaking.walk", ModelLayers.CREAKING, CreakingAnimation.CREAKING_WALK),
			new Named("creaking.attack", ModelLayers.CREAKING, CreakingAnimation.CREAKING_ATTACK),
			new Named("creaking.invulnerable", ModelLayers.CREAKING, CreakingAnimation.CREAKING_INVULNERABLE),
			new Named("creaking.death", ModelLayers.CREAKING, CreakingAnimation.CREAKING_DEATH),
			new Named("frog.croak", ModelLayers.FROG, FrogAnimation.FROG_CROAK),
			new Named("frog.walk", ModelLayers.FROG, FrogAnimation.FROG_WALK),
			new Named("frog.jump", ModelLayers.FROG, FrogAnimation.FROG_JUMP),
			new Named("frog.tongue", ModelLayers.FROG, FrogAnimation.FROG_TONGUE),
			new Named("frog.swim", ModelLayers.FROG, FrogAnimation.FROG_SWIM),
			new Named("frog.idle_water", ModelLayers.FROG, FrogAnimation.FROG_IDLE_WATER),
			new Named("nautilus.swimming", ModelLayers.NAUTILUS, NautilusAnimation.SWIMMING),
			new Named("sniffer.baby_transform", ModelLayers.SNIFFER, SnifferAnimation.BABY_TRANSFORM),
			new Named("sniffer.sniffsniff", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_SNIFFSNIFF),
			new Named("sniffer.longsniff", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_LONGSNIFF),
			new Named("sniffer.walk", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_WALK),
			new Named("sniffer.sniff_search", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_SNIFF_SEARCH),
			new Named("sniffer.dig", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_DIG),
			new Named("sniffer.stand_up", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_STAND_UP),
			new Named("sniffer.baby_fall", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_BABY_FALL),
			new Named("sniffer.happy", ModelLayers.SNIFFER, SnifferAnimation.SNIFFER_HAPPY),
			new Named("warden.emerge", ModelLayers.WARDEN, WardenAnimation.WARDEN_EMERGE),
			new Named("warden.dig", ModelLayers.WARDEN, WardenAnimation.WARDEN_DIG),
			new Named("warden.roar", ModelLayers.WARDEN, WardenAnimation.WARDEN_ROAR),
			new Named("warden.sniff", ModelLayers.WARDEN, WardenAnimation.WARDEN_SNIFF),
			new Named("warden.attack", ModelLayers.WARDEN, WardenAnimation.WARDEN_ATTACK),
			new Named("warden.sonic_boom", ModelLayers.WARDEN, WardenAnimation.WARDEN_SONIC_BOOM));
	}

	public static void write(PrintWriter out) {
		for (Named named : all()) {
			AnimationDefinition definition = named.definition();
			out.println("animation " + named.label() + " " + named.layer() + " "
				+ EntityGeometry.bits(definition.lengthInSeconds()) + " " + definition.looping());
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
