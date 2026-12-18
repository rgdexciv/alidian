use alidian_core::io::IoError;
use alidian_core::sequence::{self, Kind, MemFolder};
use glam::{DMat3, DQuat, DVec3};

/// A KITTI sweep: four floats a point.
fn kitti_bin(points: &[[f32; 4]]) -> Vec<u8> {
    points.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

/// A nuScenes sweep: five floats a point.
fn nuscenes_bin(points: &[[f32; 5]]) -> Vec<u8> {
    points.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

const P2: [f64; 12] = [721.5377, 0.0, 609.5593, 44.85728, 0.0, 721.5377, 172.854, 0.2163791, 0.0, 0.0, 1.0, 0.002745884];

fn line(key: &str, values: &[f64]) -> String {
    format!("{key}: {}\n", values.iter().map(|v| format!("{v:e}")).collect::<Vec<_>>().join(" "))
}

#[test]
fn kitti_calibration_projects_known_point() {
    // The lidar looks along x with z up; the camera along z with y down.
    let calib = line("P2", &P2) + &line("R0_rect", &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]) + &line("Tr_velo_to_cam", &[0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
    let folder = MemFolder::new()
        .with("training/velodyne/000000.bin", kitti_bin(&[[10.0, 0.0, 0.0, 0.5], [12.0, 1.0, -1.5, 1.0]]))
        .with("training/velodyne/000001.bin", kitti_bin(&[[5.0, 2.0, 0.0, 0.25]]))
        .with("training/calib/000000.txt", calib.clone())
        .with("training/calib/000001.txt", calib)
        .with("training/image_2/000000.png", b"png".to_vec());
    let seq = sequence::open(&folder).unwrap();
    assert_eq!(seq.kind, Kind::KittiObject);
    assert!(!seq.has_poses && seq.frames.iter().all(|f| f.pose.is_none()), "object frames are each on their own");
    assert_eq!(seq.frames.len(), 2);
    assert_eq!(seq.frames[0].images.len(), 1);
    assert_eq!(seq.frames[0].images[0].path, "training/image_2/000000.png");
    assert!(seq.frames[1].images.is_empty(), "no picture, no reference to one");

    // Straight ahead, 10 m: the full projection P2 · (0, 0, 10, 1).
    let z = 10.0 + P2[11];
    let expected = [(P2[2] * 10.0 + P2[3]) / z, (P2[6] * 10.0 + P2[7]) / z];
    let got = seq.cameras[0].project(DVec3::new(10.0, 0.0, 0.0)).expect("it is in front of the camera");
    assert!((got[0] - expected[0]).abs() < 1e-9 && (got[1] - expected[1]).abs() < 1e-9, "{got:?} vs {expected:?}");
    assert!(seq.cameras[0].project(DVec3::new(-10.0, 0.0, 0.0)).is_none(), "behind the camera");

    let points = seq.points(&folder, 0, true).unwrap();
    assert_eq!(points.pos, [[10.0, 0.0, 0.0], [12.0, 1.0, -1.5]]);
    assert_eq!(points.intensity, [32767, 65535]);
    assert_eq!(points.index, [0, 1]);
}

/// One line of GPS and inertial readings: position and heading, the rest zero.
fn oxts(lat: f64, lon: f64, alt: f64, yaw: f64) -> String {
    let mut v = vec![lat, lon, alt, 0.0, 0.0, yaw];
    v.extend([0.0; 24]);
    v.iter().map(|x| format!("{x}")).collect::<Vec<_>>().join(" ")
}

#[test]
fn kitti_oxts_first_pose_is_identity() {
    let (lat, lon) = (49.011_f64, 8.4227_f64);
    // Ten metres east is this much longitude at this latitude.
    let east = (10.0 / (6_378_137.0 * lat.to_radians().cos())).to_degrees();
    let drive = "2011_09_26/2011_09_26_drive_0001_sync";
    let folder = MemFolder::new()
        .with(&format!("{drive}/velodyne_points/data/0000000000.bin"), kitti_bin(&[[1.0, 0.0, 0.0, 0.1]]))
        .with(&format!("{drive}/velodyne_points/data/0000000001.bin"), kitti_bin(&[[1.0, 0.0, 0.0, 0.1]]))
        .with(&format!("{drive}/velodyne_points/data/0000000002.bin"), kitti_bin(&[[1.0, 0.0, 0.0, 0.1]]))
        .with(&format!("{drive}/velodyne_points/timestamps.txt"), "2011-09-26 13:02:25.900000000\n2011-09-26 13:02:26.000000000\n2011-09-26 13:02:26.100000000\n")
        .with(&format!("{drive}/oxts/data/0000000000.txt"), oxts(lat, lon, 110.0, 0.0))
        .with(&format!("{drive}/oxts/data/0000000001.txt"), oxts(lat, lon + east, 110.0, 0.0))
        .with(&format!("{drive}/oxts/data/0000000002.txt"), oxts(lat, lon + east, 112.0, std::f64::consts::FRAC_PI_2))
        .with("2011_09_26/calib_imu_to_velo.txt", "calib_time: 25-Sep-2011 10:00:00\nR: 1 0 0 0 1 0 0 0 1\nT: -0.8 0.3 -0.8\n");
    let seq = sequence::open(&folder).unwrap();
    assert_eq!(seq.kind, Kind::KittiRaw);
    assert_eq!(seq.name, "2011_09_26_drive_0001_sync");
    assert!(seq.has_poses);
    let times: Vec<f64> = seq.frames.iter().map(|f| (f.time * 1000.0).round() / 1000.0).collect();
    assert_eq!(times, [0.0, 0.1, 0.2]);

    let first = seq.frames[0].pose.unwrap();
    assert!(first.abs_diff_eq(glam::DMat4::IDENTITY, 1e-9), "{first:?}");
    let moved = seq.frames[1].pose.unwrap().transform_point3(DVec3::ZERO);
    assert!((moved - DVec3::new(10.0, 0.0, 0.0)).length() < 0.01, "ten metres east: {moved:?}");
    // Turned a quarter to the left: the sensor's forward now points north.
    let ahead = seq.frames[2].pose.unwrap().transform_vector3(DVec3::X);
    assert!((ahead - DVec3::Y).length() < 1e-6, "{ahead:?}");
    let up = seq.frames[2].pose.unwrap().transform_point3(DVec3::ZERO).z;
    assert!((up - 2.0).abs() < 1e-6);

    // In the world's frame, the same sweep lies where the sensor was.
    let world = seq.points(&folder, 1, true).unwrap();
    assert!((world.pos[0][0] - 11.0).abs() < 0.01);
    assert_eq!(seq.points(&folder, 1, false).unwrap().pos[0], [1.0, 0.0, 0.0]);
}

#[test]
fn nuscenes_tables_resolve_tokens() {
    // The camera looks along the vehicle's x; its own axes are x right, y down, z ahead.
    let turn = DQuat::from_mat3(&DMat3::from_cols(DVec3::new(0.0, -1.0, 0.0), DVec3::new(0.0, 0.0, -1.0), DVec3::new(1.0, 0.0, 0.0)));
    let camera_rotation = format!("[{}, {}, {}, {}]", turn.w, turn.x, turn.y, turn.z);
    let folder = MemFolder::new()
        .with("v1.0-mini/scene.json", r#"[{"token": "s1", "name": "scene-0002", "first_sample_token": "x", "nbr_samples": 1}, {"token": "s0", "name": "scene-0001", "first_sample_token": "a", "nbr_samples": 2}]"#)
        .with("v1.0-mini/sample.json", r#"[{"token": "a", "timestamp": 1000000, "scene_token": "s0", "prev": "", "next": "b"}, {"token": "b", "timestamp": 1500000, "scene_token": "s0", "prev": "a", "next": ""}, {"token": "x", "timestamp": 9000000, "scene_token": "s1", "prev": "", "next": ""}]"#)
        .with(
            "v1.0-mini/sample_data.json",
            r#"[
                {"token": "d1", "sample_token": "a", "ego_pose_token": "e1", "calibrated_sensor_token": "cl", "filename": "samples/LIDAR_TOP/a.pcd.bin", "is_key_frame": true},
                {"token": "d2", "sample_token": "a", "ego_pose_token": "e1", "calibrated_sensor_token": "cc", "filename": "samples/CAM_FRONT/a.jpg", "is_key_frame": true},
                {"token": "d3", "sample_token": "b", "ego_pose_token": "e2", "calibrated_sensor_token": "cl", "filename": "samples/LIDAR_TOP/b.pcd.bin", "is_key_frame": true},
                {"token": "d4", "sample_token": "b", "ego_pose_token": "e2", "calibrated_sensor_token": "cl", "filename": "sweeps/LIDAR_TOP/between.pcd.bin", "is_key_frame": false}
            ]"#,
        )
        .with("v1.0-mini/ego_pose.json", r#"[{"token": "e1", "translation": [100.0, 200.0, 0.0], "rotation": [1, 0, 0, 0]}, {"token": "e2", "translation": [105.0, 200.0, 0.0], "rotation": [1, 0, 0, 0]}]"#)
        .with(
            "v1.0-mini/calibrated_sensor.json",
            format!(
                r#"[{{"token": "cl", "sensor_token": "sl", "translation": [1.0, 0.0, 2.0], "rotation": [1, 0, 0, 0], "camera_intrinsic": []}},
                    {{"token": "cc", "sensor_token": "sc", "translation": [1.5, 0.0, 1.5], "rotation": {camera_rotation}, "camera_intrinsic": [[1266.0, 0.0, 816.0], [0.0, 1266.0, 491.0], [0.0, 0.0, 1.0]]}}]"#
            ),
        )
        .with("v1.0-mini/sensor.json", r#"[{"token": "sl", "channel": "LIDAR_TOP", "modality": "lidar"}, {"token": "sc", "channel": "CAM_FRONT", "modality": "camera"}]"#)
        .with("samples/LIDAR_TOP/a.pcd.bin", nuscenes_bin(&[[3.0, 0.0, 0.0, 255.0, 0.0], [f32::NAN, 0.0, 0.0, 1.0, 0.0]]))
        .with("samples/LIDAR_TOP/b.pcd.bin", nuscenes_bin(&[[3.0, 0.0, 0.0, 0.0, 0.0]]))
        .with("samples/CAM_FRONT/a.jpg", b"jpg".to_vec());

    let seq = sequence::open(&folder).unwrap();
    assert_eq!(seq.kind, Kind::NuScenes);
    assert_eq!(seq.name, "scene-0001 (1 of 2 scenes)");
    assert_eq!(seq.frames.len(), 2, "key frames only");
    assert_eq!(seq.frames[0].points, "samples/LIDAR_TOP/a.pcd.bin");
    assert_eq!(seq.frames[1].time, 0.5);
    assert!(seq.has_poses);
    assert!(seq.frames[0].pose.unwrap().abs_diff_eq(glam::DMat4::IDENTITY, 1e-9));
    let moved = seq.frames[1].pose.unwrap().transform_point3(DVec3::ZERO);
    assert!((moved - DVec3::new(5.0, 0.0, 0.0)).length() < 1e-9, "{moved:?}");

    assert_eq!(seq.cameras.len(), 1);
    assert_eq!(seq.cameras[0].name, "CAM_FRONT");
    assert_eq!(seq.frames[0].images.len(), 1);
    assert_eq!(seq.frames[0].images[0].path, "samples/CAM_FRONT/a.jpg");
    // Ten metres ahead of the lidar is half a metre below the camera's middle, 9.5 m away.
    let [u, v] = seq.cameras[0].project(DVec3::new(10.0, 0.0, 0.0)).unwrap();
    assert!((u - 816.0).abs() < 1e-6 && (v - (491.0 - 1266.0 * 0.5 / 9.5)).abs() < 1e-6, "{u} {v}");

    let points = seq.points(&folder, 1, true).unwrap();
    assert_eq!(points.pos, [[8.0, 0.0, 0.0]], "laid where the vehicle had moved to");
    let first = seq.points(&folder, 0, true).unwrap();
    assert_eq!(first.pos.len(), 1, "a point that is not a number is left out");
    assert_eq!(first.intensity, [65535]);
}

#[test]
fn a_folder_without_a_known_recording_is_refused() {
    let folder = MemFolder::new().with("notes/readme.txt", b"hello".to_vec()).with("cloud.las", b"LASF".to_vec());
    assert!(matches!(sequence::open(&folder), Err(IoError::Unsupported(_))));
    let empty = MemFolder::new().with("training/velodyne_points/data/readme.txt", b"no sweeps".to_vec());
    assert!(matches!(sequence::open(&empty), Err(IoError::Format(_))));
}

#[test]
fn a_sample_chain_that_loops_back_ends_instead_of_hanging() {
    let folder = MemFolder::new()
        .with("v1.0-mini/scene.json", r#"[{"token": "s0", "name": "scene-0001", "first_sample_token": "a"}]"#)
        .with("v1.0-mini/sample.json", r#"[{"token": "a", "timestamp": 1, "next": "b"}, {"token": "b", "timestamp": 2, "next": "a"}]"#)
        .with("v1.0-mini/sample_data.json", "[]")
        .with("v1.0-mini/ego_pose.json", "[]")
        .with("v1.0-mini/calibrated_sensor.json", "[]")
        .with("v1.0-mini/sensor.json", "[]");
    assert!(matches!(sequence::open(&folder), Err(IoError::Format(_))));
}
