package io.github.pomsky2011.n3dsr.vectors;

import io.github.pomsky2011.n3dsr.EntityAnimations;
import io.github.pomsky2011.n3dsr.EntityGeometry;
import io.github.pomsky2011.n3dsr.EntityRenders;
import java.io.PrintWriter;
import java.io.Writer;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.client.animation.KeyframeAnimation;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.server.Bootstrap;

/**
 * Parity vectors for the keyframe animation player in n3dsr-pose (DESIGN.md §3.8, §11.2): the
 * animated models' geometry and the animations, written by the helper's own writers, then every
 * animation played by the game's KeyframeAnimation on each layer it's baked on, at a range of
 * times and strengths, every part's pose afterwards (floats as raw bits). Development only; the output is Mojang-derived, so it goes
 * in the gitignored assets/ folder.
 *
 * Run from mod/: ./gradlew animationVectors
 */
public final class AnimationVectors {
	static final long[] MILLIS = {0, 1, 77, 250, 333, 499, 500, 1000, 1234, 2500, 4999, 5000, 12345, 60000};
	static final float[] SCALES = {1.0F, 0.6F};

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Path out = Path.of(args[0]);
		Map<ModelLayerLocation, LayerDefinition> roots = LayerDefinitions.createRoots();
		try (PrintWriter geometry = new PrintWriter(Files.newBufferedWriter(out.resolve("geometry.txt")));
			PrintWriter animations = new PrintWriter(Files.newBufferedWriter(out.resolve("animations.txt")));
			PrintWriter poses = new PrintWriter(Files.newBufferedWriter(out.resolve("poses.txt")))) {
			for (Map.Entry<ModelLayerLocation, LayerDefinition> layer : roots.entrySet()) {
				geometry.println("layer " + layer.getKey());
				EntityGeometry.write(geometry, "", layer.getValue().bakeRoot());
			}
			List<String> notes = new ArrayList<>();
			EntityRenders.Built built = EntityRenders.build(roots, new PrintWriter(Writer.nullWriter()));
			Map<EntityAnimations.Named, List<String>> layers = EntityAnimations.layers(built, notes);
			EntityAnimations.write(animations, layers, notes);
			Map<String, LayerDefinition> byName = new HashMap<>();
			roots.forEach((location, definition) -> byName.put(location.toString(), definition));
			for (Map.Entry<EntityAnimations.Named, List<String>> entry : layers.entrySet()) {
				EntityAnimations.Named named = entry.getKey();
				for (String layer : entry.getValue()) {
					for (long millis : MILLIS) {
						for (float scale : SCALES) {
							ModelPart root = byName.get(layer).bakeRoot();
							KeyframeAnimation animation = named.definition().bake(root);
							animation.apply(millis, scale);
							poses.println("play " + named.label() + " " + layer + " " + millis + " " + EntityGeometry.bits(scale));
							write(poses, root);
						}
					}
				}
			}
		}
	}

	/** Every part's pose, whether it's shown, and whether its own cubes are skipped (its children still drawn), in the order the helper writes the parts. */
	@SuppressWarnings("unchecked")
	static void write(PrintWriter out, ModelPart part) throws ReflectiveOperationException {
		out.println("pose " + EntityGeometry.bits(part.x, part.y, part.z, part.xRot, part.yRot, part.zRot, part.xScale, part.yScale, part.zScale)
			+ " " + part.visible + " " + part.skipDraw);
		for (ModelPart child : ((Map<String, ModelPart>) EntityGeometry.CHILDREN.get(part)).values()) {
			write(out, child);
		}
	}
}
