//! Decodes every fixture in tests/data and compares with the expected
//! results recorded by tests/gen/generate.py from independent reference
//! decoders.

use std::path::PathBuf;

use tools_tiff::Decoder;

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join("data")
}

fn fnv(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Raw rows without the padding of the canonical layout (fixtures store
/// unpadded data only for byte-aligned rows, so this is a plain copy).
fn raw_bytes(img: &tools_tiff::RawImage) -> &[u8] {
    &img.data
}

#[test]
fn fixtures_match_reference_decoders() {
    let dir = data_dir();
    let list = std::fs::read_to_string(dir.join("expected.txt")).unwrap();
    let mut checked = 0;
    let mut failures = Vec::new();
    for line in list.lines().filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (name, page, kind, w, h, want) = (
            f[0],
            f[1].parse::<usize>().unwrap(),
            f[2],
            f[3].parse::<u32>().unwrap(),
            f[4].parse::<u32>().unwrap(),
            f[5],
        );
        let bytes = std::fs::read(dir.join(name)).unwrap();
        let d = match Decoder::new(&bytes) {
            Ok(d) => d,
            Err(e) => {
                failures.push(format!("{name}: {e}"));
                continue;
            }
        };
        let got: Vec<u8> = match kind {
            "rgba" | "oriented" => match d.decode_rgba8(page) {
                Ok(img) => {
                    let img = if kind == "oriented" {
                        img.oriented(d.page_info(page).unwrap().orientation)
                    } else {
                        img
                    };
                    assert_eq!((img.width, img.height), (w, h), "{name}");
                    img.data
                }
                Err(e) => {
                    failures.push(format!("{name} page {page}: {e}"));
                    continue;
                }
            },
            _ => match d.decode_raw(page) {
                Ok(img) => {
                    assert_eq!((img.width, img.height), (w, h), "{name}");
                    raw_bytes(&img).to_vec()
                }
                Err(e) => {
                    failures.push(format!("{name} page {page}: {e}"));
                    continue;
                }
            },
        };
        if let Some(tol) = want.strip_prefix("tol:") {
            let tol: i32 = tol.parse().unwrap();
            let reference = std::fs::read(dir.join(format!("{name}.{page}.rgba"))).unwrap();
            assert_eq!(reference.len(), got.len(), "{name}");
            let worst = reference
                .iter()
                .zip(&got)
                .map(|(&a, &b)| (i32::from(a) - i32::from(b)).abs())
                .max()
                .unwrap_or(0);
            if worst > tol {
                failures.push(format!("{name}: differs by up to {worst} (allowed {tol})"));
            }
        } else if fnv(&got) != want {
            failures.push(format!("{name} page {page} {kind}: hash {} != {want}", fnv(&got)));
        }
        checked += 1;
    }
    assert!(
        failures.is_empty(),
        "{} of {} failed:\n{}",
        failures.len(),
        checked + failures.len(),
        failures.join("\n")
    );
    assert!(checked >= 70, "only {checked} fixtures checked");
}

fn open(name: &str) -> Vec<u8> {
    std::fs::read(data_dir().join(name)).unwrap()
}

#[test]
fn page_descriptions() {
    use tools_tiff::{ByteOrder, Compression, ExtraSample, Layout, Photometric, ResolutionUnit, SampleFormat};

    let f = open("multi3.tif");
    let d = Decoder::new(&f).unwrap();
    assert_eq!(d.page_count(), 3);
    let p = d.page_info(2).unwrap();
    assert_eq!(p.compression, Compression::CcittT6);
    assert_eq!(p.photometric, Photometric::WhiteIsZero);
    assert_eq!(p.orientation, 6);
    let r = p.resolution.unwrap();
    assert_eq!((r.x, r.y, r.unit), (200.0, 100.0, ResolutionUnit::Inch));
    assert_eq!(p.subfile_type, 2);
    // The Group 4 strip can be copied out as is.
    let raw = d.raw_chunk(&p, 0).unwrap();
    let params = tools_tiff::ccitt::CcittParams {
        k: -1,
        columns: p.width,
        rows: p.height,
        black_is_1: true,
        ..Default::default()
    };
    let bilevel = tools_tiff::ccitt::decode(raw, &params).unwrap();
    assert_eq!(bilevel.data, d.decode_raw(2).unwrap().data);

    let f = open("rgb_bigtiff_be.tif");
    let d = Decoder::new(&f).unwrap();
    assert_eq!(d.header().byte_order, ByteOrder::Big);
    assert!(d.header().big_tiff);

    let f = open("rgb_tiles_lzw.tif");
    let p = Decoder::new(&f).unwrap().page_info(0).unwrap();
    assert_eq!(p.layout, Layout::Tiles { width: 16, height: 16 });
    assert_eq!(p.chunks.len(), 6);

    let f = open("rgba_assoc.tif");
    let p = Decoder::new(&f).unwrap().page_info(0).unwrap();
    assert_eq!(p.extra_samples, vec![ExtraSample::AssociatedAlpha]);
    assert_eq!(p.color_samples(), 3);

    let f = open("ycbcr42.tif");
    let p = Decoder::new(&f).unwrap().page_info(0).unwrap();
    assert_eq!(p.ycbcr_subsampling, (4, 2));
    assert_eq!(p.photometric, Photometric::YCbCr);

    let f = open("gray32f_zip_pred3.tif");
    let p = Decoder::new(&f).unwrap().page_info(0).unwrap();
    assert_eq!((p.sample_format, p.predictor, p.bits_per_sample), (SampleFormat::Float, 3, 32));

    let f = open("rgb_planar_zip.tif");
    let d = Decoder::new(&f).unwrap();
    assert!(d.page_info(0).unwrap().planar);
    // Raw tag access.
    let e = d.ifd(0).unwrap().entry(tools_tiff::tags::BITS_PER_SAMPLE).unwrap();
    assert_eq!(d.value(e).unwrap().to_u64s(), Some(vec![8, 8, 8]));
}

#[test]
fn every_page_helper_and_orientation() {
    let f = open("im_multi.tif");
    let pages = tools_tiff::decode_rgba8_pages(&f).unwrap();
    assert_eq!(pages.len(), 3);
    assert_eq!((pages[1].width, pages[1].height), (203, 61));
}
