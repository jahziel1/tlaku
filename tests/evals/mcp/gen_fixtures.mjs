// Genera los fixtures de las evaluaciones (PNG y SVG pequeños, hechos aquí con fórmulas propias;
// nada de terceros). Es determinista: `node gen_fixtures.mjs` reescribe `fixtures/`.
import { deflateSync } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const OUT = join(dirname(fileURLToPath(import.meta.url)), "fixtures");
mkdirSync(OUT, { recursive: true });

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(buf) {
  let c = 0xffffffff;
  for (const b of buf) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  const td = Buffer.concat([Buffer.from(type), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}
/** PNG en escala de grises de 8 bits; `f(x, y)` devuelve 0..255. */
function png(w, h, f) {
  const raw = Buffer.alloc((w + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w + 1)] = 0;
    for (let x = 0; x < w; x++) raw[y * (w + 1) + 1 + x] = Math.max(0, Math.min(255, f(x, y) | 0));
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 0;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
const write = (name, data) => writeFileSync(join(OUT, name), data);

// Corazón (negro sobre blanco): curva implícita (x²+y²-1)³ - x²y³ <= 0.
write(
  "heart.png",
  png(300, 270, (px, py) => {
    const x = (px - 150) / 110;
    const y = (135 - py) / 110 + 0.1;
    const v = Math.pow(x * x + y * y - 1, 3) - x * x * y * y * y;
    return v <= 0 ? 0 : 255;
  }),
);

// Casa con una puerta y una ventana redonda que son huecos.
function inPoly(pts, x, y) {
  let ins = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [xi, yi] = pts[i];
    const [xj, yj] = pts[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) ins = !ins;
  }
  return ins;
}
const house = [
  [30, 150],
  [150, 30],
  [270, 150],
  [270, 270],
  [30, 270],
];
write(
  "house.png",
  png(300, 300, (x, y) => {
    if (!inPoly(house, x, y)) return 255;
    if (x > 125 && x < 175 && y > 200) return 255; // puerta
    if ((x - 150) ** 2 + (y - 140) ** 2 < 22 * 22) return 255; // ventana
    return 0;
  }),
);

// Forma orgánica con un agujero (para la tarea en español).
write(
  "forma.png",
  png(320, 240, (x, y) => {
    const dx = x - 160;
    const dy = y - 120;
    const th = Math.atan2(dy, dx);
    const r = 80 + 14 * Math.sin(3 * th) + 6 * Math.cos(5 * th);
    const d = Math.hypot(dx, dy);
    if (d > r) return 255;
    if (Math.hypot(dx + 20, dy - 5) < 18) return 255;
    return 0;
  }),
);

// «Foto»: degradado suave con ruido suave, muchos tonos de gris.
write(
  "photo.png",
  png(200, 150, (x, y) => {
    const g = 40 + 170 * (0.5 + 0.5 * Math.sin(x / 23) * Math.cos(y / 17));
    return g + 25 * Math.sin((x + y) / 5);
  }),
);

// SVG en milímetros.
const svg = (w, h, body) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${w}mm" height="${h}mm" viewBox="0 0 ${w} ${h}">\n${body}\n</svg>\n`;
const cut = 'fill="none" stroke="#ff0000" stroke-width="0.1"';

// 87,5 x 42 mm: pentágono irregular (caja exacta).
write("part.svg", svg(87.5, 42, `<path d="M0 0 L87.5 0 L87.5 30 L60 42 L0 42 Z" ${cut}/>`));

// Placa 40 x 30 con un agujero de 10 mm (subtrazados; el agujero en sentido contrario).
write(
  "plate-hole.svg",
  svg(
    40,
    30,
    `<path d="M0 0 L40 0 L40 30 L0 30 Z M15 15 A5 5 0 1 0 25 15 A5 5 0 1 0 15 15 Z" fill-rule="evenodd" ${cut}/>`,
  ),
);

// Contorno abierto (falta el lado izquierdo) y un círculo cerrado.
write(
  "open.svg",
  svg(
    80,
    30,
    `<path d="M0 0 L50 0 L50 30 L0 30" ${cut}/>\n<circle cx="65" cy="15" r="10" ${cut}/>`,
  ),
);

// Rectángulo de 350 x 80 mm (no cabe en una cama de 300 x 200).
write("wide.svg", svg(350, 80, `<rect x="0" y="0" width="350" height="80" ${cut}/>`));

// Pesas: dos cuadrados de 20 mm unidos por un puente de 0,3 mm.
write(
  "dumbbell.svg",
  svg(
    50,
    20,
    `<path d="M0 0 L20 0 L20 9.85 L30 9.85 L30 0 L50 0 L50 20 L30 20 L30 10.15 L20 10.15 L20 20 L0 20 Z" ${cut}/>`,
  ),
);

// Dos cuadrados idénticos uno sobre otro y un círculo.
write(
  "dup.svg",
  svg(
    70,
    30,
    `<rect x="0" y="0" width="30" height="30" ${cut}/>\n<rect x="0" y="0" width="30" height="30" ${cut}/>\n<circle cx="55" cy="15" r="12" ${cut}/>`,
  ),
);

// Logotipo pequeño de 40 mm de ancho: círculo con una estrella dentro (dos objetos).
const star = Array.from({ length: 10 }, (_, i) => {
  const a = (Math.PI / 5) * i - Math.PI / 2;
  const r = i % 2 ? 7 : 16;
  return `${(20 + r * Math.cos(a)).toFixed(3)} ${(20 + r * Math.sin(a)).toFixed(3)}`;
});
write(
  "logo.svg",
  svg(
    40,
    40,
    `<circle cx="20" cy="20" r="20" ${cut}/>\n<path d="M${star.join(" L")} Z" ${cut}/>`,
  ),
);

console.log("fixtures escritos en", OUT);
