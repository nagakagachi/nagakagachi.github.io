//! ユーザー設定と明示的な状態遷移。GPU資源やファイル読み込みから分離する。
use super::resolution::Resolution;
use crate::{
    models::ModelSettings,
    scene::{Camera, PreviewSettings, Settings},
};
use glam::Vec3;

/// GPU計測の比較条件。操作中のカメラやファイル選択の状態は含めない。
#[derive(Clone, PartialEq)]
pub(super) struct MeasurementKey {
    settings: Settings,
    pixels: [u32; 2],
    modeler: bool,
    model: ModelSettings,
    preview: PreviewSettings,
    specular_mip: u32,
}

#[derive(Clone, PartialEq)]
pub(super) struct Session {
    pub settings: Settings,
    pub camera: Camera,
    pub modeler: bool,
    pub model: ModelSettings,
    pub preview: PreviewSettings,
    pub modeler_leaf_lod: i32,
    pub specular_mip: u32,
    pub camera_locked: bool,
    pub auto_frame_model: bool,
    pub measure: bool,
    pub continuous: bool,
    pub resolution: Resolution,
    renderer_camera: Camera,
    modeler_camera: Camera,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            camera: Camera::default(),
            modeler: false,
            model: ModelSettings::default(),
            preview: PreviewSettings::default(),
            modeler_leaf_lod: 0,
            specular_mip: 0,
            camera_locked: false,
            auto_frame_model: true,
            measure: true,
            continuous: true,
            resolution: Resolution::Auto,
            renderer_camera: Camera::default(),
            modeler_camera: modeler_camera(),
        }
    }
}
fn modeler_camera() -> Camera {
    Camera {
        position: Vec3::new(0., 6., 18.),
        yaw: 0.,
        pitch: 0.,
        speed: 10.,
    }
}
impl Session {
    /// 起動も全設定リセットもDefaultだけを正本にする。読み込み資源には触らない。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// ビューごとの視点を保存し、レンダリング設定は書き換えない。
    pub fn switch_view(&mut self, modeler: bool) -> bool {
        if self.modeler == modeler {
            return false;
        }
        if self.modeler {
            self.modeler_camera = self.camera.clone();
            self.camera = self.renderer_camera.clone();
        } else {
            self.renderer_camera = self.camera.clone();
            self.camera = self.modeler_camera.clone();
        }
        self.modeler = modeler;
        true
    }
    pub fn default_camera(&self) -> Camera {
        if self.modeler {
            modeler_camera()
        } else {
            Camera::default()
        }
    }
    pub fn reset_camera(&mut self) {
        self.camera = self.default_camera();
    }
    /// 選択状態を初期化する。GPU配置待ちならboundsを渡さず、完了後にカメラを合わせる。
    pub fn model_loaded(&mut self, bounds: Option<([f32; 3], [f32; 3])>) {
        self.settings.model_enabled = true;
        self.settings.model_isolate = false;
        self.settings.model_cluster = 0;
        if self.auto_frame_model && !self.camera_locked {
            if let Some(bounds) = bounds {
                self.frame_model(bounds);
            }
        }
    }
    /// 比較設定を復帰したとき、現在の資源で無効なクラスタ選択だけを解除する。
    pub fn validate_model_selection(&mut self, cluster_count: usize) {
        if self.settings.model_cluster as usize >= cluster_count {
            self.settings.model_cluster = 0;
            self.settings.model_isolate = false;
        }
    }
    fn renderer_camera_mut(&mut self) -> &mut Camera {
        if self.modeler {
            &mut self.renderer_camera
        } else {
            &mut self.camera
        }
    }
    pub fn frame_model(&mut self, bounds: ([f32; 3], [f32; 3])) {
        let min = Vec3::from_array(bounds.0);
        let max = Vec3::from_array(bounds.1);
        let center = (min + max) * 0.5;
        let extent = (max - min).length().max(1.);
        let c = self.renderer_camera_mut();
        c.position = center + Vec3::new(0.55, 0.45, 0.65) * extent;
        let direction = (center - c.position).normalize();
        c.pitch = (-direction.y).asin();
        c.yaw = (-direction.x).atan2(-direction.z);
        c.speed = extent * 0.2;
    }
    pub fn frame_cluster(&mut self, bounds: ([f32; 3], [f32; 3])) {
        let min = Vec3::from_array(bounds.0);
        let max = Vec3::from_array(bounds.1);
        let c = self.renderer_camera_mut();
        let radius = (max - min).length().max(0.5);
        c.position = (min + max) * 0.5 - c.forward() * radius;
        c.speed = radius * 0.2;
    }
    /// モデラー専用LODは描画に渡すコピーへ反映し、Rendererの選択値を保持する。
    pub fn render_settings(&self) -> Settings {
        let mut settings = self.settings.clone();
        if self.modeler {
            settings.leaf_lod = self.modeler_leaf_lod;
        }
        settings
    }
    pub fn measurement_key(&self, pixels: [u32; 2]) -> MeasurementKey {
        MeasurementKey {
            settings: self.render_settings(),
            pixels,
            modeler: self.modeler,
            model: self.model.clone(),
            preview: self.preview,
            specular_mip: self.specular_mip,
        }
    }
    pub fn advance_sun(&mut self, seconds: f32) -> bool {
        if self.camera_locked || !self.settings.animate {
            return false;
        }
        self.settings.azimuth = (self.settings.azimuth + seconds.min(0.05) * 3.0) % 360.;
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const BOUNDS: ([f32; 3], [f32; 3]) = ([-10.; 3], [10.; 3]);
    #[test]
    fn model_load_preserves_user_settings_and_can_preserve_camera() {
        let mut s = Session::default();
        s.auto_frame_model = false;
        s.settings.depth_bias = 0.137;
        s.settings.normal_bias = 0.73;
        s.settings.ao.radius = 3.7;
        s.settings.ao.divisor = 2;
        s.settings.ao.apply = false;
        s.settings.ao.debug = crate::ambient_occlusion::AoDebug::Filtered;
        s.settings.shadow_distance = 16.;
        s.settings.csm_split_lambda = 0.37;
        s.settings.terrain_enabled = true;
        s.settings.polar.enabled = true;
        s.settings.fog.enabled = true;
        s.settings.freeze = true;
        let before = s.clone();
        s.model_loaded(Some(BOUNDS));
        assert!(s == before);
    }
    #[test]
    fn model_load_only_changes_resource_selection_and_explicit_framing() {
        let mut s = Session::default();
        s.settings.model_enabled = false;
        s.settings.model_isolate = true;
        s.settings.model_cluster = 100;
        let mut expected = s.clone();
        expected.settings.model_enabled = true;
        expected.settings.model_isolate = false;
        expected.settings.model_cluster = 0;
        expected.frame_model(BOUNDS);
        s.model_loaded(Some(BOUNDS));
        assert!(s == expected);
    }
    #[test]
    fn view_roundtrip_restores_camera_and_retains_renderer_lod() {
        let mut s = Session::default();
        s.camera.position = Vec3::new(13., 23., 33.);
        s.settings.leaf_lod = 3;
        s.settings.freeze = true;
        let camera = s.camera.clone();
        let settings = s.settings.clone();
        s.switch_view(true);
        s.camera.position.y += 2.;
        let modeler_view = s.camera.clone();
        assert_eq!(s.render_settings().leaf_lod, 0);
        assert!(s.settings == settings);
        s.switch_view(false);
        assert!(s.camera == camera);
        assert!(s.settings == settings);
        assert_eq!(s.render_settings().leaf_lod, 3);
        s.switch_view(true);
        assert!(s.camera == modeler_view);
        s.reset_camera();
        assert!(s.camera == modeler_camera());
    }
    #[test]
    fn locking_does_not_destroy_animation_or_culling_settings() {
        let mut s = Session::default();
        s.settings.animate = true;
        s.camera_locked = true;
        let before = s.clone();
        assert!(!s.advance_sun(0.02));
        s.model_loaded(Some(BOUNDS));
        assert!(s == before);
        s.camera_locked = false;
        assert!(s.advance_sun(0.02));
        assert!(s.settings.animate);
        assert!(!s.settings.freeze);
    }
    #[test]
    fn deferred_model_placement_does_not_frame_local_coordinates() {
        let mut s = Session::default();
        let camera = s.camera.clone();
        s.settings.model_isolate = true;
        s.model_loaded(None);
        assert_eq!(s.camera.position, camera.position);
        assert!(!s.settings.model_isolate);
        assert!(s.settings.model_terrain_snap);
    }
    #[test]
    fn full_reset_is_identical_to_startup_including_inactive_views() {
        let mut s = Session::default();
        s.settings.depth_bias = 0.9;
        s.settings.ao.enabled = false;
        s.settings.ao.radius = 7.;
        s.settings.ao.sampling.slices = 11;
        s.settings.ao.debug = crate::ambient_occlusion::AoDebug::Raw;
        s.settings.polar.enabled = true;
        s.switch_view(true);
        s.camera.position = Vec3::ONE;
        s.model.height = 19.;
        s.preview.count = 33;
        s.modeler_leaf_lod = 3;
        s.camera_locked = true;
        s.resolution = Resolution::Uhd;
        s.reset();
        assert!(s == Session::default());
    }
    #[test]
    fn loading_while_modeling_preserves_active_camera_and_all_lighting() {
        let mut s = Session::default();
        s.switch_view(true);
        let camera = s.camera.clone();
        let settings = s.settings.clone();
        s.model_loaded(Some(BOUNDS));
        assert!(s.camera == camera);
        assert!(s.settings == settings);
        s.switch_view(false);
        assert!(s.camera != Camera::default());
    }
    #[test]
    fn snapshot_validation_only_changes_invalid_resource_selection() {
        let mut s = Session::default();
        s.settings.model_cluster = 100;
        s.settings.model_isolate = true;
        s.settings.depth_bias = 0.35;
        let mut expected = s.clone();
        expected.settings.model_cluster = 0;
        expected.settings.model_isolate = false;
        s.validate_model_selection(10);
        assert!(s == expected);
        s.settings.model_cluster = 3;
        s.settings.model_isolate = true;
        let expected = s.clone();
        s.validate_model_selection(10);
        assert!(s == expected);
    }
}
