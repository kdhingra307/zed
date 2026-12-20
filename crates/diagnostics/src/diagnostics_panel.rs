use crate::{IncludeWarnings, ProjectDiagnosticsEditor, ToolbarControls};
use anyhow::Result;
use gpui::{
    App, AsyncWindowContext, Context, Entity, EventEmitter, FocusHandle, Focusable, Subscription,
    WeakEntity, Window, actions,
};
use project::{Project, project_settings::ProjectSettings};
use settings::Settings as _;
use ui::prelude::*;
use workspace::{
    Pane, PaneSearchBarCallbacks, Workspace,
    dock::{DockPosition, Panel, PanelEvent},
};

actions!(
    diagnostics_panel,
    [
        /// Toggles focus on the errors panel.
        ToggleFocus
    ]
);

const DIAGNOSTICS_PANEL_KEY: &str = "DiagnosticsPanel";

/// Shows the project diagnostics in the bottom dock.
pub struct DiagnosticsPanel {
    workspace: WeakEntity<Workspace>,
    project: Entity<Project>,
    pane: Entity<Pane>,
    focus_handle: FocusHandle,
    _pane_subscription: Subscription,
}

impl DiagnosticsPanel {
    pub(crate) fn register(
        workspace: &mut Workspace,
        _window: Option<&mut Window>,
        _: &mut Context<Workspace>,
    ) {
        workspace.register_action(|workspace, _: &ToggleFocus, window, cx| {
            workspace.toggle_panel_focus::<DiagnosticsPanel>(window, cx);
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
        let toolbar = pane.read(cx).toolbar().clone();
        toolbar.update(cx, |toolbar, cx| {
            toolbar.add_item(cx.new(|_| ToolbarControls::new()), window, cx);
        });
        if let Some(callbacks) = cx.try_global::<PaneSearchBarCallbacks>() {
            let languages = Some(project.read(cx).languages().clone());
            (callbacks.setup_search_bar)(languages, &toolbar, window, cx);
        }

        let pane_subscription = cx.subscribe_in(&pane, window, |this, pane, event, window, cx| {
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

    /// Opens the panel, showing the project diagnostics in it.
    pub(crate) fn deploy(
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        if let Some(panel) = workspace.panel::<Self>(cx) {
            panel.update(cx, |panel, cx| panel.ensure_diagnostics_editor(window, cx));
        }
        workspace.focus_panel::<Self>(window, cx);
    }

    fn ensure_diagnostics_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane.read(cx).items_len() > 0 {
            return;
        }
        let include_warnings = match cx.try_global::<IncludeWarnings>() {
            Some(include_warnings) => include_warnings.0,
            None => ProjectSettings::get_global(cx).diagnostics.include_warnings,
        };
        let diagnostics = cx.new(|cx| {
            ProjectDiagnosticsEditor::new(
                include_warnings,
                self.project.clone(),
                self.workspace.clone(),
                window,
                cx,
            )
        });
        self.pane.update(cx, |pane, cx| {
            pane.add_item(Box::new(diagnostics), false, false, None, window, cx);
        });
    }
}

impl EventEmitter<PanelEvent> for DiagnosticsPanel {}

impl Focusable for DiagnosticsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for DiagnosticsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let container = cx
            .try_global::<PaneSearchBarCallbacks>()
            .map(|callbacks| (callbacks.wrap_div_with_search_actions)(div(), self.pane.clone()))
            .unwrap_or_else(div);
        container
            .key_context("DiagnosticsPanel")
            .track_focus(&self.focus_handle)
            .size_full()
            .child(self.pane.clone())
    }
}

impl Panel for DiagnosticsPanel {
    fn persistent_name() -> &'static str {
        "DiagnosticsPanel"
    }

    fn panel_key() -> &'static str {
        DIAGNOSTICS_PANEL_KEY
    }

    fn activation_focus_handle(&self, cx: &App) -> FocusHandle {
        self.pane.focus_handle(cx)
    }

    fn position(&self, _window: &Window, _cx: &App) -> DockPosition {
        DockPosition::Bottom
    }

    fn position_is_valid(&self, position: DockPosition) -> bool {
        position == DockPosition::Bottom
    }

    fn set_position(&mut self, _: DockPosition, _: &mut Window, _: &mut Context<Self>) {}

    fn default_size(&self, _window: &Window, _cx: &App) -> Pixels {
        px(320.)
    }

    // The status bar's diagnostics counts already open this panel.
    fn icon(&self, _window: &Window, _cx: &App) -> Option<IconName> {
        None
    }

    fn icon_tooltip(&self, _window: &Window, _cx: &App) -> Option<&'static str> {
        Some("Errors")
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

    // The diagnostics are only collected while there is something to show them in.
    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if active {
            self.ensure_diagnostics_editor(window, cx);
        }
    }

    fn pane(&self) -> Option<Entity<Pane>> {
        Some(self.pane.clone())
    }

    fn activation_priority(&self) -> u32 {
        8
    }
}
