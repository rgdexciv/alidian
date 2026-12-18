//! Made-up clouds for benchmarks and tests. Same seed, same cloud.

/// Side of the square the terrain covers, in metres, centred on the origin.
pub const TERRAIN_EXTENT: f32 = 200.0;

pub struct Tile {
    /// Lowest corner of the tile.
    pub base: [f32; 3],
    /// Side of the tile in x and y.
    pub size: f32,
    pub pos: Vec<[f32; 3]>,
    pub rgba: Vec<[u8; 4]>,
    /// `intensity | class << 16 | return << 24`
    pub aux: Vec<u32>,
}

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        // xorshift must not start at zero.
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `[0, 1)`.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Ground height at a place: a few rolling hills.
pub fn terrain_height(x: f32, y: f32) -> f32 {
    6.0 * (x * 0.05).sin() * (y * 0.04).cos() + 2.0 * (x * 0.21 + y * 0.17).sin()
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn tint(z: f32) -> [u8; 4] {
    const LOW: [f32; 3] = [46.0, 92.0, 74.0];
    const MID: [f32; 3] = [150.0, 160.0, 110.0];
    const HIGH: [f32; 3] = [232.0, 226.0, 210.0];
    let t = ((z + 8.0) / 16.0).clamp(0.0, 1.0);
    let c = if t < 0.5 { lerp(LOW, MID, t * 2.0) } else { lerp(MID, HIGH, t * 2.0 - 1.0) };
    [c[0] as u8, c[1] as u8, c[2] as u8, 255]
}

/// A rolling terrain of exactly `n` points, cut into `side * side` square
/// tiles. Positions are in world space; each tile knows its own corner.
pub fn terrain(n: u32, side: u32, seed: u64) -> Vec<Tile> {
    let side = side.max(1);
    let tiles = side * side;
    let size = TERRAIN_EXTENT / side as f32;
    let each = n / tiles;
    let extra = n % tiles;
    let mut out = Vec::with_capacity(tiles as usize);
    for index in 0..tiles {
        let (tx, ty) = (index % side, index / side);
        let count = (each + u32::from(index < extra)) as usize;
        let base = [tx as f32 * size - TERRAIN_EXTENT * 0.5, ty as f32 * size - TERRAIN_EXTENT * 0.5, 0.0];
        let mut rng = Rng::new(seed ^ (u64::from(index) + 1).wrapping_mul(0xD6E8_FEB8_6659_FD93));
        let mut tile = Tile {
            base,
            size,
            pos: Vec::with_capacity(count),
            rgba: Vec::with_capacity(count),
            aux: Vec::with_capacity(count),
        };
        for _ in 0..count {
            let x = (base[0] + rng.unit() * size).min(base[0] + size);
            let y = (base[1] + rng.unit() * size).min(base[1] + size);
            let z = terrain_height(x, y) + (rng.unit() - 0.5) * 0.05;
            let intensity = (rng.unit() * 65535.0) as u32;
            tile.pos.push([x, y, z]);
            tile.rgba.push(tint(z));
            tile.aux.push(intensity | 2 << 16 | 1 << 24);
        }
        out.push(tile);
    }
    out
}
