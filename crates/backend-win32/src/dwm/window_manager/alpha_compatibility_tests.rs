use super::{window_alpha_action, WindowAlphaAction};

#[test]
fn opaque_windows_always_use_native_composition() {
    assert_eq!(
        window_alpha_action(255, false, false),
        WindowAlphaAction::RestoreNative
    );
    assert_eq!(
        window_alpha_action(255, true, true),
        WindowAlphaAction::RestoreNative
    );
}

#[test]
fn application_owned_layered_windows_are_never_reconfigured() {
    assert_eq!(
        window_alpha_action(180, true, false),
        WindowAlphaAction::SkipApplicationOwnedLayered
    );
    assert_eq!(
        window_alpha_action(180, true, true),
        WindowAlphaAction::ApplyLayered
    );
    assert_eq!(
        window_alpha_action(180, false, false),
        WindowAlphaAction::ApplyLayered
    );
}
