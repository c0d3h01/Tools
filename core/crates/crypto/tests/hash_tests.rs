//! Known-answer and cross-check tests for the hashes and CRC-32.

mod common;

use common::{rows, SplitMix};
use tools_crypto::*;

// Expected digests for the FIPS 180-4 / NIST example messages: the empty
// string, "abc", the 448-bit and 896-bit messages, and one million 'a'.
// Values produced with python3 hashlib and matching the published examples.
const SHA1_KAT: [(&str, &str); 5] = [
    ("EMPTY", "da39a3ee5e6b4b0d3255bfef95601890afd80709"),
    ("ABC", "a9993e364706816aba3e25717850c26c9cd0d89d"),
    ("M448", "84983e441c3bd26ebaae4aa1f95129e5e54670f1"),
    ("M896", "a49b2446a02c645bf419f995b67091253a04a259"),
    ("MILLION_A", "34aa973cd4c4daa4f61eeb2bdbad27316534016f"),
];
const SHA224_KAT: [(&str, &str); 5] = [
    ("EMPTY", "d14a028c2a3a2bc9476102bb288234c415a2b01f828ea62ac5b3e42f"),
    ("ABC", "23097d223405d8228642a477bda255b32aadbce4bda0b3f7e36c9da7"),
    ("M448", "75388b16512776cc5dba5da1fd890150b0c6455cb4f58b1952522525"),
    ("M896", "c97ca9a559850ce97a04a96def6d99a9e0e0e2ab14e6b8df265fc0b3"),
    ("MILLION_A", "20794655980c91d8bbb4c1ea97618a4bf03f42581948b2ee4ee7ad67"),
];
const SHA256_KAT: [(&str, &str); 5] = [
    ("EMPTY", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
    ("ABC", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"),
    ("M448", "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"),
    ("M896", "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"),
    ("MILLION_A", "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"),
];
const SHA384_KAT: [(&str, &str); 5] = [
    (
        "EMPTY",
        "38b060a751ac96384cd9327eb1b1e36a21fdb71114be07434c0cc7bf63f6e1da274edebfe76f65fbd51ad2f14898b95b",
    ),
    (
        "ABC",
        "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7",
    ),
    (
        "M448",
        "3391fdddfc8dc7393707a65b1b4709397cf8b1d162af05abfe8f450de5f36bc6b0455a8520bc4e6f5fe95b1fe3c8452b",
    ),
    (
        "M896",
        "09330c33f71147e83d192fc782cd1b4753111b173b3b05d22fa08086e3b0f712fcc7c71a557e2db966c3e9fa91746039",
    ),
    (
        "MILLION_A",
        "9d0e1809716474cb086e834e310a4a1ced149e9c00f248527972cec5704c2a5b07b8b3dc38ecc4ebae97ddd87f3d8985",
    ),
];
const SHA512_KAT: [(&str, &str); 5] = [
    (
        "EMPTY",
        "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e",
    ),
    (
        "ABC",
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f",
    ),
    (
        "M448",
        "204a8fc6dda82f0a0ced7beb8e08a41657c16ef468b228a8279be331a703c33596fd15c13b1b07f9aa1d3bea57789ca031ad85c7a71dd70354ec631238ca3445",
    ),
    (
        "M896",
        "8e959b75dae313da8cf4f72814fc143f8f7779c6eb9f7fa17299aeadb6889018501d289e4900f7e4331b99dec4b5433ac7d329eeb6dd26545e96e55b874be909",
    ),
    (
        "MILLION_A",
        "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973ebde0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b",
    ),
];
const SHA512_256_KAT: [(&str, &str); 5] = [
    ("EMPTY", "c672b8d1ef56ed28ab87c3622c5114069bdd3ad7b8f9737498d0c01ecef0967a"),
    ("ABC", "53048e2681941ef99b2e29b76b4c7dabe4c2d0c634fc6d46e0e2f13107e7af23"),
    ("M448", "bde8e1f9f19bb9fd3406c90ec6bc47bd36d8ada9f11880dbc8a22a7078b6a461"),
    ("M896", "3928e184fb8690f840da3988121d31be65cb9d3ef83ee6146feac861e19b563a"),
    ("MILLION_A", "9a59a052930187a97038cae692f30708aa6491923ef5194394dc68d56c74fb21"),
];

fn kat_message(name: &str) -> Vec<u8> {
    match name {
        "EMPTY" => Vec::new(),
        "ABC" => b"abc".to_vec(),
        "M448" => b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq".to_vec(),
        "M896" => {
            b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu".to_vec()
        }
        "MILLION_A" => vec![b'a'; 1_000_000],
        _ => unreachable!(),
    }
}

fn check_kat(alg: HashAlgorithm, table: &[(&str, &str)]) {
    for (name, want) in table {
        let msg = kat_message(name);
        assert_eq!(to_hex(&alg.digest(&msg)), *want, "{} {}", alg.name(), name);
        // Also fed one byte at a time for the short ones.
        if msg.len() < 200 {
            let mut hs = alg.hasher();
            for b in &msg {
                hs.update(std::slice::from_ref(b));
            }
            assert_eq!(to_hex(&hs.finalize()), *want, "{} {} bytewise", alg.name(), name);
        }
    }
}

#[test]
fn sha_known_answers() {
    check_kat(HashAlgorithm::Sha1, &SHA1_KAT);
    check_kat(HashAlgorithm::Sha224, &SHA224_KAT);
    check_kat(HashAlgorithm::Sha256, &SHA256_KAT);
    check_kat(HashAlgorithm::Sha384, &SHA384_KAT);
    check_kat(HashAlgorithm::Sha512, &SHA512_KAT);
    check_kat(HashAlgorithm::Sha512_256, &SHA512_256_KAT);
}

#[test]
fn sha_typed_functions_match() {
    assert_eq!(to_hex(&sha1(b"abc")), SHA1_KAT[1].1);
    assert_eq!(to_hex(&sha224(b"abc")), SHA224_KAT[1].1);
    assert_eq!(to_hex(&sha256(b"abc")), SHA256_KAT[1].1);
    assert_eq!(to_hex(&sha384(b"abc")), SHA384_KAT[1].1);
    assert_eq!(to_hex(&sha512(b"abc")), SHA512_KAT[1].1);
    assert_eq!(to_hex(&sha512_256(b"abc")), SHA512_256_KAT[1].1);
}

/// RFC 1321 Appendix A.5 test suite.
#[test]
fn md5_rfc1321_suite() {
    let suite: [(&str, &str); 7] = [
        ("", "d41d8cd98f00b204e9800998ecf8427e"),
        ("a", "0cc175b9c0f1b6a831c399e269772661"),
        ("abc", "900150983cd24fb0d6963f7d28e17f72"),
        ("message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
        ("abcdefghijklmnopqrstuvwxyz", "c3fcd3d76192e4007dfb496cca67e13b"),
        (
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            "d174ab98d277d9f5a5611c2c9f419d9f",
        ),
        (
            "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
            "57edf4a22be3c955ac49da2e2107b67a",
        ),
    ];
    for (msg, want) in suite {
        assert_eq!(to_hex(&md5(msg.as_bytes())), want, "{msg:?}");
    }
}

#[test]
fn crc32_check_value() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    assert_eq!(to_hex(&HashAlgorithm::Crc32.digest(b"123456789")), "cbf43926");
}

/// Every hash over inputs of many lengths (block boundaries +-1 and random
/// lengths up to 10000), checked against python3 hashlib and zlib.
#[test]
fn cross_check_with_python() {
    let algs = [
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha224,
        HashAlgorithm::Sha256,
        HashAlgorithm::Sha384,
        HashAlgorithm::Sha512,
        HashAlgorithm::Sha512_256,
        HashAlgorithm::Crc32,
    ];
    let mut count = 0;
    for row in rows(include_str!("data/hash_vectors.txt")) {
        let len: usize = row[0].parse().unwrap();
        let seed: u64 = row[1].parse().unwrap();
        let data = SplitMix::new(seed).bytes(len);
        for (alg, want) in algs.iter().zip(&row[2..]) {
            assert_eq!(&to_hex(&alg.digest(&data)), want, "{} len {len}", alg.name());
        }
        count += 1;
    }
    assert!(count > 200);
}

/// Incremental hashing with random chunk sizes equals one-shot hashing.
#[test]
fn incremental_equals_one_shot() {
    let mut rng = SplitMix::new(42);
    for alg in HashAlgorithm::ALL {
        for _ in 0..40 {
            let len = rng.below(3000) as usize;
            let data = rng.bytes(len);
            let want = alg.digest(&data);
            let mut h = alg.hasher();
            let mut pos = 0;
            while pos < len {
                let step = match rng.below(4) {
                    0 => 1,
                    1 => rng.below(8) as usize,
                    2 => rng.below(130) as usize,
                    _ => rng.below(700) as usize,
                };
                let end = (pos + step).min(len);
                h.update(&data[pos..end]);
                pos = end;
            }
            h.update(&[]);
            assert_eq!(h.finalize(), want, "{} len {len}", alg.name());
        }
    }
}

/// A cloned state can be finished on its own without disturbing the original.
#[test]
fn clone_forks_state() {
    for alg in HashAlgorithm::ALL {
        let mut h = alg.hasher();
        h.update(b"common prefix that is longer than one block? no, but ok ");
        let mut a = h.clone();
        let mut b = h.clone();
        a.update(b"left");
        b.update(b"right");
        let prefix = b"common prefix that is longer than one block? no, but ok ";
        assert_eq!(a.finalize(), alg.digest(&[&prefix[..], b"left"].concat()));
        assert_eq!(b.finalize(), alg.digest(&[&prefix[..], b"right"].concat()));
        assert_eq!(h.finalize(), alg.digest(prefix));
    }
    let mut s = Sha256::new();
    s.update(b"ab");
    let fork = s.clone();
    s.update(b"c");
    assert_eq!(s.finalize(), sha256(b"abc"));
    assert_eq!(fork.finalize(), sha256(b"ab"));
}

#[test]
fn reset_starts_over() {
    let mut h = Sha512::new();
    h.update(b"junk");
    h.reset();
    h.update(b"abc");
    assert_eq!(h.finalize(), sha512(b"abc"));
    let mut m = Md5::new();
    m.update(b"junk");
    m.reset();
    assert_eq!(m.finalize(), md5(b""));
    let mut c = Crc32::new();
    c.update(b"junk");
    c.reset();
    c.update(b"123456789");
    assert_eq!(c.finalize(), 0xcbf43926);
}

/// The `Digest` trait gives the same answers as the inherent methods.
#[test]
fn digest_trait() {
    fn via_trait<D: Digest>(data: &[u8]) -> Vec<u8> {
        let mut d = <D as Digest>::new();
        Digest::update(&mut d, data);
        d.finalize_vec()
    }
    assert_eq!(via_trait::<Md5>(b"abc"), md5(b"abc"));
    assert_eq!(via_trait::<Sha1>(b"abc"), sha1(b"abc"));
    assert_eq!(via_trait::<Sha224>(b"abc"), sha224(b"abc"));
    assert_eq!(via_trait::<Sha384>(b"abc"), sha384(b"abc"));
    assert_eq!(via_trait::<Sha512_256>(b"abc"), sha512_256(b"abc"));
    assert_eq!(Sha256::digest_vec(b"abc"), sha256(b"abc"));
    assert_eq!(<Sha512 as Digest>::OUTPUT_LEN, 64);
    assert_eq!(<Sha384 as Digest>::BLOCK_LEN, 128);
    assert_eq!(<Md5 as Digest>::BLOCK_LEN, 64);
}

/// Hashes 5 GiB of zeros, so the bit count passes 2^32 and 2^35 and the
/// 32-bit-length mistakes would show. Expected values from python3 hashlib.
/// Slow; run with `cargo test --release -- --ignored`.
#[test]
#[ignore]
fn five_gib_of_zeros() {
    let expect = include_str!("data/huge_zeros.txt");
    let chunk = vec![0u8; 1 << 20];
    let total: u64 = 5 << 30;
    for line in expect.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let mut it = line.split(' ');
        let name = it.next().unwrap();
        let want = it.next().unwrap();
        let alg = HashAlgorithm::from_name(name).unwrap();
        let mut h = alg.hasher();
        let mut done = 0u64;
        while done < total {
            h.update(&chunk);
            done += chunk.len() as u64;
        }
        h.update(&[0u8; 3]);
        assert_eq!(to_hex(&h.finalize()), want, "{name}");
    }
}
