package io.github.pomsky2011.lcer.vectors;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import io.github.pomsky2011.lcer.EntityRenders;
import java.io.InputStreamReader;
import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.TreeSet;
import java.util.concurrent.atomic.AtomicLong;
import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.attribute.AttributeTypes;
import net.minecraft.world.attribute.EnvironmentAttribute;
import net.minecraft.world.timeline.AttributeTrackSampler;
import net.minecraft.world.timeline.Timeline;

/**
 * Parity vectors for lcer-core's sky module (DESIGN.md §13, 2026-12-02): every track of every
 * timeline in the game's data, played by the game's own samplers (AttributeTrackSampler, with the
 * modifier the data names) onto a few base values, at the ticks of the keyframes and either side of
 * them, a spread of others, and times past the period. Floats and colours are written as raw bits.
 * Development only; the output is Mojang-derived, so it goes in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew skyVectors
 */
public final class SkyVectors {
	static final float[] FLOATS = {0.3F, 1.0E9F, -1.0E9F};
	static final int[] COLOURS = {0xFF78A7FF, 0xCCFFFFFF, 0x80336699};

	/** A time as the game's tick text: bits for numbers, the lowercased name for an enum. */
	static String show(Object v) {
		if (v instanceof Float f) {
			return Integer.toHexString(Float.floatToRawIntBits(f));
		}
		if (v instanceof Integer i) {
			return Integer.toHexString(i);
		}
		if (v instanceof Boolean b) {
			return b.toString();
		}
		if (v instanceof Enum<?> e) {
			return e.name().toLowerCase();
		}
		return v.toString();
	}

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		RegistryAccess registries = EntityRenders.registries();
		try (PrintWriter w = new PrintWriter(Files.newBufferedWriter(out.resolve("sky_timeline.txt")))) {
			for (Holder.Reference<Timeline> holder : registries.lookupOrThrow(Registries.TIMELINE).listElements().toList()) {
				String name = holder.key().identifier().toString();
				String file = "/data/" + holder.key().identifier().getNamespace() + "/timeline/" + holder.key().identifier().getPath() + ".json";
				JsonObject json;
				try (InputStreamReader in = new InputStreamReader(SkyVectors.class.getResourceAsStream(file))) {
					json = JsonParser.parseReader(in).getAsJsonObject();
				}
				int period = json.has("period_ticks") ? json.get("period_ticks").getAsInt() : 0;
				TreeSet<Long> times = new TreeSet<>();
				for (JsonElement track : json.getAsJsonObject("tracks").asMap().values()) {
					for (JsonElement key : track.getAsJsonObject().getAsJsonArray("keyframes")) {
						long ticks = key.getAsJsonObject().get("ticks").getAsLong();
						for (long d = -2; d <= 2; d++) {
							times.add(ticks + d);
						}
					}
				}
				long span = period > 0 ? period : 100000;
				for (long t = 0; t < span; t += period > 100000 ? 61 : 13) {
					times.add(t);
				}
				if (period > 0) {
					for (long t : List.of(span * 3 + 77, span * 7, span * 11 + span - 1, -5L, -span + 3)) {
						times.add(t);
					}
				}
				Timeline timeline = holder.value();
				for (EnvironmentAttribute<?> attribute : timeline.attributes()) {
					String attributeName = BuiltInRegistries.ENVIRONMENT_ATTRIBUTE.getKey(attribute).toString();
					write(w, name, attributeName, timeline, attribute, times);
				}
			}
		}
	}

	@SuppressWarnings({"unchecked", "rawtypes"})
	static void write(PrintWriter w, String timelineName, String attributeName, Timeline timeline, EnvironmentAttribute attribute, TreeSet<Long> times) {
		AtomicLong now = new AtomicLong();
		AttributeTrackSampler sampler = timeline.createTrackSampler(attribute, now::get);
		List<Object> bases;
		var type = attribute.type();
		if (type == AttributeTypes.FLOAT || type == AttributeTypes.ANGLE_DEGREES) {
			bases = List.of(FLOATS[0], FLOATS[1], FLOATS[2]);
		} else if (type == AttributeTypes.RGB_COLOR || type == AttributeTypes.ARGB_COLOR) {
			bases = List.of(COLOURS[0], COLOURS[1], COLOURS[2]);
		} else if (type == AttributeTypes.BOOLEAN) {
			bases = List.of(false, true);
		} else {
			bases = List.of(attribute.defaultValue());
		}
		int tick = 0;
		for (long time : times) {
			now.set(time);
			for (int b = 0; b < bases.size(); b++) {
				// A new tick id each call so the sampler doesn't hand back its cached value.
				Object v = sampler.applyTimeBased(bases.get(b), ++tick);
				w.println(timelineName + " " + attributeName + " " + time + " " + b + " " + show(v));
			}
		}
	}
}
