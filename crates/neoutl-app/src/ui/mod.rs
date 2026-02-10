mod effect_list;
mod inspector;
mod media_browser;
mod preview;
mod timeline;

pub use effect_list::EffectListPanel;
pub use inspector::InspectorPanel;
pub use media_browser::MediaBrowserPanel;
pub use preview::PreviewPanel;
pub use timeline::TimelinePanel;

/// Identifies each dockable panel type.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PanelKind {
    Preview,
    Timeline,
    Inspector,
    MediaBrowser,
    EffectList,
}

impl std::fmt::Display for PanelKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Preview => write!(f, "Preview"),
            Self::Timeline => write!(f, "Timeline"),
            Self::Inspector => write!(f, "Inspector"),
            Self::MediaBrowser => write!(f, "Media Browser"),
            Self::EffectList => write!(f, "Effects"),
        }
    }
}

/// The dock tab viewer that dispatches rendering to the correct panel.
pub struct PanelViewer<'a> {
    pub preview: &'a mut PreviewPanel,
    pub timeline: &'a mut TimelinePanel,
    pub inspector: &'a mut InspectorPanel,
    pub media_browser: &'a mut MediaBrowserPanel,
    pub effect_list: &'a mut EffectListPanel,
    pub preview_texture: Option<&'a egui::TextureHandle>,
}

impl egui_dock::TabViewer for PanelViewer<'_> {
    type Tab = PanelKind;

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.to_string().into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match tab {
            PanelKind::Preview => self.preview.ui(ui, self.preview_texture),
            PanelKind::Timeline => self.timeline.ui(ui),
            PanelKind::Inspector => self.inspector.ui(ui),
            PanelKind::MediaBrowser => self.media_browser.ui(ui),
            PanelKind::EffectList => self.effect_list.ui(ui),
        }
    }
}
