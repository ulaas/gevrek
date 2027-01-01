use super::AnimationCurve;

const ALL: [AnimationCurve; 8] = [
    AnimationCurve::Linear,
    AnimationCurve::EaseIn,
    AnimationCurve::EaseOut,
    AnimationCurve::EaseInOut,
    AnimationCurve::CubicOut,
    AnimationCurve::BackOut,
    AnimationCurve::Spring,
    AnimationCurve::SpringBouncy,
];

#[test]
fn every_curve_starts_where_it_was_and_ends_where_it_goes() {
    for curve in ALL {
        assert!(
            curve.sample(0.0).abs() < 1e-4,
            "{curve:?} starts at {}",
            curve.sample(0.0)
        );
        assert!(
            (curve.sample(1.0) - 1.0).abs() < 1e-4,
            "{curve:?} ends at {}",
            curve.sample(1.0)
        );
        // Just before the end it is all but there: no jump on the last frame.
        assert!(
            (curve.sample(0.99) - 1.0).abs() < 0.03,
            "{curve:?} at 0.99 is {}",
            curve.sample(0.99)
        );
    }
}

#[test]
fn a_spring_is_quick_at_first_and_only_the_bouncy_one_swings_past() {
    let steps = (0..=100).map(|step| step as f32 / 100.0);
    let highest = |curve: AnimationCurve| {
        steps
            .clone()
            .map(|t| curve.sample(t))
            .fold(0.0f32, f32::max)
    };
    assert!(
        highest(AnimationCurve::Spring) <= 1.0005,
        "the plain spring does not swing past"
    );
    let bounce = highest(AnimationCurve::SpringBouncy);
    assert!(
        bounce > 1.03 && bounce < 1.2,
        "the bouncy one swings a little past: {bounce}"
    );
    // Most of the way in the first third.
    assert!(AnimationCurve::Spring.sample(0.33) > 0.6);
    assert!(AnimationCurve::SpringBouncy.sample(0.33) > 0.8);
    // The plain spring only ever moves forward.
    let mut last = 0.0;
    for t in steps {
        let now = AnimationCurve::Spring.sample(t);
        assert!(now + 1e-5 >= last, "at {t}: {now} after {last}");
        last = now;
    }
}

#[test]
fn a_spring_from_rest_is_the_curve_and_one_already_moving_gets_further() {
    for curve in [AnimationCurve::Spring, AnimationCurve::SpringBouncy] {
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            // From rest, a whole way of 1: what `sample` draws.
            let remaining = curve.spring_remaining(t, -1.0, 0.0).unwrap();
            assert!(
                (1.0 + remaining - curve.sample(t)).abs() < 1e-4,
                "{curve:?} at {t}: {remaining}"
            );
        }
        // Already moving towards the end: nearer to it early on.
        let rest = curve.spring_remaining(0.05, -1.0, 0.0).unwrap();
        let moving = curve.spring_remaining(0.05, -1.0, 4.0).unwrap();
        assert!(moving > rest + 0.1, "{curve:?}: {moving} against {rest}");
        // Moving away from the end: further from it first, then back.
        let away = curve.spring_remaining(0.01, -1.0, -4.0).unwrap();
        assert!(away < -1.0, "{curve:?}: {away}");
        // At rest when the time is up, whatever the speed was.
        assert_eq!(curve.spring_remaining(1.0, -1.0, 9.0), Some(0.0));
        assert!(curve.spring_remaining(0.99, -1.0, 4.0).unwrap().abs() < 0.03);
    }
    // The other curves have no speed to take over.
    assert_eq!(
        AnimationCurve::EaseOut.spring_remaining(0.5, -1.0, 0.0),
        None
    );
    assert_eq!(AnimationCurve::Linear.spring_damping(), None);
}
