package io.github.pomsky2011.n3dsr.vectors;

import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import java.io.InputStreamReader;
import java.io.PrintWriter;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import net.minecraft.SharedConstants;
import net.minecraft.client.renderer.block.model.BlockModelDefinition;
import net.minecraft.client.renderer.block.model.BlockStateModel;
import net.minecraft.client.renderer.block.model.SingleVariant;
import net.minecraft.client.renderer.block.model.VariantSelector;
import net.minecraft.client.renderer.block.model.multipart.Selector;
import net.minecraft.client.resources.model.WeightedVariants;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.Mth;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.Weighted;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateHolder;
import net.minecraft.world.level.block.state.properties.Property;

/**
 * Parity vectors for n3dsr-assets' model selection (DESIGN.md §3.7, §11.2): for every vanilla block
 * and every one of its states, which variant key or multipart parts the game's own matching takes,
 * and at a few positions which weighted choice each draws, from the game's position seed, random
 * and weighted list. The multipart draw (one nextLong, then each part reseeded with it) follows
 * MultiPartModel.collectParts, which only baked models have. Blocks whose getSeed isn't the
 * position's (doors, beds, double plants) are written with the plain position seed all the same.
 * Development only; the output is Mojang-derived, so it goes in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew modelSelectVectors
 */
public final class ModelSelectVectors {
	static final int[][] POSITIONS = {{0, 0, 0}, {1, 64, -3}, {123456, -60, -987654}, {-30000000, 320, 29999999}};

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path proof = Path.of(args[0]);
		Path out = Path.of(args[1]);
		String jar = JsonParser.parseString(Files.readString(proof)).getAsJsonObject()
			.getAsJsonObject("client_jar").get("path").getAsString();

		try (ZipFile zip = new ZipFile(jar); PrintWriter writer = new PrintWriter(Files.newBufferedWriter(out))) {
			writer.println("jar " + jar);
			for (Block block : BuiltInRegistries.BLOCK) {
				Identifier id = BuiltInRegistries.BLOCK.getKey(block);
				ZipEntry entry = zip.getEntry("assets/" + id.getNamespace() + "/blockstates/" + id.getPath() + ".json");
				if (entry == null) {
					continue;
				}
				BlockModelDefinition definition;
				try (Reader reader = new InputStreamReader(zip.getInputStream(entry), StandardCharsets.UTF_8)) {
					definition = BlockModelDefinition.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseReader(reader)).getOrThrow();
				}
				var states = block.getStateDefinition();

				List<String> keys = new ArrayList<>();
				List<BlockStateModel.Unbaked> keyModels = new ArrayList<>();
				List<Predicate<StateHolder<Block, BlockState>>> keyTests = new ArrayList<>();
				definition.simpleModels().ifPresent(s -> s.models().forEach((key, model) -> {
					keys.add(key);
					keyModels.add(model);
					keyTests.add(VariantSelector.predicate(states, key));
				}));
				List<Selector> parts = definition.multiPart().map(BlockModelDefinition.MultiPartDefinition::selectors).orElse(List.of());
				List<Predicate<BlockState>> partTests = new ArrayList<>();
				for (Selector part : parts) {
					partTests.add(part.instantiate(states));
				}

				for (BlockState state : states.getPossibleStates()) {
					StringBuilder line = new StringBuilder(id.toString()).append(' ').append(properties(state));
					int key = -1;
					for (int i = 0; i < keys.size(); i++) {
						if (keyTests.get(i).test(state)) {
							key = i;
							break;
						}
					}
					for (int[] p : POSITIONS) {
						RandomSource random = RandomSource.create();
						random.setSeed(Mth.getSeed(p[0], p[1], p[2]));
						line.append(' ');
						if (key >= 0) {
							line.append("v=").append(keys.get(key)).append(':').append(pick(keyModels.get(key), random));
						} else {
							List<String> taken = new ArrayList<>();
							long seed = random.nextLong();
							for (int i = 0; i < parts.size(); i++) {
								if (partTests.get(i).test(state)) {
									random.setSeed(seed);
									taken.add(i + ":" + pick(parts.get(i).variant(), random));
								}
							}
							line.append("m=").append(String.join(",", taken));
						}
					}
					writer.println(line);
				}
			}
		}
	}

	/** The state's properties as `a=b,c=d`, or `-` for none. */
	static String properties(BlockState state) {
		List<String> pairs = new ArrayList<>();
		for (Map.Entry<Property<?>, Comparable<?>> entry : state.getValues().entrySet()) {
			pairs.add(entry.getKey().getName() + "=" + name(entry.getKey(), entry.getValue()));
		}
		return pairs.isEmpty() ? "-" : String.join(",", pairs);
	}

	@SuppressWarnings("unchecked")
	static <T extends Comparable<T>> String name(Property<T> property, Comparable<?> value) {
		return property.getName((T) value);
	}

	/** The index in the file's list of the choice the game draws; a lone object draws nothing. */
	static int pick(BlockStateModel.Unbaked model, RandomSource random) {
		if (model instanceof SingleVariant.Unbaked) {
			return 0;
		}
		WeightedList<BlockStateModel.Unbaked> list = ((WeightedVariants.Unbaked) model).entries();
		BlockStateModel.Unbaked picked = list.getRandomOrThrow(random);
		List<Weighted<BlockStateModel.Unbaked>> entries = list.unwrap();
		for (int i = 0; i < entries.size(); i++) {
			if (entries.get(i).value() == picked) {
				return i;
			}
		}
		throw new IllegalStateException("the pick isn't in its list");
	}
}
