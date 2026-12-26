//! The close-up 3D view, drawn on the GPU with the same WebGL2 canvas as the
//! globe: a sky and far Earth, then map tiles from coarse to fine (ground with
//! hills, a picture painted from NASA imagery and OpenStreetMap streets, water
//! and parks), then buildings raised to their mapped heights.

use crate::cam3::{m4_mul, tiles_for, to_f32, Cam3, Frame, M4};
use crate::{city, mesh, mvt, net};
use globe_core::geo::Vec3;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use wasm_bindgen::JsCast;
use web_sys::{
    CanvasRenderingContext2d, HtmlCanvasElement, HtmlImageElement, WebGl2RenderingContext as GL, WebGlBuffer, WebGlProgram, WebGlTexture,
    WebGlUniformLocation, WebGlVertexArrayObject,
};

type Key = (u32, u32, u32);

/// Colour grades for the sensor looks, the same as on the globe.
const GRADE: &str = r#"
uniform int u_mode;
uniform float u_time;
uniform float u_atlas;
float hash(vec2 p) { return fract(sin(dot(p, vec2(12.9898, 78.233))) * 43758.5453); }
vec3 grade(vec3 c, vec2 f) {
  float l = dot(c, vec3(0.299, 0.587, 0.114));
  if (u_mode == 1) {
    float n = hash(f + floor(u_time * 24.0));
    return vec3(0.12, 1.0, 0.38) * (l * 1.7 + 0.03) + (n - 0.5) * 0.07;
  } else if (u_mode == 2) {
    float t = clamp(l * 1.6, 0.0, 1.0);
    vec3 a = vec3(0.04, 0.0, 0.22), b = vec3(0.75, 0.0, 0.55), c2 = vec3(1.0, 0.5, 0.0), d = vec3(1.0, 1.0, 0.82);
    return t < 0.33 ? mix(a, b, t / 0.33) : (t < 0.66 ? mix(b, c2, (t - 0.33) / 0.33) : mix(c2, d, (t - 0.66) / 0.34));
  } else if (u_mode == 3) {
    float scan = 0.72 + 0.28 * sin(f.y * 3.14159265);
    return vec3(0.25, 0.95, 1.0) * l * 1.35 * scan;
  } else if (u_mode == 4) {
    return vec3(smoothstep(0.04, 0.55, l));
  } else if (u_mode == 5) {
    // Noir (after God's Eye View, MIT): panchromatic film, an S-curve, silver tone, grain at 15 Hz.
    float pan = pow(clamp(dot(c, vec3(0.32, 0.57, 0.11)), 0.0, 1.0), 0.92);
    float xa = pow(pan, 1.85), ya = pow(1.0 - pan, 1.85);
    float tone = mix(0.012, 0.975, xa / max(xa + ya, 1e-5));
    float g = hash(floor(f * 0.87) + floor(u_time * 15.0) * vec2(23.0, 71.0)) - 0.5;
    tone += g * 0.09 * 4.0 * tone * (1.0 - tone);
    return clamp(tone * vec3(0.965, 0.995, 1.035), 0.0, 1.0);
  } else if (u_mode == 6) {
    // Anime (after God's Eye View, MIT): luminance in four bands, richer colour, soft ink edges.
    float lb = floor(l * 4.0 + 0.5) / 4.0;
    vec3 cel = c * (l > 0.001 ? lb / l : 1.0);
    vec3 grey = vec3(dot(cel, vec3(0.299, 0.587, 0.114)));
    vec3 sat = clamp(grey + (cel - grey) * 1.6, 0.0, 1.0) * 1.08;
    float ink = 1.0 - smoothstep(0.06, 0.28, fwidth(l) * 2.0) * 0.55;
    return clamp(sat * vec3(1.02, 1.0, 0.95) * ink, 0.0, 1.0);
  }
  return c;
}
"#;

const SKY_VERT: &str = r#"#version 300 es
out vec2 v_ndc;
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2)) * 2.0 - 1.0;
  v_ndc = p;
  gl_Position = vec4(p, 0.0, 1.0);
}
"#;

const SKY_FRAG: &str = r#"
in vec2 v_ndc;
uniform vec3 u_eye;
uniform vec3 u_right;
uniform vec3 u_up;
uniform vec3 u_fwd;
uniform vec2 u_tan;
uniform vec3 u_sun;
uniform sampler2D u_day;
uniform sampler2D u_night;
uniform float u_has_day;
uniform float u_lights;
out vec4 o;
const float PI = 3.14159265;
void main() {
  vec3 d = normalize(u_fwd + v_ndc.x * u_tan.x * u_right + v_ndc.y * u_tan.y * u_up);
  vec3 upE = normalize(u_eye);
  float sunE = dot(upE, u_sun);
  float day = smoothstep(-0.12, 0.12, sunE);
  vec3 zen = mix(vec3(0.005, 0.012, 0.03), vec3(0.13, 0.32, 0.66), day);
  vec3 hor = mix(vec3(0.03, 0.06, 0.11), vec3(0.62, 0.74, 0.86), day);
  hor += vec3(0.9, 0.42, 0.15) * exp(-abs(sunE) * 9.0) * 0.35;
  if (u_atlas > 0.5) {
    // Atlas: a paper sky, always day.
    zen = vec3(0.86, 0.9, 0.94);
    hor = vec3(0.955, 0.95, 0.93);
    day = 1.0;
  }
  float b = dot(u_eye, d);
  float c = dot(u_eye, u_eye) - 1.0;
  float disc = b * b - c;
  float el = dot(d, upE);
  if (disc > 0.0 && -b - sqrt(disc) > 0.0) {
    float t = -b - sqrt(disc);
    vec3 w = normalize(u_eye + d * t);
    float lat = asin(clamp(w.y, -1.0, 1.0));
    float lon = atan(w.x, w.z);
    vec2 uv = vec2(lon / (2.0 * PI) + 0.5, 0.5 - lat / PI);
    float sd = dot(w, u_sun);
    vec3 dc = u_has_day > 0.5 ? pow(texture(u_day, uv).rgb, vec3(1.12)) * 0.9 : vec3(0.03, 0.09, 0.13);
    vec3 nc = texture(u_night, uv).rgb * u_lights;
    vec3 col = mix(dc * 0.06 + pow(nc, vec3(1.25)) * vec3(1.0, 0.76, 0.46) * 1.8, dc * (0.22 + 0.9 * max(sd, 0.0)), smoothstep(-0.12, 0.18, sd));
    if (u_atlas > 0.5) {
      // The far Earth in the Atlas colours: pale land, blue sea.
      vec3 s0 = u_has_day > 0.5 ? texture(u_day, uv).rgb : vec3(0.03, 0.09, 0.13);
      float wet = step(max(s0.r, s0.g) * 1.08, s0.b) * (1.0 - smoothstep(0.18, 0.35, dot(s0, vec3(0.333))));
      col = mix(vec3(0.933, 0.925, 0.894), vec3(0.47, 0.64, 0.78), wet);
    }
    float km = t * 6371.0;
    col = mix(col, hor, 1.0 - exp(-km / 260.0));
    o = vec4(grade(col, gl_FragCoord.xy), 1.0);
    return;
  }
  vec3 col = mix(hor, zen, smoothstep(-0.02, 0.45, el));
  col += vec3(1.0, 0.9, 0.7) * (pow(max(dot(d, u_sun), 0.0), 900.0) * 3.0 + pow(max(dot(d, u_sun), 0.0), 12.0) * 0.12 * day) * (1.0 - u_atlas);
  float s = hash(floor(gl_FragCoord.xy / 2.0));
  col += vec3(0.85, 0.92, 1.0) * step(0.9975, s) * (1.0 - day) * smoothstep(0.05, 0.3, el) * 0.6;
  o = vec4(grade(col, gl_FragCoord.xy), 1.0);
}
"#;

const TILE_VERT: &str = r#"#version 300 es
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec2 a_uv;
layout(location = 2) in vec3 a_n;
uniform mat4 u_mvp;
uniform mat4 u_mv;
uniform mat4 u_model;
out vec2 v_uv;
out vec3 v_n;
out float v_dist;
void main() {
  v_uv = a_uv;
  v_n = mat3(u_model) * a_n;
  v_dist = length((u_mv * vec4(a_pos, 1.0)).xyz);
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const TILE_FRAG: &str = r#"
in vec2 v_uv;
in vec3 v_n;
in float v_dist;
uniform sampler2D u_tex;
uniform vec3 u_sunl;
uniform float u_day;
uniform vec3 u_fog;
uniform float u_fogd;
out vec4 o;
void main() {
  vec3 t = texture(u_tex, v_uv).rgb;
  vec3 n = normalize(v_n);
  float lit = 0.38 + 0.72 * max(dot(n, u_sunl), 0.0);
  vec3 col = t * mix(0.3, lit, u_day);
  // At night, bright streets glow warm.
  col += (1.0 - u_day) * max(dot(t, vec3(0.333)) - 0.42, 0.0) * vec3(1.0, 0.68, 0.32) * 2.2;
  col = mix(col, u_fog, 1.0 - exp(-v_dist / u_fogd));
  o = vec4(grade(col, gl_FragCoord.xy), 1.0);
}
"#;

const BLD_VERT: &str = r#"#version 300 es
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_n;
layout(location = 2) in vec2 a_w;
uniform mat4 u_mvp;
uniform mat4 u_mv;
uniform mat4 u_model;
out vec3 v_n;
out vec2 v_w;
out float v_dist;
void main() {
  v_n = mat3(u_model) * a_n;
  v_w = a_w;
  v_dist = length((u_mv * vec4(a_pos, 1.0)).xyz);
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const BLD_FRAG: &str = r#"
in vec3 v_n;
in vec2 v_w;
in float v_dist;
uniform vec3 u_sunl;
uniform float u_day;
uniform vec3 u_fog;
uniform float u_fogd;
out vec4 o;
void main() {
  vec3 n = normalize(v_n);
  vec3 base = vec3(0.74, 0.77, 0.8);
  bool roof = v_w.y < 0.0;
  if (roof) base = vec3(0.6, 0.63, 0.66);
  if (roof && v_w.x > 0.5) {
    // Open city model roofs: pitch and one of three colours (city.rs roof_code).
    float r = v_w.x - 1.0;
    float k = floor(r * 0.5);
    float pitch = r - 2.0 * k;
    vec3 tiles = k < 0.5 ? vec3(0.62, 0.36, 0.29) : (k < 1.5 ? vec3(0.36, 0.39, 0.43) : vec3(0.52, 0.45, 0.4));
    vec3 flat_ = vec3(0.55, 0.57, 0.58) + 0.04 * (k - 1.0);
    base = mix(flat_, tiles, smoothstep(0.04, 0.12, pitch));
  }
  // Atlas: white and pale grey blocks, a plain massing model.
  if (u_atlas > 0.5) base = roof ? vec3(0.985, 0.985, 0.98) : vec3(0.93, 0.93, 0.925);
  float lit = 0.42 + 0.62 * max(dot(n, u_sunl), 0.0) + 0.08 * n.z;
  vec3 col = base * mix(0.12, lit, u_day);
  // Walls darken where they meet the ground, so buildings sit on it.
  if (!roof) col *= 0.74 + 0.26 * smoothstep(0.0, 5.0, v_w.y);
  if (!roof && u_atlas < 0.5) {
    // Floors about 3.2 m apart; some windows lit after dark.
    vec2 cell = floor(vec2(v_w.x / 2.8, v_w.y / 3.2));
    vec2 f = fract(vec2(v_w.x / 2.8, v_w.y / 3.2));
    float win = step(0.2, f.x) * step(f.x, 0.8) * step(0.3, f.y) * step(f.y, 0.78);
    col *= 1.0 - win * 0.18 * u_day;
    float on = step(0.6, hash(cell + floor(v_w.x / 40.0)));
    col += (1.0 - u_day) * win * on * vec3(1.0, 0.74, 0.4) * 0.85;
  }
  col = mix(col, u_fog, 1.0 - exp(-v_dist / u_fogd));
  o = vec4(grade(col, gl_FragCoord.xy), 1.0);
}
"#;

const MDL_VERT: &str = r#"#version 300 es
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_n;
layout(location = 2) in vec3 a_c;
uniform mat4 u_mvp;
uniform mat4 u_mv;
uniform mat4 u_model;
out vec3 v_n;
out vec3 v_c;
out vec3 v_vp;
out float v_dist;
void main() {
  // Normals and position in eye space, for shine and the rim light.
  v_n = mat3(u_mv) * a_n;
  v_c = a_c;
  v_vp = (u_mv * vec4(a_pos, 1.0)).xyz;
  v_dist = length(v_vp);
  gl_Position = u_mvp * vec4(a_pos, 1.0);
}
"#;

const MDL_FRAG: &str = r#"
in vec3 v_n;
in vec3 v_c;
in vec3 v_vp;
in float v_dist;
uniform vec3 u_sunv;
uniform vec3 u_upv;
uniform float u_day;
uniform vec3 u_fog;
uniform float u_fogd;
uniform vec3 u_glow;
uniform float u_fx;
out vec4 o;
void main() {
  vec3 n = normalize(v_n);
  vec3 vd = normalize(-v_vp);
  // The models are two-sided: light the face that looks at us.
  if (dot(n, vd) < 0.0) n = -n;
  float ndl = max(dot(n, u_sunv), 0.0);
  // Sky light from above, a little bounce from the ground below.
  float hemi = 0.5 + 0.5 * dot(n, u_upv);
  vec3 amb = mix(vec3(0.17, 0.16, 0.15), vec3(0.42, 0.5, 0.62), hemi);
  vec3 dayc = v_c * (amb * 0.8 + vec3(1.0, 0.96, 0.88) * ndl * 0.9);
  vec3 hv = normalize(u_sunv + vd);
  dayc += vec3(1.0, 0.96, 0.9) * pow(max(dot(n, hv), 0.0), 40.0) * 0.35 * u_fx * step(0.001, ndl);
  vec3 nightc = v_c * mix(0.05, 0.15, hemi);
  vec3 col = mix(nightc, dayc, u_day);
  float rim = pow(1.0 - max(dot(n, vd), 0.0), 3.0);
  // The picked vehicle glows at its edges; others get a faint sky rim.
  col += u_glow * (0.22 + rim * 1.4);
  col += vec3(0.35, 0.5, 0.7) * rim * 0.1 * u_fx * u_day;
  col = mix(col, u_fog, 1.0 - exp(-v_dist / u_fogd));
  o = vec4(grade(col, gl_FragCoord.xy), 1.0);
}
"#;

/// Navigation lights on aircraft: points in eye space with a colour and a size.
const LIGHT_VERT: &str = r#"#version 300 es
layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec4 a_col;
uniform mat4 u_proj;
out vec3 v_col;
void main() {
  v_col = a_col.rgb;
  gl_Position = u_proj * vec4(a_pos, 1.0);
  gl_PointSize = a_col.a;
}
"#;

const LIGHT_FRAG: &str = r#"
in vec3 v_col;
out vec4 o;
void main() {
  vec2 d = gl_PointCoord * 2.0 - 1.0;
  float r2 = dot(d, d);
  if (r2 > 1.0) discard;
  // A hot core and a soft glow around it.
  float k = exp(-r2 * 16.0) + exp(-r2 * 3.0) * 0.3;
  o = vec4(grade(v_col * k, gl_FragCoord.xy), 1.0);
}
"#;

/// A vehicle to draw as a 3D model in the close-up view.
pub struct Obj {
    pub model: &'static str,
    pub lat: f64,
    pub lon: f64,
    /// Metres above sea level.
    pub alt: f64,
    /// Degrees clockwise from north.
    pub hdg: f64,
    /// Length to draw it at, in metres (life size); 0 keeps the built size.
    pub len: f64,
    pub selected: bool,
}

struct Prog {
    p: WebGlProgram,
    u: HashMap<&'static str, WebGlUniformLocation>,
}

impl Prog {
    fn new(gl: &GL, vs: &str, fs: &str, names: &[&'static str]) -> Result<Prog, String> {
        let p = crate::gl::link(gl, vs, fs)?;
        let mut u = HashMap::new();
        for n in names {
            if let Some(l) = gl.get_uniform_location(&p, n) {
                u.insert(*n, l);
            }
        }
        Ok(Prog { p, u })
    }
    fn at(&self, n: &str) -> Option<&WebGlUniformLocation> {
        self.u.get(n)
    }
}

struct Mesh {
    vao: WebGlVertexArrayObject,
    bufs: Vec<WebGlBuffer>,
    count: i32,
    indexed: bool,
}

struct Tile {
    frame: Frame,
    ground: Mesh,
    tex: WebGlTexture,
    bld: Option<Mesh>,
    /// Map buildings kept on the CPU where an open city model may replace some
    /// (in Japan, North Rhine-Westphalia and the Netherlands), with where each one is.
    bld_cpu: Vec<f32>,
    spans: Vec<mesh::Span>,
    /// Ground heights on a GRID x GRID net (north row first), for setting vehicles on the ground.
    hs: Vec<f32>,
    /// Painted over a USGS aerial photo (credited on screen while drawn).
    aerial: bool,
    used: u64,
}

/// One 1 km square of real building shapes from an open city model.
struct Square {
    frame: Frame,
    mesh: Option<Mesh>,
    /// Coverage and credit (the shapes themselves are on the GPU).
    info: city::Square,
    used: u64,
}

/// A square made ready off the drawing path: None when no open model covers it.
type SquareLoaded = (String, Option<(city::Square, Vec<f32>)>);

/// A tile made ready off the drawing path, waiting to go to the GPU.
pub struct Loaded {
    key: Key,
    frame: Frame,
    gv: Vec<f32>,
    gi: Vec<u32>,
    picture: HtmlCanvasElement,
    bld: Vec<f32>,
    spans: Vec<mesh::Span>,
    hs: Vec<f32>,
    aerial: bool,
}

pub struct Ground {
    gl: GL,
    sky: Prog,
    tile: Prog,
    bld: Prog,
    mdl: Prog,
    light: Prog,
    light_vao: WebGlVertexArrayObject,
    light_buf: WebGlBuffer,
    /// Largest anisotropic filtering the GPU offers (1 when it has none).
    aniso: f32,
    /// Model name, mesh, built length, clearance below the origin, and its bounds.
    models: HashMap<&'static str, (Mesh, f32, f32, [f32; 3], [f32; 3])>,
    model_inbox: Rc<RefCell<Vec<(&'static str, crate::models::Model)>>>,
    /// Models asked for: when they may be asked for again (never, once on the way).
    model_wanted: HashMap<&'static str, f64>,
    model_failed: Rc<RefCell<Vec<&'static str>>>,
    empty: WebGlVertexArrayObject,
    tiles: HashMap<Key, Tile>,
    inbox: Rc<RefCell<Vec<Loaded>>>,
    loading: Rc<RefCell<HashSet<Key>>>,
    failed: Rc<RefCell<HashSet<Key>>>,
    squares: HashMap<String, Square>,
    sq_inbox: Rc<RefCell<Vec<SquareLoaded>>>,
    sq_loading: Rc<RefCell<HashSet<String>>>,
    /// Squares with no model, or that failed: when to ask again (ms).
    sq_skip: Rc<RefCell<HashMap<String, f64>>>,
    /// Squares whose source is a big download, waiting for the person's press.
    sq_ask: Rc<RefCell<HashSet<String>>>,
    /// What the button for them shows.
    big: Rc<Cell<Big>>,
    /// Whether one of them is near the view now.
    ask_here: bool,
    tick: u64,
    last_log: f64,
    /// Tiles drawn and tiles wanted in the last frame (shown in the HUD).
    pub shown: (usize, usize),
}

const COMMON: &[&str] = &["u_mode", "u_time", "u_atlas"];
/// EXT_texture_filter_anisotropic's two names.
const MAX_ANISOTROPY: u32 = 0x84FF;
const TEXTURE_MAX_ANISOTROPY: u32 = 0x84FE;
const MAX_LOADING: usize = 8;
const KEEP_TILES: usize = 160;
const KEEP_SQUARES: usize = 12;
/// Ground height (metres) the camera must be under before real building shapes load.
const SQUARES_BELOW: f64 = 2600.0;

fn names(extra: &[&'static str]) -> Vec<&'static str> {
    let mut v = COMMON.to_vec();
    v.extend_from_slice(extra);
    v
}

fn frag(body: &str) -> String {
    format!("#version 300 es\nprecision highp float;\n{GRADE}\n{body}")
}

impl Ground {
    pub fn new(gl: GL) -> Result<Ground, String> {
        let sky = Prog::new(
            &gl,
            SKY_VERT,
            &frag(SKY_FRAG),
            &names(&["u_eye", "u_right", "u_up", "u_fwd", "u_tan", "u_sun", "u_day", "u_night", "u_has_day", "u_lights"]),
        )?;
        let tile = Prog::new(
            &gl,
            TILE_VERT,
            &frag(TILE_FRAG),
            &names(&["u_mvp", "u_mv", "u_model", "u_tex", "u_sunl", "u_day", "u_fog", "u_fogd"]),
        )?;
        let bld = Prog::new(&gl, BLD_VERT, &frag(BLD_FRAG), &names(&["u_mvp", "u_mv", "u_model", "u_sunl", "u_day", "u_fog", "u_fogd"]))?;
        let mdl = Prog::new(
            &gl,
            MDL_VERT,
            &frag(MDL_FRAG),
            &names(&["u_mvp", "u_mv", "u_model", "u_sunv", "u_upv", "u_day", "u_fog", "u_fogd", "u_glow", "u_fx"]),
        )?;
        let light = Prog::new(&gl, LIGHT_VERT, &frag(LIGHT_FRAG), &names(&["u_proj"]))?;
        let light_vao = gl.create_vertex_array().ok_or("no vertex array")?;
        let light_buf = gl.create_buffer().ok_or("no buffer")?;
        gl.bind_vertex_array(Some(&light_vao));
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&light_buf));
        gl.enable_vertex_attrib_array(0);
        gl.vertex_attrib_pointer_with_i32(0, 3, GL::FLOAT, false, 28, 0);
        gl.enable_vertex_attrib_array(1);
        gl.vertex_attrib_pointer_with_i32(1, 4, GL::FLOAT, false, 28, 12);
        let empty = gl.create_vertex_array().ok_or("no vertex array")?;
        gl.bind_vertex_array(Some(&empty));
        // Sharper ground when the camera leans over, where the GPU offers it.
        let aniso = gl
            .get_extension("EXT_texture_filter_anisotropic")
            .ok()
            .flatten()
            .and_then(|_| gl.get_parameter(MAX_ANISOTROPY).ok())
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0)
            .max(1.0) as f32;
        Ok(Ground {
            gl,
            sky,
            tile,
            bld,
            mdl,
            light,
            light_vao,
            light_buf,
            aniso,
            models: HashMap::new(),
            model_inbox: Rc::new(RefCell::new(Vec::new())),
            model_wanted: HashMap::new(),
            model_failed: Rc::new(RefCell::new(Vec::new())),
            empty,
            tiles: HashMap::new(),
            inbox: Rc::new(RefCell::new(Vec::new())),
            loading: Rc::new(RefCell::new(HashSet::new())),
            failed: Rc::new(RefCell::new(HashSet::new())),
            squares: HashMap::new(),
            sq_inbox: Rc::new(RefCell::new(Vec::new())),
            sq_loading: Rc::new(RefCell::new(HashSet::new())),
            sq_skip: Rc::new(RefCell::new(HashMap::new())),
            sq_ask: Rc::new(RefCell::new(HashSet::new())),
            big: Rc::new(Cell::new(Big::Idle)),
            ask_here: false,
            tick: 0,
            last_log: 0.0,
            shown: (0, 0),
        })
    }

    /// For the on-screen loading line: tiles drawn, wanted, loading and failed.
    pub fn progress(&self) -> (usize, usize, usize, usize) {
        (self.shown.0, self.shown.1, self.loading.borrow().len(), self.failed.borrow().len())
    }

    fn mesh(&self, data: &[f32], idx: Option<&[u32]>, layout: &[(u32, i32)], stride: usize) -> Option<Mesh> {
        let gl = &self.gl;
        let vao = gl.create_vertex_array()?;
        gl.bind_vertex_array(Some(&vao));
        let vb = gl.create_buffer()?;
        gl.bind_buffer(GL::ARRAY_BUFFER, Some(&vb));
        // SAFETY: the view is used at once, before anything can grow wasm memory.
        unsafe {
            let arr = js_sys::Float32Array::view(data);
            gl.buffer_data_with_array_buffer_view(GL::ARRAY_BUFFER, &arr, GL::STATIC_DRAW);
        }
        let mut off = 0;
        for &(loc, n) in layout {
            gl.enable_vertex_attrib_array(loc);
            gl.vertex_attrib_pointer_with_i32(loc, n, GL::FLOAT, false, (stride * 4) as i32, off * 4);
            off += n;
        }
        let mut bufs = vec![vb];
        let (count, indexed) = match idx {
            Some(ix) => {
                let ib = gl.create_buffer()?;
                gl.bind_buffer(GL::ELEMENT_ARRAY_BUFFER, Some(&ib));
                // SAFETY: as above.
                unsafe {
                    let arr = js_sys::Uint32Array::view(ix);
                    gl.buffer_data_with_array_buffer_view(GL::ELEMENT_ARRAY_BUFFER, &arr, GL::STATIC_DRAW);
                }
                bufs.push(ib);
                (ix.len() as i32, true)
            }
            None => ((data.len() / stride) as i32, false),
        };
        gl.bind_vertex_array(Some(&self.empty));
        Some(Mesh { vao, bufs, count, indexed })
    }

    fn drop_mesh(&self, m: &Mesh) {
        for b in &m.bufs {
            self.gl.delete_buffer(Some(b));
        }
        self.gl.delete_vertex_array(Some(&m.vao));
    }

    fn upload(&mut self, l: Loaded) {
        let gl = &self.gl;
        let Some(tex) = gl.create_texture() else { return };
        gl.bind_texture(GL::TEXTURE_2D, Some(&tex));
        if gl
            .tex_image_2d_with_u32_and_u32_and_html_canvas_element(
                GL::TEXTURE_2D,
                0,
                GL::RGBA as i32,
                GL::RGBA,
                GL::UNSIGNED_BYTE,
                &l.picture,
            )
            .is_err()
        {
            gl.delete_texture(Some(&tex));
            return;
        }
        gl.generate_mipmap(GL::TEXTURE_2D);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MAG_FILTER, GL::LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_S, GL::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
        if self.aniso > 1.0 {
            let a = if crate::gl::fx_low() { 2.0 } else { 8.0 };
            gl.tex_parameterf(GL::TEXTURE_2D, TEXTURE_MAX_ANISOTROPY, self.aniso.min(a));
        }
        let Some(ground) = self.mesh(&l.gv, Some(&l.gi), &[(0, 3), (1, 2), (2, 3)], mesh::GROUND_STRIDE) else {
            gl.delete_texture(Some(&tex));
            return;
        };
        // Map buildings that a loaded city model already replaces never go up.
        let (bv, spans) = if self.squares.is_empty() {
            (l.bld, l.spans)
        } else {
            let sq = &self.squares;
            mesh::without(&l.bld, &l.spans, |s| sq.values().any(|q| q.info.covers(s.lat, s.lon)))
        };
        let bld = if bv.is_empty() { None } else { self.mesh(&bv, None, &[(0, 3), (1, 3), (2, 2)], mesh::BUILDING_STRIDE) };
        // Only where open city models exist is a CPU copy worth keeping.
        let open_model = spans.first().is_some_and(|s| city::mesh_code(s.lat, s.lon).is_some());
        let (bld_cpu, spans) = if open_model { (bv, spans) } else { (Vec::new(), Vec::new()) };
        if let Some(old) = self.tiles.remove(&l.key) {
            self.free(old);
        }
        self.tiles.insert(l.key, Tile { frame: l.frame, ground, tex, bld, bld_cpu, spans, hs: l.hs, aerial: l.aerial, used: self.tick });
    }

    /// A city model square arrived: put it on the GPU and take out the map
    /// buildings it replaces.
    fn upload_square(&mut self, code: String, sq: city::Square, v: Vec<f32>) {
        let mesh = if v.is_empty() { None } else { self.mesh(&v, None, &[(0, 3), (1, 3), (2, 2)], mesh::BUILDING_STRIDE) };
        let frame = sq.frame();
        if let Some(old) = self.squares.insert(code, Square { frame, mesh, info: sq, used: self.tick }) {
            if let Some(m) = &old.mesh {
                self.drop_mesh(m);
            }
        }
        let keys: Vec<Key> = self.tiles.iter().filter(|(_, t)| !t.spans.is_empty()).map(|(k, _)| *k).collect();
        for k in keys {
            let Some(t) = self.tiles.get(&k) else { continue };
            let sq = &self.squares;
            let (v, spans) = mesh::without(&t.bld_cpu, &t.spans, |s| sq.values().any(|q| q.info.covers(s.lat, s.lon)));
            if spans.len() == t.spans.len() {
                continue;
            }
            let m = if v.is_empty() { None } else { self.mesh(&v, None, &[(0, 3), (1, 3), (2, 2)], mesh::BUILDING_STRIDE) };
            let old = self.tiles.get_mut(&k).and_then(|t| {
                t.bld_cpu = v;
                t.spans = spans;
                std::mem::replace(&mut t.bld, m)
            });
            if let Some(o) = old {
                self.drop_mesh(&o);
            }
        }
    }

    /// The credit line for the city models on screen, if any are.
    /// Every on-screen credit for the close-up beyond the fixed line: USGS
    /// aerial photos while any are drawn, then the open city models.
    pub fn map_credit(&self) -> Option<String> {
        let aerial = self.tiles.values().any(|t| t.aerial && t.used + 2 >= self.tick);
        let photo = aerial.then(|| "AERIAL PHOTOS: USDA, USGS THE NATIONAL MAP".to_string());
        let sat = crate::sentinel::credit(&|hit| self.tiles.iter().any(|(k, t)| t.used + 2 >= self.tick && hit(k.0, k.1, k.2)));
        let all: Vec<String> = [photo, sat, self.city_credit()].into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join(" · "))
    }

    pub fn city_credit(&self) -> Option<String> {
        let mut srcs: Vec<&str> = Vec::new();
        for q in self.squares.values().filter(|q| q.mesh.is_some() && q.used + 2 >= self.tick) {
            for s in q.info.source.split('+') {
                if !srcs.contains(&s) {
                    srcs.push(s);
                }
            }
        }
        if srcs.is_empty() {
            return None;
        }
        srcs.sort_unstable();
        // France's squares each carry their own last-update day: name IGN once, with the newest.
        if let Some(fr) = srcs.iter().rev().find(|s| s.starts_with("FR")).copied() {
            srcs.retain(|s| !s.starts_with("FR") || *s == fr);
        }
        // Latin first: the Japanese credit only draws where a Japanese font is installed.
        let names: Vec<String> = srcs.iter().map(|s| source_credit(s)).collect();
        Some(format!("3D BUILDINGS: {}, CONVERTED BY THIS APP", names.join(" / ")))
    }

    /// Starts loading the real building squares around the target, when low enough.
    fn want_squares(&mut self, cam: &Cam3) {
        self.ask_here = false;
        let h = (cam.eye[2] - cam.alt.min(cam.eye[2])).max(cam.dist * 0.3);
        if h > SQUARES_BELOW || city::mesh_code(cam.lat, cam.lon).is_none() {
            self.big_done();
            return;
        }
        let now = js_sys::Date::now();
        let radius = (h * 1.2).clamp(700.0, 1600.0);
        let near = city::squares_near(cam.lat, cam.lon, radius);
        self.ask_here = near.iter().any(|c| self.sq_ask.borrow().contains(c));
        for code in near {
            if let Some(q) = self.squares.get_mut(&code) {
                q.used = self.tick;
                continue;
            }
            if !city::may_load(&self.sq_loading.borrow(), &code) {
                continue;
            }
            if self.sq_loading.borrow().contains(&code) || self.sq_skip.borrow().get(&code).is_some_and(|&t| t > now) {
                continue;
            }
            self.sq_loading.borrow_mut().insert(code.clone());
            let (inbox, loading, skip) = (self.sq_inbox.clone(), self.sq_loading.clone(), self.sq_skip.clone());
            let (asks, big) = (self.sq_ask.clone(), self.big.clone());
            wasm_bindgen_futures::spawn_local(async move {
                match load_square(&code).await {
                    Ok(Some(done)) => inbox.borrow_mut().push((code, Some(done))),
                    Ok(None) => {
                        // No open model here; ask again tomorrow.
                        skip.borrow_mut().insert(code.clone(), js_sys::Date::now() + 86_400_000.0);
                        loading.borrow_mut().remove(&code);
                    }
                    Err(e) if e == ASK => {
                        // Not again until the button is pressed.
                        skip.borrow_mut().insert(code.clone(), f64::INFINITY);
                        loading.borrow_mut().remove(&code);
                        asks.borrow_mut().insert(code);
                    }
                    Err(e) => {
                        web_sys::console::warn_1(&format!("3D city model {code}: {e}").into());
                        // After a press, ask again at once: the server then says it wants another press.
                        let pressed = big.get() == Big::Loading && city::big_download(&code);
                        if pressed {
                            big.set(Big::Failed);
                        }
                        let wait = if pressed { 1_000.0 } else { 120_000.0 };
                        skip.borrow_mut().insert(code.clone(), js_sys::Date::now() + wait);
                        loading.borrow_mut().remove(&code);
                    }
                }
            });
        }
        self.big_done();
    }

    /// A press is over once none of its squares loads any more.
    fn big_done(&self) {
        if self.big.get() == Big::Loading && !self.big_loading() {
            self.big.set(Big::Idle);
        }
    }

    /// The button for real buildings that are a big download: its words, and whether it can be
    /// pressed. None when no square here waits for one.
    pub fn big_button(&self) -> Option<(&'static str, bool)> {
        big_words(self.big.get(), self.ask_here, self.big_loading())
    }

    /// Whether a square that needs a big download is loading.
    fn big_loading(&self) -> bool {
        self.sq_loading.borrow().iter().any(|c| city::big_download(c))
    }

    /// The button was pressed and the server knows: ask for the waiting squares again.
    pub fn big_go(&mut self) {
        let mut skip = self.sq_skip.borrow_mut();
        for code in self.sq_ask.borrow_mut().drain() {
            skip.remove(&code);
        }
        self.big.set(Big::Loading);
        self.ask_here = false;
    }

    /// The press didn't reach the server.
    pub fn big_failed(&self) {
        self.big.set(Big::Failed);
    }

    /// Ground height (metres) at a spot from the finest loaded tile there, if any.
    pub fn ground_height(&self, lat: f64, lon: f64) -> Option<f64> {
        for z in (1..=14u32).rev() {
            let (fx, fy) = city::tile_frac(lat, lon, z);
            let n = 1u64 << z;
            let (x, y) = (fx.floor().clamp(0.0, (n - 1) as f64), fy.floor().clamp(0.0, (n - 1) as f64));
            if let Some(t) = self.tiles.get(&(z, x as u32, y as u32)) {
                if t.hs.len() == mesh::GRID * mesh::GRID {
                    return Some(grid_height(&t.hs, fx - x, fy - y));
                }
            }
        }
        None
    }

    /// Vehicles as 3D models, life size but never smaller than a few pixels,
    /// so a plane far below still reads as a plane. Buses, trains and ships
    /// sit on the ground (or the sea) under them; planes carry navigation lights.
    #[allow(clippy::too_many_arguments)]
    fn draw_models(&mut self, cam: &Cam3, objs: &[Obj], sunl: [f32; 3], dayk: f32, fog: [f32; 3], fogd: f32, mode: i32, time_s: f64) {
        let arrived: Vec<(&'static str, crate::models::Model)> = self.model_inbox.borrow_mut().drain(..).collect();
        for (name, m) in arrived {
            if let Some(mesh) = self.mesh(&m.data, Some(&m.idx), &[(0, 3), (1, 3), (2, 3)], crate::models::STRIDE) {
                self.models.insert(name, (mesh, m.length(), -m.lo[1], m.lo, m.hi));
            }
        }
        // A model that failed to load is asked for again after a while.
        let now_ms = js_sys::Date::now();
        for name in self.model_failed.borrow_mut().drain(..) {
            self.model_wanted.insert(name, now_ms + 15_000.0);
        }
        if objs.is_empty() {
            return;
        }
        let low = crate::gl::fx_low();
        let calm = crate::gl::calm_motion();
        let atlas_k: f32 = if crate::theme::atlas() { 1.0 } else { 0.0 };
        // Sun and up in eye space (the view's rows are the camera's axes).
        let v = &cam.view;
        let eye_dir = |d: [f64; 3]| -> [f32; 3] {
            let r = |i: usize| (v[i] * d[0] + v[4 + i] * d[1] + v[8 + i] * d[2]) as f32;
            [r(0), r(1), r(2)]
        };
        let sunv = eye_dir([sunl[0] as f64, sunl[1] as f64, sunl[2] as f64]);
        let upv = eye_dir([0.0, 0.0, 1.0]);
        let gl = &self.gl;
        gl.clear(GL::DEPTH_BUFFER_BIT);
        let p = &self.mdl;
        gl.use_program(Some(&p.p));
        gl.uniform3f(p.at("u_sunv"), sunv[0], sunv[1], sunv[2]);
        gl.uniform3f(p.at("u_upv"), upv[0], upv[1], upv[2]);
        gl.uniform1f(p.at("u_day"), dayk);
        gl.uniform3f(p.at("u_fog"), fog[0], fog[1], fog[2]);
        gl.uniform1f(p.at("u_fogd"), fogd);
        gl.uniform1f(p.at("u_fx"), if low { 0.0 } else { 1.0 });
        gl.uniform1i(p.at("u_mode"), mode);
        gl.uniform1f(p.at("u_atlas"), atlas_k);
        gl.uniform1f(p.at("u_time"), time_s as f32);
        let eye = cam.eye_world();
        let px = cam.m_per_px().max(0.01);
        // Navigation lights to draw after the models: eye-space x, y, z, then r, g, b, size.
        let mut lights: Vec<f32> = Vec::new();
        for o in objs {
            if !self.models.contains_key(o.model) && !self.model_wanted.contains_key(o.model) {
                if let Some(m) = crate::models::builtin(o.model) {
                    self.model_wanted.insert(o.model, f64::INFINITY);
                    self.model_inbox.borrow_mut().push((o.model, m));
                    continue;
                }
            }
            let Some((mesh, built, clear, lo, hi)) = self.models.get(o.model) else {
                if now_ms >= self.model_wanted.get(o.model).copied().unwrap_or(0.0) {
                    self.model_wanted.insert(o.model, f64::INFINITY);
                    let (inbox, failed, name) = (self.model_inbox.clone(), self.model_failed.clone(), o.model);
                    wasm_bindgen_futures::spawn_local(async move {
                        match net::get_bytes(&format!("/models/{name}.gmesh")).await.map(|b| crate::models::parse(&b)) {
                            Ok(Some(m)) => inbox.borrow_mut().push((name, m)),
                            Ok(None) => {
                                web_sys::console::warn_1(&format!("model {name}: unreadable file").into());
                                failed.borrow_mut().push(name);
                            }
                            Err(e) => {
                                web_sys::console::warn_1(&format!("model {name}: {e}").into());
                                failed.borrow_mut().push(name);
                            }
                        }
                    });
                }
                continue;
            };
            let built = (*built as f64).max(0.1);
            let want = if o.len > 0.0 { o.len } else { built };
            // Pixels per metre where the vehicle is, roughly: m_per_px grows with distance.
            let near = (cam.eye_height() - cam.ground).max(50.0);
            let scale_at = |alt: f64| {
                let pos = crate::cam3::ecef(o.lat, o.lon, alt);
                let d = crate::cam3::sub(pos, eye);
                let m_px = px * (globe_core::geo::dot(d, d).sqrt() / near).max(1.0);
                let min_px = if o.selected { 46.0 } else { 26.0 };
                (want.max(m_px * min_px) / built, m_px)
            };
            let (mut s, mut m_px) = scale_at(o.alt);
            // Ships float at sea level (or on the river or lake under them); trains and
            // buses stand on the ground, wheels down. Planes keep their reported altitude.
            let alt = if o.alt < 0.5 {
                self.ground_height(o.lat, o.lon).map_or(o.alt, |g| if g > 2.0 { g } else { 0.0 })
            } else if o.alt < 5.0 {
                self.ground_height(o.lat, o.lon).map_or(o.alt, |g| g + *clear as f64 * s)
            } else {
                o.alt
            };
            if (alt - o.alt).abs() > 1.0 {
                (s, m_px) = scale_at(alt);
            }
            let pos = crate::cam3::ecef(o.lat, o.lon, alt);
            let (e, n, u) = crate::cam3::basis(o.lat, o.lon);
            let frame = Frame { o: pos, e, n, u };
            // Model axes (glTF: y up, nose toward -x) into east-north-up.
            let h = o.hdg * globe_core::geo::RAD;
            let fwd = [h.sin(), h.cos(), 0.0];
            let side = [-fwd[1], fwd[0], 0.0]; // -(fwd x up)
            let rot: M4 = [-fwd[0] * s, -fwd[1] * s, 0.0, 0.0, 0.0, 0.0, s, 0.0, side[0] * s, side[1] * s, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
            let model = m4_mul(&frame.to(&cam.frame), &rot);
            let mv = m4_mul(&cam.view, &model);
            let mvp = m4_mul(&cam.proj, &mv);
            gl.uniform_matrix4fv_with_f32_array(p.at("u_mvp"), false, &to_f32(&mvp));
            gl.uniform_matrix4fv_with_f32_array(p.at("u_mv"), false, &to_f32(&mv));
            gl.uniform_matrix4fv_with_f32_array(p.at("u_model"), false, &to_f32(&model));
            let g = if o.selected { [0.2f32, 0.86, 1.0] } else { [0.0, 0.0, 0.0] };
            gl.uniform3f(p.at("u_glow"), g[0], g[1], g[2]);
            gl.bind_vertex_array(Some(&mesh.vao));
            gl.draw_elements_with_i32(GL::TRIANGLES, mesh.count, GL::UNSIGNED_INT, 0);
            // Aircraft in the air (not satellites far above) carry lights.
            if !low && o.alt > 30.0 && o.alt < 25_000.0 {
                let len_px = built * s / m_px.max(1e-6);
                let size = (len_px * 0.1).clamp(4.0, 12.0) as f32;
                let phase = (o.lat * 91.7 + o.lon * 37.3).fract().abs() as f32;
                let night = 1.0 - dayk * 0.7;
                let t = time_s as f32;
                for (p_m, col, sz) in nav_lights(*lo, *hi, t + phase * 3.0, calm) {
                    let q = crate::cam3::m4_apply(&mv, [p_m[0] as f64, p_m[1] as f64, p_m[2] as f64]);
                    let k = night * col[3];
                    lights.extend_from_slice(&[q[0] as f32, q[1] as f32, q[2] as f32, col[0] * k, col[1] * k, col[2] * k, size * sz]);
                }
            }
        }
        if !lights.is_empty() {
            let gl = &self.gl;
            let lp = &self.light;
            gl.use_program(Some(&lp.p));
            gl.uniform_matrix4fv_with_f32_array(lp.at("u_proj"), false, &to_f32(&cam.proj));
            gl.uniform1i(lp.at("u_mode"), mode);
            gl.uniform1f(lp.at("u_atlas"), atlas_k);
            gl.uniform1f(lp.at("u_time"), time_s as f32);
            gl.bind_vertex_array(Some(&self.light_vao));
            gl.bind_buffer(GL::ARRAY_BUFFER, Some(&self.light_buf));
            // SAFETY: the view is used at once, before anything can grow wasm memory.
            unsafe {
                let arr = js_sys::Float32Array::view(&lights);
                gl.buffer_data_with_array_buffer_view(GL::ARRAY_BUFFER, &arr, GL::DYNAMIC_DRAW);
            }
            gl.disable(GL::DEPTH_TEST);
            gl.enable(GL::BLEND);
            gl.blend_func(GL::ONE, GL::ONE);
            gl.draw_arrays(GL::POINTS, 0, (lights.len() / 7) as i32);
            gl.disable(GL::BLEND);
            gl.enable(GL::DEPTH_TEST);
            gl.bind_vertex_array(Some(&self.empty));
        }
    }

    /// Open city model squares on screen now, and the buildings they hold (side panel).
    pub fn squares_shown(&self) -> (usize, usize) {
        let on: Vec<&Square> = self.squares.values().filter(|q| q.mesh.is_some() && q.used + 2 >= self.tick).collect();
        (on.len(), on.iter().map(|q| q.info.count).sum())
    }

    /// Lets go of every 3D tile and building square (their meshes and pictures
    /// on the GPU). The page calls this once the view has been back on the
    /// globe for a while; the vehicle models stay, as they are small.
    pub fn release(&mut self) {
        if self.tiles.is_empty() && self.squares.is_empty() {
            return;
        }
        for (_, t) in std::mem::take(&mut self.tiles) {
            self.free(t);
        }
        for (_, q) in std::mem::take(&mut self.squares) {
            if let Some(m) = &q.mesh {
                self.drop_mesh(m);
            }
        }
        // Finished loads still waiting are dropped; take their keys off the
        // loading lists so they can load again later.
        for l in self.inbox.borrow_mut().drain(..) {
            self.loading.borrow_mut().remove(&l.key);
        }
        for (code, _) in self.sq_inbox.borrow_mut().drain(..) {
            self.sq_loading.borrow_mut().remove(&code);
        }
        self.shown = (0, 0);
    }

    /// Lets go of the tiles `hit` names, so they are painted again.
    pub fn redo(&mut self, hit: &dyn Fn(u32, u32, u32) -> bool) {
        let keys: Vec<Key> = self.tiles.keys().filter(|k| hit(k.0, k.1, k.2)).copied().collect();
        for t in keys.iter().filter_map(|k| self.tiles.remove(k)).collect::<Vec<_>>() {
            self.free(t);
        }
        let loading = &self.loading;
        self.inbox.borrow_mut().retain(|l| {
            let old = hit(l.key.0, l.key.1, l.key.2);
            if old {
                loading.borrow_mut().remove(&l.key);
            }
            !old
        });
    }

    fn free(&self, t: Tile) {
        self.drop_mesh(&t.ground);
        if let Some(b) = &t.bld {
            self.drop_mesh(b);
        }
        self.gl.delete_texture(Some(&t.tex));
    }

    /// Draws the whole close-up scene. Sizes in device pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        cam: &Cam3,
        w: u32,
        h: u32,
        sun: Vec3,
        day: Option<&WebGlTexture>,
        night: Option<&WebGlTexture>,
        mode: i32,
        time_s: f64,
        objs: &[Obj],
    ) {
        self.tick += 1;
        let atlas = crate::theme::atlas();
        let atlas_k: f32 = if atlas { 1.0 } else { 0.0 };
        let arrived: Vec<Loaded> = self.inbox.borrow_mut().drain(..).collect();
        for l in arrived {
            self.loading.borrow_mut().remove(&l.key);
            self.upload(l);
        }
        let arrived: Vec<SquareLoaded> = self.sq_inbox.borrow_mut().drain(..).collect();
        for (code, got) in arrived {
            self.sq_loading.borrow_mut().remove(&code);
            if let Some((sq, v)) = got {
                self.upload_square(code, sq, v);
            }
        }
        self.want_squares(cam);
        let wanted = tiles_for(cam);
        for k in &wanted {
            if !self.tiles.contains_key(k)
                && !self.failed.borrow().contains(k)
                && !self.loading.borrow().contains(k)
                && self.loading.borrow().len() < MAX_LOADING
            {
                self.loading.borrow_mut().insert(*k);
                let (inbox, loading, failed, key) = (self.inbox.clone(), self.loading.clone(), self.failed.clone(), *k);
                wasm_bindgen_futures::spawn_local(async move {
                    match load(key).await {
                        Ok(l) => inbox.borrow_mut().push(l),
                        Err(e) => {
                            web_sys::console::warn_1(&format!("3D tile {key:?}: {e}").into());
                            loading.borrow_mut().remove(&key);
                            failed.borrow_mut().insert(key);
                        }
                    }
                });
            }
        }

        let gl = &self.gl;
        gl.viewport(0, 0, w as i32, h as i32);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear_depth(1.0);
        gl.clear(GL::COLOR_BUFFER_BIT | GL::DEPTH_BUFFER_BIT);
        gl.disable(GL::DEPTH_TEST);
        gl.disable(GL::CULL_FACE);

        // Camera axes as Earth vectors (in Earth radii for the sky).
        let f = &cam.frame;
        let row = |i: usize| [cam.view[i], cam.view[4 + i], cam.view[8 + i]];
        let to_world = |l: [f64; 3]| {
            crate::cam3::add(crate::cam3::add(crate::cam3::scale(f.e, l[0]), crate::cam3::scale(f.n, l[1])), crate::cam3::scale(f.u, l[2]))
        };
        let (r, u, back) = (to_world(row(0)), to_world(row(1)), to_world(row(2)));
        let eye = crate::cam3::scale(cam.eye_world(), 1.0 / crate::cam3::EARTH_M);
        let ty = (cam.fov * globe_core::geo::RAD / 2.0).tan();
        let aspect = cam.w / cam.h.max(1.0);
        let sun_up = globe_core::geo::dot(crate::cam3::norm(eye), sun);
        // Atlas: always day, paper-coloured haze, light from a fixed high south-east.
        // Over a satellite photo too: it was taken by day, and at night it would hardly be seen.
        let lit = atlas || crate::sentinel::over(cam.lat, cam.lon);
        let dayk = if lit { 1.0 } else { smooth(-0.1, 0.14, sun_up) as f32 };
        let fog = if atlas {
            [0.955, 0.95, 0.93]
        } else {
            let k = dayk;
            let night = [0.03, 0.06, 0.11];
            let dayc = [0.62, 0.74, 0.86];
            [night[0] + (dayc[0] - night[0]) * k, night[1] + (dayc[1] - night[1]) * k, night[2] + (dayc[2] - night[2]) * k]
        };
        let eye_h = cam.eye_height().max(10.0);
        let fogd = (60_000.0 + eye_h * 5.0) as f32;
        let sunl = if lit {
            [0.38, -0.42, 0.82]
        } else {
            [globe_core::geo::dot(sun, f.e) as f32, globe_core::geo::dot(sun, f.n) as f32, globe_core::geo::dot(sun, f.u) as f32]
        };

        let s = &self.sky;
        gl.use_program(Some(&s.p));
        gl.bind_vertex_array(Some(&self.empty));
        gl.uniform3f(s.at("u_eye"), eye[0] as f32, eye[1] as f32, eye[2] as f32);
        gl.uniform3f(s.at("u_right"), r[0] as f32, r[1] as f32, r[2] as f32);
        gl.uniform3f(s.at("u_up"), u[0] as f32, u[1] as f32, u[2] as f32);
        gl.uniform3f(s.at("u_fwd"), -back[0] as f32, -back[1] as f32, -back[2] as f32);
        gl.uniform2f(s.at("u_tan"), (ty * aspect) as f32, ty as f32);
        gl.uniform3f(s.at("u_sun"), sun[0] as f32, sun[1] as f32, sun[2] as f32);
        gl.uniform1i(s.at("u_mode"), mode);
        gl.uniform1f(s.at("u_atlas"), atlas_k);
        gl.uniform1f(s.at("u_time"), time_s as f32);
        gl.active_texture(GL::TEXTURE0);
        gl.bind_texture(GL::TEXTURE_2D, day);
        gl.uniform1i(s.at("u_day"), 0);
        gl.active_texture(GL::TEXTURE1);
        gl.bind_texture(GL::TEXTURE_2D, night);
        gl.uniform1i(s.at("u_night"), 1);
        gl.uniform1f(s.at("u_has_day"), if day.is_some() { 1.0 } else { 0.0 });
        // The world night picture is too coarse up close: a city becomes one bright blob.
        gl.uniform1f(s.at("u_lights"), smooth(15_000.0, 120_000.0, eye_h) as f32);
        gl.draw_arrays(GL::TRIANGLES, 0, 3);

        // Tiles, coarse first; each level gets a fresh depth buffer so finer ground wins.
        let mut levels: Vec<u32> = wanted.iter().map(|k| k.0).collect();
        levels.sort_unstable();
        levels.dedup();
        gl.enable(GL::DEPTH_TEST);
        gl.depth_func(GL::LEQUAL);
        let mut drawn = 0;
        for z in levels {
            gl.clear(GL::DEPTH_BUFFER_BIT);
            let keys: Vec<Key> = wanted.iter().filter(|k| k.0 == z && self.tiles.contains_key(k)).copied().collect();
            for pass in 0..2 {
                let p = if pass == 0 { &self.tile } else { &self.bld };
                gl.use_program(Some(&p.p));
                gl.uniform3f(p.at("u_sunl"), sunl[0], sunl[1], sunl[2]);
                gl.uniform1f(p.at("u_day"), dayk);
                gl.uniform3f(p.at("u_fog"), fog[0], fog[1], fog[2]);
                gl.uniform1f(p.at("u_fogd"), fogd);
                gl.uniform1i(p.at("u_mode"), mode);
                gl.uniform1f(p.at("u_atlas"), atlas_k);
                gl.uniform1f(p.at("u_time"), time_s as f32);
                for k in &keys {
                    let Some(t) = self.tiles.get_mut(k) else { continue };
                    t.used = self.tick;
                    let model: M4 = t.frame.to(&cam.frame);
                    let mv = m4_mul(&cam.view, &model);
                    let mvp = m4_mul(&cam.proj, &mv);
                    gl.uniform_matrix4fv_with_f32_array(p.at("u_mvp"), false, &to_f32(&mvp));
                    gl.uniform_matrix4fv_with_f32_array(p.at("u_mv"), false, &to_f32(&mv));
                    gl.uniform_matrix4fv_with_f32_array(p.at("u_model"), false, &to_f32(&model));
                    let m = if pass == 0 {
                        gl.active_texture(GL::TEXTURE0);
                        gl.bind_texture(GL::TEXTURE_2D, Some(&t.tex));
                        gl.uniform1i(p.at("u_tex"), 0);
                        drawn += 1;
                        Some(&t.ground)
                    } else {
                        t.bld.as_ref()
                    };
                    if let Some(m) = m {
                        gl.bind_vertex_array(Some(&m.vao));
                        if m.indexed {
                            gl.draw_elements_with_i32(GL::TRIANGLES, m.count, GL::UNSIGNED_INT, 0);
                        } else {
                            gl.draw_arrays(GL::TRIANGLES, 0, m.count);
                        }
                    }
                }
            }
        }
        // Real building shapes, over the finest ground (its depth is still in the buffer).
        if !self.squares.is_empty() && cam.eye_height() < 12_000.0 {
            let p = &self.bld;
            gl.use_program(Some(&p.p));
            gl.uniform3f(p.at("u_sunl"), sunl[0], sunl[1], sunl[2]);
            gl.uniform1f(p.at("u_day"), dayk);
            gl.uniform3f(p.at("u_fog"), fog[0], fog[1], fog[2]);
            gl.uniform1f(p.at("u_fogd"), fogd);
            gl.uniform1i(p.at("u_mode"), mode);
            gl.uniform1f(p.at("u_atlas"), atlas_k);
            gl.uniform1f(p.at("u_time"), time_s as f32);
            let target = cam.frame.o;
            for q in self.squares.values_mut() {
                let Some(m) = &q.mesh else { continue };
                let d = crate::cam3::sub(q.frame.o, target);
                if (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > 6_000.0 {
                    continue;
                }
                q.used = self.tick;
                let model: M4 = q.frame.to(&cam.frame);
                let mv = m4_mul(&cam.view, &model);
                let mvp = m4_mul(&cam.proj, &mv);
                gl.uniform_matrix4fv_with_f32_array(p.at("u_mvp"), false, &to_f32(&mvp));
                gl.uniform_matrix4fv_with_f32_array(p.at("u_mv"), false, &to_f32(&mv));
                gl.uniform_matrix4fv_with_f32_array(p.at("u_model"), false, &to_f32(&model));
                gl.bind_vertex_array(Some(&m.vao));
                gl.draw_arrays(GL::TRIANGLES, 0, m.count);
            }
        }
        self.draw_models(cam, objs, sunl, dayk, fog, fogd, mode, time_s);
        let gl = &self.gl;
        gl.disable(GL::DEPTH_TEST);
        gl.bind_vertex_array(Some(&self.empty));
        self.shown = (drawn, wanted.len());
        let now = js_sys::Date::now();
        if now - self.last_log > 3000.0 {
            self.last_log = now;
            let eye_at = globe_core::geo::from_vec(crate::cam3::norm(eye));
            web_sys::console::log_1(
                &format!(
                    "3D view: {drawn} of {} tiles drawn, {} kept, {} loading, {} failed, eye {:.0} m, ground {:.0} m, under the eye {:.0} m",
                    wanted.len(),
                    self.tiles.len(),
                    self.loading.borrow().len(),
                    self.failed.borrow().len(),
                    cam.eye_height(),
                    cam.ground,
                    // NaN when no heights have loaded there.
                    self.ground_height(eye_at.0, eye_at.1).unwrap_or(f64::NAN)
                )
                .into(),
            );
        }

        // Forget tiles not seen for a while once there are too many.
        if self.tiles.len() > KEEP_TILES {
            let mut old: Vec<(u64, Key)> = self.tiles.iter().map(|(k, t)| (t.used, *k)).collect();
            old.sort_unstable();
            let extra = self.tiles.len() - KEEP_TILES;
            for (_, k) in old.into_iter().take(extra) {
                if let Some(t) = self.tiles.remove(&k) {
                    self.free(t);
                }
            }
        }
        if self.squares.len() > KEEP_SQUARES {
            let mut old: Vec<(u64, String)> = self.squares.iter().map(|(k, q)| (q.used, k.clone())).collect();
            old.sort_unstable();
            let extra = self.squares.len() - KEEP_SQUARES;
            for (_, k) in old.into_iter().take(extra) {
                if let Some(q) = self.squares.remove(&k) {
                    if let Some(m) = &q.mesh {
                        self.drop_mesh(m);
                    }
                }
            }
        }
        // Give failed tiles another chance now and then.
        if self.tick % 1800 == 0 {
            self.failed.borrow_mut().clear();
        }
    }
}

/// Bilinear height from a GRID x GRID net, (fx, fy) from 0 to 1 (y down).
fn grid_height(hs: &[f32], fx: f64, fy: f64) -> f64 {
    let n = mesh::GRID;
    let (gx, gy) = (fx.clamp(0.0, 1.0) * (n - 1) as f64, fy.clamp(0.0, 1.0) * (n - 1) as f64);
    let (x0, y0) = ((gx.floor() as usize).min(n - 2), (gy.floor() as usize).min(n - 2));
    let (tx, ty) = (gx - x0 as f64, gy - y0 as f64);
    let at = |x: usize, y: usize| hs[y * n + x] as f64;
    let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
    let bot = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bot * ty
}

/// The heights the ground mesh is built from, on its GRID x GRID net.
fn grid_of(terrain: &[f32]) -> Vec<f32> {
    let n = mesh::GRID;
    let mut out = Vec::with_capacity(n * n);
    for j in 0..n {
        for i in 0..n {
            out.push(mesh::height_at(terrain, i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64) as f32);
        }
    }
    out
}

/// An aircraft's lights in model units (glTF axes: nose toward -x, y up, left
/// wing toward +z): red on the left wingtip, green on the right, a white tail
/// strobe and a red beacon on top that flash, steady when motion is calmed.
/// Each with its colour and strength, and its size relative to the others.
pub fn nav_lights(lo: [f32; 3], hi: [f32; 3], t: f32, calm: bool) -> Vec<([f32; 3], [f32; 4], f32)> {
    let mid_x = (lo[0] + hi[0]) * 0.5 + (hi[0] - lo[0]) * 0.06;
    let top = hi[1] * 0.3;
    let flash = |rate: f32, width: f32, off: f32| if (t * rate + off).fract() < width { 1.0 } else { 0.0 };
    let strobe = if calm { 0.0 } else { flash(0.9, 0.06, 0.0) };
    let beacon = if calm { 0.6 } else { flash(1.1, 0.14, 0.5) };
    vec![
        ([mid_x, 0.0, hi[2] * 0.98], [1.0, 0.12, 0.1, 1.0], 1.0),
        ([mid_x, 0.0, lo[2] * 0.98], [0.15, 1.0, 0.35, 1.0], 1.0),
        ([hi[0] * 0.98, hi[1] * 0.55, 0.0], [1.0, 1.0, 1.0, 0.25 + 1.5 * strobe], 1.0 + strobe * 0.6),
        ([mid_x, top, 0.0], [1.0, 0.2, 0.15, beacon], 0.9),
    ]
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn doc() -> Result<web_sys::Document, String> {
    web_sys::window().and_then(|w| w.document()).ok_or_else(|| "no document".to_string())
}

fn canvas(size: u32) -> Result<(HtmlCanvasElement, CanvasRenderingContext2d), String> {
    let c: HtmlCanvasElement = doc()?.create_element("canvas").map_err(|_| "canvas")?.dyn_into().map_err(|_| "canvas")?;
    c.set_width(size);
    c.set_height(size);
    let ctx: CanvasRenderingContext2d = c.get_context("2d").ok().flatten().ok_or("2d")?.dyn_into().map_err(|_| "2d")?;
    Ok((c, ctx))
}

/// A small canvas whose pixels are read back: kept in memory, not on the GPU
/// (`willReadFrequently`), so reading it doesn't wait for the GPU to finish its frame.
/// The 64 tiles of the globe's relief took 15 s on a software GPU the other way.
fn read_canvas(size: u32) -> Result<(HtmlCanvasElement, CanvasRenderingContext2d), String> {
    let c: HtmlCanvasElement = doc()?.create_element("canvas").map_err(|_| "canvas")?.dyn_into().map_err(|_| "canvas")?;
    c.set_width(size);
    c.set_height(size);
    let opts = js_sys::Object::new();
    js_sys::Reflect::set(&opts, &"willReadFrequently".into(), &true.into()).map_err(|_| "2d")?;
    let ctx: CanvasRenderingContext2d =
        c.get_context_with_context_options("2d", &opts).ok().flatten().ok_or("2d")?.dyn_into().map_err(|_| "2d")?;
    Ok((c, ctx))
}

/// Ground heights from a Terrarium picture.
pub(crate) fn heights_of(img: &HtmlImageElement) -> Option<Vec<f32>> {
    let (c, ctx) = read_canvas(256).ok()?;
    ctx.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, 256.0, 256.0).ok()?;
    let data = ctx.get_image_data(0.0, 0.0, 256.0, 256.0).ok()?.data();
    drop(c);
    Some(mesh::decode_terrarium(&data))
}

/// The NASA picture tile (zoom 8 at most) holding this tile, and the part of it to use.
fn photo_part(z: u32, x: u32, y: u32, img: &HtmlImageElement) -> [f64; 4] {
    let zg = z.min(8);
    let s = z - zg;
    let (ax, ay) = (x >> s, y >> s);
    let n = (1u32 << s) as f64;
    let size = img.natural_width().max(1) as f64 / n;
    let (sx, sy) = ((x - (ax << s)) as f64 * size, (y - (ay << s)) as f64 * size);
    [sx, sy, size, size]
}

thread_local! {
    /// The whole-Earth day picture, kept once loaded: the ground of last resort.
    static WORLD: RefCell<Option<HtmlImageElement>> = const { RefCell::new(None) };
}

async fn world_picture() -> Option<HtmlImageElement> {
    if let Some(i) = WORLD.with(|w| w.borrow().clone()) {
        return Some(i);
    }
    let img = net::load_image("/tex/day").await.ok()?;
    WORLD.with(|w| *w.borrow_mut() = Some(img.clone()));
    Some(img)
}

/// Where a map tile sits on the whole-Earth picture (plate carrée), in pixels.
pub fn world_part(z: u32, x: u32, y: u32, w: f64, h: f64) -> [f64; 4] {
    let n = (1u64 << z) as f64;
    let lon0 = x as f64 / n * 360.0 - 180.0;
    let lon1 = (x + 1) as f64 / n * 360.0 - 180.0;
    let lat = |t: f64| (std::f64::consts::PI * (1.0 - 2.0 * t / n)).sinh().atan().to_degrees();
    let (top, bot) = (lat(y as f64), lat((y + 1) as f64));
    [(lon0 + 180.0) / 360.0 * w, (90.0 - top) / 180.0 * h, (lon1 - lon0) / 360.0 * w, (top - bot) / 180.0 * h]
}

const PIC: f64 = 512.0;

fn path(ctx: &CanvasRenderingContext2d, parts: &[Vec<(f64, f64)>], k: f64) {
    ctx.begin_path();
    for p in parts {
        for (i, q) in p.iter().enumerate() {
            if i == 0 {
                ctx.move_to(q.0 * k, q.1 * k);
            } else {
                ctx.line_to(q.0 * k, q.1 * k);
            }
        }
    }
}

/// Paints streets, water, parks and footprints over the photo.
pub fn paint(ctx: &CanvasRenderingContext2d, layers: &[mvt::Layer], z: u32) {
    if crate::theme::atlas() {
        paint_atlas(ctx, layers, z);
        return;
    }
    let s = 2f64.powi(z as i32 - 14);
    let find = |n: &str| layers.iter().find(|l| l.name == n);
    let fill = |name: &str, pick: &dyn Fn(&mvt::Feature) -> Option<&'static str>| {
        if let Some(l) = find(name) {
            let k = PIC / l.extent.max(1.0);
            for f in l.features.iter().filter(|f| f.kind == 3) {
                if let Some(c) = pick(f) {
                    ctx.set_fill_style_str(c);
                    path(ctx, &f.parts, k);
                    ctx.fill();
                }
            }
        }
    };
    fill("landcover", &|f| match f.get_str("class") {
        "wood" | "forest" => Some("rgba(34,84,46,0.42)"),
        "grass" | "farmland" => Some("rgba(70,104,58,0.28)"),
        "sand" | "rock" => Some("rgba(150,140,110,0.22)"),
        "ice" => Some("rgba(220,235,245,0.5)"),
        _ => None,
    });
    fill("landuse", &|f| match f.get_str("class") {
        "residential" | "suburb" | "neighbourhood" => Some("rgba(60,62,74,0.22)"),
        "industrial" | "commercial" | "retail" => Some("rgba(76,70,78,0.25)"),
        "cemetery" | "pitch" | "stadium" => Some("rgba(50,96,60,0.3)"),
        _ => None,
    });
    fill("park", &|_| Some("rgba(38,104,58,0.36)"));
    fill("water", &|_| Some("rgba(8,34,62,0.96)"));
    fill("aeroway", &|_| Some("rgba(120,124,134,0.32)"));
    if let Some(l) = find("waterway") {
        let k = PIC / l.extent.max(1.0);
        ctx.set_stroke_style_str("rgba(8,34,62,0.95)");
        ctx.set_line_width((2.2 * s).max(0.6));
        for f in l.features.iter().filter(|f| f.kind == 2) {
            path(ctx, &f.parts, k);
            ctx.stroke();
        }
    }
    if z >= 13 {
        fill("building", &|_| Some("rgba(150,158,168,0.55)"));
    }
    if let Some(l) = find("transportation") {
        let k = PIC / l.extent.max(1.0);
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
        let order = [
            ("minor", "#8d989f", 1.2),
            ("service", "#7d878e", 0.8),
            ("tertiary", "#c8cfd4", 1.8),
            ("secondary", "#d8dcd2", 2.2),
            ("primary", "#ebd8a2", 2.8),
            ("trunk", "#f2bf6a", 3.4),
            ("motorway", "#f6a94a", 4.0),
            ("rail", "#7a848b", 1.0),
        ];
        for (class, colour, wdt) in order {
            ctx.set_stroke_style_str(colour);
            ctx.set_line_width((wdt * s).max(0.5));
            for f in l.features.iter().filter(|f| f.kind == 2 && f.get_str("class") == class) {
                path(ctx, &f.parts, k);
                ctx.stroke();
            }
        }
    }
}

/// The Atlas look's street map: pale land, blue water, soft green parks, white
/// streets with a thin grey edge, light grey footprints.
fn paint_atlas(ctx: &CanvasRenderingContext2d, layers: &[mvt::Layer], z: u32) {
    let s = 2f64.powi(z as i32 - 14);
    let find = |n: &str| layers.iter().find(|l| l.name == n);
    let fill = |name: &str, pick: &dyn Fn(&mvt::Feature) -> Option<&'static str>| {
        if let Some(l) = find(name) {
            let k = PIC / l.extent.max(1.0);
            for f in l.features.iter().filter(|f| f.kind == 3) {
                if let Some(c) = pick(f) {
                    ctx.set_fill_style_str(c);
                    path(ctx, &f.parts, k);
                    ctx.fill();
                }
            }
        }
    };
    fill("landcover", &|f| match f.get_str("class") {
        "wood" | "forest" => Some("rgba(186,212,170,0.55)"),
        "grass" | "farmland" => Some("rgba(206,222,186,0.45)"),
        "sand" | "rock" => Some("rgba(232,224,204,0.5)"),
        "ice" => Some("rgba(255,255,255,0.8)"),
        _ => None,
    });
    fill("landuse", &|f| match f.get_str("class") {
        "residential" | "suburb" | "neighbourhood" => Some("rgba(228,225,218,0.6)"),
        "industrial" | "commercial" | "retail" => Some("rgba(224,220,222,0.6)"),
        "cemetery" | "pitch" | "stadium" => Some("rgba(196,220,184,0.6)"),
        _ => None,
    });
    fill("park", &|_| Some("rgba(196,222,182,0.85)"));
    fill("water", &|_| Some("#a9c6de"));
    fill("aeroway", &|_| Some("rgba(214,214,220,0.8)"));
    if let Some(l) = find("waterway") {
        let k = PIC / l.extent.max(1.0);
        ctx.set_stroke_style_str("#a9c6de");
        ctx.set_line_width((2.2 * s).max(0.6));
        for f in l.features.iter().filter(|f| f.kind == 2) {
            path(ctx, &f.parts, k);
            ctx.stroke();
        }
    }
    if z >= 13 {
        fill("building", &|_| Some("rgba(214,212,206,0.95)"));
    }
    if let Some(l) = find("transportation") {
        let k = PIC / l.extent.max(1.0);
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
        let order =
            [("minor", 1.2), ("service", 0.8), ("tertiary", 1.8), ("secondary", 2.2), ("primary", 2.8), ("trunk", 3.4), ("motorway", 4.0)];
        // A grey edge under every street, then the white street on top.
        for (edge, colour) in [(true, "#c9c6bd"), (false, "#ffffff")] {
            for (class, wdt) in order {
                ctx.set_stroke_style_str(if !edge && (class == "motorway" || class == "trunk") { "#f6e7c4" } else { colour });
                ctx.set_line_width((wdt * s + if edge { 1.2 } else { 0.0 }).max(0.5));
                for f in l.features.iter().filter(|f| f.kind == 2 && f.get_str("class") == class) {
                    path(ctx, &f.parts, k);
                    ctx.stroke();
                }
            }
        }
        ctx.set_stroke_style_str("#b5b2aa");
        ctx.set_line_width((1.0 * s).max(0.5));
        for f in l.features.iter().filter(|f| f.kind == 2 && f.get_str("class") == "rail") {
            path(ctx, &f.parts, k);
            ctx.stroke();
        }
    }
}

/// Where USGS The National Map's aerial photos (NAIP, 1 m or finer) cover:
/// the 50 states, Puerto Rico and the US Virgin Islands. Boxes are rough on
/// purpose (a little sea or border land is fine: the service has imagery there
/// at these zooms too). Only from zoom 11, where they beat NASA's picture.
pub fn aerial_covers(z: u32, lat: f64, lon: f64) -> bool {
    const BOXES: &[(f64, f64, f64, f64)] = &[
        (24.4, 49.4, -125.0, -66.9),  // lower 48
        (51.2, 71.5, -170.0, -129.9), // Alaska
        (18.8, 22.3, -160.3, -154.7), // Hawaii
        (17.6, 18.6, -67.3, -64.5),   // Puerto Rico and the Virgin Islands
    ];
    (11..=16).contains(&(z + 1)) && BOXES.iter().any(|&(s, n, w, e)| lat >= s && lat <= n && lon >= w && lon <= e)
}

/// Only the main streets, thin and see-through, over a real aerial photo.
pub fn paint_over_photo(ctx: &CanvasRenderingContext2d, layers: &[mvt::Layer], z: u32) {
    let s = 2f64.powi(z as i32 - 14);
    let Some(l) = layers.iter().find(|l| l.name == "transportation") else { return };
    let k = PIC / l.extent.max(1.0);
    ctx.set_line_cap("round");
    ctx.set_line_join("round");
    for (class, colour, wdt) in [
        ("secondary", "rgba(216,220,210,0.28)", 1.6),
        ("primary", "rgba(235,216,162,0.34)", 2.0),
        ("trunk", "rgba(242,191,106,0.38)", 2.4),
        ("motorway", "rgba(246,169,74,0.42)", 2.8),
    ] {
        ctx.set_stroke_style_str(colour);
        ctx.set_line_width((wdt * s).max(0.5));
        for f in l.features.iter().filter(|f| f.kind == 2 && f.get_str("class") == class) {
            path(ctx, &f.parts, k);
            ctx.stroke();
        }
    }
}

async fn load(key: Key) -> Result<Loaded, String> {
    let (z, x, y) = key;
    // All three requests start at once; waiting on them one after another was
    // most of the time a close-up took to appear.
    let zg = z.min(8);
    let (ax, ay) = (x >> (z - zg), y >> (z - zg));
    let terrain_url = format!("/tiles/terrain/{}/{x}/{y}.png", z.min(15));
    let photo_url = format!("/tiles/ground/{zg}/{ax}/{ay}.jpg");
    let vt_url = format!("/tiles/vt/{z}/{x}/{y}.pbf");
    let terrain_go = net::start_image(&terrain_url);
    let photo_go = net::start_image(&photo_url);
    // Sharp aerial photos where the US government publishes them (USGS The
    // National Map), four tiles one level finer filling this tile's picture.
    let (mlat, mlon) = crate::cam3::tile_point(z, x, y, 0.5, 0.5);
    // The Atlas look is a drawn map, so it skips the aerial photos.
    let atlas = crate::theme::atlas();
    let aerial_go: Vec<_> = if atlas || crate::gl::fx_low() || !aerial_covers(z, mlat, mlon) {
        Vec::new()
    } else {
        (0..4u32)
            .map(|k| {
                let (sx, sy) = (2 * x + (k & 1), 2 * y + (k >> 1));
                let url = format!("/tiles/aerial/{}/{sx}/{sy}.jpg", z + 1);
                (k, url.clone(), net::start_image(&url))
            })
            .collect()
    };
    let vt_go = if z >= 6 { net::start_get(&vt_url).ok() } else { None };

    let terrain = match terrain_go {
        Ok(go) => net::image_of(go, &terrain_url).await.ok().and_then(|i| heights_of(&i)),
        Err(_) => None,
    };
    let (pic, ctx) = canvas(PIC as u32)?;
    ctx.set_fill_style_str(if atlas { "#efede7" } else { "#0b1820" });
    ctx.fill_rect(0.0, 0.0, PIC, PIC);
    let mut have_photo = false;
    if let Ok(img) = match photo_go {
        Ok(go) => net::image_of(go, &photo_url).await,
        Err(e) => Err(e),
    } {
        let r = photo_part(z, x, y, &img);
        have_photo = ctx
            .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(&img, r[0], r[1], r[2], r[3], 0.0, 0.0, PIC, PIC)
            .is_ok();
    }
    if !have_photo {
        // No NASA tile for this spot (offline, or not saved): use the whole-Earth picture,
        // so the ground is never a black hole.
        if let Some(img) = world_picture().await {
            let r = world_part(z, x, y, img.natural_width() as f64, img.natural_height() as f64);
            have_photo = ctx
                .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
                    &img,
                    r[0],
                    r[1],
                    r[2].max(0.05),
                    r[3].max(0.05),
                    0.0,
                    0.0,
                    PIC,
                    PIC,
                )
                .is_ok();
        }
    }
    let mut aerial = 0;
    for (k, url, go) in aerial_go {
        let Ok(go) = go else { continue };
        if let Ok(img) = net::image_of(go, &url).await {
            let half = PIC / 2.0;
            let (dx, dy) = ((k & 1) as f64 * half, (k >> 1) as f64 * half);
            if ctx.draw_image_with_html_image_element_and_dw_and_dh(&img, dx, dy, half, half).is_ok() {
                aerial += 1;
            }
        }
    }
    // With the real photo under it, the map draws only a light street overlay.
    let photo_only = aerial == 4;
    let mut bld = Vec::new();
    let mut spans = Vec::new();
    let frame = mesh::tile_frame(z, x, y);
    let mut have_map = false;
    let mut streets = Vec::new();
    if let Some(go) = vt_go {
        if let Ok(b) = net::bytes_of(go, &vt_url).await {
            let layers = mvt::decode(&b);
            if !layers.is_empty() {
                // Calm the photo a little so the map reads on top of it.
                let calm = if atlas {
                    // Atlas: the photo all but washed out; the drawn map on top.
                    "rgba(242,240,234,0.9)"
                } else if photo_only {
                    "rgba(10,20,28,0.12)"
                } else if z >= 12 {
                    "rgba(10,20,28,0.42)"
                } else {
                    "rgba(10,20,28,0.18)"
                };
                ctx.set_fill_style_str(calm);
                ctx.fill_rect(0.0, 0.0, PIC, PIC);
                if photo_only {
                    paint_over_photo(&ctx, &layers, z);
                } else {
                    paint(&ctx, &layers, z);
                }
                have_map = true;
                if z >= 13 {
                    (bld, spans) = mesh::buildings_with_spans(&layers, z, x, y, &frame, terrain.as_deref());
                }
                streets = layers;
            }
        }
    }
    if atlas && have_photo && !have_map {
        // Far tiles with no street map: a pale wash, so the ground matches the paper.
        ctx.set_fill_style_str("rgba(242,240,234,0.6)");
        ctx.fill_rect(0.0, 0.0, PIC, PIC);
    }
    // A satellite photo the person asked for goes over all of it, with the main streets on top.
    if crate::sentinel::paint(&ctx, PIC, z, x, y) {
        paint_over_photo(&ctx, &streets, z);
    }
    if !have_photo && !have_map && aerial == 0 {
        return Err("no picture or map for this tile".into());
    }
    let (_, gv, gi) = mesh::ground(z, x, y, terrain.as_deref());
    let hs = terrain.as_deref().map(grid_of).unwrap_or_default();
    Ok(Loaded { key, frame, gv, gi, picture: pic, bld, spans, hs, aerial: aerial > 0 })
}

/// Part of each square's address. The browser keeps a square for a week, so this goes up
/// when saved squares were wrong (2: San Francisco's towers and Dutch squares, December 2026).
const SQUARES: u32 = 2;

/// What `load_square` answers when the server wants the person's word first (status 428).
const ASK: &str = "ask first";

/// Where the button for a big download stands.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Big {
    Idle,
    Loading,
    Failed,
}

fn big_words(big: Big, ask_here: bool, loading: bool) -> Option<(&'static str, bool)> {
    match big {
        Big::Loading if loading => Some(("Loading real roofs · this can take minutes", false)),
        Big::Failed if ask_here => Some(("The real roofs didn't load · Try again (up to 520 MB)", true)),
        _ if ask_here => Some(("Show Zurich's real roofs · Downloads up to 520 MB", true)),
        _ => None,
    }
}

/// One square of real building shapes from our server, standing on the same
/// ground heights as the map tiles. None when no open model covers it.
async fn load_square(code: &str) -> Result<Option<(city::Square, Vec<f32>)>, String> {
    let (status, b) = net::get_bytes_status(&format!("/city/{code}?v={SQUARES}")).await?;
    if status == 204 || status == 404 {
        return Ok(None);
    }
    if status == 428 {
        return Err(ASK.into());
    }
    if status != 200 {
        return Err(format!("the server answered {status}"));
    }
    let mut sq = city::decode(&b).ok_or("the building file was broken")?;
    // Ground heights from the same terrain tiles as the map (zoom 14).
    let mut need: Vec<(u32, u32)> = Vec::new();
    for bl in &sq.blds {
        let (lat, lon) = sq.lat_lon(bl.centre[0] as f64, bl.centre[1] as f64);
        let t = crate::cam3::tile_of(lat, lon, 14);
        if !need.contains(&t) {
            need.push(t);
        }
    }
    let mut hs: HashMap<(u32, u32), Vec<f32>> = HashMap::new();
    for (x, y) in need.into_iter().take(9) {
        if let Ok(img) = net::load_image(&format!("/tiles/terrain/14/{x}/{y}.png")).await {
            if let Some(h) = heights_of(&img) {
                hs.insert((x, y), h);
            }
        }
    }
    let v = sq.vertices(|lat, lon, base| {
        let (fx, fy) = city::tile_frac(lat, lon, 14);
        let (x, y) = (fx.floor(), fy.floor());
        let here = hs.get(&(x as u32, y as u32)).map(|h| mesh::height_at(h, fx - x, fy - y));
        // With no terrain tile, the model's own ground height (metres above sea level) stands in.
        here.unwrap_or(base.max(0.0) as f64)
    });
    sq.blds = Vec::new();
    Ok(Some((sq, v)))
}

/// The on-screen credit for one city model source tag ("NRW", "NYC2026-12-17", "MEL", ...).
fn source_credit(s: &str) -> String {
    match s {
        "NRW" => "GEOBASIS NRW (DL-DE/ZERO-2-0)",
        "3DBAG" => "3DBAG, TU DELFT AND 3DGI (CC BY 4.0)",
        "BERLIN" => "GEOPORTAL BERLIN (DL-DE/ZERO-2-0)",
        "BAYERN" => "BAYERISCHE VERMESSUNGSVERWALTUNG, WWW.GEODATEN.BAYERN.DE (CC BY 4.0)",
        "BRANDENBURG" => "© GEOBASIS-DE/LGB, DL-DE/BY-2-0 (DATEN GEÄNDERT)",
        "HK" => "LANDS DEPARTMENT, HKSAR GOVERNMENT, CSDI PORTAL (HEIGHTS RAISED AS BLOCKS)",
        // M-V's credit carries the year of its data ("MV2025").
        m if m.starts_with("MV") => return format!("© GEOBASIS-DE/M-V {} (CC BY 4.0)", &m[2..]).replace("  ", " "),
        // New York's carries the day it was fetched ("NYC2026-12-17"), its version.
        m if m.starts_with("NYC") => {
            return match &m[3..] {
                "" => "NYC OPEN DATA, BUILDING FOOTPRINTS BY NYC OTI, STOOD UP AS BLOCKS".to_string(),
                day => format!("NYC OPEN DATA, BUILDING FOOTPRINTS BY NYC OTI, VERSION {day}, STOOD UP AS BLOCKS"),
            }
        }
        "SF" => "DATASF, CITY AND COUNTY OF SAN FRANCISCO (PDDL 1.0)",
        // France's carries the day of the newest change in the square ("FR2025-10-12"), the date the licence asks for.
        m if m.starts_with("FR") => {
            return match &m[2..] {
                "" => "IGN – BD TOPO® (LICENCE OUVERTE 2.0), STOOD UP AS BLOCKS".to_string(),
                day => format!("IGN – BD TOPO® (LICENCE OUVERTE 2.0), LAST UPDATED {day}, STOOD UP AS BLOCKS"),
            }
        }
        "MEL" => "CITY OF MELBOURNE, 2023 BUILDING FOOTPRINTS (CC BY 4.0), STOOD UP AS BLOCKS",
        "BOS" => "CITY OF BOSTON PLANNING DEPARTMENT, ANALYZE BOSTON (PDDL 1.0), STOOD UP AS BLOCKS",
        "EDM" => "CITY OF EDMONTON, OPEN DATA TERMS OF USE, STOOD UP AS BLOCKS",
        "WIEN" => "DATENQUELLE: STADT WIEN – DATA.WIEN.GV.AT (CC BY 4.0), STOOD UP AS BLOCKS",
        "PBH" => "PREFEITURA DE BELO HORIZONTE, DADOS.PBH.GOV.BR (CC BY), SURVEY OF 2015, STOOD UP AS BLOCKS",
        "SWISSTOPO" => "©SWISSTOPO, SWISSBUILDINGS3D 3.0 BETA (DATA CHANGED)",
        _ => "PLATEAU, MLIT JAPAN (出典 国土交通省)",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_download_is_offered_with_its_size() {
        // Nothing waits here: no button, whatever happened before.
        for b in [Big::Idle, Big::Failed, Big::Loading] {
            assert_eq!(big_words(b, false, false), None);
        }
        let (words, press) = big_words(Big::Idle, true, true).unwrap();
        assert!(press && words.contains("520 MB"));
        let (words, press) = big_words(Big::Failed, true, false).unwrap();
        assert!(press && words.contains("Try again") && words.contains("520 MB"));
        // While it loads there is nothing to press; a further sheet asks again.
        assert!(!big_words(Big::Loading, false, true).unwrap().1);
        assert!(big_words(Big::Loading, true, false).unwrap().1);
    }

    #[test]
    fn each_city_source_has_its_own_credit() {
        assert!(source_credit("FR2026-12-18").contains("IGN – BD TOPO® (LICENCE OUVERTE 2.0), LAST UPDATED 2026-12-18"));
        assert!(source_credit("MEL").contains("CITY OF MELBOURNE") && source_credit("MEL").contains("CC BY 4.0"));
        assert!(source_credit("BOS").contains("CITY OF BOSTON"));
        assert!(source_credit("SWISSTOPO").contains("©SWISSTOPO"));
        assert!(source_credit("EDM").contains("CITY OF EDMONTON"));
        assert!(source_credit("WIEN").contains("STADT WIEN") && source_credit("WIEN").contains("CC BY 4.0"));
        assert!(source_credit("PBH").contains("BELO HORIZONTE") && source_credit("PBH").contains("CC BY"));
        assert!(source_credit("NYC2026-12-17").contains("VERSION 2026-12-17"));
        assert!(source_credit("PLATEAU").starts_with("PLATEAU"));
        for s in ["FR2026-12-18", "MEL", "BOS", "EDM", "WIEN", "PBH", "NYC", "SF", "HK", "NRW"] {
            assert!(!source_credit(s).contains("PLATEAU"), "{s}");
        }
    }

    #[test]
    fn heights_on_the_grid_and_between() {
        let n = mesh::GRID;
        // A slope rising 10 m per grid step eastward.
        let hs: Vec<f32> = (0..n * n).map(|k| ((k % n) * 10) as f32).collect();
        assert!((grid_height(&hs, 0.0, 0.3) - 0.0).abs() < 1e-6);
        assert!((grid_height(&hs, 1.0, 0.9) - ((n - 1) * 10) as f64).abs() < 1e-6);
        let half = grid_height(&hs, 0.5 / (n - 1) as f64, 0.5);
        assert!((half - 5.0).abs() < 1e-6, "{half}");
        // The net from a 256 x 256 terrain picture matches the mesh's own heights.
        let t: Vec<f32> = (0..256 * 256).map(|k| (k / 256) as f32).collect();
        let g = grid_of(&t);
        assert_eq!(g.len(), n * n);
        assert_eq!(g[n * (n - 1)], 255.0);
    }

    #[test]
    fn aerial_photos_only_where_published() {
        assert!(aerial_covers(14, 40.71, -74.0), "New York");
        assert!(aerial_covers(13, 61.2, -149.9), "Anchorage");
        assert!(!aerial_covers(14, 51.5, -0.12), "London");
        assert!(!aerial_covers(8, 40.71, -74.0), "too coarse to beat NASA's picture");
        assert!(!aerial_covers(16, 40.71, -74.0), "past the finest tiles we ask for");
    }

    #[test]
    fn aircraft_lights_sit_on_the_wingtips() {
        let l = nav_lights([-18.0, -3.0, -17.0], [18.0, 7.0, 17.0], 0.3, true);
        assert_eq!(l.len(), 4);
        assert!(l[0].0[2] > 16.0 && l[0].1[0] > 0.9, "red on the left (+z)");
        assert!(l[1].0[2] < -16.0 && l[1].1[1] > 0.9, "green on the right (-z)");
        assert!(l[2].0[0] > 17.0, "strobe at the tail (+x)");
        // Calm motion: nothing flashes.
        let a = nav_lights([-1.0; 3], [1.0; 3], 0.01, true);
        let b = nav_lights([-1.0; 3], [1.0; 3], 0.5, true);
        assert_eq!(a[2].1[3], b[2].1[3]);
    }

    #[test]
    fn world_part_finds_the_tile_on_the_earth_picture() {
        // The whole world at zoom 0 is the picture between the Mercator limits.
        let r = world_part(0, 0, 0, 4096.0, 2048.0);
        assert!(r[0].abs() < 1e-9 && (r[2] - 4096.0).abs() < 1e-9);
        assert!((r[1] - (90.0 - 85.0511) / 180.0 * 2048.0).abs() < 0.1, "{r:?}");
        // A New York tile at zoom 14 is a tiny spot near lon -74, lat 40.7.
        let r = world_part(14, 4824, 6159, 4096.0, 2048.0);
        let lon = r[0] / 4096.0 * 360.0 - 180.0;
        let lat = 90.0 - r[1] / 2048.0 * 180.0;
        assert!((lon + 74.0).abs() < 0.05 && (lat - 40.72).abs() < 0.05, "{lon} {lat}");
        assert!(r[2] > 0.0 && r[3] > 0.0 && r[2] < 1.0);
    }
}
