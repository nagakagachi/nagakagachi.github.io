//! カスケードのライト空間に対するLiSPSMワープ。GPUのリソース管理には依存しない。
use glam::{DMat4, DVec3, DVec4, Mat4, Vec3};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadowProjection {
    #[default]
    Uniform,
    LiSpsm,
}
impl ShadowProjection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Uniform => "Uniform",
            Self::LiSpsm => "LiSPSM",
        }
    }
}
/// 論文4.4の一般角度のn_optを使用する。ほぼ平行な場合は正射影へ戻す。
pub fn supported(forward: Vec3, light: Vec3) -> bool {
    1.0 - forward.dot(light).powi(2) > 0.025f32.powi(2)
}
pub fn lispsm(
    corners: &[Vec3],
    eye: Vec3,
    forward: Vec3,
    light: Vec3,
    near: f32,
    depth_center: f32,
    depth_half: f32,
) -> Option<(Mat4, f32)> {
    if !supported(forward, light) {
        return None;
    }
    // 大きなワールド座標でもCPU側のフィッティング誤差を増やさない。
    let l = light.as_dvec3().normalize();
    let f = forward.as_dvec3().normalize();
    let projected = f - l * f.dot(l);
    let sin = projected.length();
    let y = projected / sin;
    let x = y.cross(l).normalize();
    let eye = eye.as_dvec3();
    let origin = eye + l * (depth_center as f64 - eye.dot(l));
    let view = DMat4::from_cols(
        DVec4::new(x.x, y.x, l.x, 0.),
        DVec4::new(x.y, y.y, l.y, 0.),
        DVec4::new(x.z, y.z, l.z, 0.),
        DVec4::new(-x.dot(origin), -y.dot(origin), -l.dot(origin), 1.),
    );
    let local: Vec<_> = corners
        .iter()
        .map(|p| view.transform_point3(p.as_dvec3()))
        .collect();
    let ymin = local.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let ymax = local.iter().map(|p| p.y).fold(f64::NEG_INFINITY, f64::max);
    let d = ymax - ymin;
    if d <= 1e-8 {
        return None;
    }
    // 影を評価する区間の近距離と、ライト平面に投影された奥行きから求める。
    // z1=near+d*sin(gamma)、n_opt=(near+sqrt(near*z1))/sin(gamma)。
    let zn = near as f64;
    let n = (zn + (zn * (zn + d * sin)).sqrt()) / sin;
    let k = 1.0 / n;
    // yを先に区間先頭へ平行移動し、wを常に正に保つ。光線方向ではwは変化しない。
    let warp = DMat4::from_cols(
        DVec4::X,
        DVec4::new(0., 1., 0., k),
        DVec4::Z,
        DVec4::new(0., -ymin, 0., 1. - k * ymin),
    );
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for p in &local {
        let h = warp * p.extend(1.);
        let q = h.truncate() / h.w;
        lo = lo.min(q);
        hi = hi.max(q);
    }
    let width = hi.x - lo.x;
    let height = hi.y - lo.y;
    if width <= 1e-9 || height <= 1e-9 {
        return None;
    }
    // AtlasのPCF境界用に片辺4テクセルの余白を残す。
    let margin = 1016.0 / 1024.0;
    let sx = 2. * margin / width;
    let sy = 2. * margin / height;
    let crop = DMat4::from_cols(
        DVec4::new(sx, 0., 0., 0.),
        DVec4::new(0., sy, 0., 0.),
        DVec4::new(0., 0., 1. / (2. * depth_half as f64), 0.),
        DVec4::new(
            -sx * (hi.x + lo.x) * 0.5,
            -sy * (hi.y + lo.y) * 0.5,
            0.5,
            1.,
        ),
    );
    let matrix = (crop * warp * view).as_mat4();
    if !matrix.is_finite() || matrix.determinant() <= 0. {
        return None;
    }
    // 固定バイアス用の代表寸法は受光区間中央の局所ヤコビアンから求める。
    let center = corners.iter().copied().sum::<Vec3>() / corners.len() as f32;
    let ndc = matrix.project_point3(center);
    let inverse = matrix.inverse();
    let p = inverse.project_point3(ndc);
    let dx = inverse.project_point3(ndc + Vec3::X * (2. / 1024.)) - p;
    let dy = inverse.project_point3(ndc + Vec3::Y * (2. / 1024.)) - p;
    let texel = dx
        .reject_from_normalized(light)
        .length()
        .max(dy.reject_from_normalized(light).length());
    (texel.is_finite() && texel > 0.).then_some((matrix, texel))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::{self, Camera, Settings};
    fn corners(s: &Settings, c: &Camera, index: usize, split: &[scene::Cascade]) -> Vec<Vec3> {
        let far = split[index].split;
        let start = if index < 2 {
            scene::NEAR
        } else {
            split[index - 2].split
        };
        let near = if index == 0 {
            scene::NEAR
        } else {
            start + (split[index - 1].split - start) * 0.9
        };
        let rays = c.rays(16. / 9., s.fov);
        let f = Vec3::from_slice(&rays[0]);
        let r = Vec3::from_slice(&rays[1]);
        let u = Vec3::from_slice(&rays[2]);
        [near, far]
            .into_iter()
            .flat_map(|d| {
                [-1., 1.]
                    .into_iter()
                    .flat_map(move |y| [-1., 1.].map(move |x| c.position + (f + r * x + u * y) * d))
            })
            .collect()
    }
    #[test]
    fn defaults_and_independent_cascade_selection() {
        let mut s = Settings::default();
        let camera = Camera::default();
        assert_eq!(s.shadow_distance, 150.);
        assert_eq!(s.csm_split_lambda, 0.85);
        assert_eq!(
            s.csm_projection,
            [
                ShadowProjection::Uniform,
                ShadowProjection::LiSpsm,
                ShadowProjection::LiSpsm,
                ShadowProjection::LiSpsm
            ]
        );
        s.csm_projection = [ShadowProjection::Uniform; 4];
        let uniform = scene::cascades(&s, &camera, 16. / 9.);
        s.csm_projection[1] = ShadowProjection::LiSpsm;
        let mixed = scene::cascades(&s, &camera, 16. / 9.);
        for i in 0..4 {
            assert_eq!(mixed[i].split, uniform[i].split);
            if i == 1 {
                assert_eq!(mixed[i].projection, ShadowProjection::LiSpsm);
                assert_ne!(mixed[i].matrix, uniform[i].matrix);
            } else {
                assert_eq!(mixed[i].matrix, uniform[i].matrix);
            }
        }
    }
    #[test]
    fn warped_receiver_bounds_light_rays_and_culling_are_consistent() {
        let mut s = Settings::default();
        s.csm_projection = [ShadowProjection::LiSpsm; 4];
        for distance in [16., 150., 16000.] {
            s.shadow_distance = distance;
            for (yaw, pitch, elevation) in [
                (0., 0., 16.),
                (1.3, 0.5, 60.),
                (3., -1., 89.),
                (0., 1.5, 1.),
            ] {
                s.elevation = elevation;
                let mut c = Camera::default();
                c.yaw = yaw;
                c.pitch = pitch;
                c.position = Vec3::new(8000., 200., -12000.);
                let cascades = scene::cascades(&s, &c, 16. / 9.);
                let light = scene::light(&s);
                for (i, cascade) in cascades.iter().enumerate() {
                    assert!(cascade.matrix.is_finite());
                    assert!(cascade.world_texel.is_finite() && cascade.world_texel > 0.);
                    let m = cascade.matrix;
                    for point in corners(&s, &c, i, &cascades) {
                        let local = point - cascade.origin;
                        let h = m * local.extend(1.);
                        assert!(h.w > 0.);
                        let p = h.truncate() / h.w;
                        assert!(p.x.abs() <= 1.001 && p.y.abs() <= 1.001, "{p:?}");
                        assert!(p.z >= -0.001 && p.z <= 1.001, "{p:?}");
                        let nearer = m.project_point3(local + light * 10.);
                        assert!((nearer.truncate() - p.truncate()).length() < 0.003);
                        assert!(
                            nearer.z > p.z,
                            "distance={distance} cascade={i} yaw={yaw} pitch={pitch} elev={elevation} z={} nearer={} w={}",
                            p.z,
                            nearer.z,
                            h.w
                        );
                        for plane in scene::planes_with_origin(m, cascade.origin) {
                            assert!(Vec3::from_slice(&plane).dot(point) + plane[3] >= -0.2);
                        }
                        let biased = cascade.caster_matrix(&s).project_point3(local);
                        assert!(biased.z <= p.z + 1e-6);
                    }
                }
            }
        }
    }
    #[test]
    fn parallel_fallback_and_near_resolution() {
        assert!(!supported(Vec3::Y, Vec3::Y));
        assert!(!supported(-Vec3::Y, Vec3::Y));
        let mut s = Settings::default();
        s.csm_projection = [ShadowProjection::LiSpsm; 4];
        s.elevation = 16.;
        let mut c = Camera::default();
        let l = scene::light(&s);
        c.pitch = (-l.y).asin();
        c.yaw = (-l.x).atan2(-l.z);
        for cascade in scene::cascades(&s, &c, 16. / 9.) {
            assert_eq!(cascade.projection, ShadowProjection::Uniform);
        }
        let near = 1.;
        let far = 100.;
        let vertices = vec![
            Vec3::new(-near, 0., near),
            Vec3::new(near, 0., near),
            Vec3::new(-far, 0., far),
            Vec3::new(far, 0., far),
        ];
        let (m, _) = lispsm(&vertices, Vec3::ZERO, Vec3::Z, Vec3::Y, near, 0., 100.).unwrap();
        let footprint = |d| {
            (m.project_point3(Vec3::new(0.01, 0., d)) - m.project_point3(Vec3::new(0., 0., d)))
                .length()
        };
        assert!(footprint(near) > footprint(far) * 2.);
    }
    #[test]
    fn cache_depth_conversion_uses_the_same_relative_projection() {
        let mut s = Settings::default();
        let c = Camera::default();
        let light = scene::light(&s);
        for projection in [ShadowProjection::Uniform, ShadowProjection::LiSpsm] {
            s.csm_projection = [projection; 4];
            for cascade in scene::cascades_with_bounds(
                &s,
                &c,
                16. / 9.,
                Some((Vec3::splat(-100.), Vec3::splat(400.))),
            ) {
                let point = c.position + c.forward() * cascade.split * 0.7;
                let foot = point - light * (point - c.position).dot(light);
                let h = cascade.matrix * (foot - cascade.origin).extend(1.);
                let source = cascade.matrix.project_point3(point - cascade.origin);
                let scale = cascade.matrix.transform_vector3(light).z / h.w;
                let recovered = (source.z - h.z / h.w) / scale;
                assert!((recovered - (point - foot).dot(light)).abs() < 0.03);
            }
        }
    }
}
