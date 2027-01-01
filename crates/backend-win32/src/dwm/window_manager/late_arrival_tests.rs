use super::{LateArrival, Program, WindowHandle};
use crate::window_kind::Kind;

const EDITOR: WindowHandle = WindowHandle(1);
const FIND: WindowHandle = WindowHandle(2);

fn arrival(kind: Kind) -> LateArrival {
    LateArrival {
        already_hidden: false,
        passes_in_a_moment: false,
        gevreks_own: false,
        kind,
        sized: true,
    }
}

fn nobody() -> Program {
    panic!("the program is not asked about where a window has an owner")
}

#[test]
fn a_dialog_goes_with_the_hidden_window_it_belongs_to() {
    let dialog = arrival(Kind::Owned);
    assert_eq!(dialog.goes_with(&[(EDITOR, true)], nobody), Some(EDITOR));
    // A dialog's own dialog: with the nearest window above that is hidden.
    assert_eq!(
        dialog.goes_with(&[(FIND, false), (EDITOR, true)], nobody),
        Some(EDITOR)
    );
    assert_eq!(
        dialog.goes_with(&[(FIND, true), (EDITOR, true)], nobody),
        Some(FIND)
    );
    // A palette that is kept out of the taskbar and has an owner too.
    assert_eq!(
        arrival(Kind::Passing).goes_with(&[(EDITOR, true)], nobody),
        Some(EDITOR)
    );
}

#[test]
fn what_belongs_to_a_window_in_sight_stays() {
    let dialog = arrival(Kind::Owned);
    // Its owner is on the screen: also the moment after gevrek showed
    // both again.
    assert_eq!(dialog.goes_with(&[(EDITOR, false)], nobody), None);
    assert_eq!(
        dialog.goes_with(&[(FIND, false), (EDITOR, false)], nobody),
        None
    );
}

#[test]
fn what_gevrek_hid_already_or_has_as_its_own_or_passes_is_left() {
    let hidden = [(EDITOR, true)];
    let again = LateArrival {
        already_hidden: true,
        ..arrival(Kind::Owned)
    };
    assert_eq!(again.goes_with(&hidden, nobody), None);
    let own = LateArrival {
        gevreks_own: true,
        ..arrival(Kind::Ordinary)
    };
    assert_eq!(own.goes_with(&hidden, nobody), None);
    let menu = LateArrival {
        passes_in_a_moment: true,
        ..arrival(Kind::Passing)
    };
    assert_eq!(menu.goes_with(&hidden, nobody), None);
}

#[test]
fn a_notification_goes_only_when_all_of_its_program_is_hidden() {
    let notice = arrival(Kind::Passing);
    let away = || Program {
        in_sight: false,
        hidden: Some(EDITOR),
    };
    assert_eq!(notice.goes_with(&[], away), Some(EDITOR));
    // Another window of the program is in sight: it stays.
    let here = || Program {
        in_sight: true,
        hidden: Some(EDITOR),
    };
    assert_eq!(notice.goes_with(&[], here), None);
    // The program has no window of gevrek's at all.
    assert_eq!(notice.goes_with(&[], Program::default), None);
    // A window of its own that belongs to none is the engine's, or
    // nobody's: never hidden here.
    for kind in [Kind::Ordinary, Kind::Beside, Kind::Owned] {
        assert_eq!(arrival(kind).goes_with(&[], away), None, "{kind:?}");
    }
    // Nor one without a size.
    let empty = LateArrival {
        sized: false,
        ..notice
    };
    assert_eq!(empty.goes_with(&[], away), None);
}
