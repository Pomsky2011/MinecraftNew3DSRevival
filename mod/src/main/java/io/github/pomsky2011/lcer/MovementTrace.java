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
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.dimension.BuiltinDimensionTypes;
import net.minecraft.world.phys.Vec3;

/**
 * The reference movement traces (DESIGN.md §14 step 4, §11.2): the game's own player code driven
 * through scripted key presses in {@link MovementLevel}, its position and velocity written for
 * every tick as the exact bits of the doubles, for {@code lcer-core}'s physics to be compared with.
 * Mojang's code makes the numbers, so they go in the gitignored {@code assets/<release>/vectors/}.
 *
 * Output: first the level, {@code lane <k> <floor id>} for each lane with a special floor and {@code
 * place <k> <x> <y> <id>} for each block placed across lane k at that x and y (ids are the game's
 * global block state ids); then for each script {@code script <name> <lane> <yaw bits> <start y
 * bits> <start x bits> <xRot bits>} and one line a tick: {@code <tick>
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

	private record Script(String name, int lane, float yaw, float xRot, double startY, double startX, List<Step> steps) {
		/** The same script looking another way: yaw in degrees (0 faces +z, -90 +x, 90 -x), and pitch (positive looks down). */
		Script looking(float yaw, float xRot) {
			return new Script(name, lane, yaw, xRot, startY, startX, steps);
		}
	}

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

	/** A script that starts at the usual x. */
	private static Script script(String name, int lane, double startY, Step... steps) {
		return new Script(name, lane, EAST, 0.0F, startY, 0.5, List.of(steps));
	}

	/** One that starts at x, for something part way along a lane (in the pool). */
	private static Script script(String name, int lane, double startX, double startY, Step... steps) {
		return new Script(name, lane, EAST, 0.0F, startY, startX, List.of(steps));
	}

	private static List<Script> scripts() {
		double floor = MovementLevel.SURFACE;
		List<Script> all = new ArrayList<>(List.of(
			script("fall", 0, floor + 3, hold(30, "")),
			script("walk", 0, floor, hold(40, "forward")),
			script("walk_stop", 0, floor, hold(20, "forward"), hold(20, "")),
			script("sprint", 0, floor, hold(40, "forward sprint")),
			script("sprint_stop", 0, floor, hold(20, "forward sprint"), hold(20, "")),
			script("jump", 0, floor, hold(10, "forward"), hold(30, "forward jump")),
			script("sprint_jump", 0, floor, hold(40, "forward sprint jump")),
			script("sneak", 0, floor, hold(40, "forward sneak")),
			script("back_and_strafe", 0, floor, hold(15, "back"), hold(15, "left"), hold(15, "right")),
			script("diagonal", 0, floor, hold(40, "forward right")),
			script("double_tap_sprint", 0, floor, hold(3, "forward"), hold(2, ""), hold(30, "forward")),
			script("slab", 1, floor, hold(40, "forward")),
			script("block_then_jump", 2, floor, hold(30, "forward"), hold(30, "forward jump")),
			script("wall_sprint", 3, floor, hold(40, "forward sprint")),
			script("ice", 4, floor, hold(30, "forward"), hold(40, "")),
			// Odd shapes: stairs (a half step then a whole), fence and wall (1.5 tall), a trapdoor and a carpet.
			script("stairs_walk", 5, floor, hold(40, "forward")),
			script("stairs_jump", 5, floor, hold(20, "forward"), hold(30, "forward jump")),
			script("fence_jump", 6, floor, hold(40, "forward sprint jump")),
			script("cobble_wall_walk", 7, floor, hold(40, "forward")),
			script("trapdoor_walk", 8, floor, hold(40, "forward")),
			script("carpet_walk", 9, floor, hold(40, "forward")),
			// Water: walked into, jumped into, swum, sunk in, jumped and sneaked in, and left.
			script("water_walk_in", 10, floor, hold(60, "forward")),
			script("water_jump_in", 10, floor, hold(8, "forward"), hold(50, "forward jump")),
			script("water_sprint_swim", 10, floor, hold(70, "forward sprint")),
			script("water_sink", 10, 8.5, floor + 1, hold(60, "")),
			script("water_jump_up", 10, 8.5, floor - 1, hold(50, "jump")),
			script("water_sneak_down", 10, 8.5, floor, hold(50, "sneak")),
			script("water_exit", 10, 10.5, floor - 1, hold(50, "forward jump")),
			// Lava likewise.
			script("lava_walk_in", 11, floor, hold(60, "forward")),
			script("lava_sink", 11, 8.5, floor + 1, hold(60, "")),
			script("lava_jump_up", 11, 8.5, floor - 1, hold(50, "jump")),
			// Swimming steers by the look: sprinting down and up through the pool.
			script("water_swim_down", 10, floor, hold(70, "forward sprint")).looking(EAST, 45.0F),
			script("water_swim_up", 10, 5.5, floor - 1, hold(70, "forward sprint")).looking(EAST, -45.0F),
			// A stream, level 0 to 7 from x = 4: standing in it, then walking up it (facing -x).
			script("stream_stand", 12, 5.5, floor, hold(50, "")),
			script("stream_walk_against", 12, 10.5, floor, hold(60, "forward")).looking(90.0F, 0.0F),
			script("stream_walk_with", 12, 4.5, floor, hold(60, "forward")),
			// Ladders and vines against a wall: climbing into them, holding on, sliding down, jumping.
			script("ladder_climb", 13, 3.5, floor, hold(40, "forward")),
			script("ladder_hold", 13, 3.5, floor, hold(15, "forward"), hold(25, "forward sneak")),
			script("ladder_slide", 13, 3.5, floor, hold(15, "forward"), hold(40, "")),
			script("ladder_jump", 13, 3.5, floor, hold(10, "forward"), hold(30, "forward jump")),
			script("vine_climb", 14, 3.5, floor, hold(40, "forward")),
			script("vine_slide", 14, 3.5, floor, hold(15, "forward"), hold(40, "")),
			// Blocks that act on a body: soul sand and honey underfoot, honey's side, slime and a bed
			// bounced on, a cobweb, a berry bush, powder snow.
			script("soul_sand_walk", 15, floor, hold(40, "forward")),
			script("soul_sand_jump", 15, floor, hold(10, "forward"), hold(30, "forward jump")),
			script("honey_walk", 16, floor, hold(40, "forward")),
			script("honey_jump", 16, floor, hold(10, "forward"), hold(40, "forward jump")),
			script("honey_slide", 17, 3.74, floor + 8, hold(60, "")),
			script("slime_bounce", 18, floor + 4, hold(90, "")),
			script("slime_bounce_sneak", 18, floor + 4, hold(60, "sneak")),
			script("slime_walk", 18, floor, hold(40, "forward")),
			script("cobweb_walk", 19, floor, hold(40, "forward")),
			script("cobweb_fall", 19, 4.5, floor + 3, hold(40, "")),
			script("berry_walk", 20, floor, hold(40, "forward")),
			script("powder_snow_walk", 21, floor, hold(60, "forward")),
			script("powder_snow_fall", 21, 6.5, floor + 8, hold(60, "")),
			script("bed_bounce", 22, 4.5, floor + 5, hold(90, "")),
			// Landing hard, for the sounds: grass, honey, a bed, and a fall too short to hurt.
			script("fall_grass_short", 0, floor + 3, hold(30, "")),
			script("fall_grass_small", 0, floor + 6, hold(40, "")),
			script("fall_grass_big", 0, floor + 12, hold(40, "")),
			script("fall_honey", 16, floor + 9, hold(40, "")),
			script("fall_bed", 22, floor + 9, hold(60, ""))));
		return all;
	}

	private static String bits(double value) {
		return String.format("%016x", Double.doubleToRawLongBits(value));
	}

	private static void run(PrintWriter out, RegistryAccess registries, Script script) {
		MovementLevel level = new MovementLevel(registries,
			registries.lookupOrThrow(Registries.DIMENSION_TYPE).getOrThrow(BuiltinDimensionTypes.OVERWORLD));
		HarnessPlayer player = new HarnessPlayer(level);
		player.setPos(script.startX(), script.startY(), script.lane() * 8 + 0.5);
		player.setYRot(script.yaw());
		player.setXRot(script.xRot());
		player.setOldPosAndRot();
		out.println("script " + script.name() + ' ' + script.lane() + ' ' + String.format("%08x", Float.floatToRawIntBits(script.yaw())) + ' '
			+ bits(script.startY()) + ' ' + bits(script.startX()) + ' ' + String.format("%08x", Float.floatToRawIntBits(script.xRot())));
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
				for (String sound : level.sounds) {
					out.println("sound " + (tick - 1) + ' ' + sound);
				}
				level.sounds.clear();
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
			for (var lane : new java.util.TreeMap<>(MovementLevel.LANES).entrySet()) {
				if (lane.getValue().floor() != null) {
					out.println("lane " + lane.getKey() + ' ' + Block.BLOCK_STATE_REGISTRY.getId(lane.getValue().floor()));
				}
				for (MovementLevel.Placement placement : lane.getValue().placements()) {
					out.println("place " + lane.getKey() + ' ' + placement.x() + ' ' + placement.y() + ' '
						+ Block.BLOCK_STATE_REGISTRY.getId(placement.state()));
				}
			}
			for (Script script : all) {
				EntityGeometry.progress("Script " + ++done + "/" + all.size() + ": " + script.name());
				run(out, registries, script);
			}
		}
		EntityGeometry.progress("Wrote " + all.size() + " traces to " + args[0]);
	}
}
