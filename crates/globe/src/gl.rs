//! The Earth itself, drawn on the GPU (WebGL2): a sphere ray-cast per pixel,
//! NASA day and night pictures mixed by where the sun is, an atmosphere glow,
//! and the sensor looks (night vision, thermal, CRT, tactical, noir, anime) as colour grades.

use globe_core::geo::{Mat3, Vec3};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    HtmlCanvasElement, HtmlImageElement, WebGl2RenderingContext as GL, WebGlProgram, WebGlShader, WebGlTexture, WebGlUniformLocation,
};

pub(crate) const VERT: &str = r#"#version 300 es
void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
"#;

pub(crate) const FRAG: &str = r#"#version 300 es
precision highp float;
uniform vec2 u_res;
uniform vec2 u_center;
uniform float u_r;
uniform vec3 u_row0;
uniform vec3 u_row1;
uniform vec3 u_row2;
uniform vec3 u_sun;
uniform sampler2D u_day;
uniform sampler2D u_night;
uniform float u_has_day;
uniform float u_has_night;
uniform sampler2D u_clouds;
uniform float u_has_clouds;
uniform sampler2D u_radar;
uniform float u_has_radar;
uniform vec4 u_radar_box;
uniform float u_time;
uniform int u_mode;
uniform sampler2D u_relief;
uniform float u_has_relief;
uniform float u_fx;
uniform float u_atlas;
out vec4 o;
const float PI = 3.14159265;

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
    float scan = 0.72 + 0.28 * sin(f.y * PI);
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

vec4 tex4(sampler2D s, vec2 uv) {
  // Pick derivatives that don't jump at the date line, so no seam shows.
  vec2 uvB = vec2(fract(uv.x + 0.5), uv.y);
  vec2 dxA = dFdx(uv), dyA = dFdy(uv), dxB = dFdx(uvB), dyB = dFdy(uvB);
  bool useB = fwidth(uv.x) > fwidth(uvB.x) + 1e-6;
  return textureGrad(s, uv, useB ? dxB : dxA, useB ? dyB : dyA);
}

// The rain radar over the picture so far, in its own colours day and night.
// The texture's colours are already multiplied by their coverage.
vec3 radar(vec3 col, vec2 uv) {
  vec2 deg = vec2(uv.x * 360.0 - 180.0, 90.0 - uv.y * 180.0);
  vec2 r = vec2((deg.x - u_radar_box.x) / (u_radar_box.z - u_radar_box.x), (u_radar_box.w - deg.y) / (u_radar_box.w - u_radar_box.y));
  vec4 e = textureGrad(u_radar, r, dFdx(r), dFdy(r));
  float inside = step(0.0, r.x) * step(r.x, 1.0) * step(0.0, r.y) * step(r.y, 1.0) * u_has_radar;
  return col * (1.0 - e.a * 0.8 * inside) + e.rgb * 0.8 * inside;
}

vec3 tex(sampler2D s, vec2 uv) {
  return tex4(s, uv).rgb;
}

void main() {
  vec2 f = gl_FragCoord.xy;
  vec2 p = vec2(f.x - u_center.x, f.y - (u_res.y - u_center.y)) / u_r;
  float d = dot(p, p);
  if (d > 1.0 && u_atlas > 0.5) {
    // Atlas: the page shows through, with a soft shadow under the globe.
    float sh = 1.0 - smoothstep(0.82, 1.32, length(vec2(p.x * 0.96, p.y + 0.1)));
    float a = sh * 0.16;
    o = vec4(vec3(0.16, 0.18, 0.2) * a, a);
    return;
  }
  if (d > 1.0) {
    // Space: the atmosphere's halo, bright on the sunlit side, and faint stars.
    float e = sqrt(d) - 1.0;
    vec3 rim = normalize(p.x * u_row0 + p.y * u_row1);
    float lit = smoothstep(-0.45, 0.55, dot(rim, u_sun));
    float glow = (exp(-e * 14.0) * 0.55 + exp(-e * 55.0) * 0.4) * (0.28 + 0.95 * lit);
    vec3 hue = mix(vec3(0.05, 0.25, 0.7), vec3(0.35, 0.8, 1.0), lit);
    // Sunrise and sunset along the rim: the thin air there glows warm.
    float dusk = exp(-abs(dot(rim, u_sun)) * 6.0) * u_fx;
    hue = mix(hue, vec3(1.0, 0.52, 0.24), dusk * 0.55);
    vec3 c = grade(hue, f) * glow;
    float s = hash(floor(f / 2.0));
    float star = step(0.9975, s) * (0.35 + 0.65 * fract(s * 91.7)) * (0.75 + 0.25 * sin(u_time * 1.7 + s * 40.0));
    star *= smoothstep(0.02, 0.25, e);
    c += grade(vec3(0.85, 0.92, 1.0), f) * star * 0.55;
    o = vec4(c, max(glow, star * 0.55));
    return;
  }
  float z = sqrt(1.0 - d);
  vec3 v = vec3(p, z);
  vec3 w = v.x * u_row0 + v.y * u_row1 + v.z * u_row2;
  float lat = asin(clamp(w.y, -1.0, 1.0));
  float lon = atan(w.x, w.z);
  vec2 uv = vec2(lon / (2.0 * PI) + 0.5, 0.5 - lat / PI);
  float sunD = dot(w, u_sun);
  float dayMix = smoothstep(-0.12, 0.18, sunD);
  vec3 dayc = u_has_day > 0.5 ? tex(u_day, uv) : vec3(0.03, 0.09, 0.13);
  vec3 src0 = dayc;
  dayc = pow(dayc, vec3(1.12)) * 0.9;
  vec3 nightc = u_has_night > 0.5 ? tex(u_night, uv) : vec3(0.0);
  // Ground and sea-floor relief from the elevation picture: slopes east and
  // north (scaled by 1000) and the height, lit by the real sun.
  float colWater = step(max(src0.r, src0.g) * 1.08, src0.b) * (1.0 - smoothstep(0.18, 0.35, dot(src0, vec3(0.333))));
  float sunN = sunD;
  float hgt = 0.0;
  float sea = colWater;
  vec3 nrm = w;
  if (u_has_relief > 0.5) {
    vec4 rf = tex4(u_relief, uv);
    hgt = (rf.b * 255.0 - 128.0) * (8000.0 / 127.0);
    sea = colWater * (1.0 - smoothstep(-40.0, 0.0, hgt));
    // Exaggerated so mountains read from orbit; gentler under the sea.
    float k = mix(9.0, 4.0, sea);
    vec2 sl = (rf.rg * 255.0 - 128.0) / 1000.0 * k;
    vec3 east = vec3(cos(lon), 0.0, -sin(lon));
    vec3 north = vec3(-sin(lat) * sin(lon), cos(lat), -sin(lat) * cos(lon));
    nrm = normalize(w - sl.x * east - sl.y * north);
    sunN = dot(nrm, u_sun);
  }
  if (u_atlas > 0.5) {
    // Atlas: a paper map. Pale land, blue sea deeper offshore, shaded relief lit
    // from the upper left of the screen (not the sun), no night side.
    vec3 lw = normalize(-0.45 * u_row0 + 0.55 * u_row1 + 0.7 * u_row2);
    float shade = clamp(1.0 + 1.8 * (dot(nrm, lw) - dot(w, lw)), 0.62, 1.3);
    float lum = dot(src0, vec3(0.299, 0.587, 0.114));
    // A whisper of the picture's own tones: greener where it is green, warmer in deserts, white ice.
    float green = clamp((src0.g - max(src0.r, src0.b)) * 6.0, 0.0, 1.0);
    vec3 land = mix(vec3(0.933, 0.925, 0.894), vec3(0.95, 0.925, 0.87), smoothstep(0.25, 0.5, lum));
    land = mix(land, vec3(0.86, 0.885, 0.82), green * 0.8);
    land = mix(land, vec3(0.985, 0.985, 0.98), smoothstep(0.6, 0.85, lum) * (1.0 - green));
    float deep = u_has_relief > 0.5 ? sqrt(clamp(-hgt / 6000.0, 0.0, 1.0)) : 0.65;
    vec3 seac = mix(vec3(0.47, 0.64, 0.78), vec3(0.18, 0.34, 0.5), deep);
    float wet = u_has_day > 0.5 ? sea : 1.0;
    vec3 colA = mix(land * shade, seac * mix(1.0, shade, 0.45), wet);
    if (u_has_clouds > 0.5) {
      vec4 cc = tex4(u_clouds, uv);
      float reach = smoothstep(0.55, 1.0, textureLod(u_clouds, uv, 6.5).a);
      float cl = smoothstep(0.38, 0.84, dot(cc.rgb, vec3(0.333))) * cc.a * reach;
      colA = mix(colA, vec3(0.97, 0.975, 0.98), cl * 0.55);
    }
    colA = radar(colA, uv);
    // A slightly darker edge, then a pale rim, so the ball reads on the paper.
    colA *= 0.9 + 0.1 * z;
    colA = mix(colA, vec3(0.86, 0.9, 0.94), pow(1.0 - z, 4.0) * 0.5);
    // The rim is smoothed over about a pixel and a half, so it doesn't stair-step on the paper.
    float cover = 1.0 - smoothstep(1.0 - 1.5 / u_r, 1.0, sqrt(d));
    o = vec4(grade(colA, f) * cover, cover);
    return;
  }
  // Relief shading fades in only where the sun is up, so the terminator stays where it is.
  float diff = max(mix(sunD, sunN, smoothstep(-0.05, 0.12, sunD)), 0.0);
  if (u_has_relief > 0.5) {
    // Deep ocean darker, shallow shelves a touch of turquoise.
    float deep = sqrt(clamp(-hgt / 6000.0, 0.0, 1.0));
    float shelf = 1.0 - smoothstep(0.0, 180.0, -hgt);
    dayc = mix(dayc, dayc * mix(1.25, 0.55, deep) + vec3(0.0, 0.05, 0.055) * shelf, sea);
  }
  vec3 lit = dayc * (0.22 + 0.9 * diff);
  // City lights: warm, a touch brighter where they are densest.
  float glowL = dot(nightc, vec3(0.333));
  vec3 cities = pow(nightc, vec3(1.25)) * vec3(1.0, 0.76, 0.46) * (1.7 + 1.3 * smoothstep(0.35, 0.9, glowL));
  vec3 dark = dayc * 0.06 + cities;
  vec3 col = mix(dark, lit, dayMix);
  // Clouds from the infrared satellite pictures: cold, bright tops show white,
  // lit by the sun on the day side and dim grey at night.
  if (u_has_clouds > 0.5) {
    vec4 cc = tex4(u_clouds, uv);
    // Where the satellites' view ends (over the Atlantic and the Indian Ocean) the
    // picture stops dead; a coarse mip level of its coverage fades the clouds out
    // over about fifteen degrees instead of a hard edge.
    float reach = smoothstep(0.55, 1.0, textureLod(u_clouds, uv, 6.5).a);
    // Warm sea near the edge of a satellite's disk reads as a grey haze; it starts a little higher.
    float cl = smoothstep(0.38, 0.84, dot(cc.rgb, vec3(0.333))) * cc.a * reach;
    vec3 cloudc = vec3(0.93, 0.95, 0.97) * (0.05 + 0.95 * smoothstep(-0.12, 0.3, sunD));
    col = mix(col, cloudc, cl * 0.82);
  }
  col = radar(col, uv);
  // Sun glint on open water.
  vec3 sv = vec3(dot(u_row0, u_sun), dot(u_row1, u_sun), dot(u_row2, u_sun));
  vec3 hv = normalize(sv + vec3(0.0, 0.0, 1.0));
  float water = u_has_day * (u_has_relief > 0.5 ? sea : colWater);
  col += vec3(1.0, 0.93, 0.8) * (pow(max(dot(v, hv), 0.0), 90.0) * 0.55 + pow(max(dot(v, hv), 0.0), 12.0) * 0.06 * u_fx) * water * dayMix;
  // Atmosphere seen through the edge: blue on the day side, deep on the night side.
  float fres = pow(1.0 - z, 2.6);
  col += mix(vec3(0.02, 0.12, 0.35), vec3(0.12, 0.55, 0.95), smoothstep(-0.3, 0.4, sunD)) * fres * 0.95;
  // A thin warm band where day turns to night.
  col += vec3(1.0, 0.45, 0.2) * exp(-abs(sunD) * 14.0) * 0.045 * u_has_day;
  o = vec4(grade(col, f), 1.0);
}
"#;

pub struct EarthGl {
    gl: GL,
    prog: WebGlProgram,
    u: Vec<(String, WebGlUniformLocation)>,
    day: Option<WebGlTexture>,
    night: Option<WebGlTexture>,
    /// Cloud pictures by time (ms), and the one to show.
    clouds: Vec<(i64, WebGlTexture)>,
    pub cloud: Option<i64>,
    /// The rain radar picture, while its layer is on.
    radar: Option<WebGlTexture>,
    max_tex: u32,
    /// Ground and sea-floor relief (see `relief_pixels`), once built.
    relief: RefCell<Option<WebGlTexture>>,
    relief_inbox: Rc<RefCell<Option<Vec<u8>>>>,
    /// When to (next) start building the relief picture, in ms; infinite once started.
    relief_at: Rc<Cell<f64>>,
    relief_tries: Cell<u32>,
}

fn compile(gl: &GL, kind: u32, src: &str) -> Result<WebGlShader, String> {
    let s = gl.create_shader(kind).ok_or("no shader")?;
    gl.shader_source(&s, src);
    gl.compile_shader(&s);
    if gl.get_shader_parameter(&s, GL::COMPILE_STATUS).as_bool().unwrap_or(false) {
        Ok(s)
    } else {
        Err(gl.get_shader_info_log(&s).unwrap_or_default())
    }
}

/// Compiles and links a vertex and fragment shader pair.
pub(crate) fn link(gl: &GL, vs: &str, fs: &str) -> Result<WebGlProgram, String> {
    let v = compile(gl, GL::VERTEX_SHADER, vs)?;
    let f = compile(gl, GL::FRAGMENT_SHADER, fs)?;
    let p = gl.create_program().ok_or("no program")?;
    gl.attach_shader(&p, &v);
    gl.attach_shader(&p, &f);
    gl.link_program(&p);
    if !gl.get_program_parameter(&p, GL::LINK_STATUS).as_bool().unwrap_or(false) {
        return Err(gl.get_program_info_log(&p).unwrap_or_default());
    }
    Ok(p)
}

impl EarthGl {
    /// The shared GPU context, for the close-up 3D view.
    pub fn context(&self) -> GL {
        self.gl.clone()
    }

    pub fn day_texture(&self) -> Option<&WebGlTexture> {
        self.day.as_ref()
    }

    pub fn night_texture(&self) -> Option<&WebGlTexture> {
        self.night.as_ref()
    }

    pub fn new(canvas: &HtmlCanvasElement) -> Result<Self, String> {
        let gl: GL =
            canvas.get_context("webgl2").map_err(|_| "WebGL2 refused")?.ok_or("no WebGL2")?.dyn_into().map_err(|_| "not WebGL2")?;
        let vs = compile(&gl, GL::VERTEX_SHADER, VERT)?;
        let fs = compile(&gl, GL::FRAGMENT_SHADER, FRAG)?;
        let prog = gl.create_program().ok_or("no program")?;
        gl.attach_shader(&prog, &vs);
        gl.attach_shader(&prog, &fs);
        gl.link_program(&prog);
        if !gl.get_program_parameter(&prog, GL::LINK_STATUS).as_bool().unwrap_or(false) {
            return Err(gl.get_program_info_log(&prog).unwrap_or_default());
        }
        let names = [
            "u_res",
            "u_center",
            "u_r",
            "u_row0",
            "u_row1",
            "u_row2",
            "u_sun",
            "u_day",
            "u_night",
            "u_has_day",
            "u_has_night",
            "u_clouds",
            "u_has_clouds",
            "u_radar",
            "u_has_radar",
            "u_radar_box",
            "u_time",
            "u_mode",
            "u_relief",
            "u_has_relief",
            "u_fx",
            "u_atlas",
        ];
        let u = names.iter().filter_map(|n| gl.get_uniform_location(&prog, n).map(|l| (n.to_string(), l))).collect();
        let vao = gl.create_vertex_array();
        gl.bind_vertex_array(vao.as_ref());
        let max_tex = gl.get_parameter(GL::MAX_TEXTURE_SIZE).ok().and_then(|v| v.as_f64()).unwrap_or(4096.0) as u32;
        Ok(EarthGl {
            gl,
            prog,
            u,
            day: None,
            night: None,
            clouds: vec![],
            cloud: None,
            radar: None,
            max_tex: max_tex.min(16384),
            relief: RefCell::new(None),
            relief_inbox: Rc::new(RefCell::new(None)),
            relief_at: Rc::new(Cell::new(0.0)),
            relief_tries: Cell::new(0),
        })
    }

    fn loc(&self, n: &str) -> Option<&WebGlUniformLocation> {
        self.u.iter().find(|(k, _)| k == n).map(|(_, l)| l)
    }

    /// Uploads a loaded picture. Pictures wider than the GPU allows are scaled down first.
    pub fn set_texture(&mut self, which: &str, img: &HtmlImageElement) -> Result<(), String> {
        let gl = &self.gl;
        let t = gl.create_texture().ok_or("no texture")?;
        gl.bind_texture(GL::TEXTURE_2D, Some(&t));
        let (w, h) = (img.natural_width(), img.natural_height());
        let fmt = GL::RGB;
        if w > self.max_tex {
            let scale = self.max_tex as f64 / w as f64;
            let (nw, nh) = (self.max_tex, ((h as f64) * scale).round() as u32);
            let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
            let c: HtmlCanvasElement = doc.create_element("canvas").map_err(|_| "canvas")?.dyn_into().map_err(|_| "canvas")?;
            c.set_width(nw);
            c.set_height(nh);
            let ctx: web_sys::CanvasRenderingContext2d = c.get_context("2d").ok().flatten().ok_or("2d")?.dyn_into().map_err(|_| "2d")?;
            ctx.draw_image_with_html_image_element_and_dw_and_dh(img, 0.0, 0.0, nw as f64, nh as f64).map_err(|_| "draw")?;
            gl.tex_image_2d_with_u32_and_u32_and_html_canvas_element(GL::TEXTURE_2D, 0, fmt as i32, fmt, GL::UNSIGNED_BYTE, &c)
                .map_err(|_| "upload")?;
        } else {
            gl.tex_image_2d_with_u32_and_u32_and_html_image_element(GL::TEXTURE_2D, 0, fmt as i32, fmt, GL::UNSIGNED_BYTE, img)
                .map_err(|_| "upload")?;
        }
        gl.generate_mipmap(GL::TEXTURE_2D);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MAG_FILTER, GL::LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_S, GL::REPEAT as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
        if which == "night" {
            self.night = Some(t);
        } else {
            self.day = Some(t);
        }
        Ok(())
    }

    /// Uploads one cloud picture (with its see-through parts). Keeps the newest 12.
    pub fn set_cloud(&mut self, t: i64, img: &HtmlImageElement) -> Result<(), String> {
        let gl = &self.gl;
        let tex = gl.create_texture().ok_or("no texture")?;
        gl.bind_texture(GL::TEXTURE_2D, Some(&tex));
        gl.tex_image_2d_with_u32_and_u32_and_html_image_element(GL::TEXTURE_2D, 0, GL::RGBA as i32, GL::RGBA, GL::UNSIGNED_BYTE, img)
            .map_err(|_| "upload")?;
        // Mip levels: the shader reads a coarse one to soften the edge of the satellites' view.
        gl.generate_mipmap(GL::TEXTURE_2D);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MAG_FILTER, GL::LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_S, GL::REPEAT as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
        self.clouds.retain(|(k, _)| *k != t);
        self.clouds.push((t, tex));
        self.clouds.sort_by_key(|(k, _)| *k);
        while self.clouds.len() > 12 {
            let (_, old) = self.clouds.remove(0);
            gl.delete_texture(Some(&old));
        }
        Ok(())
    }

    /// Uploads the rain radar picture in place of the last one.
    pub fn set_radar(&mut self, img: &HtmlImageElement) -> Result<(), String> {
        if img.natural_width() > self.max_tex {
            return Err("wider than this graphics card takes".into());
        }
        let gl = &self.gl;
        let tex = gl.create_texture().ok_or("no texture")?;
        gl.bind_texture(GL::TEXTURE_2D, Some(&tex));
        // Colours times coverage, so the edge of a shower doesn't blend towards black.
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
        let up =
            gl.tex_image_2d_with_u32_and_u32_and_html_image_element(GL::TEXTURE_2D, 0, GL::RGBA as i32, GL::RGBA, GL::UNSIGNED_BYTE, img);
        gl.pixel_storei(GL::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        if up.is_err() {
            gl.delete_texture(Some(&tex));
            return Err("upload".into());
        }
        gl.generate_mipmap(GL::TEXTURE_2D);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR_MIPMAP_LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MAG_FILTER, GL::LINEAR as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_S, GL::CLAMP_TO_EDGE as i32);
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
        self.clear_radar();
        self.radar = Some(tex);
        Ok(())
    }

    pub fn clear_radar(&mut self) {
        if let Some(old) = self.radar.take() {
            self.gl.delete_texture(Some(&old));
        }
    }

    /// Cloud times already on the GPU.
    pub fn cloud_times(&self) -> Vec<i64> {
        self.clouds.iter().map(|(k, _)| *k).collect()
    }

    pub fn has_day(&self) -> bool {
        self.day.is_some()
    }

    /// All sizes in device pixels. (gx, gy) is the globe's own centre, which sits
    /// below the screen centre when the camera is tilted.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(&self, w: u32, h: u32, gx: f64, gy: f64, r: f64, m: &Mat3, sun: Vec3, mode: i32, time_s: f64) {
        let gl = &self.gl;
        gl.viewport(0, 0, w as i32, h as i32);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(GL::COLOR_BUFFER_BIT);
        gl.use_program(Some(&self.prog));
        gl.uniform2f(self.loc("u_res"), w as f32, h as f32);
        gl.uniform2f(self.loc("u_center"), gx as f32, gy as f32);
        gl.uniform1f(self.loc("u_r"), r as f32);
        gl.uniform3f(self.loc("u_row0"), m[0][0] as f32, m[0][1] as f32, m[0][2] as f32);
        gl.uniform3f(self.loc("u_row1"), m[1][0] as f32, m[1][1] as f32, m[1][2] as f32);
        gl.uniform3f(self.loc("u_row2"), m[2][0] as f32, m[2][1] as f32, m[2][2] as f32);
        gl.uniform3f(self.loc("u_sun"), sun[0] as f32, sun[1] as f32, sun[2] as f32);
        gl.uniform1f(self.loc("u_time"), time_s as f32);
        gl.uniform1i(self.loc("u_mode"), mode);
        gl.active_texture(GL::TEXTURE0);
        gl.bind_texture(GL::TEXTURE_2D, self.day.as_ref());
        gl.uniform1i(self.loc("u_day"), 0);
        gl.active_texture(GL::TEXTURE1);
        gl.bind_texture(GL::TEXTURE_2D, self.night.as_ref());
        gl.uniform1i(self.loc("u_night"), 1);
        gl.uniform1f(self.loc("u_has_day"), if self.day.is_some() { 1.0 } else { 0.0 });
        gl.uniform1f(self.loc("u_has_night"), if self.night.is_some() { 1.0 } else { 0.0 });
        let cloud = self.cloud.and_then(|t| self.clouds.iter().find(|(k, _)| *k == t)).map(|(_, x)| x);
        gl.active_texture(GL::TEXTURE2);
        gl.bind_texture(GL::TEXTURE_2D, cloud);
        gl.uniform1i(self.loc("u_clouds"), 2);
        gl.uniform1f(self.loc("u_has_clouds"), if cloud.is_some() { 1.0 } else { 0.0 });
        let low = fx_low();
        self.tend_relief(low);
        let relief = self.relief.borrow();
        let relief = if low { None } else { relief.as_ref() };
        gl.active_texture(GL::TEXTURE3);
        gl.bind_texture(GL::TEXTURE_2D, relief);
        gl.uniform1i(self.loc("u_relief"), 3);
        gl.uniform1f(self.loc("u_has_relief"), if relief.is_some() { 1.0 } else { 0.0 });
        gl.active_texture(GL::TEXTURE4);
        gl.bind_texture(GL::TEXTURE_2D, self.radar.as_ref());
        gl.uniform1i(self.loc("u_radar"), 4);
        gl.uniform1f(self.loc("u_has_radar"), if self.radar.is_some() { 1.0 } else { 0.0 });
        let [west, south, east, north] = globe_core::model::RADAR_BOX;
        gl.uniform4f(self.loc("u_radar_box"), west as f32, south as f32, east as f32, north as f32);
        gl.uniform1f(self.loc("u_fx"), if low { 0.0 } else { 1.0 });
        gl.uniform1f(self.loc("u_atlas"), if crate::theme::atlas() { 1.0 } else { 0.0 });
        gl.draw_arrays(GL::TRIANGLES, 0, 3);
        gl.active_texture(GL::TEXTURE0);
    }

    /// Starts building the relief picture once the day picture is up (so it
    /// never slows the first view), and uploads it when it is ready.
    fn tend_relief(&self, low: bool) {
        if let Some(px) = self.relief_inbox.borrow_mut().take() {
            let gl = &self.gl;
            if let Some(t) = gl.create_texture() {
                gl.bind_texture(GL::TEXTURE_2D, Some(&t));
                let ok = gl
                    .tex_image_2d_with_i32_and_i32_and_i32_and_format_and_type_and_opt_u8_array(
                        GL::TEXTURE_2D,
                        0,
                        GL::RGBA as i32,
                        RELIEF_W as i32,
                        RELIEF_H as i32,
                        0,
                        GL::RGBA,
                        GL::UNSIGNED_BYTE,
                        Some(&px),
                    )
                    .is_ok();
                if ok {
                    gl.generate_mipmap(GL::TEXTURE_2D);
                    gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR_MIPMAP_LINEAR as i32);
                    gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MAG_FILTER, GL::LINEAR as i32);
                    gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_S, GL::REPEAT as i32);
                    gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_WRAP_T, GL::CLAMP_TO_EDGE as i32);
                    if let Some(old) = self.relief.borrow_mut().replace(t) {
                        gl.delete_texture(Some(&old));
                    }
                } else {
                    gl.delete_texture(Some(&t));
                }
            }
        }
        let now = js_sys::Date::now();
        if low || self.day.is_none() || self.relief.borrow().is_some() || now < self.relief_at.get() {
            return;
        }
        // Not while the start-up screen is up: decoding 64 tiles and building
        // the picture would hold up its last steps on a slow computer.
        // Nor before the page has finished loading: its 64 pictures would hold up the
        // page's load event on a slow computer.
        if web_sys::window()
            .and_then(|w| w.document())
            .is_some_and(|d| d.get_element_by_id("boot").is_some() || d.ready_state() != "complete")
        {
            return;
        }
        // A failed build is tried again a few times, a minute apart.
        let tries = self.relief_tries.get();
        if tries >= 3 {
            return;
        }
        self.relief_tries.set(tries + 1);
        self.relief_at.set(f64::INFINITY);
        let (inbox, back) = (self.relief_inbox.clone(), self.relief_at.clone());
        wasm_bindgen_futures::spawn_local(async move {
            match build_relief(RELIEF_Z).await {
                Ok(px) => *inbox.borrow_mut() = Some(px),
                Err(e) => {
                    web_sys::console::warn_1(&format!("Relief: {e}").into());
                    back.set(js_sys::Date::now() + 60_000.0);
                }
            }
        });
    }
}

// ---- Relief ----

/// Size of the whole-world relief picture (plate carrée, like the day picture).
pub const RELIEF_W: u32 = 2048;
pub const RELIEF_H: u32 = 1024;
/// Terrain tile zoom it is built from: 8 x 8 tiles of 256 pixels, about 20 km a pixel.
const RELIEF_Z: u32 = 3;
/// Slopes are stored times this, around 128.
const SLOPE_SCALE: f64 = 1000.0;
/// Heights are stored as 128 + h * 127 / this (metres).
const HEIGHT_SCALE: f64 = 8000.0;

/// Fetches the terrain tiles of one zoom level through our server and makes
/// the relief picture from them.
async fn build_relief(z: u32) -> Result<Vec<u8>, String> {
    let t0 = js_sys::Date::now();
    let n = 1u32 << z;
    let mut started = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let path = format!("/tiles/terrain/{z}/{x}/{y}.png");
            started.push(((x, y), path.clone(), crate::net::start_image(&path)));
        }
    }
    let mut tiles: Vec<Option<Vec<f32>>> = vec![None; (n * n) as usize];
    let mut got = 0;
    for ((x, y), path, go) in started {
        let Ok(go) = go else { continue };
        if let Ok(img) = crate::net::image_of(go, &path).await {
            if let Some(h) = crate::ground::heights_of(&img) {
                tiles[(y * n + x) as usize] = Some(h);
                got += 1;
            }
        }
    }
    if got * 4 < n * n * 3 {
        return Err(format!("only {got} of {} terrain tiles loaded", n * n));
    }
    let t1 = js_sys::Date::now();
    let heights = mercator_to_plate(&tiles, n, RELIEF_W as usize, RELIEF_H as usize);
    let px = relief_pixels(&heights, RELIEF_W as usize, RELIEF_H as usize);
    // Timing for the CI feature test (console.debug only).
    web_sys::console::debug_1(&format!("timing: relief tiles {:.0} ms, picture {:.0} ms", t1 - t0, js_sys::Date::now() - t1).into());
    Ok(px)
}

/// Resamples Web Mercator terrain tiles (n x n, 256 pixels each, row by row)
/// into a plate carrée height grid w x h, north row first. Missing tiles read 0.
pub fn mercator_to_plate(tiles: &[Option<Vec<f32>>], n: u32, w: usize, h: usize) -> Vec<f32> {
    let size = n as f64 * 256.0;
    let at = |px: i64, py: i64| -> f32 {
        let px = px.rem_euclid(size as i64);
        let py = py.clamp(0, size as i64 - 1);
        let (tx, ty) = ((px / 256) as u32, (py / 256) as u32);
        match tiles.get((ty * n + tx) as usize).and_then(|t| t.as_ref()) {
            Some(t) => {
                let v = t[(py % 256) as usize * 256 + (px % 256) as usize];
                if v.is_finite() {
                    v
                } else {
                    0.0
                }
            }
            None => 0.0,
        }
    };
    let mut out = vec![0.0f32; w * h];
    let max_lat = 85.0511f64.to_radians();
    for j in 0..h {
        let lat = (90.0 - (j as f64 + 0.5) / h as f64 * 180.0).to_radians().clamp(-max_lat, max_lat);
        let my = (1.0 - (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln() / std::f64::consts::PI) / 2.0 * size - 0.5;
        let (y0, fy) = (my.floor(), my - my.floor());
        for i in 0..w {
            let mx = (i as f64 + 0.5) / w as f64 * size - 0.5;
            let (x0, fx) = (mx.floor(), mx - mx.floor());
            let (x0, y0i) = (x0 as i64, y0 as i64);
            let a = at(x0, y0i) as f64 * (1.0 - fx) + at(x0 + 1, y0i) as f64 * fx;
            let b = at(x0, y0i + 1) as f64 * (1.0 - fx) + at(x0 + 1, y0i + 1) as f64 * fx;
            out[j * w + i] = (a * (1.0 - fy) + b * fy) as f32;
        }
    }
    out
}

/// The relief picture's pixels (RGBA) from a plate carrée height grid: red and
/// green are the slopes east and north, blue the height, all around 128.
pub fn relief_pixels(hs: &[f32], w: usize, h: usize) -> Vec<u8> {
    const R: f64 = 6_371_000.0;
    let mut px = vec![0u8; w * h * 4];
    let enc = |v: f64| (128.0 + v).round().clamp(0.0, 255.0) as u8;
    let dy = std::f64::consts::PI * R / h as f64;
    for j in 0..h {
        let lat = (90.0 - (j as f64 + 0.5) / h as f64 * 180.0).to_radians();
        let dx = (2.0 * std::f64::consts::PI * R * lat.cos() / w as f64).max(dy * 0.05);
        let (jn, js) = (j.saturating_sub(1), (j + 1).min(h - 1));
        for i in 0..w {
            let (ie, iw) = ((i + 1) % w, (i + w - 1) % w);
            let hc = hs[j * w + i] as f64;
            let sx = (hs[j * w + ie] as f64 - hs[j * w + iw] as f64) / (2.0 * dx);
            let sy = (hs[jn * w + i] as f64 - hs[js * w + i] as f64) / (((js - jn).max(1)) as f64 * dy);
            let o = (j * w + i) * 4;
            px[o] = enc(sx * SLOPE_SCALE);
            px[o + 1] = enc(sy * SLOPE_SCALE);
            px[o + 2] = enc(hc * 127.0 / HEIGHT_SCALE);
            px[o + 3] = 255;
        }
    }
    px
}

// ---- The effects switch ----

thread_local! {
    /// (when last read in ms, fewer effects, calm motion)
    static FX: Cell<(f64, bool, bool)> = const { Cell::new((-1.0e12, false, false)) };
}

fn read_fx() -> (bool, bool) {
    let Some(win) = web_sys::window() else { return (false, false) };
    let doc = win.document();
    let class = |c: &str| {
        doc.as_ref().is_some_and(|d| {
            d.document_element().is_some_and(|e| e.class_list().contains(c)) || d.body().is_some_and(|b| b.class_list().contains(c))
        })
    };
    let stored = win.local_storage().ok().flatten().and_then(|s| s.get_item("globe.fx").ok().flatten()).unwrap_or_default();
    let low = class("fx-low") || class("fxlow") || class("reduce-effects") || stored == "low" || stored == "off";
    // The OS "reduce motion" setting, read through matchMedia.
    let calm = js_sys::Reflect::get(&win, &JsValue::from_str("matchMedia"))
        .ok()
        .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
        .and_then(|f| f.call1(&win, &JsValue::from_str("(prefers-reduced-motion: reduce)")).ok())
        .and_then(|m| js_sys::Reflect::get(&m, &JsValue::from_str("matches")).ok())
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    (low, calm || class("calm-motion"))
}

fn fx_state() -> (bool, bool) {
    let now = js_sys::Date::now();
    FX.with(|c| {
        let (at, low, calm) = c.get();
        if now - at < 1000.0 {
            return (low, calm);
        }
        let (low, calm) = read_fx();
        c.set((now, low, calm));
        (low, calm)
    })
}

/// True when the page asks for fewer effects: the root or body has the class
/// `fx-low` (or `fxlow`, set by the Reduce effects button, or `reduce-effects`), or local storage "globe.fx" is "low". Then
/// the relief picture, rim glow, specular shine and light glows are skipped.
pub fn fx_low() -> bool {
    fx_state().0
}

/// True when the OS asks for reduced motion (or the page sets `calm-motion`):
/// blinking lights stay steady.
pub fn calm_motion() -> bool {
    fx_state().1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relief_resamples_and_encodes() {
        // One zoom-0 tile: a ramp rising 100 m a pixel eastward, flat north-south.
        let t: Vec<f32> = (0..256 * 256).map(|k| ((k % 256) * 100) as f32).collect();
        let hs = mercator_to_plate(&[Some(t)], 1, 64, 32);
        assert_eq!(hs.len(), 64 * 32);
        // West edge low, east side high, same on every row.
        assert!(hs[16 * 64 + 2] < 2000.0 && hs[16 * 64 + 60] > 20000.0, "{} {}", hs[16 * 64 + 2], hs[16 * 64 + 60]);
        assert!((hs[5 * 64 + 30] - hs[25 * 64 + 30]).abs() < 1.0);
        let px = relief_pixels(&hs, 64, 32);
        assert_eq!(px.len(), 64 * 32 * 4);
        let o = (16 * 64 + 30) * 4;
        assert!(px[o] > 128, "rises to the east");
        assert_eq!(px[o + 1], 128, "flat north-south");
        assert!(px[o + 2] > 128 && px[o + 3] == 255);
        // Sea floor reads below 128.
        let sea = relief_pixels(&[-4000.0; 4], 2, 2);
        assert!(sea[2] < 128 && sea[2] > 40);
        // A missing tile reads as sea level, not garbage.
        assert!(mercator_to_plate(&[None], 1, 8, 4).iter().all(|v| *v == 0.0));
    }
}
