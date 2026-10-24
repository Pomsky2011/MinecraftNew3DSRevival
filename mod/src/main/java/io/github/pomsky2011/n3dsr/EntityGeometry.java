package io.github.pomsky2011.n3dsr;

import java.io.PrintWriter;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.client.model.geom.LayerDefinitions;
import net.minecraft.client.model.geom.ModelLayerLocation;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.builders.LayerDefinition;
import net.minecraft.server.Bootstrap;

/**
 * The entity models' geometry, which the game has only as code (DESIGN.md §3.8): run by
 * n3dsr-build on a JVM, outside Fabric, against Fabric's intermediary copy of the game. Bakes every
 * layer LayerDefinitions.createRoots() defines and writes its part tree: each part's pose, and each
 * cube's faces as the game draws them (positions in model pixels, UVs already over the texture's
 * size). Floats as raw bits, in hex.
 *
 * Java, not Rust, for the cubes' Polygon[] and Vertex[]: the Rust bindings can't take arrays of
 * objects yet (DESIGN.md §13).
 *
 * Output, one record a line: {@code layer <model>#<layer>}; {@code part <path> <x> <y> <z> <xRot>
 * <yRot> <zRot> <xScale> <yScale> <zScale> <visible>} (the root's path is {@code -}, a child's is its
 * parent's, or empty, plus {@code /name}); {@code face <nx> <ny> <nz>} for each face of the part's cubes,
 * followed by its {@code vertex <x> <y> <z> <u> <v>} lines.
 */
public final class EntityGeometry {
	/** ModelPart's children and cubes are private; found by type, since remapping renames them. */
	public static final Field CHILDREN = only(Map.class);
	static final Field CUBES = only(List.class);

	private EntityGeometry() {}

	public static void main(String[] args) throws Exception {
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		Map<ModelLayerLocation, LayerDefinition> roots = LayerDefinitions.createRoots();
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			for (Map.Entry<ModelLayerLocation, LayerDefinition> layer : roots.entrySet()) {
				out.println("layer " + layer.getKey());
				write(out, "", layer.getValue().bakeRoot());
			}
		}
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[1])))) {
			EntityRenders.write(out, roots);
		}
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[2])))) {
			EntityAnimations.write(out);
		}
	}

	@SuppressWarnings("unchecked")
	public static void write(PrintWriter out, String path, ModelPart part) throws ReflectiveOperationException {
		out.println("part " + (path.isEmpty() ? "-" : path) + ' '
			+ bits(part.x, part.y, part.z, part.xRot, part.yRot, part.zRot, part.xScale, part.yScale, part.zScale)
			+ ' ' + part.visible);
		for (ModelPart.Cube cube : (List<ModelPart.Cube>) CUBES.get(part)) {
			for (ModelPart.Polygon face : cube.polygons) {
				out.println("face " + bits(face.normal().x(), face.normal().y(), face.normal().z()));
				for (ModelPart.Vertex v : face.vertices()) {
					out.println("vertex " + bits(v.x(), v.y(), v.z(), v.u(), v.v()));
				}
			}
		}
		for (Map.Entry<String, ModelPart> child : ((Map<String, ModelPart>) CHILDREN.get(part)).entrySet()) {
			write(out, path + '/' + child.getKey(), child.getValue());
		}
	}

	public static String bits(float... values) {
		StringBuilder line = new StringBuilder();
		for (float value : values) {
			if (!line.isEmpty()) {
				line.append(' ');
			}
			line.append(Integer.toHexString(Float.floatToRawIntBits(value)));
		}
		return line.toString();
	}

	/** ModelPart's one declared instance field of this type, opened for reading. */
	static Field only(Class<?> type) {
		Field found = null;
		for (Field field : ModelPart.class.getDeclaredFields()) {
			if (field.getType() == type && !java.lang.reflect.Modifier.isStatic(field.getModifiers())) {
				if (found != null) {
					throw new IllegalStateException("ModelPart has more than one " + type.getSimpleName() + " field");
				}
				found = field;
			}
		}
		if (found == null) {
			throw new IllegalStateException("ModelPart has no " + type.getSimpleName() + " field");
		}
		found.setAccessible(true);
		return found;
	}
}
