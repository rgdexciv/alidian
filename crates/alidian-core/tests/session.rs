use alidian_core::cloud::Points;
use alidian_core::io::MemSource;
use alidian_core::octree::{self, BuildOpts, Built, Octree, NONE};
use alidian_core::scene::{decode_node, encode_node, tree_from_bytes, tree_to_bytes};
use alidian_core::session::{key_of, Session, MAX_IN_FLIGHT};
use glam::Vec3;

struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn built(n: usize, corner: [f64; 3], seed: u64) -> Built {
    let mut rng = Lcg(seed);
    let points = (0..n).map(|_| [corner[0] + rng.unit() * 100.0, corner[1] + rng.unit() * 60.0, corner[2] + rng.unit() * 20.0]).collect();
    let mut src = MemSource::new(points);
    octree::build(&mut src, &BuildOpts { grid: 16, max_leaf: 500, max_depth: 12 }, &mut |_| {}).unwrap()
}

/// Open the scene and keep answering requests until nothing more is wanted.
fn settle(session: &mut Session, scene: u32, b: &Built) -> usize {
    let mut loaded = 0;
    for _ in 0..10_000 {
        session.update(1.5, 900.0);
        let wanted = session.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (s, node) in wanted {
            assert_eq!(s, scene);
            session.node_load(s, node, b.chunks[node as usize].clone());
            loaded += 1;
        }
    }
    loaded
}

// --- bytes -----------------------------------------------------------------

#[test]
fn node_bytes_round_trip() {
    let full = Points {
        pos: vec![[1.5, -2.5, 3.25], [0.0, 1e6, -1e-6]],
        rgb: vec![[1, 2, 3], [250, 251, 252]],
        intensity: vec![7, 65535],
        class: vec![2, 6],
        ret: vec![0x31, 0x12],
        index: vec![9, 4_000_000_000],
    };
    assert_eq!(decode_node(&encode_node(&full)).unwrap(), full);

    let bare = Points { pos: vec![[4.0, 5.0, 6.0]], index: vec![3], ..Points::default() };
    assert_eq!(decode_node(&encode_node(&bare)).unwrap(), bare);
    assert_eq!(decode_node(&encode_node(&Points::default())).unwrap(), Points::default());
}

#[test]
fn damaged_node_bytes_are_an_error_not_a_panic() {
    let good = encode_node(&Points { pos: vec![[1.0; 3]; 10], index: (0..10).collect(), rgb: vec![[9; 3]; 10], ..Points::default() });
    for cut in [0, 1, 3, 4, 50, good.len() - 1] {
        assert!(decode_node(&good[..cut]).is_err(), "cut at {cut}");
    }
    let mut lying = good.clone();
    lying[0..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(decode_node(&lying).is_err(), "a count far past the data");
    let mut ragged = encode_node(&Points { pos: vec![[1.0; 3]; 2], index: vec![0, 1], ..Points::default() });
    let at = ragged.len() - 12; // the index section's length
    ragged[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
    ragged.truncate(ragged.len() - 4);
    assert!(decode_node(&ragged).is_err(), "columns of different lengths");
}

#[test]
fn tree_bytes_round_trip() {
    let b = built(20_000, [512_345.5, 4_649_776.25, 118.0], 1);
    let bytes = tree_to_bytes(&b.tree);
    assert_eq!(tree_from_bytes(&bytes).unwrap(), b.tree);
    let empty = built(0, [0.0; 3], 1).tree;
    assert_eq!(tree_from_bytes(&tree_to_bytes(&empty)).unwrap(), empty);
}

#[test]
fn damaged_tree_bytes_are_an_error_not_a_panic() {
    let bytes = tree_to_bytes(&built(5_000, [0.0; 3], 2).tree);
    assert!(tree_from_bytes(&[]).is_err());
    assert!(tree_from_bytes(b"nope").is_err());
    for cut in [5, 40, bytes.len() / 2, bytes.len() - 1] {
        assert!(tree_from_bytes(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    // A child that points outside the tree, or back at the root, is refused:
    // drawing code walks these links.
    let mut bad_child = bytes.clone();
    let first_child = 85 + 21; // the root's first child slot: header, then level, corner, size and count
    bad_child[first_child..first_child + 4].copy_from_slice(&0u32.to_le_bytes());
    let tree = tree_from_bytes(&bad_child);
    assert!(tree.is_err(), "a node may not be its own descendant");
}

// --- asking for nodes ------------------------------------------------------

#[test]
fn the_first_scene_fits_the_camera_and_asks_for_the_root_first() {
    let b = built(30_000, [0.0; 3], 3);
    let mut session = Session::new();
    let scene = session.scene_open("yard.las", b.tree.clone());
    let (min, max) = session.scene_bounds().expect("one scene is open");
    assert_eq!(min, b.tree.min);
    assert_eq!(max, b.tree.max);
    let center = (Vec3::from(min) + Vec3::from(max)) * 0.5;
    assert!((session.camera.target - center).length() < 1e-3);

    session.update(1.5, 900.0);
    assert!(session.draw_keys().is_empty(), "nothing is loaded yet");
    let wanted = session.node_wanted();
    assert_eq!(wanted.first(), Some(&(scene, 0)));
    assert!(wanted.len() <= MAX_IN_FLIGHT);
}

#[test]
fn a_node_on_its_way_is_not_asked_for_again() {
    let b = built(30_000, [0.0; 3], 4);
    let mut session = Session::new();
    session.scene_open("a", b.tree.clone());
    session.update(1.5, 900.0);
    let first = session.node_wanted();
    assert!(!first.is_empty());
    session.update(1.5, 900.0);
    let second = session.node_wanted();
    assert!(first.iter().all(|w| !second.contains(w)));
    assert!(first.len() + second.len() <= MAX_IN_FLIGHT, "never more than {MAX_IN_FLIGHT} on their way");
}

#[test]
fn a_failed_node_can_be_asked_for_again() {
    let b = built(30_000, [0.0; 3], 5);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.update(1.5, 900.0);
    assert!(session.node_wanted().contains(&(scene, 0)));
    session.node_failed(scene, 0);
    // After a short wait it is tried again.
    session.advance(1_100.0);
    session.update(1.5, 900.0);
    assert!(session.node_wanted().contains(&(scene, 0)));
}

#[test]
fn loaded_nodes_are_drawn_and_reported_for_upload_once() {
    let b = built(30_000, [0.0; 3], 6);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.update(1.5, 900.0);
    session.node_wanted();
    session.node_load(scene, 0, b.chunks[0].clone());
    assert_eq!(session.take_uploads(), vec![key_of(scene, 0)]);
    assert!(session.take_uploads().is_empty());
    session.update(1.5, 900.0);
    assert_eq!(session.draw_keys(), &[key_of(scene, 0)]);
    let view = session.node(key_of(scene, 0)).expect("the node is held");
    assert_eq!(view.points.pos.len(), b.tree.nodes[0].count as usize);
    assert_eq!(view.base, b.tree.nodes[0].min);
    assert_eq!(view.shift, [0.0; 3]);
}

#[test]
fn everything_in_view_ends_up_loaded_and_drawn() {
    let b = built(40_000, [0.0; 3], 7);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    let loaded = settle(&mut session, scene, &b);
    assert_eq!(loaded, b.tree.nodes.len());
    session.update(1.5, 900.0);
    assert_eq!(session.draw_keys().len(), b.tree.nodes.len());
    assert_eq!(session.drawn_points(), 40_000);
}

#[test]
fn the_point_budget_limits_what_is_asked_for() {
    let b = built(40_000, [0.0; 3], 8);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    session.budget = 6_000;
    settle(&mut session, scene, &b);
    session.update(1.5, 900.0);
    assert!(session.drawn_points() <= 6_000);
    assert!(session.drawn_points() > 0);
}

#[test]
fn answers_for_unknown_scenes_or_nodes_are_ignored() {
    let b = built(5_000, [0.0; 3], 9);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.node_load(scene + 7, 0, b.chunks[0].clone());
    session.node_load(scene, 9_999_999, b.chunks[0].clone());
    session.node_failed(99, 99);
    assert!(session.take_uploads().is_empty());
    // A node whose point count does not match the tree is not trusted either.
    session.node_load(scene, 0, Points::default());
    assert!(session.take_uploads().is_empty());
}

// --- memory ----------------------------------------------------------------

#[test]
fn eviction_drops_the_least_recently_drawn_first_and_never_what_is_on_screen() {
    let b = built(60_000, [0.0; 3], 10);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    settle(&mut session, scene, &b);
    session.take_uploads();
    assert!(session.take_evictions().is_empty(), "the default limit is far above this cloud");

    // Zoom far in on one corner so most nodes fall out of view, and draw a few frames.
    session.camera.target = Vec3::from(b.tree.min) + Vec3::splat(1.0);
    session.camera.dist = 3.0;
    session.camera.span = 3.0;
    for _ in 0..3 {
        session.update(1.5, 900.0);
    }
    let on_screen: Vec<u32> = session.draw_keys().to_vec();
    assert!(on_screen.len() < b.tree.nodes.len() / 2, "{} of {}", on_screen.len(), b.tree.nodes.len());

    // Now there is only room for what is on screen.
    let in_use: usize = on_screen.iter().map(|&k| session.node(k).unwrap().bytes).sum();
    session.set_cpu_limit(in_use + 1);
    let evicted = session.take_evictions();
    assert_eq!(evicted.len(), b.tree.nodes.len() - on_screen.len());
    assert!(evicted.iter().all(|k| !on_screen.contains(k)));
    assert!(evicted.iter().all(|&k| session.node(k).is_none()));
    assert!(on_screen.iter().all(|&k| session.node(k).is_some()));
    session.update(1.5, 900.0);
    assert_eq!(session.draw_keys(), &on_screen[..], "the picture did not change");
}

#[test]
fn what_is_on_screen_is_kept_even_past_the_limit() {
    let b = built(30_000, [0.0; 3], 11);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    session.set_cpu_limit(1);
    settle(&mut session, scene, &b);
    session.update(1.5, 900.0);
    assert_eq!(session.draw_keys().len(), b.tree.nodes.len());
    assert!(session.take_evictions().is_empty());
}

#[test]
fn an_evicted_node_is_asked_for_again_when_it_comes_back_into_view() {
    let b = built(60_000, [0.0; 3], 12);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    settle(&mut session, scene, &b);
    let home = session.camera.clone();
    session.camera.target = Vec3::from(b.tree.min) + Vec3::splat(1.0);
    session.camera.dist = 3.0;
    session.camera.span = 3.0;
    session.update(1.5, 900.0);
    session.set_cpu_limit(1);
    assert!(!session.take_evictions().is_empty());

    session.camera = home;
    session.set_cpu_limit(usize::MAX);
    let reloaded = settle(&mut session, scene, &b);
    assert!(reloaded > 0);
    session.update(1.5, 900.0);
    assert_eq!(session.draw_keys().len(), b.tree.nodes.len());
}

// --- several scenes --------------------------------------------------------

#[test]
fn a_second_scene_is_placed_by_its_own_origin() {
    let a = built(5_000, [1000.0, 2000.0, 10.0], 13);
    let b = built(5_000, [1500.0, 2000.0, 10.0], 14);
    let mut session = Session::new();
    let first = session.scene_open("a", a.tree.clone());
    let second = session.scene_open("b", b.tree.clone());
    assert_ne!(first, second);
    session.update(1.5, 900.0);
    session.node_wanted();
    session.node_load(second, 0, b.chunks[0].clone());
    let view = session.node(key_of(second, 0)).unwrap();
    let want = [0, 1, 2].map(|k| (b.tree.origin[k] - a.tree.origin[k]) as f32);
    assert_eq!(view.shift, want);
    assert!((view.shift[0] - 500.0).abs() < 101.0);

    let (min, max) = session.scene_bounds().unwrap();
    assert!(max[0] - min[0] > 590.0, "bounds cover both scenes: {min:?} {max:?}");
}

#[test]
fn closing_a_scene_evicts_all_of_it() {
    let b = built(20_000, [0.0; 3], 15);
    let mut session = Session::new();
    let scene = session.scene_open("a", b.tree.clone());
    session.min_px = 0.0;
    settle(&mut session, scene, &b);
    session.take_uploads();
    session.scene_close(scene);
    assert_eq!(session.take_evictions().len(), b.tree.nodes.len());
    session.update(1.5, 900.0);
    assert!(session.draw_keys().is_empty());
    assert!(session.scene_bounds().is_none());
    assert!(session.node_wanted().is_empty());
    session.scene_close(scene);
    session.scene_close(12345);
}

#[test]
fn an_empty_cloud_opens_and_asks_for_nothing() {
    let mut session = Session::new();
    let scene = session.scene_open("empty", built(0, [0.0; 3], 16).tree);
    session.update(1.5, 900.0);
    assert!(session.node_wanted().is_empty());
    assert!(session.draw_keys().is_empty());
    assert!(session.camera.view().is_finite());
    let _ = (scene, NONE, Octree::clone);
}

/// Keep answering requests for any of several scenes until nothing more is wanted.
fn settle_all(session: &mut Session, scenes: &[(u32, &Built)]) {
    for _ in 0..10_000 {
        session.update(1.5, 900.0);
        let wanted = session.node_wanted();
        if wanted.is_empty() {
            break;
        }
        for (s, node) in wanted {
            let b = scenes.iter().find(|(id, _)| *id == s).unwrap().1;
            session.node_load(s, node, b.chunks[node as usize].clone());
        }
    }
}

fn drawn_scenes(session: &Session) -> std::collections::BTreeSet<u32> {
    session.viewports()[0].draw.iter().map(|&key| key >> 24).collect()
}

#[test]
fn scenes_drawn_together_share_the_budget_and_each_shows_at_least_its_root() {
    let mut session = Session::new();
    session.budget = 60_000;
    let frames: Vec<Built> = (0..30).map(|k| built(8_000, [k as f64 * 3.0, 0.0, 0.0], 50 + k)).collect();
    let ids: Vec<u32> = frames.iter().enumerate().map(|(k, b)| session.scene_open(&format!("frame {k}"), b.tree.clone())).collect();
    let pairs: Vec<(u32, &Built)> = ids.iter().copied().zip(frames.iter()).collect();
    settle_all(&mut session, &pairs);
    assert_eq!(drawn_scenes(&session).len(), 30, "no frame is left out of the picture");

    // Two dense clouds side by side: the budget goes to both, not all to the first.
    let mut session = Session::new();
    session.budget = 20_000;
    let (a, b) = (built(60_000, [0.0, 0.0, 0.0], 1), built(60_000, [0.0, 70.0, 0.0], 2));
    let (ia, ib) = (session.scene_open("a", a.tree.clone()), session.scene_open("b", b.tree.clone()));
    settle_all(&mut session, &[(ia, &a), (ib, &b)]);
    let count = |id: u32| -> u64 {
        session.viewports()[0].draw.iter().filter(|&&key| key >> 24 == id).map(|&key| u64::from(if id == ia { &a } else { &b }.tree.nodes[(key & 0xFF_FFFF) as usize].count)).sum()
    };
    let (ca, cb) = (count(ia), count(ib));
    assert!(ca > 4_000 && cb > 4_000, "both clouds get a fair part: {ca} and {cb}");
    assert!(ca + cb <= 20_000 + a.tree.nodes[0].count as u64 + b.tree.nodes[0].count as u64);
}

#[test]
fn a_node_that_fails_waits_before_it_is_asked_for_again_and_is_reported_once() {
    let mut session = Session::new();
    let b = built(50_000, [0.0; 3], 9);
    let scene = session.scene_open("hills", b.tree.clone());
    session.update(1.5, 900.0);
    let first = session.node_wanted();
    let (s, node) = first[0];
    session.node_failed(s, node);
    let message = |session: &Session| -> String {
        let status: serde_json::Value = serde_json::from_str(&session.snapshot("status")).unwrap();
        status["message"].as_str().unwrap_or("").to_string()
    };
    assert!(message(&session).contains("could not be read"), "{}", message(&session));
    for _ in 0..5 {
        session.advance(100.0);
        session.update(1.5, 900.0);
        assert!(!session.node_wanted().contains(&(s, node)), "not asked for again straight away");
    }
    session.say("");
    session.node_failed(s, first[1].1);
    assert_eq!(message(&session), "", "said once for the scene, not for every part");
    session.advance(2_000.0);
    let mut asked = false;
    for _ in 0..20 {
        session.update(1.5, 900.0);
        let wanted = session.node_wanted();
        asked |= wanted.contains(&(s, node));
        for (sc, n) in wanted {
            if (sc, n) != (s, node) {
                session.node_load(sc, n, b.chunks[n as usize].clone());
            }
        }
    }
    assert!(asked, "after a while it is tried again");
    let _ = scene;
}
