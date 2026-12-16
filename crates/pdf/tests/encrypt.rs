//! Encryption: the fixtures written by `tests/oracle/make_encrypted.py`
//! (an independent implementation of the standard security handler, checked
//! against the renderer) open with the right passwords and give the plain
//! document; files this crate encrypts open again, and nothing readable is
//! left in their bytes. `tests/dump.rs` sends encrypted output to the renderer.

mod common;

use common::*;
use tools_pdf::{
    CryptMethod, Document, Encryption, EncryptionAlgorithm, Error, LoadOptions, Object, PasswordKind, Permissions, SaveOptions,
};

/// name, user password, owner password, whether printing and copying are
/// denied, whether metadata is left plain.
const FIXTURES: &[(&str, &str, &str, bool, bool)] = &[
    ("enc_rc4_40.pdf", "user", "owner", true, false),
    ("enc_rc4_128.pdf", "user", "owner", false, false),
    ("enc_rc4_v4.pdf", "user", "owner", false, false),
    ("enc_aesv2.pdf", "user", "owner", true, false),
    ("enc_aesv2_nometa.pdf", "user", "owner", false, true),
    ("enc_aes256_r5.pdf", "user", "owner", false, false),
    ("enc_aes256_r6.pdf", "user", "owner", true, false),
    ("enc_aes256_unicode.pdf", "pässwörd", "владелец", false, false),
    ("enc_owner_only.pdf", "", "owner", true, false),
    ("enc_owner_only_rc4.pdf", "", "owner", true, false),
    ("enc_stmf_identity.pdf", "user", "owner", false, false),
    ("enc_crypt_filter.pdf", "user", "owner", false, false),
    ("enc_aes256_objstm.pdf", "user", "owner", false, false),
];

fn open(data: &[u8], password: Option<&str>) -> Result<Document, Error> {
    let opts = LoadOptions {
        password: password.map(str::to_string),
        ..Default::default()
    };
    Document::load_with(data.to_vec(), &opts)
}

fn open_ok(data: &[u8], password: Option<&str>) -> Document {
    open(data, password).unwrap_or_else(|e| panic!("opening with {password:?}: {e}"))
}

/// The fixtures' content, strings and metadata as the plain file has them.
fn check_plain(doc: &Document, label: &str) {
    assert_eq!(doc.page_count().unwrap(), 2, "{label}");
    for i in 0..2 {
        assert_eq!(doc.page_content(i).unwrap(), page_content(i), "{label} page {i}");
    }
    assert_eq!(doc.info("Title").as_deref(), Some("Encrypted fixture – été"), "{label}");
    assert_eq!(doc.info("Author").as_deref(), Some("Tools tests"), "{label}");
    let annots = doc.page_dict(0).unwrap().get(b"Annots").cloned().unwrap();
    let annot = doc.resolve(&annots).as_array().unwrap()[0].clone();
    let annot = doc.resolve_dict(Some(&annot)).unwrap();
    assert_eq!(
        annot.get(b"Contents").and_then(Object::as_str_bytes),
        Some(&b"Annotation text (with parens)"[..]),
        "{label}"
    );
    let meta = doc.catalog().unwrap().get(b"Metadata").cloned().unwrap();
    let meta = doc.resolve(&meta).as_stream().unwrap();
    let xmp = doc.decode_stream(meta).unwrap();
    assert!(xmp.windows(15).any(|w| w == b"Plain XMP title"), "{label} metadata");
}

#[test]
fn fixtures_open_with_each_password() {
    let plain = load("enc_plain.pdf");
    for &(name, user, owner, restricted, nometa) in FIXTURES {
        let data = fixture(name);
        // The owner password.
        let doc = open_ok(&data, Some(owner));
        check_plain(&doc, &format!("{name} owner"));
        let info = doc.encryption().expect("encryption info").clone();
        assert_eq!(info.opened_with, PasswordKind::Owner, "{name}");
        assert_eq!(info.permissions.print, !restricted, "{name}");
        assert_eq!(info.permissions.copy, !restricted, "{name}");
        assert!(info.permissions.modify, "{name}");
        assert_eq!(info.encrypt_metadata, !nometa, "{name}");
        assert_same_graph(&doc, &plain, StreamCmp::Decoded);

        // The user password, or none when it is empty.
        if user.is_empty() {
            let doc = open_ok(&data, None);
            assert_eq!(doc.encryption().unwrap().opened_with, PasswordKind::Empty, "{name}");
            check_plain(&doc, &format!("{name} empty"));
            // A wrong password still opens it, as the user, with a warning.
            let doc = open_ok(&data, Some("wrong"));
            assert_eq!(doc.encryption().unwrap().opened_with, PasswordKind::Empty, "{name}");
            assert!(!doc.warnings().is_empty(), "{name}");
        } else {
            let doc = open_ok(&data, Some(user));
            assert_eq!(doc.encryption().unwrap().opened_with, PasswordKind::User, "{name}");
            check_plain(&doc, &format!("{name} user"));
            assert!(matches!(open(&data, None), Err(Error::NeedsPassword { wrong: false })), "{name}");
            assert!(
                matches!(open(&data, Some("")), Err(Error::NeedsPassword { wrong: false })),
                "{name}"
            );
            assert!(
                matches!(open(&data, Some("wrong")), Err(Error::NeedsPassword { wrong: true })),
                "{name}"
            );
            assert!(
                matches!(open(&data, Some("User")), Err(Error::NeedsPassword { wrong: true })),
                "{name}"
            );
        }
    }
}

#[test]
fn reported_methods() {
    let cases: &[(&str, u32, u32, CryptMethod, CryptMethod, u32)] = &[
        ("enc_rc4_40.pdf", 1, 2, CryptMethod::Rc4, CryptMethod::Rc4, 40),
        ("enc_rc4_128.pdf", 2, 3, CryptMethod::Rc4, CryptMethod::Rc4, 128),
        ("enc_rc4_v4.pdf", 4, 4, CryptMethod::Rc4, CryptMethod::Rc4, 128),
        ("enc_aesv2.pdf", 4, 4, CryptMethod::AesV2, CryptMethod::AesV2, 128),
        ("enc_aes256_r5.pdf", 5, 5, CryptMethod::AesV3, CryptMethod::AesV3, 256),
        ("enc_aes256_r6.pdf", 5, 6, CryptMethod::AesV3, CryptMethod::AesV3, 256),
        ("enc_stmf_identity.pdf", 4, 4, CryptMethod::Identity, CryptMethod::AesV2, 128),
    ];
    for &(name, v, r, stm, strf, bits) in cases {
        let doc = open_ok(&fixture(name), Some("owner"));
        let info = doc.encryption().unwrap();
        assert_eq!(
            (
                u32::from(info.version),
                u32::from(info.revision),
                info.stream_method,
                info.string_method,
                info.key_bits
            ),
            (v, r, stm, strf, bits),
            "{name}"
        );
    }
    assert!(load("enc_plain.pdf").encryption().is_none());
}

#[test]
fn permissions_from_p() {
    let p = Permissions::from_p(-24);
    assert!(!p.print && !p.copy && p.modify && p.annotate && p.fill_forms && p.assemble);
    assert_eq!(Permissions::from_p(i64::from(Permissions::all().to_p())), Permissions::all());
    assert_eq!(Permissions::from_p(i64::from(Permissions::none().to_p())), Permissions::none());
    // Unsigned storage of the same bits.
    assert_eq!(Permissions::from_p(4_294_967_272), p);
}

#[test]
fn saving_unlocks() {
    let plain = load("enc_plain.pdf");
    for &(name, _, owner, _, _) in FIXTURES {
        let doc = open_ok(&fixture(name), Some(owner));
        for opts in [SaveOptions::default(), SaveOptions::plain()] {
            let out = doc.save(&opts).unwrap();
            let back = open_ok(&out, None);
            assert!(back.encryption().is_none(), "{name}");
            assert!(!back.trailer().contains(b"Encrypt"), "{name}");
            check_plain(&back, &format!("{name} unlocked"));
            assert_same_graph(&back, &plain, StreamCmp::Decoded);
        }
    }
}

fn random(seed: u8) -> Vec<u8> {
    (0..48u8).map(|i| i.wrapping_mul(37).wrapping_add(seed)).collect()
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn encryption(algorithm: EncryptionAlgorithm, user: &str, owner: &str) -> Encryption {
    Encryption {
        algorithm,
        permissions: Permissions {
            print: false,
            copy: false,
            ..Permissions::all()
        },
        ..Encryption::aes256(user, owner, &random(1))
    }
}

#[test]
fn written_files_open_again() {
    let plain = load("enc_plain.pdf");
    for algorithm in [EncryptionAlgorithm::Aes256, EncryptionAlgorithm::Aes128] {
        for opts in [SaveOptions::default(), SaveOptions::plain(), SaveOptions::repair()] {
            let opts = SaveOptions {
                encryption: Some(encryption(algorithm, "open sesame", "the owner")),
                ..opts
            };
            let out = plain.save(&opts).unwrap();
            let label = format!("{algorithm:?}");
            for secret in [&b"%page"[..], b"re f", b"Annotation text", b"Tools tests", b"Plain XMP title"] {
                assert!(!contains(&out, secret), "{label}: {}", String::from_utf8_lossy(secret));
            }
            assert!(matches!(open(&out, None), Err(Error::NeedsPassword { wrong: false })), "{label}");
            assert!(
                matches!(open(&out, Some("open")), Err(Error::NeedsPassword { wrong: true })),
                "{label}"
            );

            let doc = open_ok(&out, Some("open sesame"));
            let info = doc.encryption().unwrap();
            assert_eq!(info.opened_with, PasswordKind::User);
            assert!(!info.permissions.print && !info.permissions.copy && info.permissions.modify);
            let (method, revision, version) = match algorithm {
                EncryptionAlgorithm::Aes256 => (CryptMethod::AesV3, 6, (2, 0)),
                EncryptionAlgorithm::Aes128 => (CryptMethod::AesV2, 4, (1, 6)),
            };
            assert_eq!(
                (info.stream_method, info.string_method, info.revision),
                (method, method, revision),
                "{label}"
            );
            assert!(doc.version() >= version, "{label}");
            check_plain(&doc, &label);
            assert_same_graph(&doc, &plain, StreamCmp::Decoded);
            assert!(doc.warnings().is_empty(), "{label}: {:?}", doc.warnings());

            let doc = open_ok(&out, Some("the owner"));
            assert_eq!(doc.encryption().unwrap().opened_with, PasswordKind::Owner);
            check_plain(&doc, &label);
        }
    }
}

#[test]
fn written_output_is_deterministic() {
    let plain = load("enc_plain.pdf");
    let save = |seed: u8| {
        let mut e = encryption(EncryptionAlgorithm::Aes256, "a", "b");
        e.random = random(seed);
        plain
            .save(&SaveOptions {
                encryption: Some(e),
                ..Default::default()
            })
            .unwrap()
    };
    assert_eq!(save(1), save(1));
    assert_ne!(save(1), save(2));
}

#[test]
fn empty_user_password_and_unicode() {
    let plain = load("enc_plain.pdf");
    for algorithm in [EncryptionAlgorithm::Aes256, EncryptionAlgorithm::Aes128] {
        let out = plain
            .save(&SaveOptions {
                encryption: Some(encryption(algorithm, "", "owner pw")),
                ..Default::default()
            })
            .unwrap();
        let doc = open_ok(&out, None);
        assert_eq!(doc.encryption().unwrap().opened_with, PasswordKind::Empty);
        assert!(!doc.encryption().unwrap().permissions.print);
        check_plain(&doc, "empty user");
        assert_eq!(
            open_ok(&out, Some("owner pw")).encryption().unwrap().opened_with,
            PasswordKind::Owner
        );
    }
    // Any Unicode for AES-256; Latin-1 letters for AES-128.
    let out = plain
        .save(&SaveOptions {
            encryption: Some(encryption(EncryptionAlgorithm::Aes256, "密码 пароль", "ñandú")),
            ..Default::default()
        })
        .unwrap();
    check_plain(&open_ok(&out, Some("密码 пароль")), "unicode user");
    check_plain(&open_ok(&out, Some("ñandú")), "unicode owner");
    let out = plain
        .save(&SaveOptions {
            encryption: Some(encryption(EncryptionAlgorithm::Aes128, "café", "")),
            ..Default::default()
        })
        .unwrap();
    // An empty owner password is the user password.
    assert_eq!(open_ok(&out, Some("café")).encryption().unwrap().opened_with, PasswordKind::Owner);
    let err = plain
        .save(&SaveOptions {
            encryption: Some(encryption(EncryptionAlgorithm::Aes128, "密码", "x")),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err}");
}

#[test]
fn metadata_can_stay_plain() {
    let plain = load("enc_plain.pdf");
    let mut e = encryption(EncryptionAlgorithm::Aes256, "u", "o");
    e.encrypt_metadata = false;
    let out = plain
        .save(&SaveOptions {
            encryption: Some(e),
            ..SaveOptions::plain()
        })
        .unwrap();
    assert!(contains(&out, b"Plain XMP title"));
    assert!(!contains(&out, b"%page"));
    let doc = open_ok(&out, Some("u"));
    assert!(!doc.encryption().unwrap().encrypt_metadata);
    check_plain(&doc, "plain metadata");
}

#[test]
fn reencrypting_and_editing() {
    // Open one method, edit, save with another.
    let mut doc = open_ok(&fixture("enc_rc4_40.pdf"), Some("owner"));
    doc.set_info("Subject", Some("Changed – ü")).unwrap();
    doc.duplicate_page(1).unwrap();
    let out = doc
        .save(&SaveOptions {
            encryption: Some(Encryption::aes256("new", "newer", &random(9))),
            ..Default::default()
        })
        .unwrap();
    let back = open_ok(&out, Some("new"));
    assert_eq!(back.info("Subject").as_deref(), Some("Changed – ü"));
    assert_eq!(back.page_count().unwrap(), 3);
    assert_eq!(back.page_content(2).unwrap(), page_content(1));
    assert!(matches!(open(&out, Some("user")), Err(Error::NeedsPassword { wrong: true })));
    // Merging encrypted sources gives a plain file.
    let a = open_ok(&fixture("enc_aesv2.pdf"), Some("user"));
    let b = open_ok(&fixture("enc_aes256_objstm.pdf"), Some("user"));
    let m = Document::merge(&[&a, &b]).unwrap();
    let back = open_ok(&m.save(&Default::default()).unwrap(), None);
    assert_eq!(back.page_count().unwrap(), 4);
    for i in 0..4 {
        assert_eq!(back.page_content(i).unwrap(), page_content(i % 2));
    }
}

#[test]
fn too_few_random_bytes() {
    let plain = load("enc_plain.pdf");
    let err = plain
        .save(&SaveOptions {
            encryption: Some(Encryption::aes256("u", "o", &[7; 16])),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err}");
}

#[test]
fn the_password_is_not_in_debug_output() {
    let e = Encryption::aes256("hunter2", "swordfish", &random(1));
    let s = format!("{e:?}");
    assert!(!s.contains("hunter2") && !s.contains("swordfish"), "{s}");
    let o = LoadOptions {
        password: Some("hunter2".into()),
        ..Default::default()
    };
    assert!(!format!("{o:?}").contains("hunter2"));
}

#[test]
fn damaged_encryption_never_panics() {
    // Flip bytes inside /O, /U, /OE, /UE, /Perms and the ciphertext of
    // every fixture and open with each password.
    for &(name, user, owner, _, _) in FIXTURES {
        let data = fixture(name);
        let mut spots = Vec::new();
        for key in [&b"/O <"[..], b"/U <", b"/OE <", b"/UE <", b"/Perms <", b"stream\n"] {
            let mut from = 0;
            // The first three streams are enough.
            let mut left = 3;
            while let Some(p) = data[from..].windows(key.len()).position(|w| w == key).filter(|_| left > 0) {
                left -= 1;
                spots.push(from + p + key.len());
                from += p + key.len();
            }
        }
        let mut rng = Rng(name.len() as u64 * 7919 + 1);
        for &spot in &spots {
            for _ in 0..2 {
                let mut d = data.clone();
                let at = (spot + rng.below(40)).min(d.len() - 1);
                d[at] = match d[at] {
                    b'0'..=b'9' | b'a'..=b'f' => b"0123456789abcdef"[rng.below(16)],
                    _ => rng.next() as u8,
                };
                // One password per case: revision 6 hashing is slow in
                // debug builds.
                let pw = [None, Some(user), Some(owner), Some("wrong")][rng.below(4)];
                {
                    if let Ok(doc) = open(&d, pw) {
                        let _ = doc.encryption();
                        for i in 0..doc.page_count().unwrap_or(0) {
                            let _ = doc.page_content(i);
                        }
                        let _ = doc.info("Title");
                        let _ = doc.save(&SaveOptions::default());
                    }
                }
            }
        }
        // Truncated anywhere.
        for len in (0..data.len()).step_by(307) {
            {
                let pw = Some(owner);
                if let Ok(doc) = open(&data[..len], pw) {
                    let _ = doc.page_count();
                    let _ = doc.save(&SaveOptions::default());
                }
            }
        }
    }
}
