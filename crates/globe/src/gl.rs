//! The Earth itself, drawn on the GPU (WebGL2): a sphere ray-cast per pixel,
//! NASA day and night pictures mixed by where the sun is, an atmosphere glow,
//! and the sensor looks (night vision, thermal, CRT, tactical) as colour grades.

use globe_core::geo::{Mat3, Vec3};
use wasm_bindgen::JsCast;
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
uniform float u_time;
uniform int u_mode;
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
  }
  return c;
}

vec3 tex(sampler2D s, vec2 uv) {
  // Pick derivatives that don't jump at the date line, so no seam shows.
  vec2 uvB = vec2(fract(uv.x + 0.5), uv.y);
  vec2 dxA = dFdx(uv), dyA = dFdy(uv), dxB = dFdx(uvB), dyB = dFdy(uvB);
  bool useB = fwidth(uv.x) > fwidth(uvB.x) + 1e-6;
  return textureGrad(s, uv, useB ? dxB : dxA, useB ? dyB : dyA).rgb;
}

void main() {
  vec2 f = gl_FragCoord.xy;
  vec2 p = vec2(f.x - u_center.x, f.y - (u_res.y - u_center.y)) / u_r;
  float d = dot(p, p);
  if (d > 1.0) {
    // Space: the atmosphere's halo, bright on the sunlit side, and faint stars.
    float e = sqrt(d) - 1.0;
    vec3 rim = normalize(p.x * u_row0 + p.y * u_row1);
    float lit = smoothstep(-0.45, 0.55, dot(rim, u_sun));
    float glow = (exp(-e * 14.0) * 0.55 + exp(-e * 55.0) * 0.4) * (0.28 + 0.95 * lit);
    vec3 hue = mix(vec3(0.05, 0.25, 0.7), vec3(0.35, 0.8, 1.0), lit);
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
  vec3 lit = dayc * (0.22 + 0.9 * max(sunD, 0.0));
  // City lights: warm, a touch brighter where they are densest.
  float glowL = dot(nightc, vec3(0.333));
  vec3 cities = pow(nightc, vec3(1.25)) * vec3(1.0, 0.76, 0.46) * (1.7 + 1.3 * smoothstep(0.35, 0.9, glowL));
  vec3 dark = dayc * 0.06 + cities;
  vec3 col = mix(dark, lit, dayMix);
  // Clouds from the infrared satellite pictures: cold, bright tops show white,
  // lit by the sun on the day side and dim grey at night.
  if (u_has_clouds > 0.5) {
    vec4 cc = texture(u_clouds, uv);
    float cl = smoothstep(0.32, 0.82, dot(cc.rgb, vec3(0.333))) * cc.a;
    vec3 cloudc = vec3(0.93, 0.95, 0.97) * (0.05 + 0.95 * smoothstep(-0.12, 0.3, sunD));
    col = mix(col, cloudc, cl * 0.82);
  }
  // Sun glint on open water.
  vec3 sv = vec3(dot(u_row0, u_sun), dot(u_row1, u_sun), dot(u_row2, u_sun));
  vec3 hv = normalize(sv + vec3(0.0, 0.0, 1.0));
  float water = u_has_day * step(max(src0.r, src0.g) * 1.08, src0.b) * (1.0 - smoothstep(0.18, 0.35, dot(src0, vec3(0.333))));
  col += vec3(1.0, 0.93, 0.8) * pow(max(dot(v, hv), 0.0), 90.0) * water * 0.55 * dayMix;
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
    max_tex: u32,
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
            "u_time",
            "u_mode",
        ];
        let u = names.iter().filter_map(|n| gl.get_uniform_location(&prog, n).map(|l| (n.to_string(), l))).collect();
        let vao = gl.create_vertex_array();
        gl.bind_vertex_array(vao.as_ref());
        let max_tex = gl.get_parameter(GL::MAX_TEXTURE_SIZE).ok().and_then(|v| v.as_f64()).unwrap_or(4096.0) as u32;
        Ok(EarthGl { gl, prog, u, day: None, night: None, clouds: vec![], cloud: None, max_tex: max_tex.min(16384) })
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
        gl.tex_parameteri(GL::TEXTURE_2D, GL::TEXTURE_MIN_FILTER, GL::LINEAR as i32);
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
        gl.draw_arrays(GL::TRIANGLES, 0, 3);
    }
}
