// Unpacks God's Eye View's fleet models (GLB with EXT_meshopt_compression and
// KHR_mesh_quantization, or Draco) into one plain format the globe can draw
// with no decoder: web/models/<name>.gmesh. Runs in CI only (see
// .github/workflows/gev-models.yml); the output is committed with its MIT credit.
//
// .gmesh, little-endian:
//   "GMS1", u32 vertex count, u32 index count, f32[6] bounds (min xyz, max xyz),
//   f32[3] position per vertex, i8[4] normal per vertex, u8[4] colour per vertex,
//   u32 index per index. Model frame as in glTF: y up, nose toward -x, metres.
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer';
import draco3d from 'draco3dgltf';
import fs from 'node:fs';
import path from 'node:path';

const [src, out] = process.argv.slice(2);
await MeshoptDecoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({
  'meshopt.decoder': MeshoptDecoder,
  'draco3d.decoder': await draco3d.createDecoderModule(),
});

function mul(a, b) {
  const o = new Array(16).fill(0);
  for (let c = 0; c < 4; c++) for (let r = 0; r < 4; r++) for (let k = 0; k < 4; k++) o[c * 4 + r] += a[k * 4 + r] * b[c * 4 + k];
  return o;
}
const apply = (m, p, w) => [0, 1, 2].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r] * w);
const toLinear = (c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
const toSrgb = (c) => (c <= 0.0031308 ? c * 12.92 : 1.055 * c ** (1 / 2.4) - 0.055);

async function convert(file) {
  const doc = await io.read(file);
  const pos = [], nrm = [], col = [], idx = [];
  const visit = (node, parent) => {
    const m = mul(parent, node.getMatrix());
    const mesh = node.getMesh();
    if (mesh) {
      for (const prim of mesh.listPrimitives()) {
        if (prim.getMode() !== 4) continue;
        const P = prim.getAttribute('POSITION');
        if (!P) continue;
        const N = prim.getAttribute('NORMAL');
        const C = prim.getAttribute('COLOR_0');
        const mat = prim.getMaterial();
        const f = mat ? mat.getBaseColorFactor() : [0.8, 0.8, 0.8, 1];
        const base = pos.length / 3;
        const t = [], e = [], n3 = [];
        for (let i = 0; i < P.getCount(); i++) {
          const p = apply(m, P.getElement(i, t), 1);
          pos.push(...p);
          let n = N ? apply(m, N.getElement(i, n3), 0) : [0, 1, 0];
          const l = Math.hypot(...n) || 1;
          nrm.push(...n.map((x) => Math.round((x / l) * 127)), 0);
          let c = C ? C.getElement(i, e) : [1, 1, 1, 1];
          // Vertex colours and factors are linear in glTF; the shader works in sRGB.
          const rgb = [0, 1, 2].map((k) => Math.round(Math.min(1, toSrgb(Math.max(0, c[k] * f[k]))) * 255));
          col.push(...rgb, 255);
        }
        const I = prim.getIndices();
        if (I) for (let i = 0; i < I.getCount(); i++) idx.push(base + I.getScalar(i));
        else for (let i = 0; i < P.getCount(); i++) idx.push(base + i);
      }
    }
    for (const ch of node.listChildren()) visit(ch, m);
  };
  const id = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  for (const scene of doc.getRoot().listScenes()) for (const node of scene.listChildren()) visit(node, id);
  const v = pos.length / 3;
  if (!v) throw new Error('no triangles');
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < v; i++) for (let k = 0; k < 3; k++) { lo[k] = Math.min(lo[k], pos[i * 3 + k]); hi[k] = Math.max(hi[k], pos[i * 3 + k]); }
  const buf = Buffer.alloc(12 + 24 + v * 12 + v * 4 + v * 4 + idx.length * 4);
  let o = 0;
  buf.write('GMS1', 0); o = 4;
  buf.writeUInt32LE(v, o); o += 4;
  buf.writeUInt32LE(idx.length, o); o += 4;
  for (const x of [...lo, ...hi]) { buf.writeFloatLE(x, o); o += 4; }
  for (const x of pos) { buf.writeFloatLE(x, o); o += 4; }
  for (const x of nrm) { buf.writeInt8(x, o); o += 1; }
  for (const x of col) { buf.writeUInt8(x, o); o += 1; }
  for (const x of idx) { buf.writeUInt32LE(x, o); o += 4; }
  return { buf, v, tris: idx.length / 3, lo, hi };
}

const list = [];
const walk = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const p = path.join(d, e.name); if (e.isDirectory()) walk(p); else if (p.endsWith('.glb')) list.push(p); } };
walk(src);
list.sort();
fs.mkdirSync(out, { recursive: true });
const report = [];
let ok = 0;
for (const f of list) {
  const name = path.basename(f, '.glb');
  const group = path.relative(src, path.dirname(f)).split(path.sep).pop() || 'stations';
  try {
    const r = await convert(f);
    fs.writeFileSync(path.join(out, `${name}.gmesh`), r.buf);
    report.push(`${group}/${name}: ${r.v} vertices, ${r.tris} triangles, ${(r.buf.length / 1024).toFixed(0)} KB, size ${r.hi.map((h, k) => (h - r.lo[k]).toFixed(1)).join(' x ')} m`);
    ok++;
  } catch (e) {
    report.push(`${group}/${name}: FAILED ${e.message}`);
  }
}
fs.writeFileSync(path.join(out, 'REPORT.txt'), report.join('\n') + '\n');
console.log(report.join('\n'));
console.log(`converted ${ok} of ${list.length}`);
