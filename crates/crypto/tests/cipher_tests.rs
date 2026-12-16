//! Known-answer and cross-check tests for AES, the block modes, RC4, HMAC
//! and the PDF revision 6 hash.

mod common;

use common::{h, hex_field, rows, SplitMix};
use tools_crypto::*;

fn block(v: &[u8]) -> [u8; 16] {
    let mut b = [0u8; 16];
    b.copy_from_slice(v);
    b
}

// ---------------------------------------------------------------- AES

/// FIPS 197 Appendix C.1, C.2 and C.3.
#[test]
fn aes_fips197_appendix_c() {
    let pt = h("00112233445566778899aabbccddeeff");
    let cases = [
        (16, "69c4e0d86a7b0430d8cdb78070b4c55a"),
        (24, "dda97ca4864cdfe06eaf70a0ec0d7191"),
        (32, "8ea2b7ca516745bfeafc49904b496089"),
    ];
    for (n, ct) in cases {
        let key: Vec<u8> = (0..n as u8).collect();
        let aes = Aes::new(&key).unwrap();
        assert_eq!(aes.key_len(), n);
        let mut b = block(&pt);
        aes.encrypt_block(&mut b);
        assert_eq!(to_hex(&b), ct, "AES-{}", n * 8);
        aes.decrypt_block(&mut b);
        assert_eq!(b.to_vec(), pt);
    }
}

const SP800_38A_PT: &str =
    "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710";
const SP800_38A_KEYS: [&str; 3] = [
    "2b7e151628aed2a6abf7158809cf4f3c",
    "8e73b0f7da0e6452c810f32b809079e562f8ead2522c6b7b",
    "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4",
];

/// NIST SP 800-38A F.1.1, F.1.3, F.1.5 (ECB) and their decryptions.
#[test]
fn aes_sp800_38a_ecb() {
    let want = [
        "3ad77bb40d7a3660a89ecaf32466ef97f5d3d58503b9699de785895a96fdbaaf43b1cd7f598ece23881b00e3ed0306887b0c785e27e8ad3f8223207104725dd4",
        "bd334f1d6e45f25ff712a214571fa5cc974104846d0ad3ad7734ecb3ecee4eefef7afd2270e2e60adce0ba2face6444e9a4b41ba738d6c72fb16691603c18e0e",
        "f3eed1bdb5d2a03c064b5a7e3db181f8591ccb10d410ed26dc5ba74a31362870b6ed21b99ca6f4f9f153e7b1beafed1d23304b7a39f9f3ff067d8d8f9e24ecc7",
    ];
    for (key, ct) in SP800_38A_KEYS.iter().zip(want) {
        let aes = Aes::new(&h(key)).unwrap();
        let mut buf = h(SP800_38A_PT);
        ecb_encrypt(&aes, &mut buf).unwrap();
        assert_eq!(to_hex(&buf), ct);
        ecb_decrypt(&aes, &mut buf).unwrap();
        assert_eq!(to_hex(&buf), SP800_38A_PT);
    }
}

/// NIST SP 800-38A F.2.1 to F.2.6 (CBC encrypt and decrypt).
#[test]
fn aes_sp800_38a_cbc() {
    let iv = block(&h("000102030405060708090a0b0c0d0e0f"));
    let want = [
        "7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b273bed6b8e3c1743b7116e69e222295163ff1caa1681fac09120eca307586e1a7",
        "4f021db243bc633d7178183a9fa071e8b4d9ada9ad7dedf4e5e738763f69145a571b242012fb7ae07fa9baac3df102e008b0e27988598881d920a9e64f5615cd",
        "f58c4c04d6e5f1ba779eabfb5f7bfbd69cfc4e967edb808d679f777bc6702c7d39f23369a9d9bacfa530e26304231461b2eb05e2c39be9fcda6c19078c6a9d1b",
    ];
    for (key, ct) in SP800_38A_KEYS.iter().zip(want) {
        let aes = Aes::new(&h(key)).unwrap();
        let mut buf = h(SP800_38A_PT);
        cbc_encrypt(&aes, &iv, &mut buf).unwrap();
        assert_eq!(to_hex(&buf), ct);
        cbc_decrypt(&aes, &iv, &mut buf).unwrap();
        assert_eq!(to_hex(&buf), SP800_38A_PT);
    }
}

/// Random keys, IVs and lengths, checked against python's `cryptography`.
#[test]
fn aes_and_rc4_cross_check_with_python() {
    let mut seen = [0usize; 4];
    for row in rows(include_str!("data/cipher_vectors.txt")) {
        let (kind, key, iv, pt, ct) = (row[0], h(row[1]), row[2], hex_field(row[3]), hex_field(row[4]));
        match kind {
            "aes-ecb" => {
                let aes = Aes::new(&key).unwrap();
                let mut buf = pt.clone();
                ecb_encrypt(&aes, &mut buf).unwrap();
                assert_eq!(buf, ct);
                ecb_decrypt(&aes, &mut buf).unwrap();
                assert_eq!(buf, pt);
                seen[0] += 1;
            }
            "aes-cbc" => {
                let aes = Aes::new(&key).unwrap();
                let iv = block(&h(iv));
                let mut buf = pt.clone();
                cbc_encrypt(&aes, &iv, &mut buf).unwrap();
                assert_eq!(buf, ct);
                cbc_decrypt(&aes, &iv, &mut buf).unwrap();
                assert_eq!(buf, pt);
                seen[1] += 1;
            }
            "aes-cbc-pkcs7" => {
                let aes = Aes::new(&key).unwrap();
                let iv = block(&h(iv));
                assert_eq!(cbc_encrypt_pkcs7(&aes, &iv, &pt), ct);
                assert_eq!(cbc_decrypt_pkcs7(&aes, &iv, &ct).unwrap(), pt);
                let prefixed = cbc_encrypt_iv_prefixed(&aes, &iv, &pt);
                assert_eq!(&prefixed[..16], &iv);
                assert_eq!(&prefixed[16..], &ct[..]);
                assert_eq!(cbc_decrypt_iv_prefixed(&aes, &prefixed).unwrap(), pt);
                seen[2] += 1;
            }
            "rc4" => {
                assert_eq!(rc4(&key, &pt).unwrap(), ct);
                // Same keystream in uneven pieces.
                let mut c = Rc4::new(&key).unwrap();
                let mut buf = pt.clone();
                let (a, b) = buf.split_at_mut(pt.len() / 3);
                c.apply_keystream(a);
                c.apply_keystream(b);
                assert_eq!(buf, ct);
                seen[3] += 1;
            }
            other => panic!("unknown kind {other}"),
        }
    }
    assert!(seen.iter().all(|&n| n >= 30), "{seen:?}");
}

/// Encrypt then decrypt for every key size and many lengths.
#[test]
fn aes_round_trips() {
    let mut rng = SplitMix::new(5);
    for n in [16, 24, 32] {
        for _ in 0..50 {
            let aes = Aes::new(&rng.bytes(n)).unwrap();
            let iv = block(&rng.bytes(16));
            let len = rng.below(300) as usize;
            let pt = rng.bytes(len);
            let ct = cbc_encrypt_pkcs7(&aes, &iv, &pt);
            assert_eq!(ct.len(), (len / 16 + 1) * 16);
            assert_eq!(cbc_decrypt_pkcs7(&aes, &iv, &ct).unwrap(), pt);
            let mut whole = rng.bytes(len / 16 * 16);
            let orig = whole.clone();
            ecb_encrypt(&aes, &mut whole).unwrap();
            ecb_decrypt(&aes, &mut whole).unwrap();
            assert_eq!(whole, orig);
        }
    }
}

#[test]
fn mode_length_errors() {
    let aes = Aes::new(&[1; 16]).unwrap();
    let iv = [0u8; 16];
    for n in [1usize, 15, 17, 31, 33] {
        let mut buf = vec![0u8; n];
        assert_eq!(ecb_encrypt(&aes, &mut buf), Err(Error::InvalidLength { got: n }));
        assert_eq!(ecb_decrypt(&aes, &mut buf), Err(Error::InvalidLength { got: n }));
        assert_eq!(cbc_encrypt(&aes, &iv, &mut buf), Err(Error::InvalidLength { got: n }));
        assert_eq!(cbc_decrypt(&aes, &iv, &mut buf), Err(Error::InvalidLength { got: n }));
        assert_eq!(cbc_decrypt_pkcs7(&aes, &iv, &buf), Err(Error::InvalidLength { got: n }));
    }
    // Empty input: fine for the unpadded modes, an error where padding is required.
    assert!(cbc_encrypt(&aes, &iv, &mut []).is_ok());
    assert!(ecb_decrypt(&aes, &mut []).is_ok());
    assert!(cbc_decrypt_pkcs7(&aes, &iv, &[]).is_err());
    assert!(cbc_decrypt_iv_prefixed(&aes, &[]).is_err());
    assert!(cbc_decrypt_iv_prefixed(&aes, &[0; 15]).is_err());
    assert!(cbc_decrypt_iv_prefixed(&aes, &[0; 16]).is_err());
    assert_eq!(cbc_decrypt_iv_prefixed(&aes, &[0; 40]), Err(Error::InvalidLength { got: 40 }));
}

/// Damaged ciphertexts and wrong keys give errors, never panics.
#[test]
fn corrupted_ciphertext_is_an_error_not_a_panic() {
    let mut rng = SplitMix::new(77);
    let aes = Aes::new(&rng.bytes(32)).unwrap();
    let wrong = Aes::new(&rng.bytes(32)).unwrap();
    let iv = block(&rng.bytes(16));
    let pt = rng.bytes(100);
    let ct = cbc_encrypt_iv_prefixed(&aes, &iv, &pt);
    let mut bad_padding = 0;
    for trial in 0..2000 {
        let mut c = ct.clone();
        match trial % 4 {
            0 => {
                let i = rng.below(c.len() as u64) as usize;
                c[i] ^= 1 << rng.below(8);
            }
            1 => c.truncate(rng.below(c.len() as u64) as usize),
            2 => {
                let extra = 1 + rng.below(40) as usize;
                c.extend(rng.bytes(extra));
            }
            _ => {}
        }
        let key = if trial % 4 == 3 { &wrong } else { &aes };
        match cbc_decrypt_iv_prefixed(key, &c) {
            Ok(out) => assert!(out.len() <= c.len()),
            Err(Error::BadPadding) => bad_padding += 1,
            Err(Error::InvalidLength { .. }) => {}
            Err(e) => panic!("unexpected {e}"),
        }
    }
    assert!(bad_padding > 100);
    // The last-block flip of a byte inside the padding is always caught.
    let mut c = ct.clone();
    let n = c.len();
    c[n - 17] ^= 0x01;
    assert_eq!(cbc_decrypt_iv_prefixed(&aes, &c), Err(Error::BadPadding));
}

#[test]
fn error_messages_are_plain_words() {
    let msgs = [
        Aes::new(&[0; 5]).unwrap_err().to_string(),
        Rc4::new(&[]).unwrap_err().to_string(),
        Error::BadPadding.to_string(),
        Error::InvalidLength { got: 7 }.to_string(),
        from_hex("x").unwrap_err().to_string(),
    ];
    for m in msgs {
        assert!(m.ends_with('.'), "{m}");
        assert!(m.len() > 20, "{m}");
    }
    let e: Box<dyn std::error::Error> = Box::new(Error::BadPadding);
    assert!(e.to_string().contains("password"));
}

// ---------------------------------------------------------------- RC4

// RFC 6229 section 2 keys (0x0102..., 40 to 256 bits) at the RFC's offsets.
// Spot values (offsets 0, 16, 240, 256 of the 40-bit key and offset 0 of
// the 128-bit key) were compared with the RFC text; the full table was
// produced with python's `cryptography` (OpenSSL) RC4.
const RFC6229: &[(&str, &[(usize, &str)])] = &[
    (
        "0102030405",
        &[
            (0, "b2396305f03dc027ccc3524a0a1118a8"),
            (16, "6982944f18fc82d589c403a47a0d0919"),
            (240, "28cb1132c96ce286421dcaadb8b69eae"),
            (256, "1cfcf62b03eddb641d77dfcf7f8d8c93"),
            (496, "42b7d0cdd918a8a33dd51781c81f4041"),
            (512, "6459844432a7da923cfb3eb4980661f6"),
            (752, "ec10327bde2beefd18f9277680457e22"),
            (768, "eb62638d4f0ba1fe9fca20e05bf8ff2b"),
            (1008, "45129048e6a0ed0b56b490338f078da5"),
            (1024, "30abbcc7c20b01609f23ee2d5f6bb7df"),
            (1520, "3294f744d8f9790507e70f62e5bbceea"),
            (1536, "d8729db41882259bee4f825325f5a130"),
            (2032, "1eb14a0c13b3bf47fa2a0ba93ad45b8b"),
            (2048, "cc582f8ba9f265e2b1be9112e975d2d7"),
            (3056, "f2e30f9bd102ecbf75aaade9bc35c43c"),
            (3072, "ec0e11c479dc329dc8da7968fe965681"),
            (4080, "068326a2118416d21f9d04b2cd1ca050"),
            (4096, "ff25b58995996707e51fbdf08b34d875"),
        ],
    ),
    (
        "01020304050607",
        &[
            (0, "293f02d47f37c9b633f2af5285feb46b"),
            (16, "e620f1390d19bd84e2e0fd752031afc1"),
            (240, "914f02531c9218810df60f67e338154c"),
            (256, "d0fdb583073ce85ab83917740ec011d5"),
            (496, "75f81411e871cffa70b90c74c592e454"),
            (512, "0bb87202938dad609e87a5a1b079e5e4"),
            (752, "c2911246b612e7e7b903dfeda1dad866"),
            (768, "32828f91502b6291368de8081de36fc2"),
            (1008, "f3b9a7e3b297bf9ad804512f9063eff1"),
            (1024, "8ecb67a9ba1f55a5a067e2b026a3676f"),
            (1520, "d2aa902bd42d0d7cfd340cd45810529f"),
            (1536, "78b272c96e42eab4c60bd914e39d06e3"),
            (2032, "f4332fd31a079396ee3cee3f2a4ff049"),
            (2048, "05459781d41fda7f30c1be7e1246c623"),
            (3056, "adfd3868b8e51485d5e610017e3dd609"),
            (3072, "ad26581c0c5be45f4cea01db2f3805d5"),
            (4080, "f3172ceffc3b3d997c85ccd5af1a950c"),
            (4096, "e74b0b9731227fd37c0ec08a47ddd8b8"),
        ],
    ),
    (
        "0102030405060708",
        &[
            (0, "97ab8a1bf0afb96132f2f67258da15a8"),
            (16, "8263efdb45c4a18684ef87e6b19e5b09"),
            (240, "9636ebc9841926f4f7d1f362bddf6e18"),
            (256, "d0a990ff2c05fef5b90373c9ff4b870a"),
            (496, "73239f1db7f41d80b643c0c52518ec63"),
            (512, "163b319923a6bdb4527c626126703c0f"),
            (752, "49d6c8af0f97144a87df21d91472f966"),
            (768, "44173a103b6616c5d5ad1cee40c863d0"),
            (1008, "273c9c4b27f322e4e716ef53a47de7a4"),
            (1024, "c6d0e7b226259fa9023490b26167ad1d"),
            (1520, "1fe8986713f07c3d9ae1c163ff8cf9d3"),
            (1536, "8369e1a965610be887fbd0c79162aafb"),
            (2032, "0a0127abb44484b9fbef5abcae1b579f"),
            (2048, "c2cdadc6402e8ee866e1f37bdb47e42c"),
            (3056, "26b51ea37df8e1d6f76fc3b66a7429b3"),
            (3072, "bc7683205d4f443dc1f29dda3315c87b"),
            (4080, "d5fa5a3469d29aaaf83d23589db8c85b"),
            (4096, "3fb46e2c8f0f068edce8cdcd7dfc5862"),
        ],
    ),
    (
        "0102030405060708090a",
        &[
            (0, "ede3b04643e586cc907dc21851709902"),
            (16, "03516ba78f413beb223aa5d4d2df6711"),
            (240, "3cfd6cb58ee0fdde640176ad0000044d"),
            (256, "48532b21fb6079c9114c0ffd9c04a1ad"),
            (496, "3e8cea98017109979084b1ef92f99d86"),
            (512, "e20fb49bdb337ee48b8d8dc0f4afeffe"),
            (752, "5c2521eacd7966f15e056544bea0d315"),
            (768, "e067a7031931a246a6c3875d2f678acb"),
            (1008, "a64f70af88ae56b6f87581c0e23e6b08"),
            (1024, "f449031de312814ec6f319291f4a0516"),
            (1520, "bdae85924b3cb1d0a2e33a30c6d79599"),
            (1536, "8a0feddbac865a09bcd127fb562ed60a"),
            (2032, "b55a0a5b51a12a8be34899c3e047511a"),
            (2048, "d9a09cea3ce75fe39698070317a71339"),
            (3056, "552225ed1177f44584ac8cfa6c4eb5fc"),
            (3072, "7e82cbabfc95381b080998442129c2f8"),
            (4080, "1f135ed14ce60a91369d2322bef25e3c"),
            (4096, "08b6be45124a43e2eb77953f84dc8553"),
        ],
    ),
    (
        "0102030405060708090a0b0c0d0e0f10",
        &[
            (0, "9ac7cc9a609d1ef7b2932899cde41b97"),
            (16, "5248c4959014126a6e8a84f11d1a9e1c"),
            (240, "065902e4b620f6cc36c8589f66432f2b"),
            (256, "d39d566bc6bce3010768151549f3873f"),
            (496, "b6d1e6c4a5e4771cad79538df295fb11"),
            (512, "c68c1d5c559a974123df1dbc52a43b89"),
            (752, "c5ecf88de897fd57fed301701b82a259"),
            (768, "eccbe13de1fcc91c11a0b26c0bc8fa4d"),
            (1008, "e7a72574f8782ae26aabcf9ebcd66065"),
            (1024, "bdf0324e6083dcc6d3cedd3ca8c53c16"),
            (1520, "b40110c4190b5622a96116b0017ed297"),
            (1536, "ffa0b514647ec04f6306b892ae661181"),
            (2032, "d03d1bc03cd33d70dff9fa5d71963ebd"),
            (2048, "8a44126411eaa78bd51e8d87a8879bf5"),
            (3056, "fabeb76028ade2d0e48722e46c4615a3"),
            (3072, "c05d88abd50357f935a63c59ee537623"),
            (4080, "ff38265c1642c1abe8d3c2fe5e572bf8"),
            (4096, "a36a4c301ae8ac13610ccbc12256cacc"),
        ],
    ),
    (
        "0102030405060708090a0b0c0d0e0f101112131415161718",
        &[
            (0, "0595e57fe5f0bb3c706edac8a4b2db11"),
            (16, "dfde31344a1af769c74f070aee9e2326"),
            (240, "b06b9b1e195d13d8f4a7995c4553ac05"),
            (256, "6bd2378ec341c9a42f37ba79f88a32ff"),
            (496, "e70bce1df7645adb5d2c4130215c3522"),
            (512, "9a5730c7fcb4c9af51ffda89c7f1ad22"),
            (752, "0485055fd4f6f0d963ef5ab9a5476982"),
            (768, "591fc66bcda10e452b03d4551f6b62ac"),
            (1008, "2753cc83988afa3e1688a1d3b42c9a02"),
            (1024, "93610d523d1d3f0062b3c2a3bbc7c7f0"),
            (1520, "96c248610aadedfeaf8978c03de8205a"),
            (1536, "0e317b3d1c73b9e9a4688f296d133a19"),
            (2032, "bdf0e6c3cca5b5b9d533b69c56ada120"),
            (2048, "88a218b6e2ece1e6246d44c759d19b10"),
            (3056, "6866397e95c140534f94263421006e40"),
            (3072, "32cb0a1e9542c6b3b8b398abc3b0f1d5"),
            (4080, "29a0b8aed54a132324c62e423f54b4c8"),
            (4096, "3cb0f3b5020a98b82af9fe154484a168"),
        ],
    ),
    (
        "0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f20",
        &[
            (0, "eaa6bd25880bf93d3f5d1e4ca2611d91"),
            (16, "cfa45c9f7e714b54bdfa80027cb14380"),
            (240, "114ae344ded71b35f2e60febad727fd8"),
            (256, "02e1e7056b0f623900496422943e97b6"),
            (496, "91cb93c787964e10d9527d999c6f936b"),
            (512, "49b18b42f8e8367cbeb5ef104ba1c7cd"),
            (752, "87084b3ba700bade955610672745b374"),
            (768, "e7a7b9e9ec540d5ff43bdb12792d1b35"),
            (1008, "c799b596738f6b018c76c74b1759bd90"),
            (1024, "7fec5bfd9f9b89ce6548309092d7e958"),
            (1520, "40f250b26d1f096a4afd4c340a588815"),
            (1536, "3e34135c79db010200767651cf263073"),
            (2032, "f656abccf88dd827027b2ce917d464ec"),
            (2048, "18b62503bfbc077fbabb98f20d98ab34"),
            (3056, "8aed95ee5b0dcbfbef4eb21d3a3f52f9"),
            (3072, "625a1ab00ee39a5327346bddb01a9c18"),
            (4080, "a13a7c79c7e119b5ab0296ab28c300b9"),
            (4096, "f3e4c0a2e02d1d01f7f0a74618af2b48"),
        ],
    ),
];

#[test]
fn rc4_rfc6229() {
    let mut n = 0;
    for (key, offsets) in RFC6229 {
        let key = h(key);
        let mut stream = vec![0u8; 4112];
        Rc4::new(&key).unwrap().apply_keystream(&mut stream);
        for (off, want) in offsets.iter() {
            assert_eq!(to_hex(&stream[*off..*off + 16]), *want, "key {} offset {off}", key.len());
            // skip() lands on the same keystream position.
            let mut c = Rc4::new(&key).unwrap();
            c.skip(*off as u64);
            let mut b = [0u8; 16];
            c.apply_keystream(&mut b);
            assert_eq!(to_hex(&b), *want);
            n += 1;
        }
    }
    assert_eq!(n, 7 * 18);
    assert_eq!(&RFC6229[0].1[0].1[..8], "b2396305");
}

// ---------------------------------------------------------------- HMAC

// RFC 4231 test cases 1 to 7: key, data, HMAC-SHA-256, HMAC-SHA-512.
// Case 5 is checked truncated to 128 bits as the RFC does.
const RFC4231: &[(&str, &str, &str, &str)] = &[
    ("0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b", "4869205468657265", "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7", "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cdedaa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854"),
    ("4a656665", "7768617420646f2079612077616e7420666f72206e6f7468696e673f", "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843", "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"),
    ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd", "773ea91e36800e46854db8ebd09181a72959098b3ef8c122d9635514ced565fe", "fa73b0089d56a284efb0f0756c890be9b1b5dbdd8ee81a3655f83e33b2279d39bf3e848279a722c806b485a47e67c807b946a337bee8942674278859e13292fb"),
    ("0102030405060708090a0b0c0d0e0f10111213141516171819", "cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd", "82558a389a443c0ea4cc819899f2083a85f0faa3e578f8077a2e3ff46729665b", "b0ba465637458c6990e5a8c5f61d4af7e576d97ff94b872de76f8050361ee3dba91ca5c11aa25eb4d679275cc5788063a5f19741120c4f2de2adebeb10a298dd"),
    ("0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c0c", "546573742057697468205472756e636174696f6e", "a3b6167473100ee06e0c796c2955552bfa6f7c0a6a8aef8b93f860aab0cd20c5", "415fad6271580a531d4179bc891d87a650188707922a4fbb36663a1eb16da008711c5b50ddd0fc235084eb9d3364a1454fb2ef67cd1d29fe6773068ea266e96b"),
    ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "54657374205573696e67204c6172676572205468616e20426c6f636b2d53697a65204b6579202d2048617368204b6579204669727374", "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54", "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f3526b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598"),
    ("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "5468697320697320612074657374207573696e672061206c6172676572207468616e20626c6f636b2d73697a65206b657920616e642061206c6172676572207468616e20626c6f636b2d73697a6520646174612e20546865206b6579206e6565647320746f20626520686173686564206265666f7265206265696e6720757365642062792074686520484d414320616c676f726974686d2e", "9b09ffa71b942fcb27635fbcd5b0e944bfdc63644f0713938a7f51535c3a35e2", "e37b6a775dc87dbaa4dfa9f96e5e3ffddebd71f8867289865df5a32d20cdc944b6022cac3c4982b10d5eeb55c3e4de15134676fb6de0446065c97440fa8c6a58"),
];

#[test]
fn hmac_rfc4231() {
    for (i, (key, data, want256, want512)) in RFC4231.iter().enumerate() {
        let (key, data) = (h(key), h(data));
        let t256 = hmac_sha256(&key, &data);
        let mut m = Hmac::<Sha512>::new(&key);
        m.update(&data[..data.len() / 2]);
        m.update(&data[data.len() / 2..]);
        let t512 = m.finalize_vec();
        if i == 4 {
            assert_eq!(to_hex(&t256[..16]), want256[..32]);
            assert_eq!(to_hex(&t512[..16]), want512[..32]);
        } else {
            assert_eq!(to_hex(&t256), *want256, "case {}", i + 1);
            assert_eq!(to_hex(&t512), *want512, "case {}", i + 1);
        }
    }
    assert_eq!(
        to_hex(&hmac_sha256(&[0x0b; 20], b"Hi There")),
        "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
    );
}

// ---------------------------------------------------------------- PDF R6

/// ISO 32000-2 Algorithm 2.B against an independent Python transcription,
/// which tests/data/check_r6_with_poppler.py checked by having poppler open
/// an AES-256 PDF encrypted with it.
#[test]
fn pdf_r6_hash_cross_check() {
    let mut n = 0;
    for row in rows(include_str!("data/r6_vectors.txt")) {
        let pw = hex_field(row[0]);
        let salt: [u8; 8] = h(row[1]).try_into().unwrap();
        let udata = hex_field(row[2]);
        assert_eq!(to_hex(&pdf_r6_hash(&pw, &salt, &udata).unwrap()), row[3], "row {n}");
        n += 1;
    }
    assert!(n >= 20);
}

#[test]
fn pdf_r6_hash_input_checks() {
    let salt = [0u8; 8];
    assert!(pdf_r6_hash(b"pw", &salt, &[0; 47]).is_err());
    assert!(pdf_r6_hash(b"pw", &salt, &[0; 49]).is_err());
    assert!(pdf_r6_hash(b"pw", &salt, &[0; 48]).is_ok());
    // Only the first 127 bytes of the password count.
    let long = vec![b'z'; 300];
    assert_eq!(
        pdf_r6_hash(&long, &salt, &[]).unwrap(),
        pdf_r6_hash(&long[..127], &salt, &[]).unwrap()
    );
}

/// The full revision 6 key flow: make /U and /UE, then recover the file key.
#[test]
fn pdf_r6_user_password_flow() {
    let mut rng = SplitMix::new(6);
    let file_key = rng.bytes(32);
    let (vsalt, ksalt): ([u8; 8], [u8; 8]) = (rng.bytes(8).try_into().unwrap(), rng.bytes(8).try_into().unwrap());
    let pw = b"secret";
    let u = [&pdf_r6_hash(pw, &vsalt, &[]).unwrap()[..], &vsalt, &ksalt].concat();
    let mut ue = file_key.clone();
    let k = Aes::new(&pdf_r6_hash(pw, &ksalt, &[]).unwrap()).unwrap();
    cbc_encrypt(&k, &[0; 16], &mut ue).unwrap();

    // Reader side.
    let check = pdf_r6_hash(pw, &u[32..40].try_into().unwrap(), &[]).unwrap();
    assert!(ct_eq(&check, &u[..32]));
    let wrong = pdf_r6_hash(b"guess", &u[32..40].try_into().unwrap(), &[]).unwrap();
    assert!(!ct_eq(&wrong, &u[..32]));
    let k2 = Aes::new(&pdf_r6_hash(pw, &u[40..48].try_into().unwrap(), &[]).unwrap()).unwrap();
    let mut fk = ue.clone();
    cbc_decrypt(&k2, &[0; 16], &mut fk).unwrap();
    assert_eq!(fk, file_key);
}
