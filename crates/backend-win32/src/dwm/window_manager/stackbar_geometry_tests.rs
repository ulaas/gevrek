use super::{
    invisible_border_content_rect, stackbar_content_rect, stackbar_tab_index_at, stackbar_tab_rects,
};

#[test]
fn a_workspace_slides_in_from_a_side_where_no_other_display_is() {
    let left = (0, 0, 2560, 1440);
    let right = (2560, 0, 2560, 1440);
    let window_on_left = [(20, 60, 1200, 1300)];
    let window_on_right = [(2580, 60, 1200, 1300)];
    // Two displays side by side. From the right, on the left display:
    // that is where the other display is; from the left it is free.
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right],
            &window_on_left,
            (2560, 0)
        ),
        Some((-2560, 0))
    );
    // From the left, on the left display: free, as asked.
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right],
            &window_on_left,
            (-2560, 0)
        ),
        Some((-2560, 0))
    );
    // On the right display it is the other way round.
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right],
            &window_on_right,
            (-2560, 0)
        ),
        Some((2560, 0))
    );
    // One display: as asked.
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(&[left], &window_on_left, (2560, 0)),
        Some((2560, 0))
    );
    // A display on either side: from below (or above), by its height.
    let middle = [(2580, 60, 1200, 1300)];
    let third = (5120, 0, 2560, 1440);
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right, third],
            &middle,
            (2560, 0)
        ),
        Some((0, 1440))
    );
    // And one below as well: from above.
    let below = (2560, 1440, 2560, 1440);
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right, third, below],
            &middle,
            (2560, 0)
        ),
        Some((0, -1440))
    );
    // A display on every side: it does not slide.
    let above = (2560, -1440, 2560, 1440);
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(
            &[left, right, third, below, above],
            &middle,
            (2560, 0)
        ),
        None
    );
    assert_eq!(
        crate::dwm::window_manager::slide_clear_of_displays(&[left], &[], (2560, 0)),
        None
    );
}

#[test]
fn invisible_borders_reserve_a_band_on_every_edge() {
    // Window rect (10, 20, 400, 300) with an 8px invisible border: the
    // content shrinks by 8px on every side and nothing is drawn.
    let content = invisible_border_content_rect((10, 20, 400, 300), 8);
    assert_eq!(content, (18, 28, 384, 284));
}

#[test]
fn invisible_border_reservation_is_clamped_to_the_window_size() {
    // A band larger than half the window must not produce a negative or
    // zero content rect; it degrades to a 1px-wide content.
    let content = invisible_border_content_rect((0, 0, 10, 300), 40);
    assert_eq!(content, (4, 40, 2, 220));
    assert_eq!(
        invisible_border_content_rect((0, 0, 100, 1), 40),
        (40, 0, 20, 1)
    );
}

#[test]
fn invisible_borders_without_size_reserve_nothing() {
    assert_eq!(
        invisible_border_content_rect((10, 20, 400, 300), 0),
        (10, 20, 400, 300)
    );
    assert_eq!(
        invisible_border_content_rect((10, 20, 400, 300), -5),
        (10, 20, 400, 300)
    );
}

#[test]
fn a_workspace_gives_way_as_its_style_says_where_the_displays_allow() {
    use super::super::window_manager::{workspace_ways, WorkspaceWays};
    use gevrek_model::settings::WorkspaceTransitionStyle as Style;
    let one = [(0, 0, 1920, 1080)];
    let incoming = [(10, 10, 900, 1000)];
    let outgoing = [(10, 10, 1900, 1000)];
    // One display, sideways: the new one comes from the right, the
    // old one goes out to the left.
    assert_eq!(
        workspace_ways(Style::Slide, &one, &incoming, &outgoing, (1920, 0)),
        WorkspaceWays {
            come: Some((1920, 0)),
            go: Some((-1920, 0)),
            fade: false
        }
    );
    // Up and down: by the display's height, the way the offset points.
    assert_eq!(
        workspace_ways(Style::SlideVertical, &one, &incoming, &outgoing, (-1920, 0)),
        WorkspaceWays {
            come: Some((0, -1080)),
            go: Some((0, 1080)),
            fade: false
        }
    );
    // A fade moves nothing.
    assert_eq!(
        workspace_ways(Style::Fade, &one, &incoming, &outgoing, (1920, 0)),
        WorkspaceWays {
            come: None,
            go: None,
            fade: true
        }
    );
    // A display to the right: the new one cannot come from there, so
    // it comes from the left; the old one would cross the other
    // display on its way out to the right, and goes out downwards.
    // (It was hidden at once before: beside another display the old
    // workspace never moved, and a change to a workspace with no
    // window on it showed nothing at all.)
    let two = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
    assert_eq!(
        workspace_ways(Style::Slide, &two, &incoming, &outgoing, (1920, 0)),
        WorkspaceWays {
            come: Some((-1920, 0)),
            go: Some((0, 1080)),
            fade: false
        }
    );
    // Asked the other way: the same, for the same reason.
    assert_eq!(
        workspace_ways(Style::Slide, &two, &incoming, &outgoing, (-1920, 0)),
        WorkspaceWays {
            come: Some((-1920, 0)),
            go: Some((0, 1080)),
            fade: false
        }
    );
    // To a workspace without windows, beside another display: the old
    // one still goes (out the way that is clear, or else downwards).
    assert!(
        workspace_ways(Style::Slide, &two, &[], &outgoing, (1920, 0))
            .go
            .is_some()
    );
    assert!(
        workspace_ways(Style::Slide, &two, &[], &outgoing, (-1920, 0))
            .go
            .is_some()
    );
    // A display on every side but above: upwards.
    let around = [
        (0, 0, 1920, 1080),
        (1920, 0, 1920, 1080),
        (-1920, 0, 1920, 1080),
        (0, 1080, 1920, 1080),
    ];
    assert_eq!(
        workspace_ways(Style::Slide, &around, &[], &outgoing, (1920, 0)).go,
        Some((0, -1080))
    );
    // To a workspace without windows: nothing comes, the old one goes.
    assert_eq!(
        workspace_ways(Style::Slide, &one, &[], &outgoing, (1920, 0)),
        WorkspaceWays {
            come: None,
            go: Some((-1920, 0)),
            fade: false
        }
    );
    // From one without: nothing goes.
    assert_eq!(
        workspace_ways(Style::Slide, &one, &incoming, &[], (1920, 0)).go,
        None
    );
}

#[test]
fn a_window_is_cut_to_the_part_of_it_on_its_display() {
    use super::super::window_manager::part_on_display;
    let display = (0, 0, 2560, 1440);
    // Wholly on it: no shape.
    assert_eq!(part_on_display((100, 100, 900, 800), display), None);
    // Past the right edge by 300: its left 500 are kept.
    assert_eq!(
        part_on_display((2060, 100, 2860, 900), display),
        Some((0, 0, 500, 800))
    );
    // Past the left edge by 200: what is right of that is kept.
    assert_eq!(
        part_on_display((-200, 50, 600, 850), display),
        Some((200, 0, 800, 800))
    );
    // On a display that does not begin at nothing.
    assert_eq!(
        part_on_display((2400, 0, 3200, 700), (2560, 0, 5120, 1440)),
        Some((160, 0, 800, 700))
    );
    // Wholly outside: nothing of it is kept.
    assert_eq!(
        part_on_display((3000, 0, 3800, 700), display),
        Some((0, 0, 0, 700))
    );
}

#[test]
fn columns_are_whole_only_where_another_display_lies_beside() {
    use super::super::window_manager::columns_must_be_whole;
    let one = (0, 0, 2560, 1440);
    assert!(!columns_must_be_whole(&[]));
    assert!(!columns_must_be_whole(&[one]));
    // Beside each other, also partly.
    assert!(columns_must_be_whole(&[one, (2560, 0, 2560, 1440)]));
    assert!(columns_must_be_whole(&[one, (-1920, 900, 1920, 1080)]));
    // One above the other: a column past the side is on neither.
    assert!(!columns_must_be_whole(&[one, (0, -1440, 2560, 1440)]));
    assert!(!columns_must_be_whole(&[one, (300, 1440, 1920, 1080)]));
    // Three, two of them beside each other.
    assert!(columns_must_be_whole(&[
        one,
        (0, 1440, 2560, 1440),
        (2560, 1440, 1920, 1080)
    ]));
}

#[test]
fn a_windows_frame_goes_around_its_strip_of_tabs() {
    use super::super::window_manager::{border_rect_with_strip, stackbar_overlap};
    // A border at y 96, 408 high, around a window with a strip of 28:
    // it begins that much higher and is that much higher.
    assert_eq!(border_rect_with_strip(96, 408, 28), (68, 436));
    // No strip (or nonsense): as it is.
    assert_eq!(border_rect_with_strip(96, 408, 0), (96, 408));
    assert_eq!(border_rect_with_strip(96, 408, -5), (96, 408));
    // The strip reaches behind the window by the radius of a window's
    // corners: eight pixels, more on a scaled display.
    assert_eq!(stackbar_overlap(96), 8);
    assert_eq!(stackbar_overlap(144), 12);
    assert_eq!(stackbar_overlap(192), 16);
    assert_eq!(stackbar_overlap(0), 8);
}

#[test]
fn stackbar_reserves_the_top_strip() {
    // Container rect (10, 20, 400, 300) with a 40px bar: the windows get
    // the rect minus the strip.
    let content = stackbar_content_rect((10, 20, 400, 300), 40);
    assert_eq!(content, (10, 60, 400, 260));
}

#[test]
fn stackbar_reservation_is_clamped_to_the_container_height() {
    // A bar taller than the container must not produce a negative or
    // zero content height; it degrades to a 1px content rect.
    let content = stackbar_content_rect((0, 0, 400, 30), 40);
    assert_eq!(content, (0, 29, 400, 1));
}

#[test]
fn stackbar_without_height_reserves_nothing() {
    assert_eq!(
        stackbar_content_rect((10, 20, 400, 300), 0),
        (10, 20, 400, 300)
    );
    assert_eq!(
        stackbar_content_rect((10, 20, 400, 300), -5),
        (10, 20, 400, 300)
    );
    // Degenerate container: never reserves, never goes negative.
    assert_eq!(stackbar_content_rect((0, 0, 100, 1), 40), (0, 0, 100, 1));
}

#[test]
fn tabs_divide_the_bar_evenly() {
    assert_eq!(
        stackbar_tab_rects(300, 3),
        vec![(0, 100), (100, 100), (200, 100)]
    );
}

#[test]
fn tab_remainder_pixels_go_to_the_first_tabs() {
    // 302 / 3 = 100 remainder 2: the first two tabs absorb it and the
    // tabs still cover the bar exactly.
    assert_eq!(
        stackbar_tab_rects(302, 3),
        vec![(0, 101), (101, 101), (202, 100)]
    );
}

#[test]
fn tabs_degenerate_inputs_are_empty() {
    assert!(stackbar_tab_rects(300, 0).is_empty());
    assert!(stackbar_tab_rects(0, 3).is_empty());
    assert!(stackbar_tab_rects(-10, 3).is_empty());
}

#[test]
fn hit_test_matches_the_tab_rects() {
    for width in [40, 300, 301, 302] {
        for count in 1..=5usize {
            let tabs = stackbar_tab_rects(width, count);
            for (index, (offset, tab_width)) in tabs.iter().enumerate() {
                // Every pixel inside the tab maps back to its index.
                for x in *offset..*offset + *tab_width {
                    assert_eq!(
                        stackbar_tab_index_at(width, count, x),
                        Some(index),
                        "x={x} width={width} count={count}"
                    );
                }
            }
        }
    }
}

#[test]
fn hit_test_rejects_points_outside_the_bar() {
    assert_eq!(stackbar_tab_index_at(300, 3, -1), None);
    assert_eq!(stackbar_tab_index_at(300, 3, 300), None);
    assert_eq!(stackbar_tab_index_at(300, 3, 5000), None);
    assert_eq!(stackbar_tab_index_at(300, 0, 10), None);
    assert_eq!(stackbar_tab_index_at(0, 3, 0), None);
}
