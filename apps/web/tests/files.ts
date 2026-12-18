// Small point-cloud files made on the spot, so no binary fixtures live in git.

/**
 * Rolling hills over a 100 m square: `n` points as a LAS 1.2 file with
 * colour. With `noiseEvery`, every so many points is a stray return 30 m up.
 */
export function lasHills(n: number, origin: [number, number, number] = [0, 0, 0], noiseEvery = 0, wkt?: string): Buffer {
  const header = Buffer.alloc(227);
  header.write("LASF", 0, "latin1");
  header[24] = 1;
  header[25] = 2;
  header.writeUInt16LE(227, 94);
  header.writeUInt32LE(227, 96);
  header[104] = 2; // point format 2: xyz, intensity, colour
  header.writeUInt16LE(26, 105);
  header.writeUInt32LE(n, 107);
  const scale = 0.001;
  for (let axis = 0; axis < 3; axis++) {
    header.writeDoubleLE(scale, 131 + axis * 8);
    header.writeDoubleLE(origin[axis], 155 + axis * 8);
  }
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];

  const body = Buffer.alloc(n * 26);
  let seed = 12345;
  const random = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed / 4294967296;
  };
  for (let i = 0; i < n; i++) {
    const x = random() * 100;
    const y = random() * 100;
    const ground = 6 * Math.sin(x * 0.08) * Math.cos(y * 0.07) + 2 * Math.sin(x * 0.31 + y * 0.23);
    const z = noiseEvery > 0 && i % noiseEvery === 0 ? ground + 30 : ground;
    const at = i * 26;
    const p = [x, y, z];
    for (let axis = 0; axis < 3; axis++) {
      body.writeInt32LE(Math.round(p[axis] / scale), at + axis * 4);
      min[axis] = Math.min(min[axis], p[axis] + origin[axis]);
      max[axis] = Math.max(max[axis], p[axis] + origin[axis]);
    }
    body.writeUInt16LE(Math.floor(random() * 65535), at + 12);
    body[at + 14] = 1 | (1 << 3);
    body[at + 15] = 2;
    const shade = Math.round(((ground + 8) / 16) * 200) + 40;
    body.writeUInt16LE(shade * 256, at + 20);
    body.writeUInt16LE((shade + 10) * 256, at + 22);
    body.writeUInt16LE((shade - 20) * 256, at + 24);
  }
  for (let axis = 0; axis < 3; axis++) {
    header.writeDoubleLE(max[axis], 179 + axis * 16);
    header.writeDoubleLE(min[axis], 187 + axis * 16);
  }
  if (wkt === undefined) return Buffer.concat([header, body]);
  // One record saying the coordinate system: OGC WKT ending in a zero byte.
  const data = Buffer.from(`${wkt}\0`, "latin1");
  const record = Buffer.alloc(54);
  record.write("LASF_Projection", 2, "latin1");
  record.writeUInt16LE(2112, 18);
  record.writeUInt16LE(data.length, 20);
  record.write("OGC WKT", 22, "latin1");
  header.writeUInt32LE(227 + 54 + data.length, 96);
  header.writeUInt32LE(1, 100);
  return Buffer.concat([header, record, data, body]);
}

/** `n` points on a slope as comma-separated text with a header row. */
export function csvSlope(n: number): Buffer {
  const rows = ["x,y,z,intensity"];
  for (let i = 0; i < n; i++) {
    const x = (i % 100) * 0.5;
    const y = Math.floor(i / 100) * 0.5;
    rows.push(`${x},${y},${(x * 0.1).toFixed(3)},${i % 255}`);
  }
  return Buffer.from(rows.join("\n"), "utf8");
}

/** A PNG image, `pixel` giving each pixel's red, green, blue and alpha (rows from the top). */
export function pngImage(width: number, height: number, pixel: (x: number, y: number) => [number, number, number, number]): Buffer {
  // eslint-disable-next-line @typescript-eslint/no-require-imports
  const zlib = require("node:zlib") as typeof import("node:zlib");
  const chunk = (type: string, data: Buffer) => {
    const head = Buffer.alloc(4);
    head.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(body) >>> 0);
    return Buffer.concat([head, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header[8] = 8; // bits a channel
  header[9] = 6; // red, green, blue and alpha
  const rows = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const at = y * (1 + width * 4);
    for (let x = 0; x < width; x++) rows.set(pixel(x, y), at + 1 + x * 4);
  }
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk("IHDR", header), chunk("IDAT", zlib.deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
}

/** Points with their classes as a LAS 1.2 file (point format 2, no colour). */
export function lasPoints(points: Array<[number, number, number]>, classes: number[]): Buffer {
  const n = points.length;
  const header = Buffer.alloc(227);
  header.write("LASF", 0, "latin1");
  header[24] = 1;
  header[25] = 2;
  header.writeUInt16LE(227, 94);
  header.writeUInt32LE(227, 96);
  header[104] = 2;
  header.writeUInt16LE(26, 105);
  header.writeUInt32LE(n, 107);
  const scale = 0.001;
  for (let axis = 0; axis < 3; axis++) header.writeDoubleLE(scale, 131 + axis * 8);
  const min = [Infinity, Infinity, Infinity];
  const max = [-Infinity, -Infinity, -Infinity];
  const body = Buffer.alloc(n * 26);
  points.forEach((p, i) => {
    const at = i * 26;
    for (let axis = 0; axis < 3; axis++) {
      body.writeInt32LE(Math.round(p[axis] / scale), at + axis * 4);
      min[axis] = Math.min(min[axis], p[axis]);
      max[axis] = Math.max(max[axis], p[axis]);
    }
    body[at + 14] = 1 | (1 << 3);
    body[at + 15] = classes[i] ?? 1;
  });
  for (let axis = 0; axis < 3; axis++) {
    header.writeDoubleLE(max[axis], 179 + axis * 16);
    header.writeDoubleLE(min[axis], 187 + axis * 16);
  }
  return Buffer.concat([header, body]);
}

/** A street: ground every half metre over 40 by 20 m, a pole 8 m tall at (10, 10) and a tree 6 m tall at (28, 10). */
export function lasStreet(): Buffer {
  const points: Array<[number, number, number]> = [];
  const classes: number[] = [];
  const add = (p: [number, number, number], c: number) => {
    points.push(p);
    classes.push(c);
  };
  for (let i = 0; i < 80; i++) for (let j = 0; j < 40; j++) add([i * 0.5, j * 0.5, 0], 2);
  for (let k = 1; k <= 80; k++) for (let a = 0; a < 8; a++) add([10 + 0.12 * Math.cos((a * Math.PI) / 4), 10 + 0.12 * Math.sin((a * Math.PI) / 4), k * 0.1], 1);
  for (let k = 1; k <= 20; k++) for (let a = 0; a < 8; a++) add([28 + 0.15 * Math.cos((a * Math.PI) / 4), 10 + 0.15 * Math.sin((a * Math.PI) / 4), k * 0.1], 1);
  for (let i = 0; i <= 24; i++)
    for (let j = 0; j < 48; j++) {
      const u = (i * Math.PI) / 24;
      const v = (j * 2 * Math.PI) / 48;
      add([28 + 2 * Math.sin(u) * Math.cos(v), 10 + 2 * Math.sin(u) * Math.sin(v), 4 + 2 * Math.cos(u)], 5);
    }
  return lasPoints(points, classes);
}
