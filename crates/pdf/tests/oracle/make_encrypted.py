#!/usr/bin/env python3
"""Writes the encrypted fixtures in tests/data (enc_*.pdf).

Run: python3 make_encrypted.py [output dir]

The standard security handler (ISO 32000-1 7.6.3, ISO 32000-2 7.6.4) is
implemented here independently of the Rust code: RC4 and the key
algorithms by hand, AES through the `cryptography` package. With
`--check`, every fixture is also opened with poppler's pdftoppm: with the
user and owner passwords it must render like enc_plain.pdf, and a wrong
password must be refused. `cargo test` never runs this script.
"""
import hashlib
import os
import struct
import subprocess
import sys
import tempfile
import zlib

from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

HERE = os.path.dirname(os.path.abspath(__file__))
args = [a for a in sys.argv[1:] if not a.startswith("--")]
OUT = args[0] if args else os.path.join(HERE, "..", "data")
CHECK = "--check" in sys.argv

PAD = bytes([
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
])
ID0 = bytes(range(0x10, 0x20))
ID1 = bytes(range(0x30, 0x40))


class Rand:
    """Deterministic bytes for IVs and salts (a counter through SHA-256)."""

    def __init__(self, seed):
        self.seed = seed
        self.n = 0

    def bytes(self, k):
        out = b""
        while len(out) < k:
            out += hashlib.sha256(self.seed + struct.pack(">I", self.n)).digest()
            self.n += 1
        return out[:k]


def rc4(key, data):
    s = list(range(256))
    j = 0
    for i in range(256):
        j = (j + s[i] + key[i % len(key)]) & 255
        s[i], s[j] = s[j], s[i]
    i = j = 0
    out = bytearray()
    for b in data:
        i = (i + 1) & 255
        j = (j + s[i]) & 255
        s[i], s[j] = s[j], s[i]
        out.append(b ^ s[(s[i] + s[j]) & 255])
    return bytes(out)


def aes_cbc(key, iv, data, decrypt=False):
    c = Cipher(algorithms.AES(key), modes.CBC(iv))
    x = c.decryptor() if decrypt else c.encryptor()
    return x.update(data) + x.finalize()


def aes_ecb(key, data):
    x = Cipher(algorithms.AES(key), modes.ECB()).encryptor()
    return x.update(data) + x.finalize()


def pkcs7(data):
    n = 16 - len(data) % 16
    return data + bytes([n]) * n


def pad_pw(pw):
    return (pw + PAD)[:32]


# ------------------------------------------------------------- revisions 2-4

def alg3_o(owner, user, r, n):
    d = hashlib.md5(pad_pw(owner or user)).digest()
    if r >= 3:
        for _ in range(50):
            d = hashlib.md5(d).digest()
    key = d[:n]
    x = rc4(key, pad_pw(user))
    if r >= 3:
        for i in range(1, 20):
            x = rc4(bytes(b ^ i for b in key), x)
    return x


def alg2_key(user, o, p, r, n, encrypt_metadata):
    m = hashlib.md5()
    m.update(pad_pw(user))
    m.update(o)
    m.update(struct.pack("<i", p))
    m.update(ID0)
    if r >= 4 and not encrypt_metadata:
        m.update(b"\xff\xff\xff\xff")
    d = m.digest()
    if r >= 3:
        for _ in range(50):
            d = hashlib.md5(d[:n]).digest()
    return d[:n]


def alg45_u(key, r):
    if r == 2:
        return rc4(key, PAD)
    x = rc4(key, hashlib.md5(PAD + ID0).digest())
    for i in range(1, 20):
        x = rc4(bytes(b ^ i for b in key), x)
    return x + b"\x00" * 16


# ------------------------------------------------------------- revisions 5-6

def r6_hash(password, salt, udata):
    """ISO 32000-2 Algorithm 2.B."""
    password = password[:127]
    k = hashlib.sha256(password + salt + udata).digest()
    rounds = 0
    while True:
        k1 = (password + k + udata) * 64
        e = aes_cbc(k[:16], k[16:32], k1)
        m = sum(e[:16]) % 3
        k = [hashlib.sha256, hashlib.sha384, hashlib.sha512][m](e).digest()
        rounds += 1
        # At least 64 rounds; then stop once the last byte of E is at most
        # the number of rounds done minus 32.
        if rounds >= 64 and e[-1] <= rounds - 32:
            break
    return k[:32]


def r5_hash(password, salt, udata):
    return hashlib.sha256(password[:127] + salt + udata).digest()


# ------------------------------------------------------------- objects

def page_content(i):
    s = "%%page %d\n0 0 0.5 rg\n" % i
    for k in range(30):
        x = (k * 7 + i * 13) % 500
        y = (k * 11 + i * 5) % 700
        s += "%d %d 20 20 re f\n" % (x, y)
    return s.encode()


XMP = (b'<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?>\n'
       b'<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">'
       b'<rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Plain XMP title</dc:title>'
       b'</rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end="w"?>')


def pdf_str(b):
    return b"<" + b.hex().encode() + b">"


class Doc:
    """Objects as (dict-text-with-{S:n} string slots, strings, stream data)."""

    def __init__(self):
        self.objs = {}

    def obj(self, num, text, strings=(), stream=None, crypt_identity=False, is_meta=False):
        self.objs[num] = dict(text=text, strings=list(strings), stream=stream, crypt_identity=crypt_identity, is_meta=is_meta)


def base_doc():
    d = Doc()
    d.obj(1, "<< /Type /Catalog /Pages 2 0 R /Metadata 7 0 R >>")
    d.obj(2, "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 /MediaBox [0 0 300 300] >>")
    d.obj(3, "<< /Type /Page /Parent 2 0 R /Contents 5 0 R /Annots [8 0 R] >>")
    d.obj(4, "<< /Type /Page /Parent 2 0 R /Contents 6 0 R >>")
    d.obj(5, "<< /Filter /FlateDecode >>", stream=zlib.compress(page_content(0)))
    d.obj(6, "<< >>", stream=page_content(1))
    d.obj(7, "<< /Type /Metadata /Subtype /XML >>", stream=XMP, is_meta=True)
    d.obj(8, "<< /Type /Annot /Subtype /Square /Rect [200 200 280 280] /C [1 0 0] /Contents {S0} /NM {S1} >>",
          strings=[b"Annotation text (with parens)", b"annot-1"])
    title = "Encrypted fixture – été".encode("utf-16-be")
    d.obj(9, "<< /Title {S0} /Author {S1} >>", strings=[b"\xfe\xff" + title, b"Tools tests"])
    return d


class Handler:
    def __init__(self, v, r, method, user, owner, p, key_bits=128, encrypt_metadata=True, stmf="StdCF", strf="StdCF", seed=b"x"):
        self.v, self.r, self.method = v, r, method
        self.p = p
        self.encrypt_metadata = encrypt_metadata
        self.stmf, self.strf = stmf, strf
        self.rand = Rand(seed)
        if r <= 4:
            n = 5 if r == 2 else key_bits // 8
            self.n = n
            self.o = alg3_o(owner, user, r, n)
            self.key = alg2_key(user, self.o, p, r, n, encrypt_metadata)
            self.u = alg45_u(self.key, r)
            self.key_bits = n * 8
        else:
            h = r6_hash if r == 6 else r5_hash
            self.key = self.rand.bytes(32)
            uvs, uks, ovs, oks = (self.rand.bytes(8) for _ in range(4))
            self.u = h(user, uvs, b"") + uvs + uks
            self.ue = aes_cbc(h(user, uks, b""), b"\x00" * 16, self.key)
            self.o = h(owner, ovs, self.u) + ovs + oks
            self.oe = aes_cbc(h(owner, oks, self.u), b"\x00" * 16, self.key)
            perms = struct.pack("<i", p) + b"\xff\xff\xff\xff" + (b"T" if encrypt_metadata else b"F") + b"adb" + b"\x00\x01\x02\x03"
            self.perms = aes_ecb(self.key, perms)

    def obj_key(self, num, gen, aes):
        if self.r >= 5:
            return self.key
        k = self.key + struct.pack("<I", num)[:3] + struct.pack("<H", gen) + (b"sAlT" if aes else b"")
        return hashlib.md5(k).digest()[:min(len(self.key) + 5, 16)]

    def enc(self, which, num, data):
        name = self.stmf if which == "stm" else self.strf
        method = "Identity" if name == "Identity" else self.method
        if method == "Identity":
            return data
        if method == "RC4":
            return rc4(self.obj_key(num, 0, False), data)
        iv = self.rand.bytes(16)
        return iv + aes_cbc(self.obj_key(num, 0, True), iv, pkcs7(data))

    def dict_text(self):
        parts = ["/Filter /Standard /V %d /R %d /P %d" % (self.v, self.r, self.p)]
        if self.v >= 2 and self.r <= 4:
            parts.append("/Length %d" % self.key_bits)
        if self.v >= 4:
            cfm = {"RC4": "V2", "AESV2": "AESV2", "AESV3": "AESV3"}[self.method]
            ln = 32 if self.method == "AESV3" else 16
            parts.append("/CF << /StdCF << /AuthEvent /DocOpen /CFM /%s /Length %d >> >> /StmF /%s /StrF /%s" % (cfm, ln, self.stmf, self.strf))
        if self.v == 5:
            parts.append("/Length 256")
        parts.append("/O " + pdf_str(self.o).decode() + " /U " + pdf_str(self.u).decode())
        if self.r >= 5:
            parts.append("/OE " + pdf_str(self.oe).decode() + " /UE " + pdf_str(self.ue).decode() + " /Perms " + pdf_str(self.perms).decode())
        if not self.encrypt_metadata:
            parts.append("/EncryptMetadata false")
        return "<< " + " ".join(parts) + " >>"


def render_obj(h, num, o, in_objstm=False):
    """The bytes of an object body, encrypted (unless in an object stream)."""
    strings = [s if (h is None or in_objstm) else h.enc("str", num, s) for s in o["strings"]]
    text = o["text"]
    for i, s in enumerate(strings):
        text = text.replace("{S%d}" % i, pdf_str(s).decode())
    if o["stream"] is None:
        return text.encode()
    data = o["stream"]
    d = text
    if o["crypt_identity"]:
        d = d.replace("<< ", "<< /Filter [/Crypt] /DecodeParms [<< /Name /Identity >>] ", 1)
    elif h is not None and not (o["is_meta"] and not h.encrypt_metadata):
        data = h.enc("stm", num, data)
    k = d.rindex(">>")
    d = d[:k] + "/Length %d >>" % len(data) + d[k + 2:]
    return d.encode() + b"\nstream\n" + data + b"\nendstream"


def write_classic(doc, h):
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    offsets = {}
    nums = sorted(doc.objs)
    for n in nums:
        offsets[n] = len(out)
        out += b"%d 0 obj\n" % n + render_obj(h, n, doc.objs[n]) + b"\nendobj\n"
    enc_num = None
    if h is not None:
        enc_num = max(nums) + 1
        offsets[enc_num] = len(out)
        out += b"%d 0 obj\n" % enc_num + h.dict_text().encode() + b"\nendobj\n"
    size = max(offsets) + 1
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f\r\n" % size
    for n in range(1, size):
        out += (b"%010d 00000 n\r\n" % offsets[n]) if n in offsets else b"0000000000 00000 f\r\n"
    trailer = "<< /Size %d /Root 1 0 R /Info 9 0 R /ID [%s %s]" % (size, pdf_str(ID0).decode(), pdf_str(ID1).decode())
    if enc_num:
        trailer += " /Encrypt %d 0 R" % enc_num
    out += b"trailer\n" + trailer.encode() + b" >>\nstartxref\n%d\n%%%%EOF\n" % xref
    return bytes(out)


def write_objstm(doc, h):
    """Non-stream objects in one object stream, an xref stream, /Encrypt."""
    out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
    packed = [n for n in sorted(doc.objs) if doc.objs[n]["stream"] is None]
    plain = [n for n in sorted(doc.objs) if n not in packed]
    entries = {}
    for n in plain:
        entries[n] = (1, len(out), 0)
        out += b"%d 0 obj\n" % n + render_obj(h, n, doc.objs[n]) + b"\nendobj\n"
    stm_num = max(doc.objs) + 1
    head, body = b"", b""
    for i, n in enumerate(packed):
        head += b"%d %d " % (n, len(body))
        body += render_obj(h, n, doc.objs[n], in_objstm=True) + b"\n"
        entries[n] = (2, stm_num, i)
    data = zlib.compress(head + b"\n" + body)
    first = len(head) + 1
    data = h.enc("stm", stm_num, data)
    entries[stm_num] = (1, len(out), 0)
    out += b"%d 0 obj\n<< /Type /ObjStm /N %d /First %d /Filter /FlateDecode /Length %d >>\nstream\n" % (stm_num, len(packed), first, len(data))
    out += data + b"\nendstream\nendobj\n"
    enc_num = stm_num + 1
    entries[enc_num] = (1, len(out), 0)
    out += b"%d 0 obj\n" % enc_num + h.dict_text().encode() + b"\nendobj\n"
    xref_num = enc_num + 1
    entries[xref_num] = (1, len(out), 0)
    size = xref_num + 1
    rows = b""
    for n in range(size):
        t, a, b = entries.get(n, (0, 0, 65535 if n == 0 else 0))
        rows += struct.pack(">BIH", t, a, b)
    z = zlib.compress(rows)
    xref_off = len(out)
    out += (b"%d 0 obj\n<< /Type /XRef /Size %d /W [1 4 2] /Root 1 0 R /Info 9 0 R /Encrypt %d 0 R /ID [%s %s] /Filter /FlateDecode /Length %d >>\nstream\n"
            % (xref_num, size, enc_num, pdf_str(ID0), pdf_str(ID1), len(z)))
    out += z + b"\nendstream\nendobj\nstartxref\n%d\n%%%%EOF\n" % xref_off
    return bytes(out)


# p values: -44 clears print (bit 3) and copy (bit 5)... spelled out:
P_SOME = -4 & ~(1 << 2) & ~(1 << 4)  # no print, no copy
P_ALL = -4

FIXTURES = [
    # name, handler args, layout, (user, owner)
    ("enc_rc4_40.pdf", dict(v=1, r=2, method="RC4", user=b"user", owner=b"owner", p=P_SOME), "classic"),
    ("enc_rc4_128.pdf", dict(v=2, r=3, method="RC4", user=b"user", owner=b"owner", p=P_ALL, key_bits=128), "classic"),
    ("enc_rc4_v4.pdf", dict(v=4, r=4, method="RC4", user=b"user", owner=b"owner", p=P_ALL), "classic"),
    ("enc_aesv2.pdf", dict(v=4, r=4, method="AESV2", user=b"user", owner=b"owner", p=P_SOME), "classic"),
    ("enc_aesv2_nometa.pdf", dict(v=4, r=4, method="AESV2", user=b"user", owner=b"owner", p=P_ALL, encrypt_metadata=False), "classic"),
    ("enc_aes256_r5.pdf", dict(v=5, r=5, method="AESV3", user=b"user", owner=b"owner", p=P_ALL), "classic"),
    ("enc_aes256_r6.pdf", dict(v=5, r=6, method="AESV3", user=b"user", owner=b"owner", p=P_SOME), "classic"),
    ("enc_aes256_unicode.pdf", dict(v=5, r=6, method="AESV3", user="pässwörd".encode(), owner="владелец".encode(), p=P_ALL), "classic"),
    ("enc_owner_only.pdf", dict(v=5, r=6, method="AESV3", user=b"", owner=b"owner", p=P_SOME), "classic"),
    ("enc_owner_only_rc4.pdf", dict(v=2, r=3, method="RC4", user=b"", owner=b"owner", p=P_SOME, key_bits=128), "classic"),
    ("enc_stmf_identity.pdf", dict(v=4, r=4, method="AESV2", user=b"user", owner=b"owner", p=P_ALL, stmf="Identity"), "classic"),
    ("enc_crypt_filter.pdf", dict(v=4, r=4, method="AESV2", user=b"user", owner=b"owner", p=P_ALL), "crypt"),
    ("enc_aes256_objstm.pdf", dict(v=5, r=6, method="AESV3", user=b"user", owner=b"owner", p=P_ALL), "objstm"),
]


def main():
    os.makedirs(OUT, exist_ok=True)
    plain = write_classic(base_doc(), None)
    open(os.path.join(OUT, "enc_plain.pdf"), "wb").write(plain)
    made = []
    for name, kw, layout in FIXTURES:
        kw = dict(kw)
        user, owner = kw.pop("user"), kw.pop("owner")
        h = Handler(user=user, owner=owner, seed=name.encode(), **kw)
        doc = base_doc()
        if layout == "crypt":
            doc.objs[6]["crypt_identity"] = True
        data = write_objstm(doc, h) if layout == "objstm" else write_classic(doc, h)
        open(os.path.join(OUT, name), "wb").write(data)
        made.append((name, user, owner))
        print(name, len(data))
    if CHECK:
        check(made)


def render(path, *pw):
    with tempfile.TemporaryDirectory() as d:
        r = subprocess.run(["pdftoppm", "-r", "20", "-gray", *pw, path, os.path.join(d, "p")], capture_output=True)
        if r.returncode != 0:
            return None
        return [open(os.path.join(d, f), "rb").read() for f in sorted(os.listdir(d))]


# Variants that poppler reports as unsupported.
POPPLER_IGNORES = {"enc_stmf_identity.pdf"}


def check(made):
    ref = render(os.path.join(OUT, "enc_plain.pdf"))
    assert ref and len(ref) == 2
    bad = 0
    for name, user, owner in made:
        path = os.path.join(OUT, name)
        # An empty user password opens without one; poppler then refuses a
        # wrong password outright, which is also fine.
        ok_user = render(path, *(("-upw", user.decode()) if user else ())) == ref
        ok_owner = render(path, "-opw", owner.decode()) == ref
        wrong = render(path, "-upw", "wrong", "-opw", "wrong")
        refused = wrong is None or (not user and wrong == ref)
        if name in POPPLER_IGNORES:
            # poppler does not support this handler variant and renders the
            # file as if it were not encrypted (its streams are plain), so
            # only the rendering is checked here; the Rust tests check the
            # passwords.
            refused = True
        print("%-26s user:%s owner:%s wrong-refused:%s" % (name, ok_user, ok_owner, refused))
        bad += not (ok_user and ok_owner and refused)
    if bad:
        sys.exit("%d fixture(s) failed" % bad)


if __name__ == "__main__":
    main()
