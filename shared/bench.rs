//! Benchmark body shared by the `baseline` and `fix` binaries.
//!
//! Spawns `--materials` bindless materials (one cube each), changes the plain
//! data of `--changed` of them every frame, and reports frame times.
//!
//! Before bevyengine/bevy#26982, a data-only change to a bindless material with
//! a `ShaderBuffer` binding always missed the in-place update fast path: the
//! material's slab slot was freed and reallocated, and the slab's bind group
//! rebuilt. `--material control` drops the `ShaderBuffer` binding, so it takes
//! the fast path on both commits.

use std::{io::Write, time::Instant};

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::{
        RenderApp, RenderStartup,
        material_bind_groups::material_uses_bindless_resources,
        render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat},
        renderer::RenderDevice,
        storage::ShaderBuffer,
    },
    window::{PresentMode, WindowResolution},
};

const USAGE: &str = "\
options:
  --material storage|control  with or without a ShaderBuffer binding  (default storage)
  --materials N               material instances, one cube each        (default 10000)
  --changed N                 materials changed every frame            (default 1000)
  --warmup N                  frames to skip before measuring          (default 200)
  --frames N                  frames to measure                        (default 500)
  --out PATH                  append a JSON result line to PATH";

#[derive(Resource, Clone)]
struct Config {
    variant: &'static str,
    material: String,
    materials: usize,
    changed: usize,
    warmup: usize,
    frames: usize,
    out: Option<String>,
}

fn parse_args(variant: &'static str) -> Config {
    let mut cfg = Config {
        variant,
        material: "storage".into(),
        materials: 10000,
        changed: 1000,
        warmup: 200,
        frames: 500,
        out: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        if flag == "-h" || flag == "--help" {
            println!("{USAGE}");
            std::process::exit(0);
        }
        let value = args.next().unwrap_or_default();
        let num = || {
            value
                .parse()
                .unwrap_or_else(|_| fail(&format!("bad number for {flag}")))
        };
        match flag.as_str() {
            "--material" if value == "storage" || value == "control" => cfg.material = value,
            "--materials" => cfg.materials = num(),
            "--changed" => cfg.changed = num(),
            "--warmup" => cfg.warmup = num(),
            "--frames" => cfg.frames = num(),
            "--out" if !value.is_empty() => cfg.out = Some(value),
            _ => fail(&format!("bad flag or value: {flag} {value}")),
        }
    }
    if cfg.frames == 0 || cfg.materials == 0 || cfg.changed > cfg.materials {
        fail("need --frames > 0, --materials > 0 and --changed <= --materials");
    }
    cfg
}

fn fail(msg: &str) -> ! {
    eprintln!("error: {msg}\n{USAGE}");
    std::process::exit(2);
}

// --- Materials --------------------------------------------------------------

/// Bindless material with plain data, a texture and a `ShaderBuffer`: the case
/// fixed by the PR.
///
/// Like `StandardMaterial`, it uses `#[data]`, which keeps every material's data
/// in one shared buffer per slab that the fast path updates in place. A
/// struct-level `#[uniform(.., binding_array(..))]` creates a new buffer on every
/// change instead, so it never takes the fast path, with or without the fix.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[data(0, BenchData, binding_array(10))]
#[bindless]
struct StorageMaterial {
    color: LinearRgba,
    #[texture(1)]
    #[sampler(2)]
    texture: Handle<Image>,
    #[storage(3, read_only, binding_array(11))]
    buffer: Handle<ShaderBuffer>,
}

/// The same material without the `ShaderBuffer`, as a control.
#[derive(Asset, TypePath, AsBindGroup, Clone)]
#[data(0, BenchData, binding_array(10))]
#[bindless]
struct ControlMaterial {
    color: LinearRgba,
    #[texture(1)]
    #[sampler(2)]
    texture: Handle<Image>,
}

#[derive(ShaderType)]
struct BenchData {
    color: LinearRgba,
}

trait BenchMaterial: Material {
    fn new(texture: Handle<Image>, buffer: Handle<ShaderBuffer>) -> Self;
    fn set_color(&mut self, color: LinearRgba);
}

impl Material for StorageMaterial {}
impl Material for ControlMaterial {}

impl BenchMaterial for StorageMaterial {
    fn new(texture: Handle<Image>, buffer: Handle<ShaderBuffer>) -> Self {
        let color = LinearRgba::WHITE;
        Self {
            color,
            texture,
            buffer,
        }
    }
    fn set_color(&mut self, color: LinearRgba) {
        self.color = color;
    }
}

impl BenchMaterial for ControlMaterial {
    fn new(texture: Handle<Image>, _: Handle<ShaderBuffer>) -> Self {
        let color = LinearRgba::WHITE;
        Self { color, texture }
    }
    fn set_color(&mut self, color: LinearRgba) {
        self.color = color;
    }
}

impl From<&StorageMaterial> for BenchData {
    fn from(m: &StorageMaterial) -> Self {
        Self { color: m.color }
    }
}

impl From<&ControlMaterial> for BenchData {
    fn from(m: &ControlMaterial) -> Self {
        Self { color: m.color }
    }
}

#[derive(Resource)]
struct Handles<M: Asset>(Vec<Handle<M>>);

fn setup<M: BenchMaterial>(
    mut commands: Commands,
    cfg: Res<Config>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<M>>,
) {
    let mesh = meshes.add(Cuboid::from_length(0.8));
    let buffer = buffers.add(ShaderBuffer::from(vec![[1.0f32; 4]; 16]));
    let side = (cfg.materials as f32).sqrt().ceil() as usize;

    let handles = (0..cfg.materials)
        .map(|i| {
            // A distinct 4x4 texture per material, so slabs hold many textures.
            let texture = images.add(Image::new_fill(
                Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[(i % 256) as u8, 128, 255, 255],
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            ));
            let material = materials.add(M::new(texture, buffer.clone()));
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_xyz((i % side) as f32, (i / side) as f32, 0.0),
            ));
            material
        })
        .collect();
    commands.insert_resource(Handles(handles));

    // Keep every cube in view so none are culled.
    let center = Vec3::new(side as f32 / 2.0, side as f32 / 2.0, 0.0);
    commands.spawn((
        Camera3d::default(),
        Transform::from_translation(center + Vec3::Z * side as f32 * 1.2)
            .looking_at(center, Vec3::Y),
    ));
}

/// Changes the color of `--changed` materials, spread evenly over all of them
/// (and so over all slabs) and shifted by one every frame.
fn mutate<M: BenchMaterial>(
    cfg: Res<Config>,
    handles: Res<Handles<M>>,
    mut materials: ResMut<Assets<M>>,
    mut frame: Local<usize>,
) {
    *frame += 1;
    let t = (*frame % 100) as f32 / 100.0;
    let n = handles.0.len();
    let stride = (n / cfg.changed.max(1)).max(1);
    for i in 0..cfg.changed {
        if let Some(mut material) = materials.get_mut(&handles.0[(i * stride + *frame) % n]) {
            material.set_color(LinearRgba::new(t, 1.0 - t, 0.5, 1.0));
        }
    }
}

/// The fixed code only runs in bindless mode, which needs GPU support.
fn log_bindless<M: BenchMaterial>(render_device: Res<RenderDevice>) {
    let bindless = material_uses_bindless_resources::<M>(&render_device);
    println!("bindless: {bindless}");
}

fn register<M: BenchMaterial>(app: &mut App)
where
    M::Data: PartialEq + Eq + std::hash::Hash + Clone,
{
    app.add_plugins(MaterialPlugin::<M>::default())
        .add_systems(Startup, setup::<M>)
        .add_systems(Update, mutate::<M>);
    app.sub_app_mut(RenderApp)
        .add_systems(RenderStartup, log_bindless::<M>);
}

// --- Sampling & reporting ---------------------------------------------------

#[derive(Resource, Default)]
struct Samples {
    frame: usize,
    last: Option<Instant>,
    frame_ms: Vec<f64>,
}

fn sample(cfg: Res<Config>, mut s: ResMut<Samples>, mut exit: MessageWriter<AppExit>) {
    let now = Instant::now();
    if let Some(last) = s.last.replace(now)
        && s.frame > cfg.warmup
    {
        s.frame_ms.push((now - last).as_secs_f64() * 1e3);
    }
    s.frame += 1;

    #[cfg(feature = "profile")]
    if s.frame == cfg.warmup + 1 {
        crate::profile::reset();
    }
    if s.frame_ms.len() == cfg.frames {
        report(&cfg, &mut s.frame_ms);
        #[cfg(feature = "profile")]
        crate::profile::report(cfg.frames, 15);
        exit.write(AppExit::Success);
    }
}

fn report(cfg: &Config, ms: &mut [f64]) {
    ms.sort_by(f64::total_cmp);
    let pct = |p: f64| ms[((ms.len() - 1) as f64 * p).round() as usize];
    let mean = ms.iter().sum::<f64>() / ms.len() as f64;
    let (median, p95) = (pct(0.5), pct(0.95));
    let Config {
        variant,
        material,
        materials,
        changed,
        ..
    } = cfg;

    println!(
        "\n[{variant}] material={material} materials={materials} changed={changed}\n  \
         frame time (ms): mean {mean:.3}, median {median:.3}, p95 {p95:.3}  ->  {:.0} fps",
        1000.0 / mean
    );

    if let Some(path) = &cfg.out {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap_or_else(|e| fail(&format!("cannot open {path}: {e}")));
        writeln!(
            file,
            r#"{{"variant":"{variant}","material":"{material}","materials":{materials},"changed":{changed},"mean_ms":{mean:.4},"median_ms":{median:.4},"p95_ms":{p95:.4}}}"#
        )
        .expect("write result");
    }
}

pub fn run(variant: &'static str) {
    let cfg = parse_args(variant);
    let window = Window {
        title: format!("bevy-bindless-shader-buffer ({variant})"),
        resolution: WindowResolution::new(640, 360),
        present_mode: PresentMode::AutoNoVsync,
        ..default()
    };

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(window),
                ..default()
            })
            .set(bevy::log::LogPlugin {
                #[cfg(feature = "profile")]
                custom_layer: |_| crate::profile::layer(),
                ..default()
            }),
    )
    .insert_resource(cfg.clone())
    .init_resource::<Samples>()
    .add_systems(Last, sample);

    match cfg.material.as_str() {
        "storage" => register::<StorageMaterial>(&mut app),
        _ => register::<ControlMaterial>(&mut app),
    }
    app.run();
}
