//! Coordinate systems against published values: EPSG Guidance Note 7-2's
//! worked examples, NAMRIA control points published with PRS92, PTM, WGS 84
//! and heights, and PROJ 9.8.1 (cs2cs, cct) at places over every zone.

use alidian_core::crs::ellipsoid::{Ellipsoid, WGS84};
use alidian_core::crs::helmert::{Helmert, ARC_SECOND};
use alidian_core::crs::tm::Tm;
use alidian_core::crs::{self, geoid, Crs, Horizontal, Vertical};

fn dms(d: f64, m: f64, s: f64) -> f64 {
    d + m / 60.0 + s / 3600.0
}

fn crs_of(h: u32, v: u32) -> Crs {
    Crs::from_epsg(h, v).unwrap()
}

/// Metres on the ground for a difference in degrees of latitude.
const METRES_PER_DEGREE: f64 = 111_000.0;

// --- Guidance Note 7-2 -------------------------------------------------------

#[test]
fn the_epsg_transverse_mercator_example_is_met() {
    // OSGB 1936 / British National Grid, GN 7-2 §3.2.3.1, JHS formulas.
    let airy = Ellipsoid { a: 6_377_563.396, inv_f: 299.324_96 };
    let tm = Tm { ellipsoid: airy, lat0: 49f64.to_radians(), lon0: (-2f64).to_radians(), k0: 0.999_601_271_7, false_easting: 400_000.0, false_northing: -100_000.0 };
    let c = tm.constants();
    // Each to half a unit of the last digit printed.
    assert!((c.n - 0.001_673_22).abs() < 5e-9, "n {}", c.n);
    assert!((c.b - 6_366_914.609).abs() < 0.0005, "B {}", c.b);
    assert!((c.h[0] - 0.000_834_745_2).abs() < 5e-11, "h1 {}", c.h[0]);
    assert!((c.h[1] - 0.000_000_755_4).abs() < 5e-11, "h2 {}", c.h[1]);
    assert!((c.h[2] - 1.184_87e-9).abs() < 5e-15, "h3 {}", c.h[2]);
    assert!((c.h[3] - 2.408_64e-12).abs() < 5e-18, "h4 {}", c.h[3]);
    assert!((c.h_reverse[0] - 0.000_834_745_5).abs() < 5e-11 && (c.h_reverse[1] - 0.000_000_058_6).abs() < 5e-11, "h' {:?}", c.h_reverse);
    assert!((c.m0 - 5_429_228.602).abs() < 0.0005, "MO {}", c.m0);
    let ([e, n], [xi, eta]) = tm.forward_with(&c, dms(50.0, 30.0, 0.0).to_radians(), 0.5f64.to_radians());
    assert!((xi - 0.879_395_617_1).abs() < 5e-11, "ξ {xi}");
    assert!((eta - 0.027_854_260_3).abs() < 5e-11, "η {eta}");
    // The guide prints E 577274.99 and N 69740.50, but its own ξ, η, B and MO
    // give 577274.984 and 69740.492, as does PROJ 9.8.1 (cs2cs +proj=tmerc,
    // exact and approx): 577274.9838, 69740.4923. Held to PROJ's, and to the
    // printed ones within a centimetre.
    assert!((e - 577_274.9838).abs() < 0.0001 && (n - 69_740.4923).abs() < 0.0001, "E {e}, N {n}");
    assert!((e - 577_274.99).abs() < 0.01 && (n - 69_740.50).abs() < 0.01, "E {e}, N {n}");
    let [lat, lon] = tm.reverse(e, n);
    assert!((lat.to_degrees() - 50.5).abs() * 3600.0 < 1e-6, "φ {}", lat.to_degrees());
    assert!((lon.to_degrees() - 0.5).abs() * 3600.0 < 1e-6, "λ {}", lon.to_degrees());
    // The reverse's intermediate values for the printed easting and northing.
    let [lat, lon] = tm.reverse(577_274.99, 69_740.50);
    assert!((lat.to_degrees() - 50.5).abs() * 3600.0 < 0.0005 && (lon.to_degrees() - 0.5).abs() * 3600.0 < 0.0005);
}

#[test]
fn the_epsg_geocentric_example_is_met() {
    // GN 7-2 §4.1.1: a North Sea point in WGS 84.
    let [lat, lon, h] = WGS84.to_geographic([3_771_793.968, 140_253.342, 5_124_304.349]);
    assert!((lat.to_degrees() - dms(53.0, 48.0, 33.820)).abs() * 3600.0 < 0.0005, "φ {}", lat.to_degrees());
    assert!((lon.to_degrees() - dms(2.0, 7.0, 46.380)).abs() * 3600.0 < 0.0005, "λ {}", lon.to_degrees());
    assert!((h - 73.0).abs() < 0.05, "h {h}");
    let back = WGS84.to_geocentric(lat, lon, h);
    for (a, b) in back.iter().zip([3_771_793.968, 140_253.342, 5_124_304.349]) {
        assert!((a - b).abs() < 1e-6, "{back:?}");
    }
}

#[test]
fn the_epsg_coordinate_frame_example_is_met() {
    // GN 7-2 §4.2.3: WGS 72 to WGS 84 in the Coordinate Frame convention.
    let shift = Helmert { t: [0.0, 0.0, 4.5], r: [0.0, 0.0, -0.554 * ARC_SECOND], ds: 0.219e-6 };
    let source = [3_657_660.66, 255_768.55, 5_201_382.11];
    let out = shift.apply(source);
    // Y and Z come out as printed, to the centimetre. X comes out 3 657 660.774:
    // the formula on the printed (rounded) inputs gives that, the guide prints .78.
    assert!((out[1] - 255_778.43).abs() < 0.005 && (out[2] - 5_201_387.75).abs() < 0.005, "{out:?}");
    assert!((out[0] - 3_657_660.78).abs() < 0.01, "{out:?}");
    // Reversed as EPSG documents (every sign changed): back within 2 cm, as the guide says.
    let back = shift.reversed().apply(out);
    for (a, b) in back.iter().zip(source) {
        assert!((a - b).abs() < 0.02, "{back:?}");
    }
    // The exact reverse lands where it started.
    let exact = shift.inverse(out);
    for (a, b) in exact.iter().zip(source) {
        assert!((a - b).abs() < 1e-6, "{exact:?}");
    }
}

#[test]
fn the_prs92_shift_reversed_by_signs_misses_the_exact_reverse_by_millimetres() {
    use alidian_core::crs::helmert::PRS92_TO_WGS84;
    let p = WGS84.to_geocentric(14.6f64.to_radians(), 121.0f64.to_radians(), 50.0);
    let (signs, exact) = (PRS92_TO_WGS84.reversed().apply(p), PRS92_TO_WGS84.inverse(p));
    let miss = (0..3).map(|k| (signs[k] - exact[k]).powi(2)).sum::<f64>().sqrt();
    assert!(miss < 0.006, "{miss}");
    let there = PRS92_TO_WGS84.apply(exact);
    assert!((0..3).all(|k| (there[k] - p[k]).abs() < 1e-6));
}

// --- NAMRIA control points -------------------------------------------------------

/// Name, PRS92 latitude and longitude, PTM zone, easting, northing, WGS 84
/// latitude and longitude, WGS 84 ellipsoidal height.
type Station = (&'static str, f64, f64, u8, f64, f64, f64, f64, f64);

/// NAMRIA points of the CALA East-West National Road feasibility study (JICA,
/// DPWH, 2007, "List of Ground Control Points for Aerial Photography"), and
/// NAMRIA's NGW-50 as the UP DREAM Danao River LiDAR report gives it (2017,
/// tables 3 and 27). The report calls NGW-50's grid "PTM Zone 5", but its
/// easting is that of zone 4 (central meridian 123° E), where 123.35° E lies;
/// PROJ gives the same 538465.927, 1204272.594 for EPSG:3124.
fn stations() -> Vec<Station> {
    vec![
        ("MMA-56", dms(14.0, 22.0, 28.61221), dms(121.0, 0.0, 55.86565), 3, 501_673.684, 1_589_616.030, dms(14.0, 22.0, 23.24884), dms(121.0, 1.0, 0.77869), 109.3519),
        ("CVT-12", dms(14.0, 21.0, 4.46609), dms(120.0, 58.0, 4.26208), 3, 496_532.237, 1_587_030.339, dms(14.0, 20.0, 59.10432), dms(120.0, 58.0, 9.17735), 126.5272),
        ("CVT-15", dms(14.0, 28.0, 25.74995), dms(120.0, 53.0, 10.84118), 3, 487_747.391, 1_600_594.188, dms(14.0, 28.0, 20.35288), dms(120.0, 53.0, 15.74646), 46.6420),
        ("BM CV-7", dms(14.0, 17.0, 34.47449), dms(120.0, 57.0, 26.86693), 3, 495_410.611, 1_580_577.336, dms(14.0, 17.0, 29.12558), dms(120.0, 57.0, 31.78719), 202.6954),
        ("BM CV-9", dms(14.0, 16.0, 12.77301), dms(120.0, 57.0, 58.69913), 3, 496_364.256, 1_578_066.446, dms(14.0, 16.0, 7.43018), dms(120.0, 58.0, 3.62124), 255.2094),
        ("NGW-50", dms(10.0, 53.0, 26.84456), dms(123.0, 21.0, 6.66798), 4, 538_465.927, 1_204_272.594, dms(10.0, 53.0, 22.52478), dms(123.0, 21.0, 11.86863), 74.422),
    ]
}

#[test]
fn namria_stations_project_onto_ptm_to_the_millimetre() {
    for (name, lat, lon, zone, e, n, ..) in stations() {
        let ptm = crs::convert([lon, lat, 0.0], crs_of(4683, 0), Crs::new(Horizontal::Ptm(zone), Vertical::Ellipsoidal)).unwrap();
        assert!((ptm[0] - e).abs() < 0.001 && (ptm[1] - n).abs() < 0.001, "{name}: {:.4}, {:.4} against {e}, {n}", ptm[0], ptm[1]);
        // And back, to the published latitude and longitude.
        let back = crs::convert([e, n, 0.0], Crs::new(Horizontal::Ptm(zone), Vertical::Ellipsoidal), crs_of(4683, 0)).unwrap();
        assert!((back[1] - lat).abs() * METRES_PER_DEGREE < 0.001 && (back[0] - lon).abs() * METRES_PER_DEGREE < 0.001, "{name}: {back:?}");
    }
}

/// UP DREAM Danao River report, table 27: name, WGS 84 latitude and
/// longitude, ellipsoidal height, UTM 51N northing and easting, MSL elevation.
const DANAO: [(&str, f64, f64, f64, f64, f64, f64); 3] = [
    ("NGW-50", 10.889_590_216_7, 123.353_296_841_7, 74.422, 1_203_793.905, 538_610.026, 13.051),
    ("NW-100", 10.820_038_980_6, 123.487_977_202_8, 68.325, 1_196_123.819, 553_341.183, 7.227),
    ("NW-130", 10.942_513_866_7, 123.270_259_147_2, 71.819, 1_209_636.397, 529_529.956, 10.643),
];

#[test]
fn namria_and_dream_points_project_onto_utm_51n_to_the_millimetre() {
    // The table's latitudes and longitudes, from d°m′s″ to 1e-10°: 10°53'22.52478", 123°21'11.86863"; 10°49'12.14033", 123°29'16.71793"; 10°56'33.04992", 123°16'12.93293".
    assert!((DANAO[0].1 - dms(10.0, 53.0, 22.52478)).abs() < 1e-10 && (DANAO[1].2 - dms(123.0, 29.0, 16.71793)).abs() < 1e-10 && (DANAO[2].1 - dms(10.0, 56.0, 33.04992)).abs() < 1e-10);
    for (name, lat, lon, h, n, e, _) in DANAO {
        let utm = crs::convert([lon, lat, h], crs_of(4326, 0), crs_of(32651, 0)).unwrap();
        assert!((utm[0] - e).abs() < 0.001 && (utm[1] - n).abs() < 0.001, "{name}: {utm:?}");
    }
}

#[test]
fn egm2008_heights_match_the_dream_msl_elevations_to_a_few_centimetres() {
    // UP DREAM gives MSL elevations from EGM2008 with a local correction.
    for (name, lat, lon, h, _, _, msl) in DANAO {
        let p = crs::convert([lon, lat, h], crs_of(4326, 0), crs_of(32651, 3855)).unwrap();
        assert!((p[2] - msl).abs() < 0.03, "{name}: EGM2008 height {:.3} against MSL {msl}", p[2]);
    }
}

#[test]
fn namria_stations_shift_between_prs92_and_wgs84_within_epsgs_accuracy() {
    let mut worst = 0.0f64;
    for (name, lat, lon, _, _, _, wlat, wlon, wh) in stations() {
        // WGS 84 with its ellipsoidal height to PRS92.
        let prs = crs::convert([wlon, wlat, wh], crs_of(4326, 0), crs_of(4683, 0)).unwrap();
        let miss = ((prs[1] - lat) * METRES_PER_DEGREE).hypot((prs[0] - lon) * METRES_PER_DEGREE * lat.to_radians().cos());
        worst = worst.max(miss);
        assert!(miss < 0.05, "{name}: {miss:.3} m from the published PRS92 place");
        // PRS92 to WGS 84 with the height that came out lands on the WGS 84 place.
        let w = crs::convert(prs, crs_of(4683, 0), crs_of(4326, 0)).unwrap();
        let back = ((w[1] - wlat) * METRES_PER_DEGREE).hypot((w[0] - wlon) * METRES_PER_DEGREE * wlat.to_radians().cos());
        assert!(back < 0.005 && (w[2] - wh).abs() < 0.005, "{name}: round trip {back:.4} m, {:.4} m in height", w[2] - wh);
    }
    println!("largest miss of the PRS92 datum shift at the NAMRIA stations: {worst:.4} m");
}

#[test]
fn namria_ngw_50_ellipsoidal_heights_follow_the_datum_shift() {
    // NAMRIA's certificate: 15.386 m on PRS92 (Clarke 1866), 74.422 m on WGS 84.
    let w = crs::convert([dms(123.0, 21.0, 6.66798), dms(10.0, 53.0, 26.84456), 15.386], crs_of(4683, 0), crs_of(4326, 0)).unwrap();
    assert!((w[2] - 74.422).abs() < 0.05, "WGS 84 height {:.4}", w[2]);
    let miss = ((w[1] - dms(10.0, 53.0, 22.52478)) * METRES_PER_DEGREE).hypot((w[0] - dms(123.0, 21.0, 11.86863)) * METRES_PER_DEGREE);
    assert!(miss < 0.05, "{miss:.4} m from the published WGS 84 place");
}

// --- PROJ 9.8.1 --------------------------------------------------------------------

/// Latitude, longitude: places over every zone.
const PLACES: [(f64, f64); 10] = [(8.0, 117.3), (10.2, 117.9), (9.74, 118.74), (12.0, 119.9), (14.6, 121.0), (18.2, 120.6), (10.3, 123.9), (13.1, 123.7), (7.07, 125.6), (9.8, 126.1)];

/// `cs2cs EPSG:4683 EPSG:312z`: easting and northing in each zone, by place.
const PROJ_PTM: [[(f64, f64); 10]; 5] = [
    [(533071.861655, 884563.642210), (598614.574216, 1127986.531461), (690942.789445, 1077466.126285), (815929.931981, 1328598.836397), (931283.376259, 1618350.126081), (881015.505764, 2016638.491113), (1257505.995976, 1147094.209435), (1228028.728015, 1458291.960181), (1453581.827219, 790569.941148), (1502287.922111, 1097244.643622)],
    [(312566.995169, 884938.665804), (379468.765912, 1128054.276686), (471472.388910, 1076986.460142), (598012.416495, 1327095.521952), (715526.168988, 1615499.290589), (669267.746249, 2013634.670141), (1037330.022239, 1143024.829637), (1010171.538389, 1453362.145219), (1230710.460324, 786908.619409), (1280778.430288, 1091876.913970)],
    [(91840.870861, 886387.657912), (160184.272832, 1129478.475722), (251968.978992, 1077803.399822), (380204.808709, 1327174.574390), (500000.000000, 1614550.815332), (457687.242342, 2012942.486179), (817774.024488, 1140347.933722), (792878.164282, 1450176.595594), (1008716.143848, 784228.809626), (1060180.007382, 1087863.089189)],
    [(-129368.059314, 888919.382212), (-59491.806198, 1132267.604981), (32178.308641, 1079921.819493), (162262.857707, 1328836.456462), (284473.831012, 1615499.290589), (246064.940470, 2014558.168188), (598583.654658, 1139047.541874), (575907.690874, 1448716.773922), (787329.777369, 782514.075923), (840232.347031, 1085178.930646)],
    [(-351324.126207, 892549.232419), (-279814.515975, 1136438.336522), (-188155.462212, 1083354.398634), (-56058.383216, 1332090.910927), (68716.623741, 1618350.126081), (34191.627653, 2018490.522599), (379506.560219, 1139115.922677), (359020.814467, 1448974.215640), (566285.833428, 781753.971353), (620678.759614, 1083808.344953)],
];

/// `cs2cs EPSG:4326 EPSG:32651`.
const PROJ_UTM: [(f64, f64); 10] = [(-129140.395724, 888664.059330), (-59289.184823, 1131941.964669), (32347.670788, 1079611.440229), (162385.298718, 1328453.938516), (284552.124736, 1615033.118993), (246157.509072, 2013974.202530), (598547.959039, 1138720.249351), (575880.151259, 1448299.450653), (787225.912812, 782289.668285), (840109.181238, 1084867.130968)];

#[test]
fn projections_match_proj_to_the_millimetre_within_four_degrees_of_their_meridian() {
    for (z, row) in PROJ_PTM.iter().enumerate() {
        let zone = (z + 1) as u8;
        let meridian = 115.0 + 2.0 * f64::from(zone);
        for ((lat, lon), (e, n)) in PLACES.iter().zip(row) {
            let p = crs::convert([*lon, *lat, 0.0], crs_of(4683, 0), Crs::new(Horizontal::Ptm(zone), Vertical::Ellipsoidal)).unwrap();
            let miss = (p[0] - e).hypot(p[1] - n);
            let allowed = if (lon - meridian).abs() <= 4.0 { 0.001 } else { 0.01 };
            assert!(miss < allowed, "zone {zone} at {lat}, {lon}: {miss:.5} m from PROJ");
        }
    }
    for ((lat, lon), (e, n)) in PLACES.iter().zip(PROJ_UTM) {
        let p = crs::convert([*lon, *lat, 0.0], crs_of(4326, 0), crs_of(32651, 0)).unwrap();
        let allowed = if (lon - 123.0).abs() <= 4.0 { 0.001 } else { 0.01 };
        assert!((p[0] - e).hypot(p[1] - n) < allowed, "UTM at {lat}, {lon}: {p:?}");
    }
}

/// PROJ's pipeline for EPSG:15708 without dropping the height (cart, helmert
/// with convention=coordinate_frame, cart inverse): longitude, latitude and
/// height on WGS 84 for each place at 0, 100 and 1000 m on PRS92.
const PROJ_SHIFT: [[(f64, f64, f64); 10]; 3] = [
    [(117.3015232436, 7.9988558662, 50.2836571336), (117.9014684370, 10.1987170552, 47.1499294946), (118.7414793244, 9.7387692436, 50.2593162721), (119.9014230443, 11.9986418251, 47.8136559874), (121.0013593929, 14.5984951057, 43.5445292043), (120.6012757981, 18.1982638133, 31.5387727255), (123.9014578833, 10.2988550035, 61.7795389434), (123.7013902634, 13.0986558546, 54.2888263296), (125.6015343397, 7.0691328113, 72.7380874418), (126.1014644329, 9.7989442101, 68.3400284676)],
    [(117.3015232231, 7.9988558822, 150.2835510932), (117.9014684163, 10.1987170736, 147.1498234486), (118.7414793038, 9.7387692615, 150.2592102261), (119.9014230235, 11.9986418455, 147.8135499358), (121.0013593719, 14.5984951290, 143.5444231443), (120.6012757767, 18.1982638401, 131.5386666562), (123.9014578627, 10.2988550224, 161.7794328947), (123.7013902426, 13.0986558766, 154.2887202743), (125.6015343194, 7.0691328265, 172.7379814042), (126.1014644124, 9.7989442286, 168.3399224216)],
    [(117.3015230383, 7.9988560258, 1050.2825967325), (117.9014682303, 10.1987172394, 1047.1488690358), (118.7414791181, 9.7387694232, 1050.2582558226), (119.9014228364, 11.9986420299, 1047.8125954755), (121.0013591829, 14.5984953385, 1043.5434686169), (120.6012755841, 18.1982640807, 1031.5377120348), (123.9014576777, 10.2988551924, 1061.7784784762), (123.7013900556, 13.0986560740, 1054.2877657814), (125.6015341367, 7.0691329639, 1072.7370270584), (126.1014642286, 9.7989443947, 1068.3389680125)],
];

#[test]
fn the_datum_shift_matches_proj_to_the_millimetre() {
    for (row, h) in PROJ_SHIFT.iter().zip([0.0, 100.0, 1000.0]) {
        for ((lat, lon), (wlon, wlat, wh)) in PLACES.iter().zip(row) {
            let w = crs::convert([*lon, *lat, h], crs_of(4683, 0), crs_of(4326, 0)).unwrap();
            assert!((w[0] - wlon).abs() * METRES_PER_DEGREE < 0.001 && (w[1] - wlat).abs() * METRES_PER_DEGREE < 0.001, "{lat}, {lon}, {h}: {w:?}");
            assert!((w[2] - wh).abs() < 0.001, "{lat}, {lon}, {h}: height {} against {wh}", w[2]);
        }
    }
}

/// `cct +proj=vgridshift +grids=us_nga_egm08_25.tif`: longitude, latitude, N.
const PROJ_GEOID: [(f64, f64, f64); 8] = [(121.0123, 14.5871, 43.443288), (120.9876, 14.4321, 43.401161), (123.8911, 10.3157, 63.076431), (125.6128, 7.0731, 67.813985), (118.7381, 9.7392, 50.446461), (120.5937, 18.1977, 36.545791), (126.0711, 9.7903, 66.121661), (124.2345, 12.3456, 57.503927)];

#[test]
fn the_geoid_matches_proj_between_nodes() {
    for (lon, lat, n) in PROJ_GEOID {
        let ours = geoid::undulation(lat, lon).unwrap();
        // The grid's values are rounded to 2 mm.
        assert!((ours - n).abs() < 0.0015, "{lat}, {lon}: {ours:.4} against {n}");
    }
    assert!(geoid::undulation(3.9, 120.0).is_none() && geoid::undulation(12.0, 127.1).is_none());
    // At the corners, nodes are read exactly.
    assert!(geoid::undulation(geoid::SOUTH, geoid::WEST).is_some() && geoid::undulation(geoid::NORTH, geoid::EAST).is_some());
}

#[test]
fn egm2008_heights_are_ellipsoidal_heights_less_the_undulation() {
    // Manila, WGS 84 ellipsoidal 100 m: H = 100 - N.
    let n = geoid::undulation(14.5871, 121.0123).unwrap();
    let h = crs::convert([121.0123, 14.5871, 100.0], crs_of(4326, 0), crs_of(4326, 3855)).unwrap();
    assert!((h[2] - (100.0 - n)).abs() < 1e-9 && (h[0] - 121.0123).abs() < 1e-12 && (h[1] - 14.5871).abs() < 1e-12, "{h:?}");
    // Between datums, an EGM2008 height does not change.
    let ptm = crs::convert([501_673.684, 1_589_616.030, 63.047], crs_of(3123, 3855), crs_of(32651, 3855)).unwrap();
    assert!((ptm[2] - 63.047).abs() < 1e-6, "{ptm:?}");
    // MMA-56: the 2007 road study's orthometric height (63.047 m) lies 2.54 m
    // below its EGM2008 height (65.588 m): that study used another geoid or
    // levelling. EGM2008 heights are not every survey's MSL.
    let egm = crs::convert([dms(121.0, 1.0, 0.77869), dms(14.0, 22.0, 23.24884), 109.3519], crs_of(4326, 0), crs_of(4326, 3855)).unwrap();
    assert!((egm[2] - 65.588).abs() < 0.002, "EGM2008 height {:.4}", egm[2]);
}

// --- Every pair, both ways -----------------------------------------------------------

#[test]
fn every_pair_of_systems_goes_there_and_back_within_a_millimetre() {
    let systems: Vec<Crs> = Horizontal::ALL.iter().flat_map(|h| [Crs::new(*h, Vertical::Ellipsoidal), Crs::new(*h, Vertical::Egm2008)]).collect();
    for (lat, lon) in [(14.6, 121.0), (10.3, 123.9), (7.07, 125.6), (9.74, 118.74)] {
        let start = crs_of(4326, 0);
        for from in &systems {
            let p = crs::convert([lon, lat, 50.0], start, *from).unwrap();
            for to in &systems {
                let q = crs::convert(p, *from, *to).unwrap();
                let back = crs::convert(q, *to, *from).unwrap();
                let scale = if from.horizontal.geographic() { METRES_PER_DEGREE } else { 1.0 };
                let miss = ((back[0] - p[0]) * scale).hypot((back[1] - p[1]) * scale);
                assert!(miss < 0.001 && (back[2] - p[2]).abs() < 0.001, "{} -> {} and back: {miss:.5} m, {:.5} m in height", from.name(), to.name(), back[2] - p[2]);
            }
        }
    }
}

// --- Refusals, names, files ------------------------------------------------------------

#[test]
fn places_outside_the_philippines_are_refused_for_prs92_and_egm2008() {
    let far = crs::convert([139.7, 35.7, 0.0], crs_of(4326, 0), crs_of(4683, 0)).unwrap_err();
    assert!(far.contains("outside the Philippines"), "{far}");
    let no_geoid = crs::convert([128.0, 12.0, 0.0], crs_of(4326, 0), crs_of(4326, 3855)).unwrap_err();
    assert!(no_geoid.contains("EGM2008 grid"), "{no_geoid}");
    let wide = crs::convert([3_000_000.0, 1_500_000.0, 0.0], crs_of(3123, 0), crs_of(4683, 0)).unwrap_err();
    assert!(wide.contains("central meridian"), "{wide}");
    assert!(Crs::from_epsg(2154, 0).unwrap_err().contains("EPSG:2154"));
    assert!(Crs::from_epsg(3123, 5773).is_err());
}

#[test]
fn a_system_is_saved_by_its_epsg_codes() {
    let c = crs_of(3123, 3855);
    let text = serde_json::to_string(&c).unwrap();
    assert_eq!(text, r#"{"horizontal":3123,"vertical":3855}"#);
    assert_eq!(serde_json::from_str::<Crs>(&text).unwrap(), c);
    let e: Crs = serde_json::from_str(r#"{"horizontal":32651,"vertical":null}"#).unwrap();
    assert_eq!(e, Crs::new(Horizontal::Utm51N, Vertical::Ellipsoidal));
    assert_eq!(serde_json::from_str::<Crs>(r#"{"horizontal":32651}"#).unwrap(), e);
    assert!(serde_json::from_str::<Crs>(r#"{"horizontal":27700}"#).is_err());
    assert_eq!(c.name(), "PRS92 / Philippines zone 3 (EPSG:3123), EGM2008 heights (EPSG:3855)");
}

#[test]
fn the_wkt_is_what_proj_writes() {
    // projinfo EPSG:3123+3855 -o WKT1_GDAL --single-line
    let proj = r#"COMPD_CS["PRS92 / Philippines zone 3 + EGM2008 height",PROJCS["PRS92 / Philippines zone 3",GEOGCS["PRS92",DATUM["Philippine_Reference_System_1992",SPHEROID["Clarke 1866",6378206.4,294.978698213898,AUTHORITY["EPSG","7008"]],AUTHORITY["EPSG","6683"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4683"]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",121],PARAMETER["scale_factor",0.99995],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],AXIS["Northing",NORTH],AUTHORITY["EPSG","3123"]],VERT_CS["EGM2008 height",VERT_DATUM["EGM2008 geoid",2005,AUTHORITY["EPSG","1027"]],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Gravity-related height",UP],AUTHORITY["EPSG","3855"]]]"#;
    assert_eq!(crs_of(3123, 3855).wkt(), proj);
    // projinfo EPSG:32651
    let utm = r#"PROJCS["WGS 84 / UTM zone 51N",GEOGCS["WGS 84",DATUM["WGS_1984",SPHEROID["WGS 84",6378137,298.257223563,AUTHORITY["EPSG","7030"]],AUTHORITY["EPSG","6326"]],PRIMEM["Greenwich",0,AUTHORITY["EPSG","8901"]],UNIT["degree",0.0174532925199433,AUTHORITY["EPSG","9122"]],AUTHORITY["EPSG","4326"]],PROJECTION["Transverse_Mercator"],PARAMETER["latitude_of_origin",0],PARAMETER["central_meridian",123],PARAMETER["scale_factor",0.9996],PARAMETER["false_easting",500000],PARAMETER["false_northing",0],UNIT["metre",1,AUTHORITY["EPSG","9001"]],AXIS["Easting",EAST],AXIS["Northing",NORTH],AUTHORITY["EPSG","32651"]]"#;
    assert_eq!(crs_of(32651, 0).wkt(), utm);
    assert!(crs_of(3125, 0).wkt().contains(r#"PARAMETER["central_meridian",125]"#));
    assert!(crs_of(4683, 0).wkt().starts_with(r#"GEOGCS["PRS92""#));
}

#[test]
fn angles_are_read_as_people_type_them() {
    let near = |a: Option<f64>, b: f64| a.is_some_and(|a| (a - b).abs() < 1e-12);
    assert!(near(crs::parse_angle(r#"14°22'28.61221" N"#), dms(14.0, 22.0, 28.61221)));
    assert!(near(crs::parse_angle("121 00 55.86565 E"), dms(121.0, 0.0, 55.86565)));
    assert!(near(crs::parse_angle("14.5"), 14.5));
    assert!(near(crs::parse_angle("S 7°30′"), -7.5));
    assert!(near(crs::parse_angle("-7 30"), -7.5));
    assert!(crs::parse_angle("14 61 0").is_none());
    assert!(crs::parse_angle("north").is_none());
}
