package io.github.pomsky2011.lcer.vectors;

import io.github.pomsky2011.lcer.EntityRenders;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Random;
import java.util.Set;
import java.util.concurrent.atomic.AtomicLong;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.Mth;
import net.minecraft.world.attribute.EnvironmentAttribute;
import net.minecraft.world.attribute.EnvironmentAttributeSystem;
import net.minecraft.world.attribute.GaussianSampler;
import net.minecraft.world.attribute.SpatialAttributeInterpolator;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.dimension.DimensionType;
import net.minecraft.world.phys.Vec3;

/**
 * Parity vectors for lcer-core's sky environment (DESIGN.md §13, 2026-12-02): the game's own
 * EnvironmentAttributeSystem, built as a level builds it (the dimension's attributes, a layer for
 * each attribute biomes set, the dimension's timelines) over a made-up but fixed biome field, read
 * at times of day and positions through the game's own Gaussian sampler and spatial interpolator.
 * Also the visual attributes' defaults and how each clamps. Floats and colours as raw bits.
 * Development only; Mojang-derived, so in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew skyEnvironmentVectors
 */
public final class SkyEnvironmentVectors {
	static final String[] ATTRIBUTES = {
		"fog_color", "fog_start_distance", "fog_end_distance", "sky_fog_end_distance", "cloud_fog_end_distance",
		"water_fog_color", "water_fog_start_distance", "water_fog_end_distance", "sky_color", "sunrise_sunset_color",
		"cloud_color", "cloud_height", "sun_angle", "moon_angle", "star_angle", "moon_phase", "star_brightness",
		"sky_light_color", "sky_light_factor",
	};
	static final String[] DIMENSIONS = {"overworld", "the_nether", "the_end"};
	static final long[] TIMES = {0, 1, 100, 1000, 6000, 11000, 11867, 12600, 13000, 13670, 15000, 18000, 22330, 23000, 23999, 24000, 50000, 190000};

	static List<Holder.Reference<Biome>> biomes;

	/** The made-up biome field: the same arithmetic in lcer-core's test. */
	static Biome biomeAt(int x, int y, int z) {
		int hash = (x * 73856093) ^ (y * 19349663) ^ (z * 83492791);
		return biomes.get(Math.floorMod(hash, biomes.size())).value();
	}

	/** The audio attributes, read from the biome at the place (the game doesn't blend them). */
	static final String[] AUDIO = {"audio/background_music", "audio/music_volume", "audio/ambient_sounds"};

	static String sound(net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent> sound) {
		return sound.value().location().toString();
	}

	static String music(java.util.Optional<net.minecraft.sounds.Music> music) {
		return music.map(m -> sound(m.sound()) + ":" + m.minDelay() + ":" + m.maxDelay() + ":" + m.replaceCurrentMusic()).orElse("-");
	}

	static String show(Object v) {
		if (v instanceof net.minecraft.world.attribute.BackgroundMusic b) {
			return "music=" + music(b.defaultMusic()) + "," + music(b.creativeMusic()) + "," + music(b.underwaterMusic());
		}
		if (v instanceof net.minecraft.world.attribute.AmbientSounds a) {
			StringBuilder s = new StringBuilder("ambient=" + a.loop().map(SkyEnvironmentVectors::sound).orElse("-") + ",");
			s.append(a.mood().map(m -> sound(m.soundEvent()) + ":" + m.tickDelay() + ":" + m.blockSearchExtent() + ":"
				+ Long.toHexString(Double.doubleToRawLongBits(m.soundPositionOffset()))).orElse("-"));
			for (var addition : a.additions()) {
				s.append(",").append(sound(addition.soundEvent())).append(":").append(Long.toHexString(Double.doubleToRawLongBits(addition.tickChance())));
			}
			return s.toString();
		}
		if (v instanceof Float f) {
			return Integer.toHexString(Float.floatToRawIntBits(f));
		}
		if (v instanceof Integer i) {
			return Integer.toHexString(i);
		}
		if (v instanceof Enum<?> e) {
			return e.name().toLowerCase();
		}
		return v.toString();
	}

	@SuppressWarnings({"unchecked", "rawtypes"})
	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		RegistryAccess registries = EntityRenders.registries();
		biomes = new ArrayList<>(registries.lookupOrThrow(Registries.BIOME).listElements().toList());
		biomes.sort(Comparator.comparing(h -> h.key().identifier().toString()));
		Random random = new Random(42);
		double[][] positions = new double[24][3];
		for (double[] p : positions) {
			p[0] = Math.round((random.nextDouble() * 400 - 200) * 1000) / 1000.0;
			p[1] = Math.round((random.nextDouble() * 360 - 60) * 1000) / 1000.0;
			p[2] = Math.round((random.nextDouble() * 400 - 200) * 1000) / 1000.0;
		}
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("sky_environment.txt")))) {
			for (String name : ATTRIBUTES) {
				EnvironmentAttribute attribute = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getValue(Identifier.withDefaultNamespace("visual/" + name));
				w.println("default minecraft:visual/" + name + " " + show(attribute.defaultValue()));
				if (attribute.defaultValue() instanceof Float) {
					for (float input : new float[] {-5.0F, 0.0F, 0.5F, 3.0F, 100.0F, 1.0E9F}) {
						w.println("sanitize minecraft:visual/" + name + " " + show(input) + " " + show(attribute.sanitizeValue(input)));
					}
				}
			}
			for (String name : AUDIO) {
				EnvironmentAttribute attribute = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getValue(Identifier.withDefaultNamespace(name));
				w.println("default minecraft:" + name + " " + show(attribute.defaultValue()));
			}
			EnvironmentAttribute level = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getValue(Identifier.withDefaultNamespace("gameplay/sky_light_level"));
			w.println("default minecraft:gameplay/sky_light_level " + show(level.defaultValue()));
			for (float input : new float[] {-5.0F, 0.0F, 7.5F, 15.0F, 100.0F}) {
				w.println("sanitize minecraft:gameplay/sky_light_level " + show(input) + " " + show(level.sanitizeValue(input)));
			}
			Set<EnvironmentAttribute<?>> biomeAttributes = new LinkedHashSet<>();
			for (Holder.Reference<Biome> biome : biomes) {
				biomeAttributes.addAll(biome.value().getAttributes().keySet());
			}
			for (String dimensionName : DIMENSIONS) {
				DimensionType dimension = registries.lookupOrThrow(Registries.DIMENSION_TYPE)
					.getOrThrow(net.minecraft.resources.ResourceKey.create(Registries.DIMENSION_TYPE, Identifier.withDefaultNamespace(dimensionName)))
					.value();
				AtomicLong now = new AtomicLong();
				EnvironmentAttributeSystem.Builder builder = EnvironmentAttributeSystem.builder();
				builder.addConstantLayer(dimension.attributes());
				for (EnvironmentAttribute<?> attribute : biomeAttributes) {
					EnvironmentAttribute raw = attribute;
					builder.addPositionalLayer(raw, (object, vec3, interpolator) -> {
						if (interpolator != null && raw.isSpatiallyInterpolated()) {
							return interpolator.applyAttributeLayer(raw, object);
						}
						Vec3 v = (Vec3) vec3;
						return biomeAt(Mth.floor(v.x) >> 2, Mth.floor(v.y) >> 2, Mth.floor(v.z) >> 2).getAttributes().applyModifier(raw, object);
					});
				}
				dimension.timelines().forEach(holder -> builder.addTimelineLayer(holder, now::get));
				EnvironmentAttributeSystem system = builder.build();
				for (long time : TIMES) {
					now.set(time);
					for (double[] p : positions) {
						system.invalidateTickCache();
						Vec3 at = new Vec3(p[0], p[1], p[2]);
						SpatialAttributeInterpolator interpolator = new SpatialAttributeInterpolator();
						GaussianSampler.sample(at.scale(0.25), SkyEnvironmentVectors::biomeAtQuart, (weight, biome) -> interpolator.accumulate(weight, biome.value().getAttributes()));
						for (String name : ATTRIBUTES) {
							EnvironmentAttribute attribute = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getValue(Identifier.withDefaultNamespace("visual/" + name));
							Object value = system.getValue(attribute, at, interpolator);
							w.println("value " + dimensionName + " minecraft:visual/" + name + " " + time + " " + p[0] + " " + p[1] + " " + p[2] + " " + show(value));
						}
						for (String name : AUDIO) {
							EnvironmentAttribute attribute = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getValue(Identifier.withDefaultNamespace(name));
							w.println("value " + dimensionName + " minecraft:" + name + " " + time + " " + p[0] + " " + p[1] + " " + p[2] + " " + show(system.getValue(attribute, at, interpolator)));
						}
						EnvironmentAttribute lightLevel = level;
						w.println("value " + dimensionName + " minecraft:gameplay/sky_light_level " + time + " " + p[0] + " " + p[1] + " " + p[2] + " " + show(system.getValue(lightLevel, at, interpolator)));
					}
				}
			}
		}
	}

	/** `Level.getBiomeManager()::getNoiseBiomeAtQuart`'s stand-in: a holder for the interpolator. */
	static Holder<Biome> biomeAtQuart(int x, int y, int z) {
		int hash = (x * 73856093) ^ (y * 19349663) ^ (z * 83492791);
		return biomes.get(Math.floorMod(hash, biomes.size()));
	}
}
