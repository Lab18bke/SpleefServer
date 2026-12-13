import { PNG } from "pngjs";
import { writeFileSync, mkdirSync } from "node:fs";

const GRID = 32;
const SCALE = 32;
const pixels = Array.from({ length: GRID }, () => Array(GRID).fill(null));

const hash = (x, y, seed) => {
  let h = (x * 374761393 + y * 668265263 + seed * 2147483647) >>> 0;
  h = ((h ^ (h >>> 13)) * 1274126177) >>> 0;
  return ((h ^ (h >>> 16)) >>> 0) / 4294967295;
};

const inside = (polygon, x, y) => {
  let result = false;
  for (let i = 0, j = polygon.length - 1; i < polygon.length; j = i++) {
    const [xi, yi] = polygon[i];
    const [xj, yj] = polygon[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) result = !result;
  }
  return result;
};

const top = [[16, 1.5], [29.5, 8.5], [16, 15.5], [2.5, 8.5]];
const left = [[2.5, 8.5], [16, 15.5], [16, 30.5], [2.5, 23.5]];
const right = [[16, 15.5], [29.5, 8.5], [29.5, 23.5], [16, 30.5]];

const grass = [[86, 168, 54], [104, 186, 64], [124, 204, 78], [74, 148, 46]];
const dirt = [[134, 96, 67], [151, 109, 77], [112, 79, 55], [166, 125, 90]];
const metal = [[58, 63, 74], [66, 72, 84], [50, 54, 64]];

const pick = (palette, x, y, seed) => palette[Math.floor(hash(x, y, seed) * palette.length) % palette.length];
const shade = ([r, g, b], factor) => [Math.round(r * factor), Math.round(g * factor), Math.round(b * factor)];

for (let y = 0; y < GRID; y++) {
  for (let x = 0; x < GRID; x++) {
    const cx = x + 0.5;
    const cy = y + 0.5;
    if (inside(top, cx, cy)) {
      pixels[y][x] = pick(grass, x, y, 1);
    } else if (inside(left, cx, cy)) {
      const v = cy - (8.5 + ((cx - 2.5) * 7) / 13.5);
      const fringe = v < 2.2 || (v < 3.6 && hash(x, 0, 7) > 0.45);
      pixels[y][x] = shade(fringe ? pick(grass, x, y, 2) : pick(dirt, x, y, 3), 0.86);
    } else if (inside(right, cx, cy)) {
      const v = cy - (15.5 - ((cx - 16) * 7) / 13.5);
      const u = cx - 16;
      let color;
      if (v < 2.2 || (v < 3.4 && hash(x, 1, 9) > 0.5)) {
        color = pick(grass, x, y, 4);
      } else {
        color = pick(metal, x, y, 5);
        const bay = [4.2, 7.6, 11].find((start) => v >= start && v < start + 2.4);
        if (bay !== undefined && u > 1.2 && u < 12.6) {
          color = [30, 33, 40];
          if (u > 9.6 && u < 11.4) {
            const leds = [[90, 255, 120], [90, 255, 120], [255, 196, 64]];
            color = leds[[4.2, 7.6, 11].indexOf(bay)];
          } else if (u > 2 && u < 8.4 && Math.floor(u) % 2 === 0) {
            color = [44, 48, 58];
          }
        }
      }
      pixels[y][x] = shade(color, 0.7);
    }
  }
}

const outline = [16, 18, 22];
const filled = (x, y) => x >= 0 && y >= 0 && x < GRID && y < GRID && pixels[y][x] && pixels[y][x] !== outline;
const edges = [];
for (let y = 0; y < GRID; y++) {
  for (let x = 0; x < GRID; x++) {
    if (!pixels[y][x] && (filled(x - 1, y) || filled(x + 1, y) || filled(x, y - 1) || filled(x, y + 1))) edges.push([x, y]);
  }
}
for (const [x, y] of edges) pixels[y][x] = outline;

const size = GRID * SCALE;
const png = new PNG({ width: size, height: size });
for (let y = 0; y < size; y++) {
  for (let x = 0; x < size; x++) {
    const color = pixels[Math.floor(y / SCALE)][Math.floor(x / SCALE)];
    const index = (y * size + x) * 4;
    png.data[index] = color ? color[0] : 0;
    png.data[index + 1] = color ? color[1] : 0;
    png.data[index + 2] = color ? color[2] : 0;
    png.data[index + 3] = color ? 255 : 0;
  }
}
mkdirSync("src-tauri/icons", { recursive: true });
writeFileSync("src-tauri/icons/source.png", PNG.sync.write(png));
mkdirSync("public", { recursive: true });
const small = new PNG({ width: GRID * 4, height: GRID * 4 });
for (let y = 0; y < GRID * 4; y++) {
  for (let x = 0; x < GRID * 4; x++) {
    const color = pixels[Math.floor(y / 4)][Math.floor(x / 4)];
    const index = (y * GRID * 4 + x) * 4;
    small.data[index] = color ? color[0] : 0;
    small.data[index + 1] = color ? color[1] : 0;
    small.data[index + 2] = color ? color[2] : 0;
    small.data[index + 3] = color ? 255 : 0;
  }
}
writeFileSync("public/logo.png", PNG.sync.write(small));
