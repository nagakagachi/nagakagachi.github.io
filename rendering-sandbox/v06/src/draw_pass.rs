use crate::scene::Settings;

/// パスの用途を明示する。ビュー番号からZPreとShadowを推測しない。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GeometryPass {
    ZPre,
    Shadow,
    Base,
    Wireframe,
    DebugSurface,
    DebugWireframe,
}
impl GeometryPass {
    pub fn uses_lighting(self) -> bool {
        matches!(self, Self::Base | Self::Wireframe)
    }
}

/// 描画先ビューとパス用途は独立した情報として受け渡す。
#[derive(Clone, Copy, Debug)]
pub enum GeometryView {
    Main,
    Shadow { cascade: usize },
}
impl GeometryView {
    pub fn supports(self, pass: GeometryPass) -> bool {
        match self {
            Self::Main => pass != GeometryPass::Shadow,
            Self::Shadow { .. } => pass == GeometryPass::Shadow,
        }
    }
    pub fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::Shadow { cascade } => cascade + 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModelKind {
    Terrain,
    ClusteredMesh,
    Primitives,
    Foliage,
}

/// 表示条件はフレームごとに一度だけ評価する。全描画パスでこのリストを共有する。
pub struct SceneDrawList {
    models: [Option<ModelKind>; 4],
}
impl SceneDrawList {
    pub fn new(s: &Settings, modeler: bool) -> Self {
        Self {
            models: [
                (s.terrain_enabled && !modeler).then_some(ModelKind::Terrain),
                (s.model_enabled && !modeler).then_some(ModelKind::ClusteredMesh),
                (s.primitives.enabled && !modeler).then_some(ModelKind::Primitives),
                (s.trees || modeler).then_some(ModelKind::Foliage),
            ],
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = ModelKind> + '_ {
        self.models.iter().flatten().copied()
    }
    pub fn contains(&self, kind: ModelKind) -> bool {
        self.iter().any(|m| m == kind)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pass_and_view_are_independent_but_must_be_compatible() {
        assert!(GeometryView::Main.supports(GeometryPass::ZPre));
        assert!(GeometryView::Main.supports(GeometryPass::Base));
        assert!(!GeometryView::Main.supports(GeometryPass::Shadow));
        let light = GeometryView::Shadow { cascade: 3 };
        assert!(light.supports(GeometryPass::Shadow));
        assert!(!light.supports(GeometryPass::ZPre));
        assert_eq!(light.index(), 4);
    }
    #[test]
    fn hidden_models_never_enter_any_pass_even_when_culling_is_frozen() {
        let mut s = Settings::default();
        s.terrain_enabled = false;
        s.model_enabled = false;
        s.primitives.enabled = false;
        s.trees = false;
        s.freeze = true;
        s.wire = true;
        assert_eq!(SceneDrawList::new(&s, false).iter().count(), 0);
        assert_eq!(
            SceneDrawList::new(&s, true).iter().collect::<Vec<_>>(),
            vec![ModelKind::Foliage]
        );
        s.terrain_enabled = true;
        assert_eq!(
            SceneDrawList::new(&s, false).iter().collect::<Vec<_>>(),
            vec![ModelKind::Terrain]
        );
    }
}
