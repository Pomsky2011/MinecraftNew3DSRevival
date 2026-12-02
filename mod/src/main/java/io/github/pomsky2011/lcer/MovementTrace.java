package io.github.pomsky2011.lcer;

import java.io.PrintWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.player.Input;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.Vec3;

/**
 * The reference movement traces (DESIGN.md §14 step 4, §11.2): the game's own player code driven
 * through scripted key presses in {@link MovementLevel}, its position and velocity written for
 * every tick as the exact bits of the doubles, for {@code lcer-core}'s physics to be compared with.
 * Mojang's code makes the numbers, so they go in the gitignored {@code assets/<release>/vectors/}.
 *
 * Output: {@code script <name> <lane> <yaw bits> <start y bits>} then one line a tick: {@code <tick>
 * <x> <y> <z> <dx> <dy> <dz> <flags> <keys>}, each double as 16 hex digits, the flags a number (1 on
 * ground, 2 horizontal collision, 4 vertical collision, 8 sprinting, 16 crouching, 32 minor
 * horizontal collision) and the keys pressed that tick another (1 forward, 2 back, 4 left, 8 right,
 * 16 jump, 32 sneak, 64 sprint). The player starts at x 0.5, z 8 * lane + 0.5, on the first tick
 * pressing the first keys.
 */
public final class MovementTrace {
	private MovementTrace() {}

	/** Some ticks of one set of keys. */
	private record Step(int ticks, Input keys) {}

	private record Script(String name, int lane, float yaw, double startY, List<Step> steps) {}

	private static Input keys(String names) {
		return new Input(
			names.contains("forward"), names.contains("back"), names.contains("left"), names.contains("right"),
			names.contains("jump"), names.contains("sneak"), names.contains("sprint"));
	}

	private static Step hold(int ticks, String names) {
		return new Step(ticks, keys(names));
	}

	/** Yaw -90 faces +x, along a lane toward its obstacles at x = 4. */
	private static final float EAST = -90.0F;

	private static List<Script> scripts() {
		double floor = MovementLevel.SURFACE;
		return List.of(
			new Script("fall", 0, EAST, floor + 3, List.of(hold(30, ""))),
			new Script("walk", 0, EAST, floor, List.of(hold(40, "forward"))),
			new Script("walk_stop", 0, EAST, floor, List.of(hold(20, "forward"), hold(20, ""))),
			new Script("sprint", 0, EAST, floor, List.of(hold(40, "forward sprint"))),
			new Script("sprint_stop", 0, EAST, floor, List.of(hold(20, "forward sprint"), hold(20, ""))),
			new Script("jump", 0, EAST, floor, List.of(hold(10, "forward"), hold(30, "forward jump"))),
			new Script("sprint_jump", 0, EAST, floor, List.of(hold(40, "forward sprint jump"))),
			new Script("sneak", 0, EAST, floor, List.of(hold(40, "forward sneak"))),
			new Script("back_and_strafe", 0, EAST, floor, List.of(hold(15, "back"), hold(15, "left"), hold(15, "right"))),
			new Script("diagonal", 0, EAST, floor, List.of(hold(40, "forward right"))),
			new Script("double_tap_sprint", 0, EAST, floor, List.of(hold(3, "forward"), hold(2, ""), hold(30, "forward"))),
			new Script("slab", 1, EAST, floor, List.of(hold(40, "forward"))),
			new Script("block_then_jump", 2, EAST, floor, List.of(hold(30, "forward"), hold(30, "forward jump"))),
			new Script("wall_sprint", 3, EAST, floor, List.of(hold(40, "forward sprint"))),
			new Script("ice", 4, EAST, floor, List.of(hold(30, "forward"), hold(40, ""))));
	}

	private static String bits(double value) {
		return String.format("%016x", Double.doubleToRawLongBits(value));
	}

	private static void run(PrintWriter out, RegistryAccess registries, Script script) {
		MovementLevel level = new MovementLevel(registries,
			registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
		HarnessPlayer player = new HarnessPlayer(level);
		player.setPos(0.5, script.startY(), script.lane() * 8 + 0.5);
		player.setYRot(script.yaw());
		player.setXRot(0.0F);
		player.setOldPosAndRot();
		out.println("script " + script.name() + ' ' + script.lane() + ' ' + String.format("%08x", Float.floatToRawIntBits(script.yaw())) + ' '
			+ bits(script.startY()));
		int tick = 0;
		for (Step step : script.steps()) {
			for (int i = 0; i < step.ticks(); i++) {
				player.press(step.keys());
				player.tick();
				Vec3 at = player.position();
				Vec3 velocity = player.getDeltaMovement();
				int flags = (player.onGround() ? 1 : 0)
					| (player.horizontalCollision ? 2 : 0)
					| (player.verticalCollision ? 4 : 0)
					| (player.isSprinting() ? 8 : 0)
					| (player.isCrouching() ? 16 : 0)
					| (player.minorHorizontalCollision ? 32 : 0);
				Input k = step.keys();
				int pressed = (k.forward() ? 1 : 0) | (k.backward() ? 2 : 0) | (k.left() ? 4 : 0) | (k.right() ? 8 : 0)
					| (k.jump() ? 16 : 0) | (k.shift() ? 32 : 0) | (k.sprint() ? 64 : 0);
				out.println(tick++ + " " + bits(at.x) + ' ' + bits(at.y) + ' ' + bits(at.z) + ' '
					+ bits(velocity.x) + ' ' + bits(velocity.y) + ' ' + bits(velocity.z) + ' ' + flags + ' ' + pressed);
			}
		}
	}

	public static void main(String[] args) throws Exception {
		EntityGeometry.progress("Starting the game's code (registries, its built-in data) on Java " + System.getProperty("java.version"));
		SharedConstants.tryDetectVersion();
		Bootstrap.bootStrap();
		EntityGeometry.progress("Loading the vanilla data pack's registries, for a level to walk in");
		RegistryAccess registries = EntityRenders.registries();
		List<Script> all = scripts();
		int done = 0;
		try (PrintWriter out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0])))) {
			for (Script script : all) {
				EntityGeometry.progress("Script " + ++done + "/" + all.size() + ": " + script.name());
				run(out, registries, script);
			}
		}
		EntityGeometry.progress("Wrote " + all.size() + " traces to " + args[0]);
	}
}
