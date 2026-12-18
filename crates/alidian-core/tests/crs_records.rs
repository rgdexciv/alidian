//! The coordinate system a LAS file states: read from its WKT or GeoTIFF
//! key records, as Alidian, PROJ, GDAL and Esri write them.

use alidian_core::crs::records::{stated, Heights, Stated};
use alidian_core::crs::{Crs, Horizontal, Vertical};
use alidian_core::io::Vlr;

fn wkt(text: &str) -> Vlr {
    let mut data = text.as_bytes().to_vec();
    data.push(0);
    Vlr { user: "LASF_Projection".into(), record: 2112, description: "OGC WKT".into(), data }
}

/// A GeoTIFF key directory holding these (key, location, count, value) entries.
fn keys(entries: &[[u16; 4]]) -> Vlr {
    let mut words = vec![1u16, 1, 0, entries.len() as u16];
    for e in entries {
        words.extend_from_slice(e);
    }
    Vlr { user: "LASF_Projection".into(), record: 34735, description: "GeoKeyDirectoryTag".into(), data: words.iter().flat_map(|w| w.to_le_bytes()).collect() }
}

#[test]
fn every_system_reads_back_from_its_own_export() {
    for h in Horizontal::ALL {
        assert_eq!(stated(&Crs::new(h, Vertical::Egm2008).las_records()), Stated::Known(h, Heights::Said(Vertical::Egm2008)), "{}", h.name());
        // Ellipsoidal heights are written as no vertical system at all.
        assert_eq!(stated(&Crs::new(h, Vertical::Ellipsoidal).las_records()), Stated::Known(h, Heights::NotSaid), "{}", h.name());
    }
}

#[test]
fn gdal_wkt_laid_out_over_lines() {
    let text = r#"PROJCS["PRS92 / Philippines zone 3",
    GEOGCS["PRS92",
        DATUM["Philippine_Reference_System_1992",
            SPHEROID["Clarke 1866",6378206.4,294.978698213898,
                AUTHORITY["EPSG","7008"]],
            TOWGS84[-127.62,-67.24,-47.04,-3.068,4.903,1.578,-1.06],
            AUTHORITY["EPSG","6683"]],
        PRIMEM["Greenwich",0,
            AUTHORITY["EPSG","8901"]],
        UNIT["degree",0.0174532925199433,
            AUTHORITY["EPSG","9122"]],
        AUTHORITY["EPSG","4683"]],
    PROJECTION["Transverse_Mercator"],
    PARAMETER["latitude_of_origin",0],
    PARAMETER["central_meridian",121],
    PARAMETER["scale_factor",0.99995],
    PARAMETER["false_easting",500000],
    PARAMETER["false_northing",0],
    UNIT["metre",1,
        AUTHORITY["EPSG","9001"]],
    AXIS["Easting",EAST],
    AXIS["Northing",NORTH],
    AUTHORITY["EPSG","3123"]]
"#;
    assert_eq!(stated(&[wkt(text)]), Stated::Known(Horizontal::Ptm(3), Heights::NotSaid));
}

#[test]
fn wkt2_ids() {
    let text = r#"COMPOUNDCRS["WGS 84 / UTM zone 51N + EGM2008 height",
  PROJCRS["WGS 84 / UTM zone 51N",
    BASEGEOGCRS["WGS 84",DATUM["World Geodetic System 1984",ELLIPSOID["WGS 84",6378137,298.257223563,LENGTHUNIT["metre",1]]],PRIMEM["Greenwich",0,ANGLEUNIT["degree",0.0174532925199433]],ID["EPSG",4326]],
    CONVERSION["UTM zone 51N",METHOD["Transverse Mercator",ID["EPSG",9807]],PARAMETER["Longitude of natural origin",123,ANGLEUNIT["degree",0.0174532925199433],ID["EPSG",8802]]],
    CS[Cartesian,2],AXIS["(E)",east,ORDER[1],LENGTHUNIT["metre",1]],AXIS["(N)",north,ORDER[2],LENGTHUNIT["metre",1]],
    ID["EPSG",32651]],
  VERTCRS["EGM2008 height",VDATUM["EGM2008 geoid"],CS[vertical,1],AXIS["gravity-related height (H)",up,LENGTHUNIT["metre",1]],ID["EPSG",3855]]]"#;
    assert_eq!(stated(&[wkt(text)]), Stated::Known(Horizontal::Utm51N, Heights::Said(Vertical::Egm2008)));
}

#[test]
fn esri_wkt_without_codes_is_read_by_name() {
    let ptm = r#"PROJCS["PRS_1992_Philippines_Zone_III",GEOGCS["GCS_PRS_1992",DATUM["D_Philippine_Reference_System_1992",SPHEROID["Clarke_1866",6378206.4,294.9786982]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["False_Easting",500000.0],PARAMETER["False_Northing",0.0],PARAMETER["Central_Meridian",121.0],PARAMETER["Scale_Factor",0.99995],PARAMETER["Latitude_Of_Origin",0.0],UNIT["Meter",1.0]]"#;
    assert_eq!(stated(&[wkt(ptm)]), Stated::Known(Horizontal::Ptm(3), Heights::NotSaid));
    let utm = r#"COMPD_CS["WGS_1984_UTM_Zone_51N + EGM2008_Geoid",PROJCS["WGS_1984_UTM_Zone_51N",GEOGCS["GCS_WGS_1984",DATUM["D_WGS_1984",SPHEROID["WGS_1984",6378137.0,298.257223563]],PRIMEM["Greenwich",0.0],UNIT["Degree",0.0174532925199433]],PROJECTION["Transverse_Mercator"],PARAMETER["Central_Meridian",123.0],UNIT["Meter",1.0]],VERTCS["EGM2008_Geoid",VDATUM["EGM2008_Geoid"],PARAMETER["Vertical_Shift",0.0],PARAMETER["Direction",1.0],UNIT["Meter",1.0]]]"#;
    assert_eq!(stated(&[wkt(utm)]), Stated::Known(Horizontal::Utm51N, Heights::Said(Vertical::Egm2008)));
    // In US survey feet, it is not a system Alidian knows.
    let feet = utm.replace(r#"PARAMETER["Central_Meridian",123.0],UNIT["Meter",1.0]"#, r#"PARAMETER["Central_Meridian",123.0],UNIT["Foot_US",0.3048006096012192]"#);
    assert!(matches!(stated(&[wkt(&feet)]), Stated::Unknown(what) if what.contains("WGS_1984_UTM_Zone_51N")));
}

#[test]
fn other_heights_are_said_but_not_taken() {
    let egm96 = Crs::new(Horizontal::Utm51N, Vertical::Egm2008).wkt().replace(r#"AUTHORITY["EPSG","3855"]"#, r#"AUTHORITY["EPSG","5773"]"#);
    let s = stated(&[wkt(&egm96)]);
    assert_eq!(s, Stated::Known(Horizontal::Utm51N, Heights::Other("heights in EPSG:5773".into())));
    assert!(s.describe().contains("does not convert"), "{}", s.describe());
}

#[test]
fn a_system_alidian_does_not_know_is_named() {
    let luzon = r#"PROJCS["Luzon 1911 / Philippines zone III",GEOGCS["Luzon 1911",AUTHORITY["EPSG","4253"]],UNIT["metre",1],AUTHORITY["EPSG","25393"]]"#;
    assert_eq!(stated(&[wkt(luzon)]), Stated::Unknown("Luzon 1911 / Philippines zone III (EPSG:25393)".into()));
}

#[test]
fn geokeys_projected_with_heights() {
    let k = keys(&[[1024, 0, 1, 1], [3072, 0, 1, 32651], [3076, 0, 1, 9001], [4096, 0, 1, 3855], [4099, 0, 1, 9001]]);
    assert_eq!(stated(&[k]), Stated::Known(Horizontal::Utm51N, Heights::Said(Vertical::Egm2008)));
    let k = keys(&[[1024, 0, 1, 1], [3072, 0, 1, 3125]]);
    assert_eq!(stated(&[k]), Stated::Known(Horizontal::Ptm(5), Heights::NotSaid));
}

#[test]
fn geokeys_geographic() {
    assert_eq!(stated(&[keys(&[[1024, 0, 1, 2], [2048, 0, 1, 4683]])]), Stated::Known(Horizontal::Prs92, Heights::NotSaid));
}

#[test]
fn geokeys_user_defined_and_unknown() {
    assert_eq!(stated(&[keys(&[[1024, 0, 1, 1], [3072, 0, 1, 32767]])]), Stated::Unknown("a system the file defines itself".into()));
    assert_eq!(stated(&[keys(&[[1024, 0, 1, 1]])]), Stated::Unknown("a system the file defines itself".into()));
    assert_eq!(stated(&[keys(&[[3072, 0, 1, 25393]])]), Stated::Unknown("EPSG:25393".into()));
}

#[test]
fn geokeys_heights_in_feet() {
    let k = keys(&[[3072, 0, 1, 32651], [4096, 0, 1, 3855], [4099, 0, 1, 9003]]);
    assert_eq!(stated(&[k]), Stated::Known(Horizontal::Utm51N, Heights::Other("heights not in metres".into())));
}

#[test]
fn wkt_wins_over_geokeys() {
    let both = [keys(&[[3072, 0, 1, 32651]]), wkt(&Crs::new(Horizontal::Ptm(4), Vertical::Egm2008).wkt())];
    assert_eq!(stated(&both), Stated::Known(Horizontal::Ptm(4), Heights::Said(Vertical::Egm2008)));
    // A WKT that cannot be read leaves the keys to say.
    let broken = [keys(&[[3072, 0, 1, 32651]]), wkt("PROJCS[\"half")];
    assert_eq!(stated(&broken), Stated::Known(Horizontal::Utm51N, Heights::NotSaid));
    assert!(matches!(stated(&[wkt("PROJCS[\"half")]), Stated::Unknown(_)));
}

#[test]
fn nothing_or_broken_keys_say_nothing() {
    assert_eq!(stated(&[]), Stated::Nothing);
    let mut short = keys(&[[3072, 0, 1, 32651]]);
    short.data.truncate(10);
    assert_eq!(stated(&[short]), Stated::Nothing);
    let other_user = Vlr { user: "Someone".into(), ..wkt(&Crs::new(Horizontal::Utm51N, Vertical::Egm2008).wkt()) };
    assert_eq!(stated(&[other_user]), Stated::Nothing);
    // A value held elsewhere (location not 0) is not a code.
    assert_eq!(stated(&[keys(&[[3072, 34736, 1, 0]])]), Stated::Nothing);
}
