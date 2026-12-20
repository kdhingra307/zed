use std::{cell::Cell, rc::Rc};

use anyhow::Result;
use gpui::{
    App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription,
    WeakEntity, Window, actions,
};
use project::Project;
use ui::prelude::*;
use workspace::{
    Pane, PaneSearchBarCallbacks, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

use crate::project_search::{ActiveSettings, ProjectSearch, ProjectSearchBar, ProjectSearchView};

actions!(
    project_search_panel,
    [
        /// Toggles focus on the project search panel.
        ToggleFocus
    ]
);

const PROJECT_SEARCH_PANEL_KEY: &str = "ProjectSearchPanel";

/// Shows project searches in the left dock, in place of the panels the dock otherwise shows.
pub struct ProjectSearchPanel {
    workspace: WeakEntity<Workspace>,
    project: Entity<Project>,
    pane: Entity<Pane>,
    focus_handle: FocusHandle,
    _pane_subscription: Subscription,
}

impl ProjectSearchPanel {
    pub(crate) fn register(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<ProjectSearchPanel>(window, cx);
        });
    }

    pub async fn load(
        workspace: WeakEntity<Workspace>,
        mut cx: AsyncWindowContext,
    ) -> Result<Entity<Self>> {
        workspace.update_in(&mut cx, |workspace, window, cx| {
            cx.new(|cx| Self::new(workspace, window, cx))
        })
    }

    fn new(workspace: &Workspace, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let project = workspace.project().clone();
        let pane =
            workspace::dock::new_panel_pane(workspace.weak_handle(), project.clone(), window, cx);

        // The pane can't be read while it decides whether to show its tab bar, so its item count
        // is mirrored here. Searches opened with `NewSearch` need the tabs to switch between them.
        let has_several_searches = Rc::new(Cell::new(false));
        pane.update(cx, |pane, cx| {
            let has_several_searches = has_several_searches.clone();
            pane.set_should_display_tab_bar(move |_, _| has_several_searches.get());
            pane.set_render_tab_bar_buttons(cx, |_, _, _| (None, None));
        });

        let toolbar = pane.read(cx).toolbar().clone();
        toolbar.update(cx, |toolbar, cx| {
            toolbar.add_item(cx.new(|_| ProjectSearchBar::new_narrow()), window, cx);
        });
        if let Some(callbacks) = cx.try_global::<PaneSearchBarCallbacks>() {
            let languages = Some(project.read(cx).languages().clone());
            (callbacks.setup_search_bar)(languages, &toolbar, window, cx);
        }

        let pane_subscription =
            cx.subscribe_in(&pane, window, move |this, pane, event, window, cx| {
                has_several_searches.set(pane.read(cx).items_len() > 1);
                workspace::dock::handle_panel_pane_event(&this.workspace, pane, event, window, cx);
            });

        Self {
            workspace: workspace.weak_handle(),
            project,
            pane,
            focus_handle: cx.focus_handle(),
            _pane_subscription: pane_subscription,
        }
    }

    /// Shows an empty search when the panel opens without one, as the center pane would.
    fn ensure_search_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane.read(cx).items_len() > 0 {
            return;
        }
        let project = self.project.clone();
        let settings = cx
            .try_global::<ActiveSettings>()
            .and_then(|settings| settings.0.get(&project.downgrade()).cloned());
        let project_search = cx.new(|cx| ProjectSearch::new(project, self.workspace.clone(), cx));
        let search_view = cx.new(|cx| {
            ProjectSearchView::new(self.workspace.clone(), project_search, window, cx, settings)
        });
        self.pane.update(cx, |pane, cx| {
            pane.add_item(Box::new(search_view), false, false, None, window, cx);
        });
    }
}

/// The pane project searches open in, when the workspace has a search panel.
pub(crate) fn search_panel_pane(workspace: &Workspace, cx: &App) -> Option<Entity<Pane>> {
    workspace
        .panel::<ProjectSearchPanel>(cx)
        .map(|panel| panel.read(cx).pane.clone())
}

/// The pane whose project search the workspace's search actions apply to: the search panel's
/// while it has focus, otherwise the active center pane.
pub(crate) fn focused_search_pane(
    workspace: &Workspace,
    window: &Window,
    cx: &App,
) -> Entity<Pane> {
    workspace
        .panel::<ProjectSearchPanel>(cx)
        .filter(|panel| panel.focus_handle(cx).contains_focused(window, cx))
        .map(|panel| panel.read(cx).pane.clone())
        .unwrap_or_else(|| workspace.active_pane().clone())
}

/// Shows a new project search and focuses it: in the search panel, or in the active center pane
/// when the workspace has no search panel.
pub(crate) fn add_project_search(
    workspace: &mut Workspace,
    search: Entity<ProjectSearchView>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(pane) = search_panel_pane(workspace, cx) else {
        workspace.add_item_to_active_pane(Box::new(search), None, true, window, cx);
        return;
    };
    // Added before the panel opens, so that opening it doesn't create an empty search too.
    pane.update(cx, |pane, cx| {
        pane.add_item(Box::new(search), true, false, None, window, cx);
    });
    workspace.reveal_panel::<ProjectSearchPanel>(window, cx);
    pane.update(cx, |pane, cx| pane.focus_active_item(window, cx));
}

/// Activates and focuses a project search, wherever it is.
pub(crate) fn activate_project_search(
    workspace: &mut Workspace,
    search: &Entity<ProjectSearchView>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let panel_item_index = search_panel_pane(workspace, cx)
        .and_then(|pane| Some((pane.read(cx).index_for_item(search)?, pane)));
    if let Some((index, pane)) = panel_item_index {
        workspace.reveal_panel::<ProjectSearchPanel>(window, cx);
        pane.update(cx, |pane, cx| {
            pane.activate_item(index, true, true, window, cx)
        });
    } else {
        workspace.activate_item(search, true, true, window, cx);
    }
}

impl EventEmitter<PanelEvent> for ProjectSearchPanel {}

impl Focusable for ProjectSearchPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ProjectSearchPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let container = cx
            .try_global::<PaneSearchBarCallbacks>()
            .map(|callbacks| (callbacks.wrap_div_with_search_actions)(div(), self.pane.clone()))
            .unwrap_or_else(div);
        container
            .key_context("ProjectSearchPanel")
            .track_focus(&self.focus_handle)
            .size_full()
            .child(self.pane.clone())
    }
}

impl Panel for ProjectSearchPanel {
    fn persistent_name() -> &'static str {
        "ProjectSearchPanel"
    }

    fn panel_key() -> &'static str {
        PROJECT_SEARCH_PANEL_KEY
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.pane.focus_handle(cx)
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Left
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        position == DockPosition::Left
    }

    fn set_position(&mut self, _: DockPosition, _: &mut Window, _: &mut Context<Self>) {}

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        px(360.)
    }

    // The status bar's search button already opens this panel.
    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        None
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Project Search")
    }

    fn toggle_action(&self) -> Box<dyn gpui::Action> {
        Box::new(ToggleFocus)
    }

    fn is_zoomed(&self, _window: &Window, cx: &App) -> bool {
        self.pane.read(cx).is_zoomed()
    }

    fn set_zoomed(&mut self, zoomed: bool, _window: &mut Window, cx: &mut Context<Self>) {
        self.pane.update(cx, |pane, cx| pane.set_zoomed(zoomed, cx));
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.ensure_search_view(window, cx);
        }
    }

    fn pane(&self) -> Option<Entity<Pane>> {
        Some(self.pane.clone())
    }

    fn activation_priority(&self) -> u32 {
        4
    }
}
