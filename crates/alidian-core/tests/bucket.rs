use alidian_core::cloud::Points;
use alidian_core::io::{IoError, MemSource};
use alidian_core::octree::{self, build_out_of_core, node_key, plan_buckets, BuildOpts, ChunkStore, LogStore, MemStore, Octree, COUNT_LEVELS, NONE};
use alidian_core::scene;
use std::io::Cursor;

struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Rolling ground 200 x 150 m at survey coordinates, with a dense patch,
/// colours and intensities.
fn source(n: usize) -> MemSource {
    let mut rng = Lcg(11);
    let pos: Vec<[f64; 3]> = (0..n)
        .map(|i| {
            let (x, y) = if i % 4 == 0 { (20.0 + rng.unit() * 3.0, 30.0 + rng.unit() * 3.0) } else { (rng.unit() * 200.0, rng.unit() * 150.0) };
            [512_000.0 + x, 4_180_000.0 + y, 100.0 + 4.0 * (x * 0.05).sin() + rng.unit() * 0.2]
        })
        .collect();
    let rgb = (0..n).map(|i| [(i % 251) as u8, (i % 13) as u8, 200]).collect();
    let intensity = (0..n).map(|i| (i * 37 % 4096) as u16).collect();
    MemSource::new(pos).with_rgb(rgb).with_intensity(intensity)
}

fn opts() -> BuildOpts {
    BuildOpts { grid: 32, max_leaf: 1_500, max_depth: 14 }
}

/// Every point, as its place in the file with its exact position, colour and
/// intensity, sorted.
fn every_point(chunks: impl Iterator<Item = Points>) -> Vec<(u32, [u32; 3], [u8; 3], u16)> {
    let mut all = Vec::new();
    for c in chunks {
        for i in 0..c.len() {
            all.push((c.index[i], c.pos[i].map(f32::to_bits), c.rgb[i], c.intensity[i]));
        }
    }
    all.sort_unstable();
    all
}

fn node_points(store: &dyn ChunkStore, tree: &Octree) -> Vec<Points> {
    (0..tree.nodes.len()).map(|id| scene::decode_node(&store.get(&node_key(id as u32)).expect("every node is stored")).expect("and decodes")).collect()
}

#[test]
fn out_of_core_matches_in_memory_point_set() {
    let n = 60_000;
    let built = octree::build(&mut source(n), &opts(), &mut |_| {}).unwrap();
    let (mut scratch, mut out) = (MemStore::new(), MemStore::new());
    let (mut last, mut rising) = (0.0_f32, true);
    let ooc = build_out_of_core(&mut source(n), &mut scratch, &mut out, &opts(), 4_000, &mut |p| {
        rising &= p >= last;
        last = p;
    })
    .unwrap();
    assert!(ooc.buckets > 8, "the cloud was split, into {} buckets", ooc.buckets);
    assert!(rising && last == 1.0, "progress rises to 1");
    assert!(scratch.is_empty(), "the working store is left empty");

    let tree = &ooc.tree;
    assert_eq!((tree.total, tree.origin, tree.min, tree.max, tree.attrs), (built.tree.total, built.tree.origin, built.tree.min, built.tree.max, built.tree.attrs));
    assert_eq!(scene::tree_from_bytes(&scene::tree_to_bytes(tree)).expect("the tree passes the same checks as any other"), *tree);
    for a in 0..2 {
        assert!((tree.spread.z[a] - built.tree.spread.z[a]).abs() < 0.01, "heights spread {:?} vs {:?}", tree.spread.z, built.tree.spread.z);
    }
    assert_eq!(tree.spread.intensity, built.tree.spread.intensity);

    let chunks = node_points(&out, tree);
    for (node, chunk) in tree.nodes.iter().zip(&chunks) {
        assert_eq!(node.count as usize, chunk.len());
        for p in &chunk.pos {
            assert!((0..3).all(|a| p[a] >= node.min[a] - 1e-3 && p[a] <= node.min[a] + node.size + 1e-3), "{p:?} lies in its node");
        }
        for &child in node.children.iter().filter(|&&c| c != NONE) {
            assert_eq!(tree.nodes[child as usize].level, node.level + 1);
        }
    }
    assert!(chunks[0].len() > 100, "the root has a sample to draw from afar");
    assert_eq!(every_point(chunks.into_iter()), every_point(built.chunks.into_iter()), "the same points, each once");
}

#[test]
fn a_cloud_that_fits_one_bucket_is_one_subtree() {
    let (mut scratch, mut out) = (MemStore::new(), MemStore::new());
    let ooc = build_out_of_core(&mut source(5_000), &mut scratch, &mut out, &opts(), 1_000_000, &mut |_| {}).unwrap();
    assert_eq!(ooc.buckets, 1);
    let built = octree::build(&mut source(5_000), &opts(), &mut |_| {}).unwrap();
    assert_eq!(ooc.tree.nodes.len(), built.tree.nodes.len());

    let empty = build_out_of_core(&mut MemSource::new(Vec::new()), &mut scratch, &mut out, &opts(), 10, &mut |_| {}).unwrap();
    assert_eq!((empty.tree.total, empty.tree.nodes.len()), (0, 0));
}

#[test]
fn bucket_never_exceeds_limit_unless_one_cell_does() {
    let side = 1usize << COUNT_LEVELS;
    let mut counts = vec![0u32; side.pow(3)];
    let mut rng = Lcg(3);
    for _ in 0..40_000 {
        // Points pile up on a slanted sheet, as ground does.
        let (x, y) = ((rng.unit() * side as f64) as usize, (rng.unit() * side as f64) as usize);
        let z = ((x + y) / 4).min(side - 1);
        counts[x + side * (y + side * z)] += 1 + (rng.unit() * 30.0) as u32;
    }
    let lone = 9 + side * (7 + side * 5);
    counts[lone] = 50_000;
    let limit = 10_000;
    let plan = plan_buckets(&counts, limit);
    let total: u64 = counts.iter().map(|&c| u64::from(c)).sum();
    assert_eq!(plan.buckets.iter().map(|b| b.count).sum::<u64>(), total, "every point is in a bucket");
    for b in &plan.buckets {
        assert!(b.count > 0);
        assert!(b.count <= limit || b.level == COUNT_LEVELS, "{b:?} is over the limit and could have been split");
    }
    assert!(plan.buckets.iter().any(|b| b.count == 50_000 && b.level == COUNT_LEVELS && b.cell == [9, 7, 5]));

    // Every non-empty cell lies in exactly one bucket.
    let mut owners = vec![0u8; side.pow(3)];
    for b in &plan.buckets {
        let block = side >> b.level;
        for z in 0..block {
            for y in 0..block {
                for x in 0..block {
                    let (cx, cy, cz) = (b.cell[0] as usize * block + x, b.cell[1] as usize * block + y, b.cell[2] as usize * block + z);
                    owners[cx + side * (cy + side * cz)] += 1;
                }
            }
        }
    }
    assert!(counts.iter().zip(&owners).all(|(&c, &o)| o <= 1 && (c == 0 || o == 1)));
    assert!(plan.uppers.len() > 1 && plan.uppers[0].level == 0);

    let whole = plan_buckets(&counts, total);
    assert_eq!((whole.buckets.len(), whole.uppers.len()), (1, 0), "a cloud under the limit is one bucket");
    assert_eq!(plan_buckets(&vec![0; side.pow(3)], 10), Default::default());
}

/// A store that refuses to write once its budget is spent.
struct Full {
    budget: usize,
    inner: MemStore,
}

impl ChunkStore for Full {
    fn put(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.spend()?;
        self.inner.put(key, bytes)
    }
    fn append(&mut self, key: &str, bytes: &[u8]) -> Result<(), IoError> {
        self.spend()?;
        self.inner.append(key, bytes)
    }
    fn get(&self, key: &str) -> Result<Vec<u8>, IoError> {
        self.inner.get(key)
    }
    fn remove(&mut self, key: &str) -> Result<(), IoError> {
        self.inner.remove(key)
    }
}

impl Full {
    fn new(budget: usize) -> Full {
        Full { budget, inner: MemStore::new() }
    }
    fn spend(&mut self) -> Result<(), IoError> {
        if self.budget == 0 {
            return Err(IoError::Io("The disk is full.".into()));
        }
        self.budget -= 1;
        Ok(())
    }
}

#[test]
fn store_failure_surfaces_as_error() {
    for budget in [0, 5, 40] {
        let result = build_out_of_core(&mut source(20_000), &mut Full::new(budget), &mut MemStore::new(), &opts(), 2_000, &mut |_| {});
        assert!(matches!(&result, Err(IoError::Io(m)) if m == "The disk is full."), "scratch budget {budget}: {result:?}");
        let result = build_out_of_core(&mut source(20_000), &mut MemStore::new(), &mut Full::new(budget), &opts(), 2_000, &mut |_| {});
        assert!(matches!(&result, Err(IoError::Io(m)) if m == "The disk is full."), "output budget {budget}: {result:?}");
    }
}

#[test]
fn a_sealed_log_store_opens_again_and_anything_else_does_not() {
    let mut store = LogStore::create(Cursor::new(b"old contents".to_vec())).unwrap();
    store.put("tree", b"abc").unwrap();
    store.append("b0", b"12").unwrap();
    store.put("gone", b"x").unwrap();
    store.append("b0", b"34").unwrap();
    store.remove("gone").unwrap();
    store.put("tree", b"abcd").unwrap();
    assert_eq!(store.get("b0").unwrap(), b"1234");
    store.seal().unwrap();
    let bytes = store.into_inner().into_inner();
    assert!(!bytes.starts_with(b"old"), "a new store starts from nothing");

    let again = LogStore::open(Cursor::new(bytes.clone())).unwrap().expect("a sealed store opens");
    assert_eq!(again.get("tree").unwrap(), b"abcd");
    assert_eq!(again.get("b0").unwrap(), b"1234");
    assert!(again.get("gone").is_err());

    let mut unsealed = LogStore::create(Cursor::new(Vec::new())).unwrap();
    unsealed.put("a", b"1").unwrap();
    assert!(LogStore::open(Cursor::new(unsealed.into_inner().into_inner())).unwrap().is_none(), "never finished");
    assert!(LogStore::open(Cursor::new(bytes[..bytes.len() - 1].to_vec())).unwrap().is_none(), "cut short");
    assert!(LogStore::open(Cursor::new(b"hello".to_vec())).unwrap().is_none(), "something else");
    let mut lying = bytes.clone();
    let len = lying.len();
    lying[len - 16..len - 8].copy_from_slice(&0u64.to_le_bytes());
    assert!(LogStore::open(Cursor::new(lying)).unwrap().is_none(), "an index in the wrong place");
}

#[test]
fn an_out_of_core_tree_in_a_log_store_opens_again() {
    let mut out = LogStore::create(Cursor::new(Vec::new())).unwrap();
    let ooc = build_out_of_core(&mut source(12_000), &mut MemStore::new(), &mut out, &opts(), 1_500, &mut |_| {}).unwrap();
    out.put("tree", &scene::tree_to_bytes(&ooc.tree)).unwrap();
    out.seal().unwrap();
    let again = LogStore::open(out.into_inner()).unwrap().expect("it opens");
    let tree = scene::tree_from_bytes(&again.get("tree").unwrap()).unwrap();
    assert_eq!(tree, ooc.tree);
    let total: usize = node_points(&again, &tree).iter().map(Points::len).sum();
    assert_eq!(total, 12_000);
}

#[test]
fn open_or_create_reopens_a_sealed_store_and_starts_anything_else_afresh() {
    let mut store = LogStore::create(Cursor::new(Vec::new())).unwrap();
    store.put("tree", b"abc").unwrap();
    store.seal().unwrap();
    let (again, opened) = LogStore::open_or_create(store.into_inner()).unwrap();
    assert!(opened);
    assert_eq!(again.get("tree").unwrap(), b"abc");

    let (fresh, opened) = LogStore::open_or_create(Cursor::new(b"half a build".to_vec())).unwrap();
    assert!(!opened);
    assert_eq!(fresh.keys().count(), 0);
    assert!(fresh.into_inner().into_inner().is_empty(), "the old bytes are gone");
}

#[test]
fn a_sealed_index_whose_pieces_overrun_the_data_is_refused_not_trusted() {
    let mut store = LogStore::create(Cursor::new(Vec::new())).unwrap();
    store.put("a", &[7u8; 64]).unwrap();
    store.seal().unwrap();
    let mut bytes = store.into_inner().into_inner();
    // Rewrite the index so key "a" lists its one 64-byte piece a thousand times.
    let len = bytes.len();
    let at = u64::from_le_bytes(bytes[len - 16..len - 8].try_into().unwrap()) as usize;
    let mut index = Vec::new();
    index.extend_from_slice(&1u32.to_le_bytes());
    index.extend_from_slice(&1u16.to_le_bytes());
    index.extend_from_slice(b"a");
    index.extend_from_slice(&1000u32.to_le_bytes());
    for _ in 0..1000 {
        index.extend_from_slice(&0u64.to_le_bytes());
        index.extend_from_slice(&64u32.to_le_bytes());
    }
    bytes.truncate(at);
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(b"ALIDIAN1");
    bytes.extend_from_slice(&(at as u64).to_le_bytes());
    bytes.extend_from_slice(&(index.len() as u64).to_le_bytes());
    let opened = LogStore::open(Cursor::new(bytes)).unwrap();
    let ok = opened.map_or(true, |s| s.get("a").is_err());
    assert!(ok, "pieces adding up to more than the file holds mean a damaged index");
}
