// The Northern Lights mark: three thin ribbons of light, green to cyan to
// violet, drawn in code (no image files). Used in the start-up screen, the top
// bar of every look and the classic look's corner.
const NS = "http://www.w3.org/2000/svg";
let n = 0;

/** A small inline SVG of the mark, `w` pixels wide. */
export function markSvg(w = 22) {
  const id = `nlg${n++}`;
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 22 14");
  svg.setAttribute("width", String(w));
  svg.setAttribute("height", String(Math.round((w * 14) / 22)));
  svg.setAttribute("class", "nlmark");
  svg.setAttribute("aria-hidden", "true");
  const defs = document.createElementNS(NS, "defs");
  const g = document.createElementNS(NS, "linearGradient");
  g.setAttribute("id", id);
  g.setAttribute("x1", "0");
  g.setAttribute("x2", "1");
  for (const [o, c] of [["0", "#5be3a1"], ["0.55", "#36dcff"], ["1", "#b48cff"]]) {
    const s = document.createElementNS(NS, "stop");
    s.setAttribute("offset", o);
    s.setAttribute("stop-color", c);
    g.append(s);
  }
  defs.append(g);
  svg.append(defs);
  const ribbons = [
    ["M1 8 Q 6 1 11 6 T 21 3", 1],
    ["M1 11 Q 6 4.5 11 9 T 21 6.5", 0.62],
    ["M1 13.2 Q 6 8 11 11.6 T 21 9.6", 0.32],
  ];
  for (const [d, op] of ribbons) {
    const p = document.createElementNS(NS, "path");
    p.setAttribute("d", d);
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", `url(#${id})`);
    p.setAttribute("stroke-width", "1.7");
    p.setAttribute("stroke-linecap", "round");
    p.setAttribute("opacity", String(op));
    svg.append(p);
  }
  return svg;
}

/** The mark and the name, as one element (`upper` for the command look). */
export function wordmark(cls, upper) {
  const w = document.createElement("span");
  w.className = cls;
  w.append(markSvg(cls === "btitle" ? 24 : 20));
  const name = document.createElement("span");
  name.className = "nlname";
  name.textContent = upper ? "NORTHERN LIGHTS" : "Northern Lights";
  w.append(name);
  return w;
}

/** The classic look's corner: the mark in place of the old dot. */
export function brandClassic() {
  const logo = document.querySelector(".hud-root .brand .logo");
  if (logo && !logo.querySelector("svg")) logo.replaceChildren(markSvg(20));
}
