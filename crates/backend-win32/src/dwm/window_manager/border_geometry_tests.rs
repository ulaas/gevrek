use super::{border_rect_around_frame, border_rect_for_window, seen_frame, visible_frame_rect};

#[test]
fn visible_frame_subtracts_frame_insets() {
    // Window rect (100, 100)-(500, 400) with 7px invisible margins
    // left/right and 0px top/bottom (typical Windows 10/11 values).
    let frame = visible_frame_rect((100, 100, 500, 400), (7, 0, 7, 0));
    assert_eq!(frame, (107, 100, 386, 300));
}

#[test]
fn visible_frame_with_zero_insets_is_window_rect() {
    let frame = visible_frame_rect((10, 20, 310, 220), (0, 0, 0, 0));
    assert_eq!(frame, (10, 20, 300, 200));
}

#[test]
fn what_belongs_to_a_window_on_its_way_goes_around_where_the_window_is() {
    use crate::dwm::container::Rect;
    let asked = Rect::new(100, 100, 400, 300);
    // It went where it was asked to (its whole rectangle is the seen
    // one and the frame that is not seen, 7 at the sides and below).
    assert_eq!(seen_frame((93, 100, 414, 307), (7, 0, 7, 7), asked), asked);
    // It would not be as small: it is as large as it is.
    assert_eq!(
        seen_frame((93, 100, 654, 487), (7, 0, 7, 7), asked),
        Rect::new(100, 100, 640, 480)
    );
    // Its program is busy and it has not moved yet: where it stands.
    assert_eq!(
        seen_frame((1913, 100, 414, 307), (7, 0, 7, 7), asked),
        Rect::new(1920, 100, 400, 300)
    );
    // Nothing left of it (minimised): what was asked.
    assert_eq!(
        seen_frame((-32000, -32000, 10, 5), (7, 0, 7, 7), asked),
        asked
    );
}

#[test]
fn border_rect_grows_around_frame() {
    // 4px border with 2px outward offset around a 300x200 frame at (10, 20).
    let rect = border_rect_around_frame((10, 20, 300, 200), 4, 2);
    assert_eq!(rect, (4, 14, 312, 212));
}

#[test]
fn border_rect_with_negative_offset_hugs_window_edge() {
    // Negative offset pulls the border back over the window edge; the
    // visible band stays border_width wide.
    let rect = border_rect_around_frame((10, 20, 300, 200), 4, -2);
    assert_eq!(rect, (8, 18, 304, 204));
}

#[test]
fn border_rect_with_zero_width_collapses_to_frame() {
    let rect = border_rect_around_frame((10, 20, 300, 200), 0, 0);
    assert_eq!(rect, (10, 20, 300, 200));
}

#[test]
fn border_rect_with_zero_width_and_offset_expands_by_offset() {
    let rect = border_rect_around_frame((10, 20, 300, 200), 0, 5);
    assert_eq!(rect, (5, 15, 310, 210));
}

#[test]
fn border_rect_for_window_combines_insets_and_growth() {
    // Same inputs as the live GetWindowRect path: insets shrink to the
    // visible frame first, then the border grows around it.
    let rect = border_rect_for_window((100, 100, 500, 400), (7, 0, 7, 0), 4, -1);
    // visible frame = (107, 100, 386, 300); grow = 4 + (-1) = 3
    assert_eq!(rect, (104, 97, 392, 306));
}

#[test]
fn explicit_and_live_paths_agree_for_same_frame() {
    // The explicit path passes the layout rect (already the visible
    // frame); the live path derives the frame from GetWindowRect +
    // insets. Given consistent inputs both must produce the same border.
    let layout_rect = (107, 100, 386, 300);
    let explicit = border_rect_around_frame(layout_rect, 4, -1);
    let live = border_rect_for_window((100, 100, 500, 400), (7, 0, 7, 0), 4, -1);
    assert_eq!(explicit, live);
}
