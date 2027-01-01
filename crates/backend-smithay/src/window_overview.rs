//! The overview of one workspace's windows (`DispatchCommand::ToggleExpose`),
//! as far as the compositor adds to it.
//!
//! The engine says where each window's picture goes (`expose::arrange`),
//! and the desktop draws the window there, smaller (`WlWindow::overview`).
//! What is here is what stands around the pictures and what chooses among
//! them, as on Windows (`backend-win32/src/dwm/overview.rs`): each
//! window's title under its picture, a frame around the one that is
//! pointed at, the arrow keys and Tab to go from one to another, Enter to
//! go to it, Escape to put the overview away.
//!
//! What is drawn is made when the overview comes up and when a picture's
//! place or a window's title is another (`sync_window_overview`), not at
//! every frame.

use crate::state::State;
use gevrek_engine::{Rect, WindowHandle};
use gevrek_host::wm::commands::Commands as _;
use gevrek_model::command::DispatchCommand;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::element::Id;

/// How far the frame of the picture that is pointed at stands out.
pub const MARK: i32 = 4;

/// One window of the overview: where its picture is, and its title as
/// something to draw.
pub struct Shown {
    pub window: WindowHandle,
    pub rect: Rect,
    pub title: String,
    /// There is room for its title under it.
    pub titled: bool,
    pub label: MemoryRenderBuffer,
    pub label_size: (i32, i32),
    /// The names its frame's four sides are drawn under.
    pub ids: [Id; 4],
}

/// The overview's own part, kept in [`State`].
#[derive(Default)]
pub struct WindowOverview {
    pub shown: Vec<Shown>,
    /// The one that is pointed at, by the pointer or the keys.
    pub marked: Option<WindowHandle>,
    /// The keys that went down while it was up: their release is the
    /// overview's too, though it may be gone by then.
    pub(crate) held: std::collections::HashSet<u32>,
    /// The button that went down on a space from far away: its release is
    /// the overview's too.
    pub(crate) button: Option<u32>,
    /// Where the view is to be, where the wheel said so.
    pub(crate) went: Option<(i32, i32)>,
    /// A key of the overview's was pressed: carried out after the key.
    pub(crate) asked: Option<String>,
}

/// Whether a key is one the overview answers to.
pub fn is_its_key(name: &str) -> bool {
    matches!(
        name,
        "ESCAPE" | "ENTER" | "SPACE" | "TAB" | "LEFT" | "RIGHT" | "UP" | "DOWN"
    )
}

/// Whether a key makes a space nearer or further, shows all of it, or
/// tidies it.
pub fn is_a_far_views_key(name: &str) -> bool {
    matches!(name, "EQUALS" | "MINUS" | "0" | "T")
}

/// How wide the title of a picture so wide may be. (Wider than a narrow
/// picture, so that a title can be read.)
fn title_width(rect: &Rect) -> i32 {
    rect.width.max(160)
}

impl State {
    /// Whether the overview of one workspace's windows is up.
    pub fn window_overview_is_up(&self) -> bool {
        !self.desktop.decorations_visible
            && !self.desktop.overview_all
            && self.workspace_overview.is_none()
            && self
                .desktop
                .windows
                .values()
                .any(|window| window.overview.is_some() && !window.hidden_by_wm)
    }

    /// What is drawn around the pictures is as the pictures are now: made
    /// anew where a place or a title is another, gone when the overview is.
    pub fn sync_window_overview(&mut self) {
        if !self.window_overview_is_up() {
            if let Some(far) = self.desktop.far.take() {
                // What floats is put where it was let go of now that it is
                // known where the view is.
                let camera = self
                    .window_overview
                    .went
                    .take()
                    .unwrap_or_else(|| far.camera_for(self.desktop.focused));
                self.desktop.canvas_changes.extend(far.floated(camera));
                // (That it is over is told, too.)
                self.host_soon();
            }
            if !self.window_overview.shown.is_empty() || self.window_overview.marked.is_some() {
                self.window_overview.shown.clear();
                self.window_overview.marked = None;
                self.desktop.needs_redraw = true;
            }
            return;
        }
        if let Some(far) = self.desktop.far.as_mut() {
            let windows = &self.desktop.windows;
            far.keep(|window| {
                windows
                    .get(&window)
                    .is_some_and(|window| window.overview.is_some())
            });
        }
        let pictures = self.desktop.far.as_ref().map(|far| far.pictures());
        let titled = |window: WindowHandle| {
            pictures.as_ref().is_none_or(|pictures| {
                pictures
                    .iter()
                    .any(|picture| picture.window == window && picture.titled)
            })
        };
        let mut there: Vec<(WindowHandle, Rect, String)> = self
            .desktop
            .windows
            .iter()
            .filter(|(_, window)| !window.hidden_by_wm && window.mapped && !window.minimized)
            .filter_map(|(id, window)| Some((*id, window.overview?, window.title.clone())))
            .collect();
        there.sort_by_key(|(id, rect, _)| (rect.y, rect.x, id.0));
        let same = there.len() == self.window_overview.shown.len()
            && there
                .iter()
                .zip(&self.window_overview.shown)
                .all(|((id, rect, title), shown)| {
                    *id == shown.window && *rect == shown.rect && *title == shown.title
                });
        if same {
            return;
        }
        let mut before = std::mem::take(&mut self.window_overview.shown);
        self.window_overview.shown = there
            .into_iter()
            .map(|(window, rect, title)| {
                let titled = titled(window);
                // (A picture that is dragged keeps the title made for it.)
                let known = before.iter().position(|shown| {
                    shown.window == window
                        && shown.title == title
                        && title_width(&shown.rect) == title_width(&rect)
                });
                if let Some(known) = known {
                    return Shown {
                        rect,
                        titled,
                        ..before.swap_remove(known)
                    };
                }
                let (label, label_size) =
                    crate::overview::label(&title, title_width(&rect), (225, 225, 230));
                Shown {
                    window,
                    rect,
                    title,
                    titled,
                    label,
                    label_size,
                    ids: std::array::from_fn(|_| Id::new()),
                }
            })
            .collect();
        // The window with the keyboard is the one pointed at first: Enter
        // goes back to it, the arrows go on from it.
        let marked = self
            .window_overview
            .marked
            .or(self.desktop.focused)
            .filter(|marked| {
                self.window_overview
                    .shown
                    .iter()
                    .any(|shown| shown.window == *marked)
            });
        self.window_overview.marked = marked;
        self.desktop.needs_redraw = true;
    }

    /// The overview is put away with nothing chosen.
    fn leave_window_overview(&mut self) {
        if let Err(error) = self.run_command(DispatchCommand::ToggleExpose) {
            log::warn!("the overview was not put away: {error}");
        }
    }

    /// This window is the one that was chosen: the overview is over.
    fn choose_in_window_overview(&mut self, window: WindowHandle) {
        // (The one with the keyboard already: nothing is chosen anew, the
        // overview is only put away.)
        if self.desktop.focused == Some(window) {
            self.leave_window_overview();
        } else {
            self.focus_window(window);
            self.settle();
        }
    }

    /// Whether a space is seen from far away, with the pointer on it (and
    /// not on a panel over it).
    fn far_view_is_pointed_at(&self) -> bool {
        let (x, y) = self.desktop.pointer;
        self.desktop.far.is_some()
            && self.window_overview_is_up()
            && self
                .layer_surface_under(
                    (f64::from(x), f64::from(y)).into(),
                    &[
                        smithay::wayland::shell::wlr_layer::Layer::Overlay,
                        smithay::wayland::shell::wlr_layer::Layer::Top,
                    ],
                )
                .is_none()
    }

    /// A button went down or up while a space is seen from far away.
    /// Returns whether it was the overview's.
    pub(crate) fn far_view_button(&mut self, button: u32, pressed: bool) -> bool {
        use gevrek_engine::far_view::LetGo;
        if pressed {
            if button != crate::input::BUTTON_LEFT || !self.far_view_is_pointed_at() {
                return false;
            }
            let at = self.desktop.pointer;
            if let Some(far) = self.desktop.far.as_mut() {
                far.press(at);
            }
            self.window_overview.button = Some(button);
            return true;
        }
        if self.window_overview.button != Some(button) {
            return false;
        }
        self.window_overview.button = None;
        let let_go = self.desktop.far.as_mut().and_then(|far| far.let_go());
        match let_go {
            Some(LetGo::Chosen(window)) => self.choose_in_window_overview(window),
            Some(LetGo::Ground) => self.leave_window_overview(),
            Some(LetGo::Dragged(Some(_))) => {
                if let Some(far) = &self.desktop.far {
                    self.desktop.canvas_changes.extend(far.changes());
                }
                self.host_soon();
            }
            Some(LetGo::Dragged(None)) | None => {}
        }
        true
    }

    /// The wheel was turned over a space that is seen from far away, by so
    /// many steps (more than none: nearer). Returns whether it was.
    pub fn far_view_wheel(&mut self, steps: f64) -> bool {
        if !self.far_view_is_pointed_at() {
            return false;
        }
        let at = self.desktop.pointer;
        if let Some(zoomed) = self.desktop.far.as_mut().map(|far| far.zoom(at, steps)) {
            self.far_view_zoomed(zoomed);
        }
        true
    }

    fn far_view_zoomed(&mut self, zoomed: gevrek_engine::far_view::Zoomed) {
        use gevrek_engine::far_view::{CanvasChange, Zoomed};
        match zoomed {
            Zoomed::Same => {}
            Zoomed::Changed => self.far_view_moved(),
            Zoomed::There { camera, window } => {
                // (Told first: the layout that follows is of the view one
                // went to.)
                self.desktop
                    .canvas_changes
                    .push(CanvasChange::Viewed { window, camera });
                self.window_overview.went = Some(camera);
                self.choose_in_window_overview(window);
            }
        }
    }

    fn far_view_moved(&mut self) {
        self.desktop.follow_far_view();
        self.sync_window_overview();
    }

    /// The pointer is over a picture: that one is pointed at. One that is
    /// held goes with it.
    pub(crate) fn window_overview_pointed(&mut self) {
        if self.window_overview.shown.is_empty() {
            return;
        }
        let at = self.desktop.pointer;
        if let Some(far) = self.desktop.far.as_mut().filter(|far| far.is_pressed()) {
            let moved = far.drag(at);
            let dragged = far.dragged();
            if moved {
                if let Some(dragged) = dragged {
                    self.desktop.raise(dragged);
                    self.window_overview.marked = Some(dragged);
                }
                self.far_view_moved();
            }
            return;
        }
        let (x, y) = self.desktop.pointer;
        let Some(under) = self.desktop.window_at(x, y) else {
            return;
        };
        if self
            .window_overview
            .shown
            .iter()
            .any(|shown| shown.window == under)
            && self.window_overview.marked != Some(under)
        {
            self.window_overview.marked = Some(under);
            self.desktop.needs_redraw = true;
        }
    }

    /// A key of the overview's: Escape puts it away, the arrows and Tab go
    /// from picture to picture, Enter and the space bar go to the window
    /// that is pointed at.
    pub(crate) fn window_overview_key(&mut self, name: &str) {
        if !self.window_overview_is_up() {
            return;
        }
        let places: Vec<Rect> = self
            .window_overview
            .shown
            .iter()
            .map(|shown| shown.rect)
            .collect();
        let at = self.window_overview.marked.and_then(|marked| {
            self.window_overview
                .shown
                .iter()
                .position(|shown| shown.window == marked)
        });
        let marked = self.window_overview.marked;
        match name {
            "ESCAPE" => self.leave_window_overview(),
            "ENTER" | "SPACE" => match marked {
                Some(marked) => self.choose_in_window_overview(marked),
                None => self.leave_window_overview(),
            },
            "EQUALS" | "MINUS" => {
                let steps = if name == "EQUALS" { 1.0 } else { -1.0 };
                if let Some(far) = self.desktop.far.as_mut() {
                    let zoomed = far.zoom_by_key(marked, steps);
                    self.far_view_zoomed(zoomed);
                }
            }
            "T" => {
                if self.desktop.far.as_mut().is_some_and(|far| far.tidy()) {
                    if let Some(far) = &self.desktop.far {
                        self.desktop.canvas_changes.extend(far.changes());
                    }
                    self.far_view_moved();
                }
            }
            "0" => {
                if self.desktop.far.as_mut().is_some_and(|far| far.fit()) {
                    self.far_view_moved();
                }
            }
            _ if places.is_empty() => {}
            _ => {
                let next = match (at, name) {
                    (None, _) => 0,
                    (Some(from), "TAB") => (from + 1) % places.len(),
                    (Some(from), key) => {
                        let (across, down) = match key {
                            "LEFT" => (-1, 0),
                            "RIGHT" => (1, 0),
                            "UP" => (0, -1),
                            _ => (0, 1),
                        };
                        gevrek_engine::expose::towards(&places, from, across, down).unwrap_or(from)
                    }
                };
                let window = self.window_overview.shown[next].window;
                self.window_overview.marked = Some(window);
                self.desktop.needs_redraw = true;
                if self
                    .desktop
                    .far
                    .as_mut()
                    .is_some_and(|far| far.reveal(window))
                {
                    self.far_view_moved();
                }
            }
        }
    }
}
