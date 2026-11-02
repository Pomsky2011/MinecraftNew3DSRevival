use n3dsr_core::clock::*;

/// Runs `frames` frames, each taking `dt(i)` seconds, and returns the ticks and the time spent.
fn run(frames: usize, dt: impl Fn(usize) -> f64) -> (u64, f64) {
    let mut clock = TickClock::new();
    let (mut ticks, mut time) = (0u64, 0.0);
    for i in 0..frames {
        let d = dt(i);
        clock.add(d);
        ticks += u64::from(clock.take_ticks());
        time += d;
    }
    (ticks, time)
}

#[test]
fn twenty_ticks_a_second_at_any_framerate() {
    for fps in [20.0, 24.0, 30.0, 45.0, 60.0, 90.0, 144.0, 400.0] {
        let (ticks, time) = run((fps * 100.0) as usize, |_| 1.0 / fps);
        // A hundred seconds: 2000 ticks, give or take the one being banked.
        assert!(
            (ticks as f64 - time * 20.0).abs() <= 1.0,
            "{fps} fps: {ticks} ticks in {time} s"
        );
    }
}

#[test]
fn uneven_frames_still_come_to_twenty_a_second() {
    // Frames of 7 to 40 ms, in a pattern.
    let (ticks, time) = run(6000, |i| [0.007, 0.016, 0.033, 0.04, 0.011][i % 5]);
    assert!(
        (ticks as f64 - time * 20.0).abs() <= 1.0,
        "{ticks} ticks in {time} s"
    );
}

#[test]
fn a_long_frame_is_spent_in_few_ticks_and_the_game_runs_slow() {
    let mut clock = TickClock::new();
    clock.add(3.0);
    assert_eq!(clock.take_ticks(), MAX_TICKS_PER_FRAME);
    // The rest of those 3 seconds is not owed.
    assert_eq!(clock.take_ticks(), 0);
}

#[test]
fn the_partial_tick_is_between_zero_and_one() {
    let mut clock = TickClock::new();
    for i in 0..1000 {
        clock.add(0.003 + (i % 7) as f64 * 0.002);
        clock.take_ticks();
        let p = clock.partial();
        assert!((0.0..1.0).contains(&p), "partial {p}");
    }
    let mut clock = TickClock::new();
    clock.add(0.025);
    assert_eq!(clock.take_ticks(), 0);
    assert!((clock.partial() - 0.5).abs() < 1e-6);
}

#[test]
fn nothing_banked_when_time_does_not_pass() {
    let mut clock = TickClock::new();
    clock.add(0.0);
    clock.add(-1.0);
    assert_eq!(clock.take_ticks(), 0);
}
