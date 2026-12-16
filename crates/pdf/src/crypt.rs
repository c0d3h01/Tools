//! The standard security handler (ISO 32000-1 7.6.3, ISO 32000-2 7.6.4):
//! password checks, file keys, decryption at load and encryption at save.
//!
//! RC4 (revisions 2 to 4) and AES-128 (`/AESV2`) and AES-256 (`/AESV3`,
//! revisions 5 and 6) are read. Only AES is written.

use tools_crypto::{cbc_decrypt, cbc_encrypt, ecb_decrypt, ecb_encrypt, md5, pdf_r6_hash, pkcs7_pad, pkcs7_unpad, Aes, Md5, Rc4, Sha256};

use crate::error::{Error, Result};
use crate::object::{Dict, Object, PdfString, Stream};
use crate::text::pdfdoc_byte;

/// The 32-byte padding string of Algorithm 2.
const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68,
    0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// How strings or streams are encrypted (the `/CFM` of a crypt filter).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptMethod {
    /// Not encrypted (`/Identity` or `/None`).
    Identity,
    /// RC4 with a per-object key (`/V2`, and revisions 2 and 3).
    Rc4,
    /// AES-128-CBC with a per-object key (`/AESV2`).
    AesV2,
    /// AES-256-CBC with the file key (`/AESV3`).
    AesV3,
}

/// Which password opened the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordKind {
    /// The empty user password (no password was needed).
    Empty,
    /// The user ("open") password.
    User,
    /// The owner ("permissions") password.
    Owner,
}

/// What a document allows (the `/P` entry, ISO 32000-1 table 22). The crate
/// reports these; enforcing them is up to the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Permissions {
    /// Print (bit 3).
    pub print: bool,
    /// Change the document in other ways than the ones below (bit 4).
    pub modify: bool,
    /// Copy or extract text and graphics (bit 5).
    pub copy: bool,
    /// Add or change annotations and fill forms (bit 6).
    pub annotate: bool,
    /// Fill in form fields, even when `annotate` is off (bit 9).
    pub fill_forms: bool,
    /// Extract text and graphics for accessibility (bit 10).
    pub accessibility: bool,
    /// Insert, rotate or delete pages, make bookmarks and thumbnails (bit 11).
    pub assemble: bool,
    /// Print at full quality; with this off only a low-resolution print
    /// is allowed (bit 12).
    pub print_high_quality: bool,
}

impl Permissions {
    /// Everything allowed.
    pub fn all() -> Self {
        Permissions {
            print: true,
            modify: true,
            copy: true,
            annotate: true,
            fill_forms: true,
            accessibility: true,
            assemble: true,
            print_high_quality: true,
        }
    }

    /// Nothing allowed (viewing only).
    pub fn none() -> Self {
        Permissions {
            print: false,
            modify: false,
            copy: false,
            annotate: false,
            fill_forms: false,
            accessibility: false,
            assemble: false,
            print_high_quality: false,
        }
    }

    /// Reads a `/P` value.
    pub fn from_p(p: i64) -> Self {
        let bit = |n: u32| (p >> (n - 1)) & 1 == 1;
        Permissions {
            print: bit(3),
            modify: bit(4),
            copy: bit(5),
            annotate: bit(6),
            fill_forms: bit(9),
            accessibility: bit(10),
            assemble: bit(11),
            print_high_quality: bit(12),
        }
    }

    /// The `/P` value to write: the reserved bits 7, 8 and 13 to 32 set,
    /// bits 1 and 2 clear.
    pub fn to_p(&self) -> i32 {
        let mut p: u32 = 0xFFFF_F0C0;
        for (on, n) in [
            (self.print, 3),
            (self.modify, 4),
            (self.copy, 5),
            (self.annotate, 6),
            (self.fill_forms, 9),
            (self.accessibility, 10),
            (self.assemble, 11),
            (self.print_high_quality, 12),
        ] {
            if on {
                p |= 1 << (n - 1);
            }
        }
        p as i32
    }
}

impl Default for Permissions {
    fn default() -> Self {
        Permissions::all()
    }
}

/// How an opened document was encrypted.
#[derive(Debug, Clone, PartialEq)]
pub struct EncryptionInfo {
    /// `/V`: the algorithm family (1, 2, 4 or 5).
    pub version: u8,
    /// `/R`: the security handler revision (2 to 6).
    pub revision: u8,
    /// How streams were encrypted.
    pub stream_method: CryptMethod,
    /// How strings were encrypted.
    pub string_method: CryptMethod,
    /// File key length in bits.
    pub key_bits: u32,
    /// The raw `/P` value.
    pub p: i32,
    /// What the document allows.
    pub permissions: Permissions,
    /// Whether XMP metadata streams were encrypted.
    pub encrypt_metadata: bool,
    /// Which password opened it.
    pub opened_with: PasswordKind,
}

// ---------------------------------------------------------------- passwords

/// SASLprep (RFC 4013) mapping only: non-ASCII spaces become U+0020 and the
/// "commonly mapped to nothing" characters are removed. NFKC and the
/// prohibited-character checks are not done (see DESIGN.md).
fn saslprep_map(pw: &str) -> String {
    pw.chars()
        .filter_map(|c| match c as u32 {
            0x00A0 | 0x1680 | 0x2000..=0x200B | 0x202F | 0x205F | 0x3000 => Some(' '),
            0x00AD | 0x034F | 0x1806 | 0x180B..=0x180D | 0x200C | 0x200D | 0x2060 | 0xFE00..=0xFE0F | 0xFEFF => None,
            _ => Some(c),
        })
        .collect()
}

/// UTF-8 passwords for revisions 5 and 6, each cut to 127 bytes.
fn utf8_candidates(pw: &str) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    for s in [saslprep_map(pw), pw.to_string()] {
        let mut b = s.into_bytes();
        b.truncate(127);
        if !out.contains(&b) {
            out.push(b);
        }
    }
    out
}

/// Password bytes for revisions 2 to 4: PDFDocEncoding, then Latin-1 and
/// UTF-8 for passwords PDFDocEncoding cannot hold.
fn legacy_candidates(pw: &str) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut push = |b: Vec<u8>| {
        if !out.contains(&b) {
            out.push(b);
        }
    };
    if let Some(b) = pw.chars().map(pdfdoc_byte).collect::<Option<Vec<u8>>>() {
        push(b);
    }
    if let Some(b) = pw.chars().map(|c| u8::try_from(c as u32).ok()).collect::<Option<Vec<u8>>>() {
        push(b);
    }
    push(pw.as_bytes().to_vec());
    out
}

fn padded(pw: &[u8]) -> [u8; 32] {
    let mut out = PAD;
    let n = pw.len().min(32);
    out[..n].copy_from_slice(&pw[..n]);
    out[n..].copy_from_slice(&PAD[..32 - n]);
    out
}

fn rc4_apply(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = data.to_vec();
    if let Ok(mut c) = Rc4::new(key) {
        c.apply_keystream(&mut out);
    }
    out
}

/// Algorithm 2: the file key from a (user) password, revisions 2 to 4.
fn legacy_key(pw: &[u8], o: &[u8], p: i32, id0: &[u8], r: u8, n: usize, encrypt_metadata: bool) -> Vec<u8> {
    let mut h = Md5::new();
    h.update(&padded(pw));
    h.update(&o[..o.len().min(32)]);
    h.update(&p.to_le_bytes());
    h.update(id0);
    if r >= 4 && !encrypt_metadata {
        h.update(&[0xFF; 4]);
    }
    let mut d = h.finalize();
    if r >= 3 {
        for _ in 0..50 {
            d = md5(&d[..n]);
        }
    }
    d[..n].to_vec()
}

/// Algorithms 4 and 5: the `/U` value for a file key (32 bytes; for
/// revision 3 and later only the first 16 are significant).
fn legacy_u(key: &[u8], id0: &[u8], r: u8) -> Vec<u8> {
    if r == 2 {
        return rc4_apply(key, &PAD);
    }
    let mut h = Md5::new();
    h.update(&PAD);
    h.update(id0);
    let mut x = rc4_apply(key, &h.finalize());
    for i in 1..=19u8 {
        let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
        x = rc4_apply(&k, &x);
    }
    x.extend_from_slice(&PAD[..16]);
    x
}

/// The RC4 key of Algorithm 3 steps a to d (from the owner password).
fn owner_rc4_key(owner: &[u8], r: u8, n: usize) -> Vec<u8> {
    let mut d = md5(&padded(owner));
    if r >= 3 {
        for _ in 0..50 {
            d = md5(&d);
        }
    }
    d[..n].to_vec()
}

/// Algorithm 3: the `/O` value.
fn legacy_o(owner: &[u8], user: &[u8], r: u8, n: usize) -> Vec<u8> {
    let key = owner_rc4_key(if owner.is_empty() { user } else { owner }, r, n);
    let mut x = rc4_apply(&key, &padded(user));
    if r >= 3 {
        for i in 1..=19u8 {
            let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
            x = rc4_apply(&k, &x);
        }
    }
    x
}

/// Algorithm 7, first part: the padded user password hidden in `/O`.
fn user_from_o(owner: &[u8], o: &[u8], r: u8, n: usize) -> Vec<u8> {
    let key = owner_rc4_key(owner, r, n);
    let o = &o[..o.len().min(32)];
    if r == 2 {
        return rc4_apply(&key, o);
    }
    let mut x = o.to_vec();
    for i in (0..=19u8).rev() {
        let k: Vec<u8> = key.iter().map(|b| b ^ i).collect();
        x = rc4_apply(&k, &x);
    }
    x
}

fn sha256_parts(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize()
}

/// The password hash of revision 5 (plain SHA-256) or 6 (Algorithm 2.B).
fn modern_hash(r: u8, pw: &[u8], salt: &[u8], udata: &[u8]) -> Option<[u8; 32]> {
    if r == 5 {
        return Some(sha256_parts(&[pw, salt, udata]));
    }
    let salt: &[u8; 8] = salt.try_into().ok()?;
    pdf_r6_hash(pw, salt, udata).ok()
}

/// AES-256-CBC with a zero IV and no padding over 32 bytes (`/UE`, `/OE`).
fn aes256_unwrap(key: &[u8; 32], data: &[u8]) -> Option<Vec<u8>> {
    let mut d = data.get(..32)?.to_vec();
    let aes = Aes::new(key).ok()?;
    cbc_decrypt(&aes, &[0; 16], &mut d).ok()?;
    Some(d)
}

fn aes256_wrap(key: &[u8; 32], data: &[u8]) -> Vec<u8> {
    let mut d = data.to_vec();
    if let Ok(aes) = Aes::new(key) {
        let _ = cbc_encrypt(&aes, &[0; 16], &mut d);
    }
    d
}

// ---------------------------------------------------------------- reading

/// A security handler with a checked password: decrypts objects.
pub(crate) struct SecurityHandler {
    key: Vec<u8>,
    pub(crate) info: EncryptionInfo,
    stm: CryptMethod,
    strf: CryptMethod,
    named: Vec<(Vec<u8>, CryptMethod)>,
    /// Object number of the `/Encrypt` dictionary, which is never decrypted.
    pub(crate) encrypt_num: Option<u32>,
}

impl std::fmt::Debug for SecurityHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecurityHandler").field("info", &self.info).finish()
    }
}

fn bytes_of<'a>(d: &'a Dict, key: &[u8]) -> Option<&'a [u8]> {
    d.get(key).and_then(Object::as_str_bytes)
}

fn unsupported(what: &str) -> Error {
    Error::Unsupported(format!("this PDF's encryption ({what})"))
}

impl SecurityHandler {
    /// Checks `password` (or the empty password) against the encryption
    /// dictionary `enc` (with references already resolved one level) and
    /// sets up decryption. `id0` is the first file identifier.
    pub(crate) fn open(enc: &Dict, id0: &[u8], password: Option<&str>) -> Result<(SecurityHandler, Option<String>)> {
        if enc.get_name(b"Filter") != Some(b"Standard") {
            return Err(Error::Encrypted);
        }
        let v = enc.get_int(b"V").unwrap_or(0);
        let r = enc.get_int(b"R").unwrap_or(0);
        let (v, r) = match (u8::try_from(v), u8::try_from(r)) {
            (Ok(v @ (1 | 2 | 4 | 5)), Ok(r @ 2..=6)) => (v, r),
            _ => return Err(Error::Encrypted),
        };
        let p = enc.get_int(b"P").unwrap_or(-4);
        // /P is a 32-bit signed value; some writers store it unsigned.
        let p = (p as u32) as i32;
        let encrypt_metadata = enc.get(b"EncryptMetadata").and_then(Object::as_bool).unwrap_or(true);
        let o = bytes_of(enc, b"O").ok_or(Error::Encrypted)?;
        let u = bytes_of(enc, b"U").ok_or(Error::Encrypted)?;

        // Methods.
        let mut named: Vec<(Vec<u8>, CryptMethod)> = vec![(b"Identity".to_vec(), CryptMethod::Identity)];
        let (stm, strf) = if v >= 4 {
            if let Some(cf) = enc.get(b"CF").and_then(Object::as_dict) {
                for (k, f) in cf.iter() {
                    let Some(f) = f.as_dict() else { continue };
                    let m = match f.get_name(b"CFM").unwrap_or(b"None") {
                        b"None" => CryptMethod::Identity,
                        b"V2" => CryptMethod::Rc4,
                        b"AESV2" => CryptMethod::AesV2,
                        b"AESV3" => CryptMethod::AesV3,
                        other => return Err(unsupported(&format!("crypt filter method {}", String::from_utf8_lossy(other)))),
                    };
                    named.push((k.as_bytes().to_vec(), m));
                }
            }
            let find = |key: &[u8]| -> Result<CryptMethod> {
                let n = enc.get_name(key).unwrap_or(b"Identity");
                named
                    .iter()
                    .rev()
                    .find(|(k, _)| k == n)
                    .map(|(_, m)| *m)
                    .ok_or_else(|| unsupported(&format!("crypt filter {} is not defined", String::from_utf8_lossy(n))))
            };
            (find(b"StmF")?, find(b"StrF")?)
        } else {
            (CryptMethod::Rc4, CryptMethod::Rc4)
        };
        if (v == 5) != (r >= 5) {
            return Err(Error::Encrypted);
        }

        let given = password.filter(|p| !p.is_empty());
        let mut tries: Vec<(&str, bool)> = Vec::new();
        if let Some(pw) = given {
            tries.push((pw, true));
            tries.push((pw, false));
        }
        tries.push(("", false));

        let mut found: Option<(Vec<u8>, PasswordKind)> = None;
        if r >= 5 {
            if o.len() < 48 || u.len() < 48 {
                return Err(Error::Encrypted);
            }
            let (o, u) = (&o[..48], &u[..48]);
            let oe = bytes_of(enc, b"OE");
            let ue = bytes_of(enc, b"UE");
            'outer: for (pw, as_owner) in &tries {
                for cand in utf8_candidates(pw) {
                    let kind = if pw.is_empty() {
                        PasswordKind::Empty
                    } else if *as_owner {
                        PasswordKind::Owner
                    } else {
                        PasswordKind::User
                    };
                    let key = if *as_owner {
                        let h = modern_hash(r, &cand, &o[32..40], u);
                        if h.as_ref().map(|h| &h[..]) != Some(&o[..32]) {
                            continue;
                        }
                        let k = modern_hash(r, &cand, &o[40..48], u);
                        k.and_then(|k| aes256_unwrap(&k, oe?))
                    } else {
                        let h = modern_hash(r, &cand, &u[32..40], &[]);
                        if h.as_ref().map(|h| &h[..]) != Some(&u[..32]) {
                            continue;
                        }
                        let k = modern_hash(r, &cand, &u[40..48], &[]);
                        k.and_then(|k| aes256_unwrap(&k, ue?))
                    };
                    match key {
                        Some(k) => {
                            found = Some((k, kind));
                            break 'outer;
                        }
                        None => return Err(Error::Encrypted),
                    }
                }
            }
        } else {
            if o.len() < 32 || u.len() < 32 {
                return Err(Error::Encrypted);
            }
            let n = if r == 2 {
                5
            } else {
                let bits = enc.get_int(b"Length").unwrap_or(if v >= 4 { 128 } else { 40 });
                usize::try_from(bits / 8).unwrap_or(5).clamp(5, 16)
            };
            let check_user = |padded_pw: &[u8]| -> Option<Vec<u8>> {
                let key = legacy_key(padded_pw, o, p, id0, r, n, encrypt_metadata);
                let calc = legacy_u(&key, id0, r);
                let cmp = if r == 2 { 32 } else { 16 };
                (calc.get(..cmp) == u.get(..cmp)).then_some(key)
            };
            'outer2: for (pw, as_owner) in &tries {
                for cand in legacy_candidates(pw) {
                    let kind = if pw.is_empty() {
                        PasswordKind::Empty
                    } else if *as_owner {
                        PasswordKind::Owner
                    } else {
                        PasswordKind::User
                    };
                    let user_pw = if *as_owner { user_from_o(&cand, o, r, n) } else { cand };
                    if let Some(k) = check_user(&user_pw) {
                        found = Some((k, kind));
                        break 'outer2;
                    }
                }
            }
        }
        let Some((key, opened_with)) = found else {
            return Err(Error::NeedsPassword { wrong: given.is_some() });
        };
        let mut warning = None;
        if given.is_some() && opened_with == PasswordKind::Empty {
            warning = Some("the password given is not this file's password; it opened with the empty user password".to_string());
        }
        if r == 6 {
            if let (Some(perms), Ok(aes)) = (bytes_of(enc, b"Perms"), Aes::new(&key)) {
                let mut block = perms.get(..16).map(<[u8]>::to_vec).unwrap_or_default();
                let ok = block.len() == 16
                    && ecb_decrypt(&aes, &mut block).is_ok()
                    && &block[9..12] == b"adb"
                    && i32::from_le_bytes([block[0], block[1], block[2], block[3]]) == p;
                if !ok {
                    warning = Some("the encryption dictionary's /Perms check failed; /P was used".to_string());
                }
            }
        }
        let key_bits = (key.len() * 8) as u32;
        Ok((
            SecurityHandler {
                key,
                info: EncryptionInfo {
                    version: v,
                    revision: r,
                    stream_method: stm,
                    string_method: strf,
                    key_bits,
                    p,
                    permissions: Permissions::from_p(i64::from(p)),
                    encrypt_metadata,
                    opened_with,
                },
                stm,
                strf,
                named,
                encrypt_num: None,
            },
            warning,
        ))
    }

    fn object_key(&self, method: CryptMethod, num: u32, gen: u16) -> Vec<u8> {
        if method == CryptMethod::AesV3 {
            return self.key.clone();
        }
        let mut h = Md5::new();
        h.update(&self.key);
        h.update(&num.to_le_bytes()[..3]);
        h.update(&gen.to_le_bytes());
        if method == CryptMethod::AesV2 {
            h.update(b"sAlT");
        }
        let d = h.finalize();
        d[..(self.key.len() + 5).min(16)].to_vec()
    }

    /// Decrypts `data`; the flag is false when it was damaged (and what
    /// could be decrypted is returned).
    fn decrypt(&self, method: CryptMethod, num: u32, gen: u16, data: &[u8]) -> (Vec<u8>, bool) {
        match method {
            CryptMethod::Identity => (data.to_vec(), true),
            CryptMethod::Rc4 => (rc4_apply(&self.object_key(method, num, gen), data), true),
            CryptMethod::AesV2 | CryptMethod::AesV3 => {
                if data.is_empty() {
                    return (Vec::new(), true);
                }
                let Some((iv, ct)) = data.split_first_chunk::<16>() else {
                    return (Vec::new(), false);
                };
                let whole = ct.len() - ct.len() % 16;
                let mut buf = ct[..whole].to_vec();
                let Ok(aes) = Aes::new(&self.object_key(method, num, gen)) else {
                    return (Vec::new(), false);
                };
                if cbc_decrypt(&aes, iv, &mut buf).is_err() {
                    return (Vec::new(), false);
                }
                match pkcs7_unpad(&buf) {
                    Ok(p) => {
                        let n = p.len();
                        buf.truncate(n);
                        (buf, whole == ct.len())
                    }
                    Err(_) => {
                        let ok = buf.is_empty() && whole == ct.len();
                        (buf, ok)
                    }
                }
            }
        }
    }

    /// Decrypts every string in `obj` and a stream's data; `warn` is called
    /// once if something was damaged.
    pub(crate) fn decrypt_object(&self, num: u32, gen: u16, obj: Object, warn: &dyn Fn(String)) -> Object {
        let mut damaged = false;
        let out = match obj {
            Object::Stream(s) => {
                let is_xref = s.dict.get_name(b"Type") == Some(b"XRef");
                if is_xref {
                    Object::Stream(s)
                } else {
                    let mut dict = s.dict;
                    self.strings(num, gen, &mut dict, &mut damaged);
                    let is_meta = dict.get_name(b"Type") == Some(b"Metadata");
                    let method = match self.take_crypt_filter(&mut dict) {
                        Some(m) => m,
                        None if is_meta && !self.info.encrypt_metadata => CryptMethod::Identity,
                        None => self.stm,
                    };
                    let (data, ok) = self.decrypt(method, num, gen, &s.data);
                    damaged |= !ok;
                    let mut st = Stream::new(dict, data);
                    // Stream::new sets /Length; keep the original key order.
                    st.dict.set("Length", Object::Int(st.data.len() as i64));
                    Object::Stream(st)
                }
            }
            Object::Dict(mut d) => {
                self.strings(num, gen, &mut d, &mut damaged);
                Object::Dict(d)
            }
            mut other => {
                self.object_strings(num, gen, &mut other, &mut damaged);
                other
            }
        };
        if damaged {
            warn(format!("object {num} could not be fully decrypted (damaged encrypted data)"));
        }
        out
    }

    /// Removes a leading `/Crypt` filter, returning its method.
    fn take_crypt_filter(&self, dict: &mut Dict) -> Option<CryptMethod> {
        let names: Vec<Object> = match dict.get(b"Filter") {
            Some(Object::Name(n)) => vec![Object::Name(n.clone())],
            Some(Object::Array(a)) => a.clone(),
            _ => return None,
        };
        if names.first().and_then(Object::as_name) != Some(b"Crypt") {
            return None;
        }
        let parms: Vec<Object> = match dict.get(b"DecodeParms") {
            Some(Object::Dict(d)) => vec![Object::Dict(d.clone())],
            Some(Object::Array(a)) => a.clone(),
            _ => vec![],
        };
        let name = parms
            .first()
            .and_then(Object::as_dict)
            .and_then(|d| d.get_name(b"Name"))
            .unwrap_or(b"Identity")
            .to_vec();
        let method = self
            .named
            .iter()
            .rev()
            .find(|(k, _)| *k == name)
            .map(|(_, m)| *m)
            .unwrap_or(CryptMethod::Identity);
        let rest: Vec<Object> = names.into_iter().skip(1).collect();
        let rest_parms: Vec<Object> = parms.into_iter().skip(1).collect();
        dict.remove(b"Filter");
        dict.remove(b"DecodeParms");
        match rest.len() {
            0 => {}
            1 => {
                dict.set("Filter", rest.into_iter().next().unwrap_or_default());
                if let Some(p) = rest_parms.into_iter().next().filter(|p| !p.is_null()) {
                    dict.set("DecodeParms", p);
                }
            }
            _ => {
                dict.set("Filter", Object::Array(rest));
                if !rest_parms.is_empty() {
                    dict.set("DecodeParms", Object::Array(rest_parms));
                }
            }
        }
        Some(method)
    }

    fn strings(&self, num: u32, gen: u16, d: &mut Dict, damaged: &mut bool) {
        let sig = is_signature(d);
        for (k, v) in d.iter_mut() {
            if sig && k.as_bytes() == b"Contents" {
                continue;
            }
            self.object_strings(num, gen, v, damaged);
        }
    }

    fn object_strings(&self, num: u32, gen: u16, o: &mut Object, damaged: &mut bool) {
        match o {
            Object::String(s) => {
                let (b, ok) = self.decrypt(self.strf, num, gen, &s.bytes);
                *damaged |= !ok;
                s.bytes = b;
            }
            Object::Array(a) => {
                for x in a {
                    self.object_strings(num, gen, x, damaged);
                }
            }
            Object::Dict(d) => self.strings(num, gen, d, damaged),
            _ => {}
        }
    }
}

/// A signature dictionary, whose `/Contents` is never encrypted.
fn is_signature(d: &Dict) -> bool {
    matches!(d.get_name(b"Type"), Some(b"Sig" | b"DocTimeStamp"))
        || (d.contains(b"ByteRange") && d.contains(b"Contents") && d.contains(b"Filter"))
}

// ---------------------------------------------------------------- writing

/// The encryption algorithm to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EncryptionAlgorithm {
    /// AES-256, security handler revision 6 (ISO 32000-2). The default.
    #[default]
    Aes256,
    /// AES-128 (`/AESV2`), revision 4, for readers older than PDF 2.0.
    Aes128,
}

/// Encryption settings for [`crate::SaveOptions::encryption`].
#[derive(Clone, PartialEq)]
pub struct Encryption {
    /// The algorithm.
    pub algorithm: EncryptionAlgorithm,
    /// The user ("open") password; empty lets anyone open the file.
    pub user_password: String,
    /// The owner password, which lifts the permissions. Empty means the
    /// same as the user password; pass a random one instead.
    pub owner_password: String,
    /// What readers opening with the user password may do.
    pub permissions: Permissions,
    /// Encrypt XMP metadata streams too (default true).
    pub encrypt_metadata: bool,
    /// At least 32 random bytes from the caller (the crate has no random
    /// number generator). They decide the key, salts and IVs: the same
    /// bytes give the same file.
    pub random: Vec<u8>,
}

impl std::fmt::Debug for Encryption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Encryption")
            .field("algorithm", &self.algorithm)
            .field("permissions", &self.permissions)
            .field("encrypt_metadata", &self.encrypt_metadata)
            .finish_non_exhaustive()
    }
}

impl Encryption {
    /// AES-256 with these passwords, every permission and the given random
    /// bytes.
    pub fn aes256(user_password: &str, owner_password: &str, random: &[u8]) -> Self {
        Encryption {
            algorithm: EncryptionAlgorithm::Aes256,
            user_password: user_password.to_string(),
            owner_password: owner_password.to_string(),
            permissions: Permissions::all(),
            encrypt_metadata: true,
            random: random.to_vec(),
        }
    }
}

/// AES-256 in counter mode keyed by SHA-256 of the caller's random bytes.
struct Generator {
    aes: Aes,
    counter: u128,
    buf: [u8; 16],
    used: usize,
}

impl Generator {
    fn new(seed: &[u8]) -> Result<Generator> {
        let key = sha256_parts(&[b"tools-pdf encryption", seed]);
        let aes = Aes::new(&key).map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(Generator {
            aes,
            counter: 0,
            buf: [0; 16],
            used: 16,
        })
    }

    fn fill(&mut self, out: &mut [u8]) {
        for b in out {
            if self.used == 16 {
                self.buf = self.counter.to_be_bytes();
                self.aes.encrypt_block(&mut self.buf);
                self.counter = self.counter.wrapping_add(1);
                self.used = 0;
            }
            *b = self.buf[self.used];
            self.used += 1;
        }
    }

    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut b = [0u8; N];
        self.fill(&mut b);
        b
    }
}

/// Encrypts objects while a document is written.
pub(crate) struct Encryptor {
    key: Vec<u8>,
    method: CryptMethod,
    gen: Generator,
    encrypt_metadata: bool,
    /// The `/Encrypt` dictionary to write.
    pub(crate) dict: Dict,
    /// Lowest header version for this algorithm.
    pub(crate) min_version: (u8, u8),
}

fn r4_password(pw: &str) -> Result<Vec<u8>> {
    pw.chars().map(pdfdoc_byte).collect::<Option<Vec<u8>>>().ok_or_else(|| {
        Error::Invalid("this password has characters AES-128 encryption cannot store; use AES-256 or a password in Latin letters".into())
    })
}

impl Encryptor {
    /// Builds the keys and the `/Encrypt` dictionary. `id0` is the first
    /// file identifier, or `None` to make one from the random bytes (it is
    /// returned).
    pub(crate) fn new(e: &Encryption, id0: Option<Vec<u8>>) -> Result<(Encryptor, Vec<u8>)> {
        if e.random.len() < 32 {
            return Err(Error::Invalid("encryption needs at least 32 random bytes".into()));
        }
        let mut gen = Generator::new(&e.random)?;
        let id0 = match id0 {
            Some(id) if !id.is_empty() => id,
            _ => gen.bytes::<16>().to_vec(),
        };
        let p = e.permissions.to_p();
        let mut d = Dict::new();
        d.set("Filter", Object::name("Standard"));
        let hex = |b: &[u8]| Object::String(PdfString::hex(b.to_vec()));
        let (key, method, min_version) = match e.algorithm {
            EncryptionAlgorithm::Aes256 => {
                let user: Vec<u8> = utf8_candidates(&e.user_password).swap_remove(0);
                let owner_src = if e.owner_password.is_empty() {
                    &e.user_password
                } else {
                    &e.owner_password
                };
                let owner: Vec<u8> = utf8_candidates(owner_src).swap_remove(0);
                let key: [u8; 32] = gen.bytes();
                let uvs: [u8; 8] = gen.bytes();
                let uks: [u8; 8] = gen.bytes();
                let h = pdf_r6_hash(&user, &uvs, &[]).map_err(|e| Error::Invalid(e.to_string()))?;
                let mut u = h.to_vec();
                u.extend_from_slice(&uvs);
                u.extend_from_slice(&uks);
                let ue = aes256_wrap(&pdf_r6_hash(&user, &uks, &[]).map_err(|e| Error::Invalid(e.to_string()))?, &key);
                let ovs: [u8; 8] = gen.bytes();
                let oks: [u8; 8] = gen.bytes();
                let h = pdf_r6_hash(&owner, &ovs, &u).map_err(|e| Error::Invalid(e.to_string()))?;
                let mut o = h.to_vec();
                o.extend_from_slice(&ovs);
                o.extend_from_slice(&oks);
                let oe = aes256_wrap(&pdf_r6_hash(&owner, &oks, &u).map_err(|e| Error::Invalid(e.to_string()))?, &key);
                let mut perms = [0u8; 16];
                perms[..4].copy_from_slice(&p.to_le_bytes());
                perms[4..8].copy_from_slice(&[0xFF; 4]);
                perms[8] = if e.encrypt_metadata { b'T' } else { b'F' };
                perms[9..12].copy_from_slice(b"adb");
                gen.fill(&mut perms[12..]);
                if let Ok(aes) = Aes::new(&key) {
                    let _ = ecb_encrypt(&aes, &mut perms);
                }
                d.set("V", 5);
                d.set("R", 6);
                d.set("Length", 256);
                d.set(
                    "CF",
                    Object::Dict(Dict::from_pairs([(
                        "StdCF",
                        Object::Dict(Dict::from_pairs([
                            ("AuthEvent", Object::name("DocOpen")),
                            ("CFM", Object::name("AESV3")),
                            ("Length", Object::Int(32)),
                        ])),
                    )])),
                );
                d.set("StmF", Object::name("StdCF"));
                d.set("StrF", Object::name("StdCF"));
                d.set("O", hex(&o));
                d.set("U", hex(&u));
                d.set("OE", hex(&oe));
                d.set("UE", hex(&ue));
                d.set("P", i64::from(p));
                d.set("Perms", hex(&perms));
                (key.to_vec(), CryptMethod::AesV3, (2, 0))
            }
            EncryptionAlgorithm::Aes128 => {
                let user = r4_password(&e.user_password)?;
                let owner = r4_password(&e.owner_password)?;
                let o = legacy_o(&owner, &user, 4, 16);
                let key = legacy_key(&user, &o, p, &id0, 4, 16, e.encrypt_metadata);
                let mut u = legacy_u(&key, &id0, 4);
                u.truncate(16);
                let tail: [u8; 16] = gen.bytes();
                u.extend_from_slice(&tail);
                d.set("V", 4);
                d.set("R", 4);
                d.set("Length", 128);
                d.set(
                    "CF",
                    Object::Dict(Dict::from_pairs([(
                        "StdCF",
                        Object::Dict(Dict::from_pairs([
                            ("AuthEvent", Object::name("DocOpen")),
                            ("CFM", Object::name("AESV2")),
                            ("Length", Object::Int(16)),
                        ])),
                    )])),
                );
                d.set("StmF", Object::name("StdCF"));
                d.set("StrF", Object::name("StdCF"));
                d.set("O", hex(&o));
                d.set("U", hex(&u));
                d.set("P", i64::from(p));
                (key, CryptMethod::AesV2, (1, 6))
            }
        };
        if !e.encrypt_metadata {
            d.set("EncryptMetadata", false);
        }
        Ok((
            Encryptor {
                key,
                method,
                gen,
                encrypt_metadata: e.encrypt_metadata,
                dict: d,
                min_version,
            },
            id0,
        ))
    }

    fn object_key(&self, num: u32, gen: u16) -> Vec<u8> {
        if self.method == CryptMethod::AesV3 {
            return self.key.clone();
        }
        let mut h = Md5::new();
        h.update(&self.key);
        h.update(&num.to_le_bytes()[..3]);
        h.update(&gen.to_le_bytes());
        h.update(b"sAlT");
        h.finalize().to_vec()
    }

    /// Encrypts bytes as a string or stream of object `num`.
    pub(crate) fn encrypt(&mut self, num: u32, data: &[u8]) -> Vec<u8> {
        let iv: [u8; 16] = self.gen.bytes();
        let Ok(aes) = Aes::new(&self.object_key(num, 0)) else {
            return data.to_vec();
        };
        let mut body = pkcs7_pad(data);
        let _ = cbc_encrypt(&aes, &iv, &mut body);
        let mut out = Vec::with_capacity(16 + body.len());
        out.extend_from_slice(&iv);
        out.extend_from_slice(&body);
        out
    }

    /// Whether a stream with this dictionary is left unencrypted.
    pub(crate) fn skips_stream(&self, d: &Dict) -> bool {
        !self.encrypt_metadata && d.get_name(b"Type") == Some(b"Metadata")
    }

    /// A copy of `o` with every string encrypted for object `num`.
    pub(crate) fn encrypt_strings(&mut self, num: u32, o: &Object) -> Object {
        let mut o = o.clone();
        self.strings_in(num, &mut o);
        o
    }

    /// Encrypts the strings of a dictionary in place.
    pub(crate) fn encrypt_dict_strings(&mut self, num: u32, d: &mut Dict) {
        let sig = is_signature(d);
        for (k, v) in d.iter_mut() {
            if sig && k.as_bytes() == b"Contents" {
                continue;
            }
            self.strings_in(num, v);
        }
    }

    fn strings_in(&mut self, num: u32, o: &mut Object) {
        match o {
            Object::String(s) => {
                s.bytes = self.encrypt(num, &s.bytes);
                s.hex = true;
            }
            Object::Array(a) => {
                for x in a {
                    self.strings_in(num, x);
                }
            }
            Object::Dict(d) => self.encrypt_dict_strings(num, d),
            Object::Stream(s) => self.encrypt_dict_strings(num, &mut s.dict),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_round_trip() {
        assert_eq!(Permissions::from_p(-4), Permissions::all());
        assert_eq!(Permissions::all().to_p(), -4);
        let none = Permissions::none().to_p();
        assert_eq!(none as u32 & 0xF3C, 0);
        assert_eq!(Permissions::from_p(i64::from(none)), Permissions::none());
        let mut p = Permissions::none();
        p.print = true;
        p.assemble = true;
        assert_eq!(Permissions::from_p(i64::from(p.to_p())), p);
    }

    #[test]
    fn saslprep_mapping() {
        assert_eq!(saslprep_map("a\u{00A0}b\u{00AD}c"), "a bc");
        assert_eq!(utf8_candidates("x").len(), 1);
        assert_eq!(utf8_candidates(&"é".repeat(100))[0].len(), 127);
    }

    #[test]
    fn legacy_round_trip() {
        // Algorithm 3 then 7 gives back the padded user password.
        for r in [2u8, 3, 4] {
            let n = if r == 2 { 5 } else { 16 };
            let o = legacy_o(b"owner", b"user", r, n);
            assert_eq!(user_from_o(b"owner", &o, r, n), padded(b"user"));
        }
    }

    fn enc_dict(e: &Encryption) -> (Dict, Vec<u8>) {
        let (enc, id) = Encryptor::new(e, None).unwrap();
        (enc.dict, id)
    }

    #[test]
    fn written_dictionaries_open() {
        for alg in [EncryptionAlgorithm::Aes256, EncryptionAlgorithm::Aes128] {
            let mut e = Encryption::aes256("user", "owner", &[9; 32]);
            e.algorithm = alg;
            e.permissions = Permissions::none();
            let (d, id) = enc_dict(&e);
            let (h, _) = SecurityHandler::open(&d, &id, Some("user")).unwrap();
            assert_eq!(h.info.opened_with, PasswordKind::User);
            assert_eq!(h.info.permissions, Permissions::none());
            let (h2, _) = SecurityHandler::open(&d, &id, Some("owner")).unwrap();
            assert_eq!(h2.info.opened_with, PasswordKind::Owner);
            assert_eq!(h.key, h2.key);
            assert_eq!(
                SecurityHandler::open(&d, &id, Some("nope")).unwrap_err(),
                Error::NeedsPassword { wrong: true }
            );
            assert_eq!(
                SecurityHandler::open(&d, &id, None).unwrap_err(),
                Error::NeedsPassword { wrong: false }
            );
        }
    }

    #[test]
    fn empty_user_password_opens() {
        let e = Encryption::aes256("", "owner", &[1; 40]);
        let (d, id) = enc_dict(&e);
        let (h, _) = SecurityHandler::open(&d, &id, None).unwrap();
        assert_eq!(h.info.opened_with, PasswordKind::Empty);
        let (h, w) = SecurityHandler::open(&d, &id, Some("wrong")).unwrap();
        assert_eq!(h.info.opened_with, PasswordKind::Empty);
        assert!(w.is_some());
    }

    #[test]
    fn encrypt_decrypt_strings() {
        let e = Encryption::aes256("u", "o", &[3; 32]);
        let (mut enc, id) = Encryptor::new(&e, None).unwrap();
        let (h, _) = SecurityHandler::open(&enc.dict, &id, Some("u")).unwrap();
        for msg in [&b""[..], b"x", b"exactly sixteen!", b"a longer message that spans blocks"] {
            let c = enc.encrypt(7, msg);
            assert_eq!(c.len() % 16, 0);
            assert_eq!(h.decrypt(CryptMethod::AesV3, 7, 0, &c), (msg.to_vec(), true));
        }
        // Damaged ciphertext never panics.
        for n in 0..40 {
            let _ = h.decrypt(CryptMethod::AesV3, 7, 0, &vec![0xAB; n]);
            let _ = h.decrypt(CryptMethod::AesV2, 7, 0, &vec![0xAB; n]);
            let _ = h.decrypt(CryptMethod::Rc4, 7, 0, &vec![0xAB; n]);
        }
    }

    #[test]
    fn too_few_random_bytes() {
        let e = Encryption::aes256("u", "o", &[3; 31]);
        assert!(Encryptor::new(&e, None).is_err());
    }

    #[test]
    fn r4_password_must_fit() {
        let mut e = Encryption::aes256("пароль", "o", &[3; 32]);
        e.algorithm = EncryptionAlgorithm::Aes128;
        assert!(Encryptor::new(&e, None).is_err());
    }

    #[test]
    fn sha256_parts_matches() {
        assert_eq!(sha256_parts(&[b"ab", b"c"]), tools_crypto::sha256(b"abc"));
    }
}
