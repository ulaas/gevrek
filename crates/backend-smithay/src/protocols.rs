//! The protocols beyond the window basics: layer-shell (bars, launchers,
//! wallpapers and the space they reserve), activation requests, the window
//! list for external bars, and the small ones clients expect to find.

use crate::state::State;
use gevrek_engine::outputs::MonitorHandle;
use gevrek_engine::{Rect, WindowHandle};
use smithay::desktop::{layer_map_for_output, LayerSurface, WindowSurfaceType};
use smithay::input::pointer::CursorImageStatus;
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point};
use smithay::wayland::compositor::{add_pre_commit_hook, with_states};
use smithay::wayland::foreign_toplevel_list::{
    ForeignToplevelListHandler, ForeignToplevelListState,
};
use smithay::wayland::fractional_scale::{with_fractional_scale, FractionalScaleHandler};
use smithay::wayland::idle_inhibit::IdleInhibitHandler;
use smithay::wayland::selection::primary_selection::{
    PrimarySelectionHandler, PrimarySelectionState,
};
use smithay::wayland::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceCachedState,
    LayerSurfaceData, WlrLayerShellHandler, WlrLayerShellState,
};
use smithay::wayland::tablet_manager::TabletSeatHandler;
use smithay::wayland::xdg_activation::{
    XdgActivationHandler, XdgActivationState, XdgActivationToken, XdgActivationTokenData,
};

/// An activation token older than this no longer gives the focus.
const ACTIVATION_TOKEN_LIFETIME: std::time::Duration = std::time::Duration::from_secs(10);

/// Keep a program that commits a surface after its layer surface is gone,
/// as Qt does to hide a window (`destroy`, then a commit of no picture).
///
/// TODO(smithay): a workaround for a bug of Smithay 0.7.1. Remove it, or
/// change it to what is then needed, once Smithay is updated here to a
/// release with the fix: it is on Smithay's master since 2026-09-21
/// (<https://github.com/Smithay/smithay/pull/2174>, commit ed563d9, for
/// issue 1979), but not in 0.7.1. Smithay's own hook before a commit (`wlr_layer/handlers.rs`)
/// still checks the size and the anchors of a layer surface that was
/// destroyed. They were reset by then, so it finds "width 0 without
/// anchors" and posts the error to the dead object, which disconnects the
/// program without a word. To see whether it is still needed, take away
/// the call in `new_surface` (state.rs) and the anchors' reset in
/// `new_layer_surface` below, and run the tests
/// `a_commit_after_its_layer_surface_is_gone_keeps_the_client` and
/// `a_layer_surface_without_a_size_is_refused_on_a_used_surface_too`.
///
/// Hooks run in the order they were added. This one is added when the
/// surface is made, so before Smithay's, which comes with the layer
/// surface: it fixes the dead one to all edges, and the check passes.
pub(crate) fn keep_client_of_a_closed_layer(surface: &WlSurface) {
    add_pre_commit_hook::<State, _>(surface, |state, _display, surface| {
        let was_layer = with_states(surface, |data| {
            data.data_map.get::<LayerSurfaceData>().is_some()
        });
        if !was_layer
            || state
                .layer_shell_state
                .layer_surfaces()
                .any(|layer| layer.wl_surface() == surface)
        {
            return;
        }
        with_states(surface, |data| {
            data.cached_state
                .get::<LayerSurfaceCachedState>()
                .pending()
                .anchor = Anchor::all();
        });
    });
}

/// The layer a surface of a shell was on and how it took the keyboard
/// when it was last committed.
#[derive(Default)]
struct Standing(std::sync::Mutex<Option<(Layer, KeyboardInteractivity)>>);

/// Whether a surface that stands so has the keyboard without being
/// pressed: above the windows, and asking for all of it.
pub fn holds_the_keyboard(standing: (Layer, KeyboardInteractivity)) -> bool {
    matches!(standing.0, Layer::Top | Layer::Overlay)
        && standing.1 == KeyboardInteractivity::Exclusive
}

/// Whether a surface that has the keyboard lets go of it by a change of
/// how it stands: it held the keyboard and holds it no more (it left the
/// layers above the windows, or no longer asks for all of it), or it
/// takes no keyboard at all now. One that was given the keyboard by a
/// press keeps it through a change of its layer.
pub fn gives_up_the_keyboard(
    before: (Layer, KeyboardInteractivity),
    now: (Layer, KeyboardInteractivity),
) -> bool {
    (holds_the_keyboard(before) && !holds_the_keyboard(now))
        || (before.1 != KeyboardInteractivity::None && now.1 == KeyboardInteractivity::None)
}

/// The name the shell gives the surfaces that keep room for its zones
/// (`Place::reserved_strip`, as `crates/shell` opens them); an instance
/// of the shell may add to it.
pub const ZONES_ROOM: &str = "gevrek-zones-room";

/// The side of a display a layer surface keeps room at and how deep, by
/// what it is fixed to: one edge, or one edge and both beside it. `None`
/// for one that keeps none (no exclusive zone, or fixed to no single
/// side).
pub fn kept_side(
    anchor: smithay::wayland::shell::wlr_layer::Anchor,
    exclusive: i32,
) -> Option<(gevrek_engine::shell_room::Side, i32)> {
    use gevrek_engine::shell_room::Side;
    use smithay::wayland::shell::wlr_layer::Anchor;
    if exclusive <= 0 {
        return None;
    }
    let across = Anchor::LEFT | Anchor::RIGHT;
    let down = Anchor::TOP | Anchor::BOTTOM;
    let side = if anchor == Anchor::TOP || anchor == Anchor::TOP | across {
        Side::Top
    } else if anchor == Anchor::BOTTOM || anchor == Anchor::BOTTOM | across {
        Side::Bottom
    } else if anchor == Anchor::LEFT || anchor == Anchor::LEFT | down {
        Side::Left
    } else if anchor == Anchor::RIGHT || anchor == Anchor::RIGHT | down {
        Side::Right
    } else {
        return None;
    };
    Some((side, exclusive))
}

impl State {
    /// How much of the room kept on a display is the shell's zones' own:
    /// at each side the deepest room a surface of theirs keeps there, as
    /// the layers are arranged now. Told with the state, so that the
    /// shell can take its own room out of the work area it reads.
    pub fn zones_room(&self, id: MonitorHandle) -> gevrek_model::settings::ReservedArea {
        use gevrek_engine::shell_room::{by_display, ShellRoom};
        let Some((_, output)) = self.outputs.iter().find(|(known, _)| *known == id) else {
            return Default::default();
        };
        let rooms: Vec<ShellRoom> = layer_map_for_output(output)
            .layers()
            .filter(|layer| layer.namespace().starts_with(ZONES_ROOM))
            .filter_map(|layer| {
                let state = layer.cached_state();
                kept_side(state.anchor, state.exclusive_zone.into())
            })
            .map(|(side, depth)| ShellRoom {
                display: String::new(),
                side,
                depth,
            })
            .collect();
        by_display(&rooms).remove("").unwrap_or_default()
    }

    /// The display a layer surface is on.
    pub(crate) fn display_of_layer(&self, surface: &WlSurface) -> Option<MonitorHandle> {
        self.output_for_layer(surface).map(|(display, _)| display)
    }

    fn output_for_layer(&self, surface: &WlSurface) -> Option<(MonitorHandle, Output)> {
        self.outputs
            .iter()
            .find(|(_, output)| {
                layer_map_for_output(output)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned()
    }

    /// A layer surface was committed: arrange the layers of its output,
    /// answer its first commit with a configure, and give the windows the
    /// space that is left.
    pub(crate) fn layer_committed(&mut self, surface: &WlSurface) -> bool {
        let Some((id, output)) = self.output_for_layer(surface) else {
            return false;
        };
        let initial_configure_sent = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .map(|data| {
                    data.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .initial_configure_sent
                })
                .unwrap_or(true)
        });
        let standing = {
            let mut map = layer_map_for_output(&output);
            map.arrange();
            let layer = map
                .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .cloned();
            if let Some(layer) = &layer {
                if !initial_configure_sent {
                    layer.layer_surface().send_configure();
                }
            }
            layer.map(|layer| {
                let state = layer.cached_state();
                (state.layer, state.keyboard_interactivity)
            })
        };
        let wants_keyboard = standing.is_some_and(holds_the_keyboard);
        // What it was at its commit before this one: a surface may go to
        // another layer while it is shown (zones raised over the windows
        // to be looked at, and put back), and take the keyboard another
        // way.
        let before = standing.and_then(|now| {
            with_states(surface, |states| {
                states
                    .data_map
                    .insert_if_missing_threadsafe(Standing::default);
                states.data_map.get::<Standing>().and_then(|kept| {
                    kept.0
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .replace(now)
                })
            })
        });
        // A launcher or a lock prompt takes the keyboard while it is there.
        if wants_keyboard && self.layer_focus.as_ref() != Some(surface) {
            self.layer_focus = Some(surface.clone());
            self.desktop.focus_dirty = true;
        }
        if let (Some(before), Some(now)) = (before, standing) {
            // It had the keyboard because it held it, or cannot have it
            // any more: the keyboard goes back to the windows.
            if gives_up_the_keyboard(before, now) && self.layer_focus.as_ref() == Some(surface) {
                self.layer_focus = None;
                self.desktop.focus_dirty = true;
            }
        }
        self.update_work_area(id, &output);
        // On another layer, another thing may be under the pointer where
        // it rests: the surface itself, or what it covered.
        if before.is_some_and(|before| Some(before.0) != standing.map(|now| now.0)) {
            self.desktop.needs_redraw = true;
            let (x, y) = self.pointer_exact;
            self.pointer_moved((x, y).into(), self.start_time.elapsed().as_millis() as u32);
        }
        true
    }

    /// The space of an output that no bar reserves is where windows go.
    pub(crate) fn update_work_area(&mut self, id: MonitorHandle, output: &Output) {
        let free = layer_map_for_output(output).non_exclusive_zone();
        let Some(record) = self
            .desktop
            .outputs
            .iter_mut()
            .find(|record| record.id == id)
        else {
            return;
        };
        let work = record.work_of(Rect::new(free.loc.x, free.loc.y, free.size.w, free.size.h));
        if record.work == work {
            return;
        }
        self.desktop.needs_redraw = true;
        record.work = work;
        self.publish_outputs();
        self.core.executor.mark_layout_dirty(id);
        self.settle();
    }

    /// The layer surface at a point of an output, on one of `layers`, with
    /// the surface (or popup, or subsurface) of it that is there.
    pub(crate) fn layer_surface_under(
        &self,
        location: Point<f64, Logical>,
        layers: &[Layer],
    ) -> Option<(WlSurface, Point<f64, Logical>)> {
        for (id, output) in &self.outputs {
            let Some(screen) = self.desktop.output_rectangle(*id) else {
                continue;
            };
            let local: Point<f64, Logical> = (
                location.x - f64::from(screen.x),
                location.y - f64::from(screen.y),
            )
                .into();
            let map = layer_map_for_output(output);
            for layer in layers {
                let Some(surface) = map.layer_under(*layer, local) else {
                    continue;
                };
                let Some(geometry) = map.layer_geometry(surface) else {
                    continue;
                };
                let inside = local - geometry.loc.to_f64();
                if let Some((found, at)) = surface.surface_under(inside, WindowSurfaceType::ALL) {
                    let global = (
                        f64::from(at.x + geometry.loc.x + screen.x),
                        f64::from(at.y + geometry.loc.y + screen.y),
                    )
                        .into();
                    return Some((found, global));
                }
            }
        }
        None
    }

    /// A click on a layer surface that takes the keyboard on demand gives
    /// it the keyboard; a click anywhere else takes it back.
    pub(crate) fn click_layer_focus(&mut self, location: Point<f64, Logical>) {
        // Only a layer surface that is what the press landed on: one below
        // the windows (the zones' surface fills every display) is under
        // each of them, and a press on a window is not a press on it.
        let topmost = self.surface_under(location).1.map(|(surface, _)| surface);
        let clicked = self
            .layer_surface_under(
                location,
                &[Layer::Overlay, Layer::Top, Layer::Bottom, Layer::Background],
            )
            .map(|(surface, _)| surface)
            .filter(|surface| topmost.as_ref() == Some(surface));
        let wanted = clicked.filter(|surface| {
            self.output_for_layer(surface).is_some_and(|(_, output)| {
                layer_map_for_output(&output)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some_and(|layer| layer.can_receive_keyboard_focus())
            })
        });
        let exclusive = self.layer_focus.as_ref().is_some_and(|surface| {
            self.output_for_layer(surface).is_some_and(|(_, output)| {
                layer_map_for_output(&output)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some_and(|layer| {
                        layer.cached_state().keyboard_interactivity
                            == KeyboardInteractivity::Exclusive
                    })
            })
        });
        // An exclusive surface keeps the keyboard until it goes away.
        if exclusive && wanted.is_none() {
            return;
        }
        if self.layer_focus != wanted {
            self.layer_focus = wanted;
            self.desktop.focus_dirty = true;
        }
    }

    /// Tell the window list (external bars) about a new window.
    pub(crate) fn announce_toplevel(&mut self, id: WindowHandle) {
        let Some(window) = self.desktop.windows.get(&id) else {
            return;
        };
        let handle = self
            .foreign_toplevels
            .new_toplevel::<State>(window.title.clone(), window.app_id.clone());
        handle.send_done();
        self.foreign_handles.insert(id, handle);
    }

    /// The title or application id of a window changed.
    pub(crate) fn update_toplevel(&mut self, id: WindowHandle) {
        let (Some(window), Some(handle)) =
            (self.desktop.windows.get(&id), self.foreign_handles.get(&id))
        else {
            return;
        };
        handle.send_title(&window.title);
        handle.send_app_id(&window.app_id);
        handle.send_done();
    }

    /// A window is gone.
    pub(crate) fn withdraw_toplevel(&mut self, id: WindowHandle) {
        if let Some(handle) = self.foreign_handles.remove(&id) {
            self.foreign_toplevels.remove_toplevel(&handle);
        }
    }
}

impl WlrLayerShellHandler for State {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell_state
    }

    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        layer: Layer,
        namespace: String,
    ) {
        // A surface used for a layer before starts from nothing again, not
        // from the anchors `keep_client_of_a_closed_layer` left (goes with it).
        with_states(surface.wl_surface(), |data| {
            data.cached_state
                .get::<LayerSurfaceCachedState>()
                .pending()
                .anchor = Anchor::empty();
        });
        let named = output.is_some();
        // On the output the client named, else the one the pointer is on.
        let output = output.as_ref().and_then(Output::from_resource).or_else(|| {
            let at_pointer = gevrek_engine::Desktop::output_at_cursor(&self.desktop);
            self.outputs
                .iter()
                .find(|(id, _)| Some(*id) == at_pointer)
                .or(self.outputs.first())
                .map(|(_, output)| output.clone())
        });
        let Some(output) = output else {
            log::debug!(
                "the layer surface {namespace:?} ({layer:?}) is not shown: there is no display"
            );
            return;
        };
        log::debug!(
            "{} made the layer surface {namespace:?} ({layer:?}) on {}{}",
            self.client_named(surface.wl_surface()),
            output.name(),
            if named {
                ""
            } else {
                ", the display it did not name"
            },
        );
        let mut map = layer_map_for_output(&output);
        if let Err(error) = map.map_layer(&LayerSurface::new(surface, namespace)) {
            log::warn!("layer surface: {error:?}");
        }
    }

    /// A popup was given a layer surface (a panel's menu): placed where
    /// its program asks, moved by the program's own rules so that all of
    /// it is on the surface's output. This is its first configure: until
    /// it has a parent there is nothing to place it against.
    fn new_popup(
        &mut self,
        parent: WlrLayerSurface,
        popup: smithay::wayland::shell::xdg::PopupSurface,
    ) {
        let positioner = popup.with_pending_state(|state| state.positioner);
        let target = self
            .output_for_layer(parent.wl_surface())
            .and_then(|(id, output)| {
                let screen = self.desktop.output_rectangle(id)?;
                let map = layer_map_for_output(&output);
                let layer =
                    map.layer_for_surface(parent.wl_surface(), WindowSurfaceType::TOPLEVEL)?;
                let at = map.layer_geometry(layer)?.loc;
                // The output as the layer surface sees it.
                Some(smithay::utils::Rectangle::new(
                    (-at.x, -at.y).into(),
                    (screen.width, screen.height).into(),
                ))
            });
        let geometry = match target {
            Some(target) => positioner.get_unconstrained_geometry(target),
            None => positioner.get_geometry(),
        };
        popup.with_pending_state(|state| state.geometry = geometry);
        log::debug!(
            "the popup is given {}",
            self.surface_named(parent.wl_surface())
        );
        if let Err(error) = popup.send_configure() {
            log::debug!("popup configure: {error:?}");
        }
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        let wl_surface = surface.wl_surface().clone();
        let found = self.outputs.iter().find_map(|(id, output)| {
            let mut map = layer_map_for_output(output);
            let layer = map
                .layers()
                .find(|layer| layer.layer_surface() == &surface)
                .cloned()?;
            map.unmap_layer(&layer);
            log::debug!(
                "the layer surface {:?} on {} is closed",
                layer.namespace(),
                output.name()
            );
            Some((*id, output.clone()))
        });
        if self.layer_focus.as_ref() == Some(&wl_surface) {
            self.layer_focus = None;
            self.desktop.focus_dirty = true;
        }
        if let Some((id, output)) = found {
            self.update_work_area(id, &output);
        }
        self.settle();
    }
}

impl XdgActivationHandler for State {
    fn activation_state(&mut self) -> &mut XdgActivationState {
        &mut self.activation_state
    }

    /// A client asks for one of its windows (or another client's, with a
    /// token it was handed) to get the focus. With `prevent_focus_steal`
    /// the request needs a token made from a user action; without it a
    /// fresh token is enough.
    fn request_activation(
        &mut self,
        token: XdgActivationToken,
        token_data: XdgActivationTokenData,
        surface: WlSurface,
    ) {
        let fresh = token_data.timestamp.elapsed() < ACTIVATION_TOKEN_LIFETIME;
        let from_user_action = token_data.serial.is_some();
        self.activation_state.remove_token(&token);
        let Some(id) = self.desktop.id_of_surface(&surface) else {
            log::debug!(
                "{} asked for the focus for a surface that is no window: left as it is",
                self.surface_named(&surface)
            );
            return;
        };
        log::debug!(
            "{} asks for the focus (token {}, {})",
            self.window_named(id),
            if fresh { "fresh" } else { "too old" },
            if from_user_action {
                "made from a user action"
            } else {
                "made from no user action"
            },
        );
        self.activation_requested(id, fresh, from_user_action);
    }
}

impl State {
    /// A window asks for the focus with a token that is `fresh` or not and
    /// was made `from_user_action` or not. Whether it got it.
    ///
    /// The window rules come first: a window with `NoFocus` never gets the
    /// focus this way, and one with `NoInitialFocus` does not get it before
    /// it has had it once (a program started with a token of its launcher
    /// asks as it opens). Then the focus-steal policy: the token must be
    /// fresh, and made from a user action unless the program is on the
    /// whitelist.
    pub fn activation_requested(
        &mut self,
        id: gevrek_engine::WindowHandle,
        fresh: bool,
        from_user_action: bool,
    ) -> bool {
        let executor = &self.core.executor;
        let refused_by_rule = executor.no_focus_enabled(id)
            || (executor.no_initial_focus_enabled(id) && !self.desktop.had_focus.contains(&id));
        // A program on the whitelist may always take the focus.
        let program = gevrek_engine::WindowQueries::exe(&self.desktop, id);
        let allowed = !refused_by_rule
            && fresh
            && (from_user_action || self.core.focus_manager.can_steal_focus(&program));
        if !allowed {
            log::info!(
                "Window {id:?} asked for the focus and was refused{}",
                if refused_by_rule {
                    " by a window rule"
                } else {
                    ""
                }
            );
            // (It asks for the person's attention instead: its button
            // says so until it gets the focus.)
            self.set_urgent(id, true);
            return false;
        }
        if !self.desktop.shown(id) {
            log::debug!(
                "{} is not given the focus: it is not shown",
                self.window_named(id)
            );
            return false;
        }
        self.focus_window(id);
        true
    }
}

impl ForeignToplevelListHandler for State {
    fn foreign_toplevel_list_state(&mut self) -> &mut ForeignToplevelListState {
        &mut self.foreign_toplevels
    }
}

impl FractionalScaleHandler for State {
    fn new_fractional_scale(&mut self, surface: WlSurface) {
        // Until the surface is known to be a window on some output
        // (`sync_surface_outputs`): the output the pointer is on, where a
        // new window opens.
        // (A surface of the shell is on the output it was made for.)
        let pointer = self.desktop.pointer;
        let preferred = match self.output_for_layer(&surface) {
            Some((_, output)) => output.current_scale().fractional_scale(),
            None => self
                .desktop
                .outputs
                .iter()
                .find(|output| output.rect.contains_point(pointer.0, pointer.1))
                .or_else(|| self.desktop.outputs.first())
                .map_or(1.0, |output| output.scale),
        };
        with_states(&surface, |states| {
            with_fractional_scale(states, |scale| scale.set_preferred_scale(preferred));
        });
    }
}

impl IdleInhibitHandler for State {
    fn inhibit(&mut self, surface: WlSurface) {
        log::debug!(
            "{} keeps the session from going idle",
            self.surface_named(&surface)
        );
        self.idle_inhibitors.insert(surface);
        self.sync_idle_inhibit();
    }

    fn uninhibit(&mut self, surface: WlSurface) {
        log::debug!(
            "{} no longer keeps the session from going idle",
            self.surface_named(&surface)
        );
        self.idle_inhibitors.remove(&surface);
        self.sync_idle_inhibit();
    }
}

impl PrimarySelectionHandler for State {
    fn primary_selection_state(&self) -> &PrimarySelectionState {
        &self.primary_selection_state
    }
}

impl TabletSeatHandler for State {
    fn tablet_tool_image(
        &mut self,
        _tool: &smithay::backend::input::TabletToolDescriptor,
        _image: CursorImageStatus,
    ) {
    }
}

smithay::delegate_layer_shell!(State);
smithay::delegate_xdg_activation!(State);
smithay::delegate_foreign_toplevel_list!(State);
smithay::delegate_fractional_scale!(State);
smithay::delegate_idle_inhibit!(State);
smithay::delegate_primary_selection!(State);
smithay::delegate_viewporter!(State);
smithay::delegate_cursor_shape!(State);
