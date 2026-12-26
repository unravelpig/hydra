//! Browse the disk inside Big Picture and pick a file (or a folder): the
//! drives, the current folder's entries filtered by extension, "Select this
//! directory", the read-only path field.
//!
//! The logic is `hydra_core::file_explorer` (the folder's entries, the
//! drives, the path info, the filters, the parent path) and the icons
//! `hydra_bp_data::helpers::file_entry_icon`. Reads only.
//!
//! The shell's `Modal` has no back button, so the chrome is drawn here as
//! the download modal's (TODO(shell)). B goes to the parent folder
//! (then the drives, then closes); holding B closes; Escape doesn't.
//!
//! Animations: the dialog's presence (the shell's `ModalMotion`), the rows' background
//! (0.15s ease) and their size's fade (0.15s ease), the skeleton's shimmer.

use std::rc::Rc;
use std::time::Instant;

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::*, px,
};
use hydra_bp_nav::screen_actions::{ScreenActionDefinition, ScreenActions};
use hydra_bp_nav::{FocusDirection, FocusOverrideTarget, FocusOverrides};
use hydra_core::file_explorer::{self as fe, DirectoryEntry, FileFilter};

use crate::app::tr;
use crate::big_picture::app::BigPicture;
use crate::big_picture::components::empty_state::EmptyState;
use crate::big_picture::components::modal::ModalMotion;
use crate::big_picture::components::{css, exact, icon};
use crate::big_picture::nav::{
    self, Handler,
    elements::{FocusItem, Group, Layer},
};
use crate::big_picture::theme;

/// Finds the opener's explorer from the root.
pub type Access = fn(&mut BigPicture) -> &mut FileExplorerModal;
/// Called with the picked path.
pub type OnSelect = Rc<dyn Fn(String, &mut App)>;

const SKELETON_COUNT: usize = 6;
const SELECT_DIR_ID: &str = "file-explorer-select-dir";
/// The handheld layout's own: the system's dialog, and the drives.
const SYSTEM_ID: &str = "file-explorer-system";
const DRIVES_ID: &str = "file-explorer-drives";

fn drive_focus_id(drive: &str) -> String {
    format!("file-explorer-drive-{drive}")
}

fn entry_focus_id(path: &str) -> String {
    format!("file-explorer-entry-{path}")
}

/// What the explorer opens with.
pub struct FileExplorerOptions {
    pub title: SharedString,
    pub initial_path: Option<String>,
    pub filters: Vec<FileFilter>,
    pub select_directory: bool,
    pub select_file_and_directory: bool,
    pub on_select: OnSelect,
}

pub struct FileExplorerModal {
    access: Access,
    layer_id: String,
    motion: ModalMotion,
    options: Option<FileExplorerOptions>,
    current_path: String,
    entries: Vec<DirectoryEntry>,
    drives: Vec<String>,
    loading: bool,
    error: Option<String>,
    /// Bumped on every load: late answers are dropped.
    request: u64,
    /// The folder just left by going up: the focus stays on it.
    came_from: Option<String>,
}

fn shortcuts_region(layer_id: &str) -> String {
    format!("file-explorer-shortcuts-{layer_id}")
}

fn list_scroll_id(layer_id: &str) -> String {
    format!("file-explorer-list-{layer_id}")
}

/// The system's own dialog, for who would rather use it (the handheld
/// layout: a finger drives it well). A pick is as one made here.
fn open_system_dialog(access: Access) -> Handler {
    Handler::new(move |window, cx| {
        let owner = crate::services::file_dialog::Owner::of(window);
        let Some(root) = crate::big_picture::root() else {
            return;
        };
        let asked = root.update(cx, |root, _| {
            let modal = access(root);
            modal.options.as_ref().map(|o| {
                (
                    o.title.to_string(),
                    o.filters.clone(),
                    o.select_directory && !o.select_file_and_directory,
                    // (a folder that can't be read: the system's own choice)
                    if modal.error.is_some() {
                        String::new()
                    } else {
                        modal.current_path.clone()
                    },
                )
            })
        });
        let Some((title, filters, folder, at)) = asked else {
            return;
        };
        crate::ui_thread::spawn(
            "bp-file-explorer-system",
            move || {
                // HYDRA_DEV_PICK_FILE answers the dialog in scripted runs
                if let Some(path) = std::env::var_os("HYDRA_DEV_PICK_FILE") {
                    return Some(path.to_string_lossy().into_owned());
                }
                if hydra_core::test_mode::block("the system's file dialog") {
                    return None;
                }
                let mut dialog = crate::services::file_dialog::FileDialog::new()
                    .over(owner)
                    .set_title(title);
                if !at.is_empty() {
                    dialog = dialog.set_directory(at);
                }
                if folder {
                    dialog.pick_folder()
                } else {
                    for filter in filters {
                        dialog = dialog.add_filter(filter.name, &filter.extensions);
                    }
                    dialog.pick_file()
                }
                .map(|path| path.to_string_lossy().into_owned())
            },
            move |picked, cx| {
                let Some(path) = picked else {
                    return;
                };
                let on_select = crate::big_picture::root().and_then(|root| {
                    root.update(cx, |root, _| {
                        let modal = access(root);
                        // (closed meanwhile: the pick is for nobody)
                        modal
                            .visible()
                            .then(|| modal.options.as_ref().map(|o| o.on_select.clone()))
                            .flatten()
                    })
                });
                if let Some(on_select) = on_select {
                    on_select(path, cx);
                }
            },
        );
    })
}

fn update(access: Access, cx: &mut App, f: impl FnOnce(&mut FileExplorerModal)) {
    if let Some(root) = crate::big_picture::root() {
        root.update(cx, |root, cx| {
            f(access(root));
            cx.notify();
        });
    }
}

fn handler(access: Access, f: impl Fn(&mut FileExplorerModal) + 'static) -> Handler {
    let f = Rc::new(f);
    Handler::new(move |_, cx| {
        let f = f.clone();
        update(access, cx, move |m| f(m));
    })
}

/// Calls the opener with the picked path after the root's update (the
/// opener updates the root again).
fn select(access: Access, path: String) -> Handler {
    Handler::new(move |_, cx| {
        let Some(root) = crate::big_picture::root() else {
            return;
        };
        let on_select = root.update(cx, |root, _| {
            access(root).options.as_ref().map(|o| o.on_select.clone())
        });
        if let Some(on_select) = on_select {
            on_select(path.clone(), cx);
        }
    })
}

impl FileExplorerModal {
    pub fn new(access: Access, layer_id: impl Into<String>) -> Self {
        FileExplorerModal {
            access,
            layer_id: layer_id.into(),
            motion: ModalMotion::new(),
            options: None,
            current_path: String::new(),
            entries: Vec::new(),
            drives: Vec::new(),
            loading: false,
            error: None,
            request: 0,
            came_from: None,
        }
    }

    pub fn visible(&self) -> bool {
        self.motion.visible()
    }

    /// Opens the explorer: resolve the start folder, list the drives.
    pub fn open(&mut self, options: FileExplorerOptions, _cx: &mut Context<BigPicture>) {
        let initial = options.initial_path.clone();
        self.options = Some(options);
        self.current_path.clear();
        self.entries.clear();
        self.drives.clear();
        self.error = None;
        self.loading = true;
        self.request += 1;
        self.motion.set_visible(true, Instant::now());
        let (access, request) = (self.access, self.request);
        let preferences = crate::app::preferences();
        crate::ui_thread::spawn(
            "bp-file-explorer-start",
            move || {
                let downloads = preferences
                    .get("downloadsPath")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);
                let fallback = crate::game::default_downloads_path();
                let start =
                    fe::resolve_start_path(initial.as_deref(), downloads.as_deref(), &fallback);
                (start, fe::list_drives())
            },
            move |(start, drives), cx| {
                update(access, cx, |m| {
                    if m.request != request {
                        return;
                    }
                    m.drives = drives;
                    m.navigate(start);
                })
            },
        );
    }

    /// Closes the explorer.
    pub fn close(&mut self) {
        self.motion.set_visible(false, Instant::now());
        self.request += 1;
    }

    /// Go to `path` and load the folder.
    fn navigate(&mut self, path: String) {
        nav::elements::scroll_handle(&list_scroll_id(&self.layer_id))
            .set_offset(gpui::point(px(0.), px(0.)));
        self.came_from = Some(std::mem::take(&mut self.current_path)).filter(|from| {
            !from.is_empty()
                && (path.is_empty() || fe::parent_path(from).as_deref() == Some(path.as_str()))
        });
        self.current_path = path.clone();
        self.request += 1;
        self.error = None;
        if path.is_empty() {
            self.entries.clear();
            self.loading = false;
            return;
        }
        self.loading = true;
        let handheld = crate::big_picture::handheld::enabled();
        let (access, request) = (self.access, self.request);
        crate::ui_thread::spawn(
            "bp-file-explorer-read",
            move || {
                let mut entries = fe::read_directory(&path).map_err(|e| e.kind())?;
                if handheld {
                    entries.retain(|entry| !fe::is_protected(&entry.path));
                }
                Ok(entries)
            },
            move |result, cx| {
                update(access, cx, |m| {
                    if m.request != request {
                        return;
                    }
                    m.loading = false;
                    match result {
                        Ok(entries) => m.entries = entries,
                        Err(kind) => {
                            m.entries.clear();
                            m.error = Some(
                                tr(match kind {
                                    std::io::ErrorKind::PermissionDenied => {
                                        "big_picture.file_explorer_error_eacces"
                                    }
                                    std::io::ErrorKind::NotFound => {
                                        "big_picture.file_explorer_error_enoent"
                                    }
                                    std::io::ErrorKind::NotADirectory => {
                                        "big_picture.file_explorer_error_enotdir"
                                    }
                                    _ => "big_picture.file_explorer_error_default",
                                })
                                .to_string(),
                            );
                        }
                    }
                })
            },
        );
    }

    /// B: the parent, else the drives, else close.
    fn back(&mut self) {
        if let Some(parent) = fe::parent_path(&self.current_path) {
            self.navigate(parent);
        } else if self.current_path.is_empty() || self.drives.is_empty() {
            self.close();
        } else {
            self.navigate(String::new());
        }
    }

    fn has_parent(&self) -> bool {
        !self.current_path.is_empty()
            && (fe::parent_path(&self.current_path).is_some() || !self.drives.is_empty())
    }

    /// The header's back button: the parent, else the drives.
    fn go_to_parent(&mut self) {
        if let Some(parent) = fe::parent_path(&self.current_path) {
            self.navigate(parent);
        } else if !self.drives.is_empty() {
            self.navigate(String::new());
        }
    }

    fn filtered(&self) -> Vec<DirectoryEntry> {
        let Some(options) = &self.options else {
            return Vec::new();
        };
        if !self.drives.is_empty() && self.current_path.is_empty() {
            return Vec::new();
        }
        let filters = fe::normalize_filters(&options.filters);
        self.entries
            .iter()
            .filter(|e| {
                fe::matches_filters(
                    e,
                    filters.as_ref(),
                    options.select_directory && !options.select_file_and_directory,
                )
            })
            .cloned()
            .collect()
    }

    /// The modal while it is mounted: a portal over the window.
    pub fn render(
        &mut self,
        window: &mut Window,
        _cx: &mut Context<BigPicture>,
    ) -> Option<AnyElement> {
        let now = Instant::now();
        if !self.motion.mounted(now) {
            return None;
        }
        if self.motion.running(now) || self.loading {
            window.request_animation_frame();
        }
        let access = self.access;
        let layer_id = self.layer_id.clone();
        let pointer = nav::pointer_events();
        let visible = self.motion.visible();
        let exiting = self.motion.exiting(now);
        let entries = self.filtered();
        let select_directory = self.options.as_ref().is_some_and(|o| o.select_directory);
        let show_select_dir = select_directory && !self.current_path.is_empty();
        let show_drives = self.current_path.is_empty() && !self.drives.is_empty();
        let handheld = crate::big_picture::handheld::enabled();
        let pointer = pointer || handheld;
        // the first focus
        let came_from = self
            .came_from
            .as_ref()
            .filter(|_| handheld)
            .and_then(|from| {
                if show_drives {
                    self.drives
                        .iter()
                        .find(|drive| *drive == from)
                        .map(|drive| drive_focus_id(drive))
                } else {
                    entries
                        .iter()
                        .find(|entry| entry.path == *from)
                        .map(|entry| entry_focus_id(&entry.path))
                }
            });
        let initial_focus = if came_from.is_some() {
            came_from
        } else if handheld && !show_drives && !show_select_dir && entries.is_empty() {
            (!self.loading).then(|| SYSTEM_ID.to_string())
        } else if show_select_dir {
            Some(SELECT_DIR_ID.to_string())
        } else if show_drives {
            self.drives.first().map(|d| drive_focus_id(d))
        } else {
            entries.first().map(|e| entry_focus_id(&e.path))
        };
        let title = self
            .options
            .as_ref()
            .map(|o| o.title.clone())
            .unwrap_or_default();
        let has_parent = self.has_parent();
        if handheld && visible && has_parent {
            crate::big_picture::handheld::hints::back_within_layer();
        }

        let element = nav::elements::without_region(|| {
            // press B → back, hold B → close
            let mut actions = ScreenActions::default();
            if exiting {
                actions.press.b = Some(ScreenActionDefinition::Handler(Handler::new(|_, _| {})));
            } else if visible {
                let layer = layer_id.clone();
                actions.press.b = Some(ScreenActionDefinition::Handler(Handler::new(
                    move |_, cx| {
                        if nav::active_layer_id().as_deref() == Some(layer.as_str()) {
                            update(access, cx, |m| m.back());
                        }
                    },
                )));
                actions.hold.b = Some(ScreenActionDefinition::Handler(handler(access, |m| {
                    m.close()
                })));
            }
            nav::screen_actions(format!("file-explorer-back-{layer_id}"), actions);

            let mut layer = Layer::new(layer_id.clone()).generated();
            if handheld {
                layer = layer.root_region(shortcuts_region(&layer_id));
            }
            if let Some(initial) = &initial_focus {
                layer = layer.initial_focus(initial.clone());
            }
            let content = layer.scope(|| {
                self.render_body(
                    &entries,
                    show_select_dir,
                    show_drives,
                    initial_focus.as_deref(),
                    window,
                )
            });

            let close = div()
                .id("file-explorer-close")
                .absolute()
                .right(px(theme::spacing(6.)))
                .top(px(theme::spacing(6.)))
                // (room for a finger, the cross where it was)
                .when(handheld, |d| {
                    d.right(px(theme::spacing(6.) - 14.))
                        .top(px(theme::spacing(6.) - 14.))
                        .p(px(14.))
                })
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.5)
                .transitions(|t| t.opacity(css(200, crate::theme::ease_in_out)))
                .child(icon("x", 24., theme::text()))
                .when(crate::big_picture::nav::taps(), |d| {
                    let on_close = handler(access, |m| m.close());
                    d.cursor_pointer()
                        .when(pointer, |d| d.hover(|s| s.opacity(1.)))
                        .on_click(move |_, window, cx| (on_close.0)(window, cx))
                });
            let back = has_parent.then(|| {
                let on_back = handler(access, |m| m.go_to_parent());
                div()
                    .id("file-explorer-back")
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(px(theme::SPACING_UNIT))
                    .when(handheld, |d| d.p(px(12.)).m(px(-12.)).mr(px(0.)))
                    .rounded(px(crate::big_picture::theme::corner(theme::spacing(1.5))))
                    .opacity(0.8)
                    .transitions(|t| t.opacity(css(200, crate::theme::ease_in_out)))
                    .child(icon("arrow-left", 20., theme::text()))
                    .when(crate::big_picture::nav::taps(), |d| {
                        d.cursor_pointer()
                            .when(pointer, |d| d.hover(|s| s.opacity(1.)))
                            .on_click(move |_, window, cx| (on_back.0)(window, cx))
                    })
            });
            let header = div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .p(px(theme::spacing(6.)))
                .gap(px(theme::spacing(2.)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::SPACING_UNIT))
                        .opacity(0.8)
                        .text_size(px(16.))
                        .line_height(theme::normal_line_height(16.))
                        .font_weight(FontWeight::BOLD)
                        .children(back)
                        .child(title.clone()),
                )
                .child(close);
            let viewport = window.viewport_size();
            let (viewport_w, viewport_h) = (f32::from(viewport.width), f32::from(viewport.height));
            // max height: the window's less 64px, at most 60% of it
            let max_h = (viewport_h - theme::spacing(6.))
                .min(viewport_h - 64.)
                .min(viewport_h * 0.6);
            // a handheld's screen is small: all of it but the bars
            let max_h = if handheld {
                viewport_h - 2. * (crate::big_picture::handheld::hints::HEIGHT + 4.)
            } else {
                max_h
            };
            let width = if handheld { 860f32 } else { 672. };
            let opacity = self.motion.opacity(now);
            let aside = div()
                .id(SharedString::from(format!("modal-{layer_id}")))
                .relative()
                .flex()
                .flex_col()
                .overflow_hidden()
                .w(px(width.min(viewport_w - 24.)))
                .max_h(px(max_h))
                .when(handheld, |d| d.h(px(max_h)))
                .rounded(px(crate::big_picture::theme::corner(theme::spacing(3.))))
                .bg(theme::background())
                .border_1()
                .border_color(theme::secondary())
                .text_color(theme::text())
                .shadow(vec![crate::big_picture::components::css_shadow(
                    0.,
                    24.,
                    80.,
                    theme::black(0.55),
                )])
                .opacity(opacity)
                .when(opacity < 1., |d| d.opacity_group())
                .transform(
                    gpui::ElementTransform::translate(px(0.), px(self.motion.y(now)))
                        .then_scale(self.motion.scale(now)),
                )
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(header)
                .child(
                    // the body: the divider and the content. The dialog
                    // only has a max height, so the content's `flex: 1`
                    // basis falls back to its content's height and a dialog
                    // held to 60% of the window shrinks the divider with
                    // it, each by its share, as the shared modal does
                    // (`components::modal`)
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .child(
                            div()
                                .h(px(1.))
                                .flex_shrink(if handheld { 0. } else { 1. })
                                .min_h(px(0.))
                                .mx(px(theme::spacing(6.)))
                                .bg(theme::white(0.1)),
                        )
                        .child(
                            // the content: a flex column that fills the rest, clipped
                            div()
                                .flex()
                                .flex_col()
                                .flex_grow(1.)
                                .flex_shrink(1.)
                                .flex_basis(gpui::Length::Auto)
                                .min_h(px(0.))
                                .overflow_hidden()
                                .p(px(theme::spacing(6.)))
                                .child(content),
                        ),
                );
            let layer = layer_id.clone();
            let on_backdrop = handler(access, |m| m.close());
            div()
                .w(px(viewport_w))
                .h(px(viewport_h))
                .child(
                    crate::big_picture::components::backdrop::backdrop(
                        self.motion.backdrop(now),
                        None,
                    )
                    .id(SharedString::from(format!("backdrop-{layer_id}")))
                    .when(visible, |d| {
                        d.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
                            if nav::active_layer_id().as_deref() == Some(layer.as_str()) {
                                (on_backdrop.0)(window, cx);
                            }
                        })
                    })
                    .occlude()
                    .child(aside),
                )
                .into_any_element()
        });
        // the backdrop: the shell's modal layer, over the page and under the
        // header and the sidebar
        crate::big_picture::components::modal::layer_portal(element);
        None
    }

    /// The explorer's body: the skeletons, the error, or the path field
    /// and the list.
    fn render_body(
        &self,
        entries: &[DirectoryEntry],
        show_select_dir: bool,
        show_drives: bool,
        initial_focus: Option<&str>,
        window: &mut Window,
    ) -> AnyElement {
        let access = self.access;
        let handheld = crate::big_picture::handheld::enabled();
        // the first row, which the buttons above go down to
        let first_row = if show_select_dir {
            Some(SELECT_DIR_ID.to_string())
        } else if show_drives {
            self.drives.first().map(|drive| drive_focus_id(drive))
        } else {
            entries.first().map(|entry| entry_focus_id(&entry.path))
        }
        .filter(|_| !self.loading && self.error.is_none());
        let body = div()
            .when(handheld, |d| {
                d.gap(px(theme::spacing(3.)))
                    .child(self.render_shortcuts(first_row.clone()))
            })
            .flex()
            .flex_col()
            .when(!handheld, |d| d.gap(px(theme::spacing(2.))))
            .flex_1()
            .min_h_0();
        if self.loading {
            let skeletons = (0..SKELETON_COUNT).map(|_| {
                crate::big_picture::components::skeleton::skeleton(1500., window)
                    .h(px(36.))
                    .rounded(px(crate::big_picture::theme::corner(theme::spacing(1.5))))
                    .into_any_element()
            });
            return body
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(theme::spacing(2.)))
                        .py(px(theme::spacing(2.)))
                        .children(skeletons),
                )
                .into_any_element();
        }
        if let Some(error) = &self.error {
            return body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(theme::spacing(8.)))
                        .text_size(px(14.))
                        .text_color(theme::text_error())
                        .child(SharedString::from(error.clone())),
                )
                .into_any_element();
        }
        let path_field = div()
            .relative()
            .flex()
            .items_center()
            .w_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .w_full()
                    .h(px(44.))
                    .py(px(theme::spacing(2.)))
                    .pr(px(theme::spacing(4.)))
                    .pl(px(46.))
                    .rounded(px(crate::big_picture::theme::corner(theme::spacing(2.))))
                    .border_1()
                    .border_color(theme::secondary_border())
                    .bg(theme::background())
                    .text_size(px(14.))
                    .line_height(px(16.59))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .map(|d| {
                        if self.current_path.is_empty() {
                            d.text_color(theme::text_secondary())
                                .child(exact(&tr("big_picture.file_explorer_path_placeholder")))
                        } else {
                            d.text_color(theme::text())
                                .child(SharedString::from(self.current_path.clone()))
                        }
                    }),
            )
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .flex()
                    .items_center()
                    .child(icon("folder-open-fill-24", 24., theme::text_secondary())),
            );
        let list_region = format!("file-explorer-region-{}", self.layer_id);
        let list = nav::elements::list_scroll(&list_scroll_id(&self.layer_id), || {
            Group::vertical(list_region.clone()).scope(|| {
                let row = |focus_id: String,
                           glyph: AnyElement,
                           name: SharedString,
                           meta: Option<String>,
                           action: Handler| {
                    let focus_visible = nav::is_focus_visible(&focus_id);
                    let pointer = nav::pointer_events();
                    let first = handheld && first_row.as_ref() == Some(&focus_id);
                    let group = SharedString::from(format!("{focus_id}-row"));
                    FocusItem::new(focus_id.clone())
                        .label(name.to_string())
                        .primary(action.clone())
                        .on_click(action)
                        // (another folder's list takes the focus over)
                        .steal_focus_on_appear(handheld && initial_focus == Some(focus_id.as_str()))
                        .navigation_overrides(if first {
                            FocusOverrides::new()
                                .with(FocusDirection::Up, FocusOverrideTarget::item(SYSTEM_ID))
                        } else {
                            FocusOverrides::new()
                        })
                        .wrap(
                            div()
                                .id(SharedString::from(focus_id))
                                .group(group.clone())
                                .flex()
                                .items_center()
                                .gap(px(theme::spacing(2.)))
                                .w_full()
                                .py(px(theme::spacing(2.)))
                                .px(px(theme::spacing(3.)))
                                .rounded(px(crate::big_picture::theme::corner(theme::spacing(1.5))))
                                .text_size(px(14.))
                                .when(handheld, |d| {
                                    d.flex_none()
                                        .min_h(px(52.))
                                        .px(px(theme::spacing(4.)))
                                        .gap(px(theme::spacing(3.)))
                                        .text_size(px(16.))
                                })
                                .text_color(theme::text())
                                .when(focus_visible, |d| d.bg(theme::secondary_hover()))
                                .transitions(|t| t.bg(css(150, crate::theme::ease)))
                                .when(pointer, |d| {
                                    d.cursor_pointer().hover(|s| s.bg(theme::secondary_hover()))
                                })
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .flex_none()
                                        .opacity(0.7)
                                        .child(glyph),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(name),
                                )
                                .children(meta.map(|meta| {
                                    div()
                                        .id(SharedString::from(format!("{group}-meta")))
                                        .ml_auto()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .text_size(px(12.))
                                        .text_color(theme::text_secondary())
                                        .opacity(if focus_visible || handheld { 0.6 } else { 0. })
                                        .transitions(|t| t.opacity(css(150, crate::theme::ease)))
                                        .group_hover(group.clone(), |s| s.opacity(0.6))
                                        .child(SharedString::from(meta))
                                })),
                        )
                        .into_any_element()
                };
                let mut items: Vec<AnyElement> = Vec::new();
                if show_select_dir {
                    items.push(row(
                        SELECT_DIR_ID.to_string(),
                        icon("check-circle-fill-22", 22., theme::text()).into_any_element(),
                        exact(&tr("big_picture.file_explorer_select_this_directory")),
                        None,
                        select(access, self.current_path.clone()),
                    ));
                }
                if show_drives {
                    items.push(
                        div()
                            .py(px(theme::spacing(2.)))
                            .px(px(theme::spacing(3.)))
                            .text_size(px(12.))
                            .text_color(theme::text_secondary())
                            .child(SharedString::from(
                                exact(&tr("big_picture.file_explorer_drives")).to_uppercase(),
                            ))
                            .into_any_element(),
                    );
                    for drive in &self.drives {
                        let target = drive.clone();
                        items.push(row(
                            drive_focus_id(drive),
                            icon("fe-folder", 22., theme::text()).into_any_element(),
                            SharedString::from(drive.clone()),
                            None,
                            handler(access, move |m| m.navigate(target.clone())),
                        ));
                    }
                }
                if entries.is_empty() && !show_drives {
                    let title = if select_directory_title(self) {
                        tr("big_picture.file_explorer_empty_directory")
                    } else {
                        tr("big_picture.file_explorer_empty_folder")
                    };
                    items.push(
                        div()
                            .pt(px(theme::spacing(4.)))
                            .pb(px(theme::spacing(16.)))
                            .child(
                                EmptyState::new(exact(&title))
                                    .icon("folder-open-fill-32")
                                    .render(window),
                            )
                            .into_any_element(),
                    );
                }
                for entry in entries {
                    let glyph =
                        hydra_bp_data::helpers::file_entry_icon::directory_entry_icon(entry);
                    let meta = entry
                        .is_file
                        .then(|| crate::data::format_bytes(entry.size as f64));
                    let picked = entry.clone();
                    items.push(row(
                        entry_focus_id(&entry.path),
                        icon(&format!("fe-{}", glyph.phosphor_name()), 22., theme::text())
                            .into_any_element(),
                        SharedString::from(entry.name.clone()),
                        meta,
                        // a folder opens, a file is picked
                        if picked.is_directory {
                            handler(access, move |m| m.navigate(picked.path.clone()))
                        } else {
                            select(access, picked.path.clone())
                        },
                    ));
                }
                div()
                    .id(SharedString::from(list_region.clone()))
                    .relative()
                    .flex()
                    .flex_col()
                    // the focus group's 16px gap
                    .gap(px(if handheld { 4. } else { 16. }))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(nav::elements::region_probe(&list_region))
                    .children(items)
            })
        });
        body.child(path_field).child(list).into_any_element()
    }
}

impl FileExplorerModal {
    /// The handheld layout's buttons over the list: the system's dialog, and
    /// the drives at once.
    fn render_shortcuts(&self, first_row: Option<String>) -> AnyElement {
        let access = self.access;
        let drives = !self.current_path.is_empty() && !self.drives.is_empty();
        let down = |overrides: FocusOverrides| match &first_row {
            Some(id) => overrides.with(FocusDirection::Down, FocusOverrideTarget::item(id.clone())),
            None => overrides.with(FocusDirection::Down, FocusOverrideTarget::Block),
        };
        let button = |id: &'static str,
                      glyph: &'static str,
                      label: SharedString,
                      overrides: FocusOverrides,
                      action: Handler| {
            let focus_visible = nav::is_focus_visible(id);
            FocusItem::new(id)
                .label(label.to_string())
                // (while a folder loads the focus waits for its list)
                .focusable(!self.loading)
                .navigation_overrides(overrides)
                .primary(action.clone())
                .on_click(action)
                .wrap(
                    div()
                        .id(id)
                        .flex()
                        .items_center()
                        .gap(px(theme::spacing(2.)))
                        .h(px(48.))
                        .px(px(theme::spacing(4.)))
                        .rounded(px(crate::big_picture::theme::corner(theme::spacing(2.))))
                        .bg(if focus_visible {
                            theme::secondary_hover()
                        } else {
                            theme::white(0.06)
                        })
                        .border_1()
                        .border_color(if focus_visible {
                            theme::text()
                        } else {
                            theme::white(0.1)
                        })
                        .text_size(px(15.))
                        .text_color(theme::text())
                        .child(icon(glyph, 20., theme::text()))
                        .child(label),
                )
                .into_any_element()
        };
        let region = shortcuts_region(&self.layer_id);
        Group::horizontal(region.clone())
            .scope(|| {
                let mut buttons = vec![button(
                    SYSTEM_ID,
                    if cfg!(windows) {
                        "fe-windows-logo"
                    } else {
                        "folder-open"
                    },
                    crate::app::tr_or(
                        if cfg!(windows) {
                            "big_picture.explorer_windows"
                        } else {
                            "big_picture.explorer_system"
                        },
                        if cfg!(windows) {
                            "Use the Windows picker"
                        } else {
                            "Use the system's picker"
                        },
                    ),
                    down(
                        FocusOverrides::new().with(FocusDirection::Up, FocusOverrideTarget::Block),
                    ),
                    open_system_dialog(access),
                )];
                if drives {
                    buttons.push(button(
                        DRIVES_ID,
                        "hard-drives",
                        exact(&tr("big_picture.file_explorer_drives")),
                        down(
                            FocusOverrides::new()
                                .with(FocusDirection::Up, FocusOverrideTarget::Block),
                        ),
                        handler(access, |m| m.navigate(String::new())),
                    ));
                }
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .gap(px(theme::spacing(2.)))
                    .child(nav::elements::region_probe(&region))
                    .children(buttons)
            })
            .into_any_element()
    }
}

fn select_directory_title(m: &FileExplorerModal) -> bool {
    m.options.as_ref().is_some_and(|o| o.select_directory)
}
