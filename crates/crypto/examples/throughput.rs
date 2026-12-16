//! Prints throughput for every hash and cipher.
//!
//! Run with `cargo run --release --example throughput`.

use std::time::Instant;
use tools_crypto::*;

fn report(name: &str, bytes: usize, f: impl FnOnce()) {
    let t = Instant::now();
    f();
    let secs = t.elapsed().as_secs_f64();
    println!("{name:<22} {:>8.1} MB/s", bytes as f64 / secs / 1e6);
}

fn main() {
    let size = 64 << 20;
    let data: Vec<u8> = (0..size).map(|i| (i * 31 % 251) as u8).collect();
    for alg in HashAlgorithm::ALL {
        report(alg.name(), size, || {
            std::hint::black_box(alg.digest(&data));
        });
    }
    for n in [16, 32] {
        let aes = Aes::new(&vec![7u8; n]).unwrap();
        let mut buf = data.clone();
        report(&format!("aes-{} cbc encrypt", n * 8), size, || {
            cbc_encrypt(&aes, &[1; 16], &mut buf).unwrap();
        });
        report(&format!("aes-{} cbc decrypt", n * 8), size, || {
            cbc_decrypt(&aes, &[1; 16], &mut buf).unwrap();
        });
        assert_eq!(buf, data);
    }
    let mut buf = data.clone();
    report("rc4 (128-bit key)", size, || {
        Rc4::new(&[9; 16]).unwrap().apply_keystream(&mut buf);
    });
    let t = Instant::now();
    for i in 0..20u8 {
        std::hint::black_box(pdf_r6_hash(&[b'p', i], &[i; 8], &[]).unwrap());
    }
    println!(
        "pdf_r6_hash            {:>8.2} ms per call",
        t.elapsed().as_secs_f64() * 1000.0 / 20.0
    );
}
