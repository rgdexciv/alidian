//! E57 scans, read through the `e57` crate. A file can hold several scans;
//! they are read one after another, each moved into the file's common frame.

use super::{plural, IoError, PointSource, ReadSeek, SourceInfo};
use crate::cloud::{Attrs, Points};
use e57::{CartesianCoordinate, E57Reader, PointCloud, PointCloudReaderSimple};

type Source = Box<dyn ReadSeek>;

/// Points looked at when opening, to find one with a position.
const SAMPLE: usize = 4096;

fn e57_error(e: e57::Error) -> IoError {
    IoError::Format(format!("The E57 file could not be read: {e}."))
}

pub(crate) struct E57Source {
    // Field order matters: `scan` borrows from `reader`, so it is declared
    // first and therefore dropped first.
    scan: Option<PointCloudReaderSimple<'static, Source>>,
    reader: Box<E57Reader<Source>>,
    clouds: Vec<PointCloud>,
    /// The scan being read, or the next one to open.
    cloud: usize,
    row: u64,
    skipped: u64,
    done: bool,
    has_rgb: bool,
    has_intensity: bool,
    info: SourceInfo,
}

pub fn open(reader: Source) -> Result<Box<dyn PointSource>, IoError> {
    let reader = Box::new(E57Reader::new(reader).map_err(e57_error)?);
    let clouds = reader.pointclouds();
    let has_rgb = clouds.iter().any(PointCloud::has_color);
    let has_intensity = clouds.iter().any(PointCloud::has_intensity);
    let mut attrs = Attrs::default();
    if has_rgb {
        attrs.insert(Attrs::RGB);
    }
    if has_intensity {
        attrs.insert(Attrs::INTENSITY);
    }
    let count = clouds.iter().map(|c| c.records).fold(0u64, u64::saturating_add);
    let info = SourceInfo { count: Some(count), bounds: None, attrs, anchor: [0.0; 3], warnings: Vec::new(), crs: Vec::new(), layout: None };
    let mut source = E57Source { scan: None, reader, clouds, cloud: 0, row: 0, skipped: 0, done: false, has_rgb, has_intensity, info };

    // Find a first point to anchor the scene on.
    let mut seen = 0;
    'find: while seen < SAMPLE && source.open_scan()? {
        while let Some(point) = source.scan.as_mut().and_then(Iterator::next) {
            seen += 1;
            if let Ok(e57::Point { cartesian: CartesianCoordinate::Valid { x, y, z }, .. }) = point {
                if x.is_finite() && y.is_finite() && z.is_finite() {
                    source.info.anchor = [x, y, z];
                    break 'find;
                }
            }
            if seen >= SAMPLE {
                break 'find;
            }
        }
        source.cloud += 1;
        source.scan = None;
    }
    source.rewind()?;
    Ok(Box::new(source))
}

impl E57Source {
    /// Open the scan `self.cloud` points at. False when there are no more.
    fn open_scan(&mut self) -> Result<bool, IoError> {
        self.scan = None;
        let Some(cloud) = self.clouds.get(self.cloud) else {
            return Ok(false);
        };
        // SAFETY: the scan reader borrows the file reader for as long as it
        // lives. The file reader is boxed, so it never moves; `scan` is
        // dropped before it (field order) and was cleared just above, so no
        // other borrow of the file reader exists while this one does.
        let reader: &'static mut E57Reader<Source> = unsafe { &mut *std::ptr::addr_of_mut!(*self.reader) };
        self.scan = Some(reader.pointcloud_simple(cloud).map_err(e57_error)?);
        Ok(true)
    }

    fn finish(&mut self) {
        if self.done {
            return;
        }
        self.done = true;
        self.scan = None;
        if self.skipped > 0 {
            let what = plural(self.skipped, "point has no position and was", "points have no position and were");
            self.info.warnings.push(format!("{what} skipped."));
        }
    }
}

fn byte(v: f32) -> u8 {
    (v * 255.0).round() as u8
}

impl PointSource for E57Source {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    fn read(&mut self, origin: [f64; 3], max: usize, out: &mut Points) -> Result<usize, IoError> {
        let mut appended = 0;
        while appended < max && !self.done {
            if self.scan.is_none() && !self.open_scan()? {
                self.finish();
                break;
            }
            let point = match self.scan.as_mut().and_then(Iterator::next) {
                None => {
                    self.scan = None;
                    self.cloud += 1;
                    continue;
                }
                Some(Err(e)) => {
                    self.info.warnings.push(format!("The file is damaged after point {}: {e}.", self.row));
                    self.info.count = Some(self.row);
                    self.finish();
                    break;
                }
                Some(Ok(point)) => point,
            };
            let index = self.row;
            self.row += 1;
            let CartesianCoordinate::Valid { x, y, z } = point.cartesian else {
                self.skipped += 1;
                continue;
            };
            let pos = [(x - origin[0]) as f32, (y - origin[1]) as f32, (z - origin[2]) as f32];
            if !pos.iter().all(|v| v.is_finite()) {
                self.skipped += 1;
                continue;
            }
            out.pos.push(pos);
            out.index.push(index.min(u64::from(u32::MAX)) as u32);
            if self.has_rgb {
                out.rgb.push(point.color.map_or([255; 3], |c| [byte(c.red), byte(c.green), byte(c.blue)]));
            }
            if self.has_intensity {
                out.intensity.push(point.intensity.map_or(0, |v| (v * 65535.0).round() as u16));
            }
            appended += 1;
        }
        Ok(appended)
    }

    fn rewind(&mut self) -> Result<(), IoError> {
        self.scan = None;
        self.cloud = 0;
        self.row = 0;
        self.skipped = 0;
        self.done = false;
        self.info.warnings.clear();
        self.info.count = Some(self.clouds.iter().map(|c| c.records).fold(0u64, u64::saturating_add));
        Ok(())
    }
}
