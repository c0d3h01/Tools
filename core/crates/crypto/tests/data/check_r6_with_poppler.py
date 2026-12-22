#!/usr/bin/env python3
"""Checks gen_vectors.r6_hash against poppler, which is independent of it.

Writes an AES-256 (revision 6) encrypted one-page PDF using the Python hash,
then asks pdftoppm to render it with the user password, the owner password
and a wrong password. Only the first two may succeed, and the page must be
the black square drawn in the encrypted content stream. Not used by
`cargo test`.

    python3 -I check_r6_with_poppler.py   # run from this folder
"""
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from gen_vectors import r6_hash, aes  # noqa: E402
from cryptography.hazmat.primitives.ciphers import modes  # noqa: E402
from cryptography.hazmat.primitives import padding  # noqa: E402


def cbc_nopad(key, iv, data):
    e = aes(key, modes.CBC(iv)).encryptor()
    return e.update(data) + e.finalize()


def build(upw, opw):
    fk = os.urandom(32)
    uvs, uks, ovs, oks = (os.urandom(8) for _ in range(4))
    u = r6_hash(upw, uvs, b"") + uvs + uks
    ue = cbc_nopad(r6_hash(upw, uks, b""), b"\0" * 16, fk)
    o = r6_hash(opw, ovs, u) + ovs + oks
    oe = cbc_nopad(r6_hash(opw, oks, u), b"\0" * 16, fk)
    p = -4
    perms_plain = (p & 0xFFFFFFFF).to_bytes(4, "little") + b"\xff" * 4 + b"Tadb" + os.urandom(4)
    e = aes(fk, modes.ECB()).encryptor()
    perms = e.update(perms_plain) + e.finalize()

    content = b"0 0 0 rg 10 10 80 80 re f"
    iv = os.urandom(16)
    pad = padding.PKCS7(128).padder()
    stream = iv + cbc_nopad(fk, iv, pad.update(content) + pad.finalize())

    objs = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R >>",
        b"<< /Length %d >>\nstream\n" % len(stream) + stream + b"\nendstream",
        (
            "<< /Filter /Standard /V 5 /R 6 /Length 256 /P %d "
            "/CF << /StdCF << /AuthEvent /DocOpen /CFM /AESV3 /Length 32 >> >> "
            "/StmF /StdCF /StrF /StdCF /O <%s> /U <%s> /OE <%s> /UE <%s> /Perms <%s> >>"
            % (p, o.hex(), u.hex(), oe.hex(), ue.hex(), perms.hex())
        ).encode(),
    ]
    out = bytearray(b"%PDF-2.0\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for i, body in enumerate(objs, 1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % i + body + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1)
    for off in offsets:
        out += b"%010d 00000 n \n" % off
    fid = os.urandom(16).hex().encode()
    out += (
        b"trailer\n<< /Size %d /Root 1 0 R /Encrypt 5 0 R /ID [<%s> <%s>] >>\nstartxref\n%d\n%%%%EOF\n"
        % (len(objs) + 1, fid, fid, xref)
    )
    return bytes(out)


def render(path, args):
    with tempfile.TemporaryDirectory() as d:
        r = subprocess.run(
            ["pdftoppm", "-gray", "-r", "72", *args, path, os.path.join(d, "p")],
            capture_output=True,
        )
        files = os.listdir(d)
        if r.returncode != 0 or not files:
            return None
        data = open(os.path.join(d, files[0]), "rb").read()
        # PGM: header "P5\n100 100\n255\n" then pixels; the centre must be black.
        body = data[data.index(b"255\n") + 4 :]
        return body[50 * 100 + 50], body[2 * 100 + 2]


def main():
    upw, opw = "pässwörd".encode(), b"owner-secret"
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, "r6.pdf")
        open(path, "wb").write(build(upw, opw))
        good_user = render(path, ["-upw", upw.decode()])
        good_owner = render(path, ["-opw", opw.decode()])
        bad = render(path, ["-upw", "wrong"])
    print("user:", good_user, "owner:", good_owner, "wrong:", bad)
    assert good_user == (0, 255), good_user
    assert good_owner == (0, 255), good_owner
    assert bad is None
    print("poppler agrees with the Python Algorithm 2.B")


if __name__ == "__main__":
    main()
