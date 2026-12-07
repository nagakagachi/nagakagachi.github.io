mod ao_ui;
mod cortao_ui;
mod inspector;
mod reset;
#[cfg(target_arch = "wasm32")]
const CONVERT_PORT: u16 = 8797;
const CONVERT_TARGET_MESHLETS: u32 = 32;
const CONVERT_RATIO: f32 = 1.;
const CONVERT_ENCODING: u32 = 0;
const MODEL_SAMPLE_SELECTED: usize = 0;
mod model_samples;
mod resolution;
mod session;
use crate::{profiler::GpuProfiler, renderer::Renderer};
use session::Session;
use std::sync::Arc;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    window::{Window, WindowId},
};

#[cfg(target_arch = "wasm32")]
thread_local! {
    static COPY_PROXY: std::cell::RefCell<Option<EventLoopProxy<Event>>> = const { std::cell::RefCell::new(None) };
}
#[cfg(target_arch = "wasm32")]
pub fn request_model_load(
    bytes: Vec<u8>,
    material_bytes: Vec<u8>,
    name: &str,
    material_name: &str,
) -> Result<(), String> {
    if bytes.len() > clustered_mesh::MAX_FILE_BYTES
        || material_bytes.len() > clustered_mesh::MAX_MATERIAL_BYTES
    {
        return Err("モデルファイルが上限を超えています".into());
    }
    let bytes = clustered_mesh::decode_file(name, &bytes, clustered_mesh::MAX_FILE_BYTES)
        .map_err(|e| e.to_string())?
        .into_owned();
    let material_bytes = clustered_mesh::decode_file(
        material_name,
        &material_bytes,
        clustered_mesh::MAX_MATERIAL_BYTES,
    )
    .map_err(|e| e.to_string())?
    .into_owned();
    COPY_PROXY.with(|p| {
        p.borrow()
            .as_ref()
            .ok_or("ビューを先に起動してください".to_string())?
            .send_event(Event::LoadModel((bytes, material_bytes)))
            .map_err(|e| e.to_string())
    })
}
#[cfg(target_arch = "wasm32")]
pub fn set_model_catalog(bytes: Vec<u8>) {
    COPY_PROXY.with(|p| {
        if let Some(proxy) = p.borrow().as_ref() {
            let _ = proxy.send_event(Event::ModelCatalog(bytes));
        }
    });
}
#[cfg(target_arch = "wasm32")]
pub fn converter_status(message: String, busy: bool, ready: bool) {
    COPY_PROXY.with(|p| {
        if let Some(proxy) = p.borrow().as_ref() {
            let _ = proxy.send_event(Event::ConverterStatus(message, busy, ready));
        }
    });
}
#[cfg(target_arch = "wasm32")]
pub fn model_file_status(message: String, loading: bool) {
    COPY_PROXY.with(|p| {
        if let Some(proxy) = p.borrow().as_ref() {
            let _ = proxy.send_event(Event::ModelStatus(message, loading));
        }
    });
}
#[cfg(target_arch = "wasm32")]
pub fn request_view_copy() {
    COPY_PROXY.with(|p| {
        if let Some(proxy) = p.borrow().as_ref() {
            let _ = proxy.send_event(Event::CopyView);
        }
    });
}
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = window, js_name = rustCaptureView)]
    fn capture_view(x: f32, y: f32, width: f32, height: f32);
    #[wasm_bindgen(catch, js_namespace = window, js_name = rustOpenModel)]
    fn open_model_file() -> Result<(), wasm_bindgen::JsValue>;
    #[wasm_bindgen(catch, js_namespace = window, js_name = rustLoadModelSample)]
    fn load_model_sample(path: &str) -> Result<(), wasm_bindgen::JsValue>;
    #[wasm_bindgen(catch, js_namespace = window, js_name = rustConverterAction)]
    fn converter_action(
        action: &str,
        port: u32,
        config: &str,
        encoding: &str,
    ) -> Result<(), wasm_bindgen::JsValue>;
}
#[derive(Debug)]
enum Event {
    #[cfg(target_arch = "wasm32")]
    CopyView,
    Ready,
    LoadModel((Vec<u8>, Vec<u8>)),
    #[cfg(target_arch = "wasm32")]
    ModelCatalog(Vec<u8>),
    ModelStatus(String, bool),
    ConverterStatus(String, bool, bool),
    #[cfg(not(target_arch = "wasm32"))]
    Converted(std::path::PathBuf),
    Wake,
    #[cfg(not(target_arch = "wasm32"))]
    RepaintAfter(std::time::Duration),
    Metrics,
    Failure(String),
}
struct App {
    state: Option<State>,
    #[cfg(not(target_arch = "wasm32"))]
    repaint_at: Option<std::time::Instant>,
    proxy: EventLoopProxy<Event>,
    error: Option<String>,
    pending: std::rc::Rc<std::cell::RefCell<Option<State>>>,
    #[cfg(target_arch = "wasm32")]
    model_catalog_pending: Option<Vec<u8>>,
}
#[derive(Clone)]
struct Snapshot {
    session: Session,
}
struct State {
    model_open_requested: bool,
    convert_requested: Option<&'static str>,
    convert_message: String,
    convert_busy: bool,
    convert_ready: bool,
    #[cfg(target_arch = "wasm32")]
    convert_port: u16,
    convert_target_meshlets: u32,
    convert_ratio: f32,
    convert_encoding: u32,
    #[cfg(not(target_arch = "wasm32"))]
    converted_path: Option<std::path::PathBuf>,
    model_sample_requested: Option<usize>,
    model_frame_pending: bool,
    model_samples: Vec<model_samples::Sample>,
    model_sample_selected: usize,
    model_catalog_error: String,
    model_loading: bool,
    model_status: String,
    #[cfg(not(target_arch = "wasm32"))]
    file_proxy: EventLoopProxy<Event>,
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    ctx: egui::Context,
    input: egui_winit::State,
    gui: egui_wgpu::Renderer,
    renderer: Renderer,
    profiler: GpuProfiler,
    image: egui::TextureId,
    #[cfg(target_arch = "wasm32")]
    copy_rect: Option<[f32; 4]>,
    #[cfg(target_arch = "wasm32")]
    copy_requested: bool,
    session: Session,
    metrics_only: bool,
    occluded: bool,
    adapter: String,
    comparisons: [Option<Snapshot>; 2],
    generation_busy: bool,
    measurement_key: Option<session::MeasurementKey>,
}
impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sandbox State")
    }
}
impl App {
    fn fail(&mut self, message: String) {
        log::error!("{message}");
        self.error = Some(message.clone());
        #[cfg(target_arch = "wasm32")]
        if let Some(document) = web_sys::window().and_then(|w| w.document()) {
            if let Some(status) = document.get_element_by_id("rust-status") {
                status.set_text_content(Some(&message));
            }
        }
    }
}
impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let attributes =
            Window::default_attributes().with_title("RenderingSandbox v06 — Rust / wgpu");
        #[cfg(not(target_arch = "wasm32"))]
        let attributes = attributes.with_inner_size(winit::dpi::LogicalSize::new(1200., 760.));
        #[cfg(target_arch = "wasm32")]
        let attributes = {
            use wasm_bindgen::JsCast;
            use winit::platform::web::WindowAttributesExtWebSys;
            let document = web_sys::window()
                .expect("ブラウザWindow")
                .document()
                .expect("Document");
            let canvas = document
                .get_element_by_id("rust-canvas")
                .expect("rust-canvas")
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .expect("Canvas");
            // Webではinner_sizeを指定しない。winitが固定pxのCSSを書き込み、
            // ページ幅に追従するwidth/heightを上書きしてしまうため。
            // CSSのサイズ変更はwinit内蔵ResizeObserverがResizedへ伝える。
            attributes
                .with_canvas(Some(canvas))
                .with_prevent_default(true)
        };
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.fail(e.to_string());
                return;
            }
        };
        let proxy = self.proxy.clone();
        let pending = self.pending.clone();
        let task = async move {
            match State::new(window, proxy.clone()).await {
                Ok(s) => {
                    *pending.borrow_mut() = Some(s);
                    let _ = proxy.send_event(Event::Ready);
                }
                Err(e) => {
                    let _ = proxy.send_event(Event::Failure(e));
                }
            }
        };
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(task);
        #[cfg(not(target_arch = "wasm32"))]
        pollster::block_on(task);
    }
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Event) {
        match event {
            Event::Ready => {
                if let Some(state) = self.pending.borrow_mut().take() {
                    state.window.request_redraw();
                    self.state = Some(state);
                    #[cfg(target_arch = "wasm32")]
                    if let Some(bytes) = self.model_catalog_pending.take() {
                        let _ = self.proxy.send_event(Event::ModelCatalog(bytes));
                    }
                }
                #[cfg(target_arch = "wasm32")]
                if let Some(el) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("rust-status"))
                {
                    el.set_text_content(Some("起動済み — 操作・設定はビュー内のeguiにあります"));
                }
            }
            #[cfg(target_arch = "wasm32")]
            Event::CopyView => {
                if let Some(s) = &mut self.state {
                    s.copy_requested = true;
                    s.window.request_redraw();
                }
            }
            #[cfg(target_arch = "wasm32")]
            Event::ModelCatalog(bytes) => {
                if self.state.is_none() {
                    self.model_catalog_pending = Some(bytes);
                    return;
                }
                if let Some(s) = &mut self.state {
                    match model_samples::parse(&bytes) {
                        Ok(entries) => {
                            s.model_samples = entries;
                            s.model_catalog_error.clear();
                            s.queue_default_model();
                        }
                        Err(error) => {
                            s.model_catalog_error = format!("サンプル一覧を読み込めません: {error}")
                        }
                    }
                    s.window.request_redraw();
                }
            }
            Event::ConverterStatus(message, busy, ready) => {
                if let Some(s) = &mut self.state {
                    s.convert_message = message;
                    s.convert_busy = busy;
                    s.convert_ready = ready;
                    s.window.request_redraw();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Event::Converted(path) => {
                if let Some(s) = &mut self.state {
                    s.convert_message = format!("変換完了: {}", path.display());
                    s.convert_busy = false;
                    s.convert_ready = true;
                    s.converted_path = Some(path);
                    s.window.request_redraw();
                }
            }
            Event::ModelStatus(message, loading) => {
                if let Some(s) = &mut self.state {
                    s.model_status = message;
                    s.model_loading = loading;
                    s.metrics_only = false;
                    s.window.request_redraw();
                }
            }
            Event::LoadModel((bytes, material_bytes)) => {
                if let Some(s) = &mut self.state {
                    s.model_loading = false;
                    if let Err(error) = s.load_model(&bytes, &material_bytes) {
                        s.model_status = format!("モデルを読み込めません: {error}");
                        #[cfg(target_arch = "wasm32")]
                        if let Some(el) = web_sys::window()
                            .and_then(|w| w.document())
                            .and_then(|d| d.get_element_by_id("rust-status"))
                        {
                            el.set_text_content(Some(&format!("モデルを読み込めません: {error}")));
                        }
                    } else {
                        s.model_status = "モデルを読み込みました".into();
                        #[cfg(target_arch = "wasm32")]
                        if let Some(el) = web_sys::window()
                            .and_then(|w| w.document())
                            .and_then(|d| d.get_element_by_id("rust-status"))
                        {
                            el.set_text_content(Some("モデルを読み込みました"));
                        }
                    }
                    s.metrics_only = false;
                    s.window.request_redraw();
                }
            }
            Event::Metrics => {
                if let Some(s) = &mut self.state {
                    s.collect_model_placement();
                    s.renderer.ao.collect();
                    s.profiler.collect();
                    s.renderer.foliage.collect();
                    s.metrics_only &= !s.renderer.foliage.needs_frame;
                    s.window.request_redraw();
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            Event::RepaintAfter(delay) => {
                let at = std::time::Instant::now() + delay;
                self.repaint_at = Some(self.repaint_at.map_or(at, |old| old.min(at)));
            }
            Event::Wake => {
                if let Some(s) = &self.state {
                    s.window.request_redraw();
                }
            }
            Event::Failure(e) => {
                self.fail(e);
                event_loop.exit();
            }
        }
    }
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(s) = &mut self.state else {
            return;
        };
        let response = s.input.on_window_event(&s.window, &event);
        if response.repaint && !matches!(event, WindowEvent::RedrawRequested) {
            s.metrics_only = false;
            s.window.request_redraw();
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    s.config.width = size.width;
                    s.config.height = size.height;
                    s.surface.configure(&s.device, &s.config);
                    s.window.request_redraw();
                }
            }
            WindowEvent::Occluded(hidden) => {
                s.occluded = hidden;
                if !hidden {
                    s.window.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                if s.occluded {
                    return;
                }
                #[cfg(target_arch = "wasm32")]
                if web_sys::window()
                    .and_then(|w| w.document())
                    .is_some_and(|d| d.hidden())
                {
                    return;
                }
                if let Err(e) = s.draw(&self.proxy) {
                    self.fail(e);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed {
                    s.metrics_only = false;
                    s.window.request_redraw();
                }
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(s) = &self.state {
            let _ = s.device.poll(wgpu::PollType::Poll);
            let now = std::time::Instant::now();
            if self.repaint_at.is_some_and(|t| t <= now) {
                self.repaint_at = None;
                s.window.request_redraw();
            }
            let gpu = (s.profiler.pending() || s.renderer.foliage.pending())
                .then_some(now + std::time::Duration::from_millis(8));
            let deadline = match (gpu, self.repaint_at) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            };
            event_loop.set_control_flow(deadline.map_or(
                winit::event_loop::ControlFlow::Wait,
                winit::event_loop::ControlFlow::WaitUntil,
            ));
        }
        #[cfg(target_arch = "wasm32")]
        let _ = event_loop;
    }
}
impl State {
    async fn new(window: Arc<Window>, proxy: EventLoopProxy<Event>) -> Result<Self, String> {
        let backends = if cfg!(target_arch = "wasm32") {
            wgpu::Backends::BROWSER_WEBGPU
        } else {
            wgpu::Backends::DX12
        };
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
            })
            .await
            .map_err(|e| e.to_string())?;
        let features =
            adapter.features() & (wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::SUBGROUP);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Sandbox共通GPU"),
                required_features: features,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let error_proxy = proxy.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let _ = error_proxy.send_event(Event::Failure(e.to_string()));
        }));
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .ok_or("非sRGB Surface形式がありません")?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
        };
        surface.configure(&device, &config);
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::dark());
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "日本語".into(),
            Arc::new(egui::FontData::from_static(include_bytes!(
                "../assets/NotoSansJP-UI.ttf"
            ))),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("日本語".into());
        ctx.set_fonts(fonts);
        let wake = proxy.clone();
        ctx.set_request_repaint_callback(move |info| {
            schedule_repaint(wake.clone(), info.delay);
        });
        let input = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        let mut gui =
            egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        let renderer = Renderer::new(&device);
        let image = gui.register_native_texture(
            &device,
            &renderer.output.create_view(&Default::default()),
            wgpu::FilterMode::Linear,
        );
        let profiler = GpuProfiler::new(&device, &queue);
        let adapter = format!(
            "{} / {:?}",
            adapter.get_info().name,
            adapter.get_info().backend
        );
        let state = Self {
            model_open_requested: false,
            convert_requested: None,
            convert_message: String::new(),
            convert_busy: false,
            convert_ready: false,
            #[cfg(target_arch = "wasm32")]
            convert_port: CONVERT_PORT,
            convert_target_meshlets: CONVERT_TARGET_MESHLETS,
            convert_ratio: CONVERT_RATIO,
            convert_encoding: CONVERT_ENCODING,
            #[cfg(not(target_arch = "wasm32"))]
            converted_path: None,
            model_sample_requested: None,
            model_frame_pending: false,
            model_samples: {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    model_samples::parse(include_bytes!(
                        "../../../site/static/models/clustered-mesh/catalog.json"
                    ))
                    .unwrap_or_default()
                }
                #[cfg(target_arch = "wasm32")]
                {
                    Vec::new()
                }
            },
            model_sample_selected: MODEL_SAMPLE_SELECTED,
            model_catalog_error: String::new(),
            model_loading: false,
            model_status: String::new(),
            #[cfg(not(target_arch = "wasm32"))]
            file_proxy: proxy.clone(),
            window,
            surface,
            device,
            queue,
            config,
            ctx,
            input,
            gui,
            renderer,
            profiler,
            image,
            session: Session::default(),
            metrics_only: false,
            #[cfg(target_arch = "wasm32")]
            copy_rect: None,
            #[cfg(target_arch = "wasm32")]
            copy_requested: false,
            occluded: false,
            adapter,
            comparisons: [None, None],
            generation_busy: true,
            measurement_key: None,
        };
        #[cfg(not(target_arch = "wasm32"))]
        let mut state = state;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(path) = std::env::args().skip_while(|s| s != "--model").nth(1) {
            let (bytes, material_bytes) = clustered_mesh::read_pair(std::path::Path::new(&path))?;
            state.load_model(&bytes, &material_bytes)?;
        } else {
            state.queue_default_model();
        }
        Ok(state)
    }
    fn queue_default_model(&mut self) {
        if self.renderer.clustered.is_none()
            && !self.model_loading
            && self.model_sample_requested.is_none()
        {
            if let Some(index) = self
                .model_samples
                .iter()
                .position(|s| s.available && s.file == "bistro-exterior.cmesh.zst")
            {
                self.model_sample_selected = index;
                self.model_sample_requested = Some(index);
            }
        }
    }
    fn collect_model_placement(&mut self) {
        if let Some(model) = &mut self.renderer.clustered {
            if model.placement.collect() {
                self.metrics_only = false;
                if std::mem::take(&mut self.model_frame_pending) && !self.session.camera_locked {
                    self.session
                        .frame_model(model.placement.bounds(model.bounds));
                    self.renderer.reset_frozen_views();
                }
            }
        }
    }
    fn load_model(&mut self, bytes: &[u8], material_bytes: &[u8]) -> Result<(), String> {
        self.renderer
            .load_clustered_mesh(&self.device, &self.queue, bytes, material_bytes)?;
        self.session.model_loaded(None);
        self.model_frame_pending = self.session.auto_frame_model && !self.session.camera_locked;
        self.model_status = "モデルを読み込みました".into();
        self.profiler.reset();
        Ok(())
    }
    pub(super) fn invalidate_view_state(&mut self) {
        self.renderer.invalidate_session_history();
        self.profiler.reset();
        self.measurement_key = None;
    }
    pub(super) fn reset_session(&mut self) {
        self.session.reset();
        self.invalidate_view_state();
    }
    pub(super) fn restore_session(&mut self, mut session: Session) {
        let count = self
            .renderer
            .clustered
            .as_ref()
            .map_or(0, |m| m.chunks.len());
        session.validate_model_selection(count);
        self.session = session;
        self.invalidate_view_state();
    }
    pub(super) fn frame_model(&mut self) {
        if let Some(model) = &self.renderer.clustered {
            self.session
                .frame_model(model.placement.bounds(model.bounds));
            self.renderer.reset_frozen_views();
        }
    }
    pub(super) fn frame_selected_cluster(&mut self) {
        if let Some(model) = &self.renderer.clustered {
            let index = (self.session.settings.model_cluster as usize).min(model.chunks.len() - 1);
            let chunk = &model.chunks[index];
            self.session
                .frame_cluster(model.placement.bounds((chunk.min, chunk.max)));
            self.renderer.reset_frozen_views();
        }
    }
    fn request_conversion(&mut self, action: &'static str) {
        let encoding = if self.convert_encoding == 0 {
            "utf-8"
        } else {
            "windows-1252"
        };
        #[cfg(target_arch = "wasm32")]
        {
            let config=serde_json::json!({"units_to_meters":1.,"meshlet_builder":"spatial",
                "target_meshlets":self.convert_target_meshlets,"position_min_exponent":-10,"simplify_ratio":self.convert_ratio,
                "simplify_error_m":0.005}).to_string();
            if let Err(e) = converter_action(action, self.convert_port as u32, &config, encoding) {
                self.convert_message = format!("変換ツールを呼び出せません: {e:?}");
                self.convert_busy = false;
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let proxy = self.file_proxy.clone();
            if action == "load" {
                if let Some(path) = self.converted_path.clone() {
                    std::thread::spawn(move || {
                        let event = match clustered_mesh::read_pair(&path) {
                            Ok(bytes) => Event::LoadModel(bytes),
                            Err(e) => Event::ModelStatus(e.to_string(), false),
                        };
                        let _ = proxy.send_event(event);
                    });
                }
                return;
            }
            let bin = if cfg!(windows) {
                "mesh-converter.exe"
            } else {
                "mesh-converter"
            };
            let current = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|p| p.join(bin)));
            let fallback = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../target/release")
                .join(bin);
            let path = current.filter(|p| p.is_file()).unwrap_or(fallback);
            if !path.is_file() {
                self.convert_message =
                    "mesh-converterを先にビルドしてください（手順は記事に記載）".into();
                return;
            }
            let target = self.convert_target_meshlets.to_string();
            let ratio = self.convert_ratio.to_string();
            let encoding = encoding.to_owned();
            self.convert_busy = true;
            self.convert_ready = false;
            self.convert_message = "入力・ライセンス・保存先を選択してください".into();
            std::thread::spawn(move || {
                let version = std::process::Command::new(&path).arg("--version").output();
                if !version.as_ref().is_ok_and(|v| {
                    v.status.success()
                        && String::from_utf8_lossy(&v.stdout).contains("cmesh v6 + cmeshmat v1")
                }) {
                    let _ = proxy.send_event(Event::ConverterStatus(
                        format!(
                            "旧版の変換ツールです。cmesh v6対応版へ再ビルドしてください: {}",
                            path.display()
                        ),
                        false,
                        false,
                    ));
                    return;
                }
                let result = std::process::Command::new(path)
                    .args([
                        "dialog",
                        "--target-meshlets",
                        &target,
                        "--simplify-ratio",
                        &ratio,
                        "--license-encoding",
                        &encoding,
                    ])
                    .output();
                let event = match result {
                    Ok(output) if output.status.success() => {
                        match serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                            Ok(value) if value.get("output").and_then(|v| v.as_str()).is_some() => {
                                Event::Converted(value["output"].as_str().unwrap().into())
                            }
                            _ => Event::ConverterStatus(
                                "変換をキャンセルしました".into(),
                                false,
                                false,
                            ),
                        }
                    }
                    Ok(output) => Event::ConverterStatus(
                        String::from_utf8_lossy(&output.stderr)
                            .chars()
                            .rev()
                            .take(1500)
                            .collect::<String>()
                            .chars()
                            .rev()
                            .collect(),
                        false,
                        false,
                    ),
                    Err(e) => Event::ConverterStatus(e.to_string(), false, false),
                };
                let _ = proxy.send_event(event);
            });
        }
    }
    fn choose_model_sample(&mut self, index: usize) {
        let Some(sample) = self.model_samples.get(index).filter(|s| s.available) else {
            return;
        };
        self.model_loading = true;
        self.model_status = format!("{}を読み込んでいます", sample.name);
        #[cfg(target_arch = "wasm32")]
        if let Err(e) = load_model_sample(&format!("{}{}", model_samples::WEB_ROOT, sample.file)) {
            self.model_status = format!("サンプルを読み込めません: {e:?}");
            self.model_loading = false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = std::path::Path::new(model_samples::REPOSITORY_ROOT).join(&sample.file);
            let proxy = self.file_proxy.clone();
            std::thread::spawn(move || {
                let result = std::fs::metadata(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|m| {
                        if m.len() > clustered_mesh::MAX_FILE_BYTES as u64 {
                            return Err("ファイルの上限は512 MiBです".into());
                        }
                        clustered_mesh::read_pair(&path)
                    });
                let _ = proxy.send_event(match result {
                    Ok(bytes) => Event::LoadModel(bytes),
                    Err(e) => Event::ModelStatus(format!("サンプルを読み込めません: {e}"), false),
                });
            });
        }
    }
    fn choose_model_file(&mut self) {
        self.model_loading = true;
        self.model_status = "ファイルを選択してください".into();
        #[cfg(target_arch = "wasm32")]
        if let Err(e) = open_model_file() {
            self.model_status = format!("ファイル選択を開けません: {e:?}");
            self.model_loading = false;
        }
        #[cfg(all(not(windows), not(target_arch = "wasm32")))]
        {
            self.model_status = "ファイル選択はWindows版で対応しています。--modelで読み込んでください".into();
            self.model_loading = false;
        }
        #[cfg(windows)]
        {
            let proxy = self.file_proxy.clone();
            // ネイティブのダイアログとファイルI/Oは描画スレッドを止めない。
            std::thread::spawn(move || {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("Clustered Mesh", &["cmesh", "cmesh.zst"])
                    .pick_file()
                else {
                    let _ = proxy.send_event(Event::ModelStatus(
                        "ファイル選択をキャンセルしました".into(),
                        false,
                    ));
                    return;
                };
                let result = std::fs::metadata(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|m| {
                        if m.len() > clustered_mesh::MAX_FILE_BYTES as u64 {
                            return Err("ファイルの上限は512 MiBです".into());
                        }
                        clustered_mesh::read_pair(&path)
                    });
                let event = match result {
                    Ok(bytes) => Event::LoadModel(bytes),
                    Err(e) => Event::ModelStatus(e, false),
                };
                let _ = proxy.send_event(event);
            });
        }
    }
    fn draw(&mut self, proxy: &EventLoopProxy<Event>) -> Result<(), String> {
        self.collect_model_placement();
        self.renderer.ao.collect();
        self.profiler.collect();
        let raw = self.input.take_egui_input(&self.window);
        let mut pixels = [1, 1];
        #[cfg(target_arch = "wasm32")]
        let mut copy_rect = egui::Rect::NOTHING;
        let mut moving = false;
        let mut hovered = false;
        let mut drag = egui::Vec2::ZERO;
        let ctx = self.ctx.clone();
        let output = ctx.run(raw, |ctx| {
            egui::SidePanel::right("inspector")
                .default_width(290.)
                .resizable(true)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        self.inspector(ui);
                    });
                });
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label("WASD：移動　Q/E：上下　Shift：加速　ドラッグ：回転");
                // パネルを除いた領域に16:9のビューを収め、余白では引き伸ばさない。
                let available = ui.available_size();
                let width = available.x.min(available.y * 16. / 9.).max(1.);
                let size = egui::vec2(width, width * 9. / 16.);
                pixels = self.session.resolution.pixels(
                    size.x * ctx.pixels_per_point(),
                    self.device.limits().max_texture_dimension_2d,
                );
                let offset = (available - size) * 0.5;
                let rect = egui::Rect::from_min_size(ui.cursor().min + offset, size);
                #[cfg(target_arch = "wasm32")]
                {
                    copy_rect = rect;
                }
                let response = ui.put(
                    rect,
                    egui::Image::new((self.image, size)).sense(egui::Sense::click_and_drag()),
                );
                hovered = response.hovered();
                drag = if response.dragged() {
                    response.drag_delta()
                } else {
                    egui::Vec2::ZERO
                };
            });
        });
        // UIの複数レイアウトパスで移動を重複適用しない。入力を確定後に1回だけ反映する。
        if !self.session.camera_locked && drag.length_sq() > 0. {
            self.session.camera.yaw -= drag.x * 0.004;
            self.session.camera.pitch =
                (self.session.camera.pitch + drag.y * 0.004).clamp(-1.54, 1.54);
            moving = true;
        }
        if !self.session.camera_locked && hovered && !self.ctx.wants_keyboard_input() {
            self.ctx.input(|i| {
                let axis = |a, b| i.key_down(a) as u32 as f32 - i.key_down(b) as u32 as f32;
                let dt = i.stable_dt.min(0.05);
                let delta = self.session.camera.forward() * axis(egui::Key::W, egui::Key::S)
                    + glam::Vec3::new(
                        self.session.camera.yaw.cos(),
                        0.,
                        -self.session.camera.yaw.sin(),
                    ) * axis(egui::Key::D, egui::Key::A)
                    + glam::Vec3::Y * axis(egui::Key::E, egui::Key::Q);
                if delta.length_squared() > 0. {
                    self.session.camera.position += delta.normalize()
                        * self.session.camera.speed
                        * dt
                        * if i.modifiers.shift { 4. } else { 1. };
                    moving = true;
                }
                let yaw = axis(egui::Key::ArrowLeft, egui::Key::ArrowRight);
                let pitch = axis(egui::Key::ArrowDown, egui::Key::ArrowUp);
                if yaw != 0. || pitch != 0. {
                    self.session.camera.yaw += yaw * dt;
                    self.session.camera.pitch =
                        (self.session.camera.pitch + pitch * dt).clamp(-1.54, 1.54);
                    moving = true;
                }
                if i.smooth_scroll_delta.y.abs() > 0.01 {
                    self.session.camera.position +=
                        self.session.camera.forward() * i.smooth_scroll_delta.y * 0.2;
                    moving = true;
                }
            });
        }
        if let Some(action) = self.convert_requested.take() {
            self.request_conversion(action);
        }
        if let Some(index) = self.model_sample_requested.take() {
            self.choose_model_sample(index);
        }
        if std::mem::take(&mut self.model_open_requested) {
            self.choose_model_file();
        }
        self.input
            .handle_platform_output(&self.window, output.platform_output);
        moving |= self.session.advance_sun(self.ctx.input(|i| i.stable_dt));
        if self.renderer.resize(&self.device, pixels) {
            self.gui.update_egui_texture_from_wgpu_texture(
                &self.device,
                &self.renderer.output.create_view(&Default::default()),
                wgpu::FilterMode::Linear,
                self.image,
            );
        }
        self.renderer
            .prepare_screen(&self.device, &self.session.settings);
        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(e) => return Err(e.to_string()),
        };
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Sandbox Frame"),
            });
        self.renderer.cluster_mode = self.session.preview.mode;
        self.renderer.skeleton = self.session.preview.skeleton;
        self.renderer.preview_count = self.session.preview.count;
        self.renderer.wood_lod = self.session.preview.wood_lod;
        self.renderer.specular_mip = self.session.specular_mip;
        let render_settings = self.session.render_settings();
        self.renderer.configure_model(
            &self.device,
            if self.session.modeler {
                Some(&self.session.model)
            } else {
                None
            },
        );
        let key = self.session.measurement_key(self.renderer.size);
        let generation_busy = self.renderer.foliage.needs_frame;
        if self.generation_busy && !generation_busy {
            self.profiler.reset();
        }
        self.generation_busy = generation_busy;
        if self.measurement_key.as_ref() != Some(&key) {
            self.profiler.reset();
            self.measurement_key = Some(key);
        }
        let active_frame = !self.metrics_only
            || moving
            || self.session.continuous
            || self.session.settings.animate
            || self.renderer.foliage.needs_frame;
        self.renderer.refresh_statistics = active_frame;
        self.profiler.begin(
            self.renderer.frame + 1,
            self.session.measure && active_frame,
        );
        self.metrics_only = true;
        self.renderer.encode(
            &self.queue,
            &mut encoder,
            &render_settings,
            &self.session.camera,
            &mut self.profiler,
            self.ctx.input(|i| i.stable_dt),
        );
        let paint = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point: output.pixels_per_point,
        };
        for (id, delta) in &output.textures_delta.set {
            self.gui
                .update_texture(&self.device, &self.queue, *id, delta);
        }
        let commands =
            self.gui
                .update_buffers(&self.device, &self.queue, &mut encoder, &paint, &screen);
        let view = frame.texture.create_view(&Default::default());
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui合成"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.025,
                            g: 0.035,
                            b: 0.04,
                            a: 1.,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: self.profiler.render_writes("egui"),
                occlusion_query_set: None,
            });
            self.gui
                .render(&mut pass.forget_lifetime(), &paint, &screen);
        }
        self.profiler.resolve(&mut encoder);
        self.queue.submit(
            commands
                .into_iter()
                .chain(std::iter::once(encoder.finish())),
        );
        let wake = proxy.clone();
        self.profiler.submitted(move || {
            let _ = wake.send_event(Event::Metrics);
        });
        if let Some(model) = &mut self.renderer.clustered {
            let wake = proxy.clone();
            model.placement.submitted(move || {
                let _ = wake.send_event(Event::Metrics);
            });
        }
        let ao_wake = proxy.clone();
        self.renderer.ao.submitted(move || {
            let _ = ao_wake.send_event(Event::Metrics);
        });
        let foliage_wake = proxy.clone();
        self.renderer.foliage.submitted(move || {
            let _ = foliage_wake.send_event(Event::Metrics);
        });
        #[cfg(target_arch = "wasm32")]
        {
            // ブラウザ側で設定パネルを除外してコピーするため、表示領域だけを共有する。
            // 正規化座標なのでCSS拡大率やDPRに依存せず、変更時だけDOMを更新する。
            let scale = output.pixels_per_point;
            let rect = [
                copy_rect.min.x * scale / self.config.width as f32,
                copy_rect.min.y * scale / self.config.height as f32,
                copy_rect.width() * scale / self.config.width as f32,
                copy_rect.height() * scale / self.config.height as f32,
            ];
            // Present後のCanvas保持に依存せず、このフレームの画像を確保する。
            // JS側はここで2D Canvasへコピーし、PNG変換だけを非同期に進める。
            if self.copy_requested {
                self.copy_requested = false;
                capture_view(rect[0], rect[1], rect[2], rect[3]);
            }
            if self.copy_rect != Some(rect) {
                if let Some(canvas) = web_sys::window()
                    .and_then(|w| w.document())
                    .and_then(|d| d.get_element_by_id("rust-canvas"))
                {
                    if canvas
                        .set_attribute(
                            "data-view-rect",
                            &format!("{},{},{},{}", rect[0], rect[1], rect[2], rect[3]),
                        )
                        .is_ok()
                    {
                        self.copy_rect = Some(rect);
                    }
                }
            }
        }
        frame.present();
        for id in &output.textures_delta.free {
            self.gui.free_texture(id);
        }
        if moving || self.session.continuous {
            self.window.request_redraw();
        }
        Ok(())
    }
}
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<Event>::with_user_event().build()?;
    let app = App {
        state: None,
        proxy: event_loop.create_proxy(),
        error: None,
        pending: Default::default(),
        #[cfg(target_arch = "wasm32")]
        model_catalog_pending: None,
        #[cfg(not(target_arch = "wasm32"))]
        repaint_at: None,
    };
    #[cfg(target_arch = "wasm32")]
    {
        use winit::platform::web::EventLoopExtWebSys;
        COPY_PROXY.with(|p| *p.borrow_mut() = Some(app.proxy.clone()));
        event_loop.spawn_app(app);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut app = app;
        event_loop.run_app(&mut app)?;
        if let Some(error) = app.error {
            return Err(error.into());
        }
    }
    Ok(())
}

// eguiの遅延再描画要求を即時に戻すと、静止時にもループしてしまうため期限を守る。
fn schedule_repaint(proxy: EventLoopProxy<Event>, delay: std::time::Duration) {
    if delay == std::time::Duration::MAX {
        return;
    }
    if delay.is_zero() {
        let _ = proxy.send_event(Event::Wake);
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = proxy.send_event(Event::RepaintAfter(delay));
    }
    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let callback = wasm_bindgen::closure::Closure::once_into_js(move || {
            let _ = proxy.send_event(Event::Wake);
        });
        if let Some(window) = web_sys::window() {
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                callback.unchecked_ref(),
                delay.as_millis().min(i32::MAX as u128) as i32,
            );
        }
    }
}
