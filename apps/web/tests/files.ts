// Small point-cloud files made on the spot, so no binary fixtures live in git.

/** Rolling hills over a 100 m square: `n` points as a LAS 1.2 file with colour. */
export function lasHills(n: number, origin: [number, number, number] = [0, 0, 0]): Buffer {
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
    const z = 6 * Math.sin(x * 0.08) * Math.cos(y * 0.07) + 2 * Math.sin(x * 0.31 + y * 0.23);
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
    const shade = Math.round(((z + 8) / 16) * 200) + 40;
    body.writeUInt16LE(shade * 256, at + 20);
    body.writeUInt16LE((shade + 10) * 256, at + 22);
    body.writeUInt16LE((shade - 20) * 256, at + 24);
  }
  for (let axis = 0; axis < 3; axis++) {
    header.writeDoubleLE(max[axis], 179 + axis * 16);
    header.writeDoubleLE(min[axis], 187 + axis * 16);
  }
  return Buffer.concat([header, body]);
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
