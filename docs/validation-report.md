# Alidian validation report

How accurate Alidian's engine is, measured on shapes of known volume and on
public survey data with published answers. Every number below comes from
`crates/alidian-core/examples/validate.rs`, which calls the engine's own code:
the octree, Classify, the DTM and the volume. Nothing was tuned for the tests.

Run on 2026-12-18, engine commit `9726109`, release build in Kali WSL on a
laptop.

## Summary

| Check | Data | Result |
|---|---|---|
| Volume | Cone stockpile (r 10 m, h 5 m, 523.599 m³) and triangular prism (20 × 8 × 3 m, 240 m³), synthetic | Error 0.024 m³ (0.005 %) or less on the cone and 0.033 m³ (0.014 %) or less on the prism, at 0.25 to 1 m cells, with and without ±3 cm noise |
| Ground classification | ISPRS filter test: 15 reference samples, 384,955 hand-labelled points | Mean total error 5.91 % (Type I 5.54 %, Type II 7.66 %), kappa 80.67 %. Second of nine beside the eight filters of the 2003 test, behind Axelsson (4.82 %). Newer filters do better. |
| DTM against an official DTM | UP DREAM sample, Buayan River Basin, Philippines: a classified LAS and a DTM | Not run. The two files cover the same ground but not in the same coordinates (shifted 3.1 m east, 7.0 m north and 46.93 m in height). |
| DEM against USGS 3DEP | 1 m DEMs | Not run. They are GeoTIFF, and Alidian has no GeoTIFF reader. |

## How to reproduce

Download the public data inside WSL (it goes to `~/validate`, on the WSL disk):

```
bash scripts/validation-data.sh
```

Then run the three checks. Inside WSL:

```
cargo run --release -p alidian-core --example validate -- synthetic
cargo run --release -p alidian-core --example validate -- isprs ~/validate/reference
cargo run --release -p alidian-core --example validate -- dream \
  "$HOME/validate/Classified-LAS/Classified LAS/pt000180_shifted.las" \
  ~/validate/DTM-XYZ/v_pamagno.xyz
```

From Windows, put `bash scripts/win.sh` in front of `cargo` and write the WSL
paths in full (`/home/<you>/validate/...`): Git Bash turns `~` into the Windows
home folder.

Settings, the app's defaults throughout:

- Classify: cell 1 m, slope 0.3, window 33 m, tolerance 0.3 m.
- DTM: gaps filled up to 10 m, no breaklines. Ground is class 2.
- Volume: against a level, counting each cell whose middle lies inside the
  boundary.

## 1. Volumes of shapes of known volume

Ground points every 0.25 m over 40 × 40 m (25,600 points), all marked ground
(class 2), on flat ground at 100 m:

- **Cone stockpile**: radius 10 m, 5 m high, centred in the area. Exact volume
  π r² h / 3 = 523.599 m³.
- **Prism**: a berm 20 m long, 8 m wide at the foot and 3 m high, with
  triangular cross-section and upright ends. Exact volume ½ × 8 × 3 × 20 =
  240.000 m³.

Each shape was run as exact points and again with every height moved by up to
±3 cm (uniform random noise). For each, a DTM was made at 1, 0.5 and 0.25 m
cells, and the volume was measured inside a 30 × 30 m boundary (its edge on
the flat ground) against the 100 m level. The DTM error is each cell's height
minus the true surface at the cell's middle.

| Shape | Noise | Cell | Exact m³ | Measured m³ | Error m³ | Error % | DTM RMSE m | DTM 95th pct m |
|---|---|---|---|---|---|---|---|---|
| Cone | none | 1.00 | 523.599 | 523.609 | +0.010 | +0.002 | 0.008 | 0.015 |
| Cone | none | 0.50 | 523.599 | 523.609 | +0.010 | +0.002 | 0.004 | 0.007 |
| Cone | none | 0.25 | 523.599 | 523.609 | +0.010 | +0.002 | 0.003 | 0.002 |
| Cone | ±3 cm | 1.00 | 523.599 | 523.584 | −0.015 | −0.003 | 0.009 | 0.016 |
| Cone | ±3 cm | 0.50 | 523.599 | 523.581 | −0.018 | −0.003 | 0.009 | 0.018 |
| Cone | ±3 cm | 0.25 | 523.599 | 523.575 | −0.024 | −0.005 | 0.020 | 0.036 |
| Prism | none | 1.00 | 240.000 | 240.000 | +0.000 | +0.000 | 0.024 | 0.047 |
| Prism | none | 0.50 | 240.000 | 240.000 | +0.000 | +0.000 | 0.030 | 0.023 |
| Prism | none | 0.25 | 240.000 | 240.000 | +0.000 | +0.000 | 0.071 | 0.000 |
| Prism | ±3 cm | 1.00 | 240.000 | 239.976 | −0.024 | −0.010 | 0.024 | 0.046 |
| Prism | ±3 cm | 0.50 | 240.000 | 239.972 | −0.028 | −0.011 | 0.031 | 0.028 |
| Prism | ±3 cm | 0.25 | 240.000 | 239.967 | −0.033 | −0.014 | 0.074 | 0.038 |

No part of the boundary was left unknown or off the grid in any run.

The prism's DTM RMSE grows at finer cells because of a few cells at its
upright ends, where the true surface steps from the ground to up to 3 m within
one cell. Most cells are exact (95th percentile 0.000 m without noise), and
the volume still comes out right to 0.001 m³, so the errors at the two ends
offset each other.

What this shows: the DTM gridding and the volume integration are exact to a
few hundredths of a cubic metre on clean shapes. What it does not show: on a
real stockpile the error comes from the survey, not from the arithmetic: how
much of the pile the scanner saw, where the toe is drawn, and what base
surface is chosen.

## 2. Ground classification: the ISPRS filter test

**Data.** In 2003 ISPRS Working Group III/3 compared eight ground filters on
airborne laser data of Vaihingen and Stuttgart (Optech ALTM). Fifteen samples
were cut from the data and every point was labelled by hand as bare earth or
object (Sithole and Vosselman, 2003 and 2004). Samples 11 to 42 are urban,
51 to 71 rural. The point counts below match the published ones exactly.

**Measures.**

- Type I: bare-earth points that Alidian did not class as ground, over all
  bare-earth points. These leave holes in the DTM.
- Type II: object points that Alidian classed as ground, over all object
  points. These lift the DTM where there are cars, low vegetation, bridges.
- Total: both kinds of error over all points.
- Kappa: Cohen's kappa, agreement beyond chance (100 % is perfect).

Every point of each sample was classified with the default settings, the same
for all fifteen. Each sample took 0.1 to 1.5 s.

### Alidian per sample

| Sample | Points | Bare earth | Object | Type I % | Type II % | Total % | Kappa % | Best published total % | Alidian's rank of 9 |
|---|---|---|---|---|---|---|---|---|---|
| 11 | 38,010 | 21,786 | 16,224 | 16.09 | 7.45 | 12.40 | 75.10 | 10.76 Axelsson | 2 |
| 12 | 52,119 | 26,691 | 25,428 | 2.82 | 4.73 | 3.75 | 92.49 | 3.25 Axelsson | 2 |
| 21 | 12,960 | 10,085 | 2,875 | 1.53 | 8.24 | 3.02 | 91.17 | 2.57 Pfeifer | 2 |
| 22 | 32,706 | 22,504 | 10,202 | 4.13 | 4.74 | 4.32 | 90.05 | 3.63 Axelsson | 2 |
| 23 | 25,095 | 13,223 | 11,872 | 9.85 | 4.93 | 7.52 | 84.96 | 4.00 Axelsson | 2 |
| 24 | 7,492 | 5,434 | 2,058 | 4.86 | 7.00 | 5.45 | 86.58 | 4.42 Axelsson | 2 |
| 31 | 28,862 | 15,556 | 13,306 | 0.49 | 6.82 | 3.41 | 93.12 | 1.80 Pfeifer | 5 |
| 41 | 11,231 | 5,602 | 5,629 | 15.73 | 3.29 | 9.49 | 81.01 | 8.76 Elmqvist | 3 |
| 42 | 42,470 | 12,443 | 30,027 | 0.67 | 4.02 | 3.04 | 92.85 | 1.62 Axelsson | 4 |
| 51 | 17,845 | 13,950 | 3,895 | 1.10 | 14.48 | 4.02 | 87.74 | 2.72 Axelsson | 4 |
| 52 | 22,474 | 20,112 | 2,362 | 7.30 | 12.91 | 7.89 | 65.53 | 3.07 Axelsson | 2 |
| 53 | 34,378 | 32,989 | 1,389 | 10.64 | 7.92 | 10.53 | 37.50 | 8.91 Axelsson | 2 |
| 54 | 8,608 | 3,983 | 4,625 | 0.95 | 9.69 | 5.65 | 88.73 | 3.23 Axelsson | 4 |
| 61 | 35,060 | 33,854 | 1,206 | 2.96 | 5.14 | 3.03 | 66.82 | 2.08 Axelsson | 3 |
| 71 | 15,645 | 13,875 | 1,770 | 4.02 | 13.50 | 5.09 | 76.46 | 1.63 Axelsson | 3 |
| **Mean** | | | | **5.54** | **7.66** | **5.91** | **80.67** | | |

### Beside the eight filters of the 2003 test

Means over the fifteen samples. The published Type I, Type II and total
errors are taken sample by sample from Appendix B of the 2003 report; kappa
is worked out from the counts in the same tables (it matches the values that
Pingel et al., 2013, give for Axelsson, Pfeifer and Elmqvist).

| Filter | Method | Type I % | Type II % | Total % | Kappa % |
|---|---|---|---|---|---|
| Axelsson | Progressive TIN densification | 5.55 | 7.46 | 4.82 | 84.19 |
| **Alidian** | **Progressive morphological filter** | **5.54** | **7.66** | **5.91** | **80.67** |
| Pfeifer | Hierarchical robust interpolation | 10.82 | 3.32 | 8.02 | 75.27 |
| Sohn | Regularisation method | 9.94 | 8.59 | 9.35 | 73.58 |
| Wack | Hierarchical modified block minimum | 16.52 | 1.58 | 12.04 | 67.88 |
| Roggero | Modified slope based | 17.12 | 3.11 | 12.35 | 67.35 |
| Sithole | Modified slope based | 24.59 | 2.08 | 17.48 | 58.88 |
| Elmqvist | Active contours | 39.43 | 1.96 | 20.73 | 57.78 |
| Brovelli | Spline interpolation | 36.77 | 1.88 | 25.78 | 46.93 |

Total error per sample, %:

| Sample | Alidian | Elmqvist | Sohn | Axelsson | Pfeifer | Brovelli | Roggero | Wack | Sithole |
|---|---|---|---|---|---|---|---|---|---|
| 11 | 12.40 | 22.40 | 20.49 | 10.76 | 17.35 | 36.96 | 20.80 | 24.02 | 23.25 |
| 12 | 3.75 | 8.18 | 8.39 | 3.25 | 4.50 | 16.28 | 6.61 | 6.61 | 10.21 |
| 21 | 3.02 | 8.53 | 8.80 | 4.25 | 2.57 | 9.30 | 9.84 | 4.55 | 7.76 |
| 22 | 4.32 | 8.93 | 7.54 | 3.63 | 6.71 | 22.28 | 23.78 | 7.51 | 20.86 |
| 23 | 7.52 | 12.28 | 9.84 | 4.00 | 8.22 | 27.80 | 23.20 | 10.97 | 22.71 |
| 24 | 5.45 | 13.83 | 13.33 | 4.42 | 8.64 | 36.06 | 23.25 | 11.53 | 25.28 |
| 31 | 3.41 | 5.34 | 6.39 | 4.78 | 1.80 | 12.92 | 2.14 | 2.21 | 3.15 |
| 41 | 9.49 | 8.76 | 11.27 | 13.91 | 10.75 | 17.03 | 12.21 | 9.01 | 23.67 |
| 42 | 3.04 | 3.68 | 1.78 | 1.62 | 2.64 | 6.38 | 4.30 | 3.54 | 3.85 |
| 51 | 4.02 | 21.31 | 9.31 | 2.72 | 3.71 | 22.81 | 3.01 | 11.45 | 7.02 |
| 52 | 7.89 | 57.95 | 12.04 | 3.07 | 19.64 | 45.56 | 9.78 | 23.83 | 27.53 |
| 53 | 10.53 | 48.45 | 20.19 | 8.91 | 12.60 | 52.81 | 17.29 | 27.24 | 37.07 |
| 54 | 5.65 | 21.26 | 5.68 | 3.23 | 5.47 | 23.89 | 4.96 | 7.63 | 6.33 |
| 61 | 3.03 | 35.87 | 2.99 | 2.08 | 6.91 | 21.68 | 18.99 | 13.47 | 21.63 |
| 71 | 5.09 | 34.22 | 2.20 | 1.63 | 8.85 | 34.98 | 5.11 | 16.97 | 21.83 |
| **Mean** | **5.91** | 20.73 | 9.35 | 4.82 | 8.02 | 25.78 | 12.35 | 12.04 | 17.48 |

### Reading the results

- Alidian's mean total error, 5.91 %, is the second lowest of the nine,
  behind Axelsson's 4.82 %. Alidian is second on 8 samples, third on 3,
  fourth on 3 and fifth on 1. It is lowest on none.
- Alidian rarely drops real ground: its Type I error, 5.54 %, is the lowest
  of the nine (with Axelsson, 5.55 %).
- It keeps more objects as ground than most: its Type II error, 7.66 %, is
  the second highest (after Sohn, 8.59 %). For a DTM this is the error that
  matters more, because it lifts the surface. It is worst on sample 51
  (14.48 %) and 52 (12.91 %), vegetation on steep slopes, and on sample 71
  (13.50 %), which has a bridge.
- Kappa is low on samples 52, 53 and 61 (65.53 %, 37.50 % and 66.82 %)
  although their total errors are small to moderate: these samples have very
  few object points (1,206 to 2,362), so kappa weighs each mistake heavily.
  Sample 53's error is mostly real ground taken for object (Type I 10.64 %).
- Filters published since 2003 do better on the same samples. The Simple
  Morphological Filter (Pingel et al., 2013), the closest relative of
  Alidian's filter, reaches a mean total error of 4.40 % and kappa 85.4 %
  with one setting for all samples, and 2.97 % and kappa 90.02 % when tuned
  for each sample. The Cloth Simulation Filter (Zhang et al., 2016) reports
  4.58 %. Alidian was not tuned per sample; whether tuning lowers its errors
  was not tested here.

### How this run differs from the 2003 test

- The 2003 participants filtered the whole data sets, and the samples were
  cut from their output. Alidian filtered each sample on its own, so it had
  less ground around the edges to work from.
- The 2003 comparison matched each filter's points to the reference points
  and left out those it could not match (8 to 2,831 points, by filter and
  sample). Alidian
  classified the reference points themselves, so every point counts.
- The 2003 participants chose their own settings. Alidian used its defaults.

## 3. UP DREAM sample (Philippines): not run

**Data.** The UP DREAM programme's product samples for the Buayan River
Basin: `pt000180_shifted.las` (LAS 1.2, 3,257,382 points, 738,726 of them
ground, class 2) and the DTM `v_pamagno.xyz` (1,001 × 1,001 heights, one
every metre).

**The overlap check, made first.** Alidian's LAS reader read the file. The
ground points in each node's square metre were averaged and set against the
DTM's height at that node:

| | LAS | DTM |
|---|---|---|
| x | 283,992.40 to 284,992.39 | 283,999.951 to 284,999.951 |
| y | 1,661,993.00 to 1,662,992.99 | 1,661,999.500 to 1,662,999.500 |
| Ground height | 65.90 to 97.63 m | 18.958 to 50.811 m |

- The two cover the same place in plan: 98.6 % of the LAS tile lies inside
  the DTM.
- As given, the LAS ground is 46.939 m above the DTM on average, and the
  difference varies with a standard deviation of 0.586 m over 461,851 cells.
- Searching shifts in plan (whole metres up to 10 m each way, then tenths of
  a metre), the two fit best with the DTM read 3.1 m east and 7.0 m north of
  the LAS. There the difference is 46.927 m on average with a standard
  deviation of only 0.082 m.

**Conclusion.** The files show the same ground, but not in the same
coordinates: they are about 7.7 m apart in plan and 46.93 m apart in height.
The LAS file is named `_shifted`; the source does not say whether the height
offset is part of that shift or a different height datum. Alidian's DTM was
therefore not compared with DREAM's.

To make the comparison, either the unshifted LAS for this tile is needed, or
the shift has to be agreed and applied first. With a fitted shift, the mean
difference is zero by construction; only the RMSE and the 95th percentile
would still say something.

## 4. USGS 3DEP: not run

The USGS 3D Elevation Program publishes its 1 m DEMs as GeoTIFF. Alidian has
no GeoTIFF reader, so the comparison was left out. It needs a GeoTIFF reader
in Alidian, or the DEM converted to XYZ text outside it.

## What this report does not show

- Absolute accuracy against the ground. That needs check points surveyed on
  site (GNSS or total station) on the project's own data.
- Classification on dense modern data. The ISPRS samples are 2003 airborne
  data, much sparser than today's drone and airborne surveys.
- Volumes on real stockpiles, where coverage, the toe and the base surface
  decide the error.

## Sources

- G. Sithole and G. Vosselman, *Report: ISPRS Comparison of Filters*, ISPRS
  Commission III, Working Group 3, August 2003.
  [Report](https://www.itc.nl/isprs/wgIII-3/filtertest/report05082003.pdf),
  [Appendix B](https://www.itc.nl/isprs/wgIII-3/filtertest/appendixb05082003.pdf),
  [reference data](https://www.itc.nl/isprs/wgIII-3/filtertest/reference.zip).
- G. Sithole and G. Vosselman, Experimental comparison of filter algorithms
  for bare-Earth extraction from airborne laser scanning point clouds,
  *ISPRS Journal of Photogrammetry and Remote Sensing* 59 (2004) 85–101.
- T. J. Pingel, K. C. Clarke and W. A. McBride, An improved simple
  morphological filter for the terrain classification of airborne LIDAR
  data, *ISPRS Journal of Photogrammetry and Remote Sensing* 77 (2013)
  21–30.
- W. Zhang et al., An easy-to-use airborne LiDAR data filtering method based
  on cloth simulation, *Remote Sensing* 8 (2016) 501.
- UP DREAM product samples:
  [classified LAS](https://dream.upd.edu.ph/assets/sample-data/Classified-LAS.zip),
  [DTM as XYZ](https://dream.upd.edu.ph/assets/sample-data/DTM-XYZ.zip).
