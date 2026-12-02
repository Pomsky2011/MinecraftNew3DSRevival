package io.github.pomsky2011.lcer;

import com.mojang.authlib.GameProfile;
import java.util.UUID;
import net.minecraft.util.Mth;
import net.minecraft.world.entity.Pose;
import net.minecraft.world.entity.ai.attributes.Attributes;
import net.minecraft.world.entity.player.Input;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.Level;
import net.minecraft.world.phys.Vec2;
import net.minecraft.world.phys.Vec3;

/**
 * A player the reference movement traces drive (DESIGN.md §14 step 4): the game's own {@code Player}
 * and everything under it (movement, collision, fluids, friction), with the few lines of the
 * client's {@code LocalPlayer} and {@code KeyboardInput} that turn key presses into what {@code
 * aiStep} reads, written out here since a real {@code LocalPlayer} needs a connection and a game.
 * Left out: portals, the tutorial, flying and the creative double-jump, elytra, riding, using
 * items, auto-jump (off, as an option) and {@code moveTowardsClosestSpace} (nothing here stands
 * inside a block).
 */
final class HarnessPlayer extends Player {
	/** Options' {@code sprintWindow} default: the ticks a second forward tap counts as a double tap. */
	private static final int SPRINT_WINDOW = 7;

	/** The keys as of the last tick, and the move vector they make. */
	private Input keys = new Input(false, false, false, false, false, false, false);
	private Vec2 moveVector = Vec2.ZERO;
	/** The keys the next tick takes. */
	private Input next = keys;
	private int sprintTriggerTime;
	private boolean crouching;

	HarnessPlayer(Level level) {
		super(level, new GameProfile(UUID.fromString("00000000-0000-0000-0000-00000000c0de"), "Harness"));
	}

	void press(Input keys) {
		this.next = keys;
	}

	boolean crouchingNow() {
		return crouching;
	}

	@Override
	public GameType gameMode() {
		return GameType.SURVIVAL;
	}

	@Override
	public boolean isLocalPlayer() {
		return true;
	}

	@Override
	public boolean isSpectator() {
		return false;
	}

	@Override
	public boolean isCreative() {
		return false;
	}

	@Override
	public boolean isShiftKeyDown() {
		return keys.shift();
	}

	@Override
	public boolean isCrouching() {
		return crouching;
	}

	private static float impulse(boolean positive, boolean negative) {
		if (positive == negative) {
			return 0.0F;
		}
		return positive ? 1.0F : -1.0F;
	}

	private boolean hasForwardImpulse() {
		return moveVector.y > 1.0E-5F;
	}

	private boolean movingSlowly() {
		return isCrouching() || isVisuallyCrawling();
	}

	/** {@code LocalPlayer.applyInput}: the move vector shaped into what the movement code reads. */
	@Override
	protected void applyInput() {
		Vec2 shaped = modifyInput(moveVector);
		this.xxa = shaped.x;
		this.zza = shaped.y;
		this.jumping = keys.jump();
	}

	private Vec2 modifyInput(Vec2 vec) {
		if (vec.lengthSquared() == 0.0F) {
			return vec;
		}
		Vec2 scaled = vec.scale(0.98F);
		if (movingSlowly()) {
			scaled = scaled.scale((float) getAttributeValue(Attributes.SNEAKING_SPEED));
		}
		return squareMovement(scaled);
	}

	/** Diagonals reach the corners of the unit square, not only its inscribed circle. */
	private static Vec2 squareMovement(Vec2 vec) {
		float length = vec.length();
		if (length <= 0.0F) {
			return vec;
		}
		Vec2 unit = vec.scale(1.0F / length);
		float x = Math.abs(unit.x);
		float y = Math.abs(unit.y);
		float ratio = y > x ? x / y : y / x;
		float toSquare = Mth.sqrt(1.0F + Mth.square(ratio));
		return unit.scale(Math.min(length * toSquare, 1.0F));
	}

	/**
	 * {@code LocalPlayer.isHorizontalCollisionMinor}: a hit that is only a graze, the move being almost
	 * along the wall, doesn't stop a sprint.
	 */
	@Override
	protected boolean isHorizontalCollisionMinor(Vec3 moved) {
		float yaw = getYRot() * (float) (Math.PI / 180.0);
		double sin = Mth.sin(yaw);
		double cos = Mth.cos(yaw);
		double wishX = this.xxa * cos - this.zza * sin;
		double wishZ = this.zza * cos + this.xxa * sin;
		double wish = Mth.square(wishX) + Mth.square(wishZ);
		double went = Mth.square(moved.x) + Mth.square(moved.z);
		if (!(wish < 1.0E-5F) && !(went < 1.0E-5F)) {
			double dot = wishX * moved.x + wishZ * moved.z;
			double angle = Math.acos(dot / Math.sqrt(wish * went));
			return angle < 0.13962634F;
		}
		return false;
	}

	private boolean sprintingPossible(boolean flying) {
		return !isMobilityRestricted()
			&& hasEnoughFoodToDoExhaustiveManoeuvres()
			&& (flying || !isInShallowWater());
	}

	private boolean canStartSprinting() {
		return !isSprinting()
			&& hasForwardImpulse()
			&& sprintingPossible(getAbilities().flying)
			&& (!isFallFlying() || isUnderWater())
			&& (!movingSlowly() || isUnderWater());
	}

	/** {@code LocalPlayer.aiStep}, up to the point it hands over to the entity's own. */
	@Override
	public void aiStep() {
		if (sprintTriggerTime > 0) {
			sprintTriggerTime--;
		}
		// What the keys were before this tick's.
		boolean wasShift = keys.shift();
		boolean hadForward = hasForwardImpulse();
		this.crouching = !getAbilities().flying
			&& !isSwimming()
			&& !isPassenger()
			&& canPlayerFitWithinBlocksAndEntitiesWhen(Pose.CROUCHING)
			&& (isShiftKeyDown() || !isSleeping() && !canPlayerFitWithinBlocksAndEntitiesWhen(Pose.STANDING));
		// ClientInput.tick: this tick's keys.
		this.keys = next;
		this.moveVector = new Vec2(impulse(keys.left(), keys.right()), impulse(keys.forward(), keys.backward())).normalized();

		if (wasShift || keys.backward()) {
			sprintTriggerTime = 0;
		}
		if (canStartSprinting()) {
			if (!hadForward) {
				if (sprintTriggerTime > 0) {
					setSprinting(true);
				} else {
					sprintTriggerTime = SPRINT_WINDOW;
				}
			}
			if (keys.sprint()) {
				setSprinting(true);
			}
		}
		if (isSprinting()) {
			if (isSwimming()) {
				boolean stop = !sprintingPossible(true)
					|| !isInWater()
					|| !hasForwardImpulse() && !onGround() && !keys.shift();
				if (stop) {
					setSprinting(false);
				}
			} else if (!sprintingPossible(getAbilities().flying) || !hasForwardImpulse() || horizontalCollision && !minorHorizontalCollision) {
				setSprinting(false);
			}
		}
		if (isInWater() && keys.shift() && isAffectedByFluids()) {
			goDownInWater();
		}
		super.aiStep();
	}
}
