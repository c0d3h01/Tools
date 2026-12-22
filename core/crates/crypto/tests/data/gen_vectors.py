#!/usr/bin/env python3
"""Regenerates the cross-check fixtures in this folder.

Not needed by `cargo test`; kept so the fixtures can be remade. Needs python3
with hashlib and the `cryptography` package. Inputs come from a splitmix64
generator that tests/common/mod.rs reimplements, so only outputs (and short
inputs) are stored.

    python3 -I gen_vectors.py   # run from this folder
"""
import hashlib
import zlib
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.decrepit.ciphers.algorithms import ARC4

MASK = (1 << 64) - 1


class SplitMix:
    def __init__(self, seed):
        self.s = seed & MASK

    def next(self):
        self.s = (self.s + 0x9E3779B97F4A7C15) & MASK
        z = self.s
        z = ((z ^ (z >> 30)) * 0xBF58476D1CE4E5B9) & MASK
        z = ((z ^ (z >> 27)) * 0x94D049BB133111EB) & MASK
        return z ^ (z >> 31)

    def bytes(self, n):
        out = bytearray()
        while len(out) < n:
            out += self.next().to_bytes(8, "little")
        return bytes(out[:n])

    def below(self, n):
        return self.next() % n


def data_for(seed, n):
    return SplitMix(seed).bytes(n)


def hashes(d):
    return [
        hashlib.md5(d).hexdigest(),
        hashlib.sha1(d).hexdigest(),
        hashlib.sha224(d).hexdigest(),
        hashlib.sha256(d).hexdigest(),
        hashlib.sha384(d).hexdigest(),
        hashlib.sha512(d).hexdigest(),
        hashlib.new("sha512_256", d).hexdigest(),
        "%08x" % zlib.crc32(d),
    ]


def hash_vectors():
    lengths = list(range(0, 131))
    for k in [2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 31, 32, 33, 64, 78, 100, 128, 156]:
        for d in (-1, 0, 1):
            lengths.append(64 * k + d)
    r = SplitMix(2026)
    lengths += [r.below(10001) for _ in range(40)]
    lengths.append(10000)
    lines = ["# len seed md5 sha1 sha224 sha256 sha384 sha512 sha512_256 crc32"]
    for i, n in enumerate(lengths):
        seed = 1000 + i
        lines.append(" ".join([str(n), str(seed)] + hashes(data_for(seed, n))))
    with open("hash_vectors.txt", "w") as f:
        f.write("\n".join(lines) + "\n")


def aes(key, mode):
    return Cipher(algorithms.AES(key), mode)


def rc4_py(key, data):
    """Plain RC4, for key sizes the cryptography package refuses."""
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


def cipher_vectors():
    r = SplitMix(7)
    lines = ["# kind key iv plaintext ciphertext (hex; '-' for none)"]
    for i in range(36):
        key = r.bytes([16, 24, 32][i % 3])
        pt = r.bytes(16 * r.below(9))
        e = aes(key, modes.ECB()).encryptor()
        lines.append(f"aes-ecb {key.hex()} - {pt.hex() or '-'} {(e.update(pt) + e.finalize()).hex() or '-'}")
    for i in range(36):
        key = r.bytes([16, 24, 32][i % 3])
        iv = r.bytes(16)
        pt = r.bytes(16 * r.below(9))
        e = aes(key, modes.CBC(iv)).encryptor()
        lines.append(f"aes-cbc {key.hex()} {iv.hex()} {pt.hex() or '-'} {(e.update(pt) + e.finalize()).hex() or '-'}")
    from cryptography.hazmat.primitives import padding
    for i in range(48):
        key = r.bytes([16, 24, 32][i % 3])
        iv = r.bytes(16)
        pt = r.bytes(i if i < 40 else r.below(200))
        p = padding.PKCS7(128).padder()
        padded = p.update(pt) + p.finalize()
        e = aes(key, modes.CBC(iv)).encryptor()
        lines.append(f"aes-cbc-pkcs7 {key.hex()} {iv.hex()} {pt.hex() or '-'} {(e.update(padded) + e.finalize()).hex()}")
    for i in range(40):
        klen = [1, 5, 16, 256, 7, 8, 10, 20, 24, 32][i] if i < 10 else 1 + r.below(256)
        key = r.bytes(klen)
        pt = r.bytes(r.below(300))
        ct = rc4_py(key, pt)
        if len(key) * 8 in ARC4.key_sizes:
            e = Cipher(ARC4(key), mode=None).encryptor()
            assert e.update(pt) + e.finalize() == ct
        lines.append(f"rc4 {key.hex()} - {pt.hex() or '-'} {ct.hex() or '-'}")
    with open("cipher_vectors.txt", "w") as f:
        f.write("\n".join(lines) + "\n")


def r6_hash(password, salt, udata):
    """ISO 32000-2 Algorithm 2.B, transcribed independently of the Rust code."""
    password = password[:127]
    k = hashlib.sha256(password + salt + udata).digest()
    i = 0
    while True:
        k1 = (password + k + udata) * 64
        e = aes(k[:16], modes.CBC(k[16:32])).encryptor()
        e = e.update(k1) + e.finalize()
        m = int.from_bytes(e[:16], "big") % 3
        k = [hashlib.sha256, hashlib.sha384, hashlib.sha512][m](e).digest()
        i += 1
        if i >= 64 and e[-1] <= i - 32:
            return k[:32]


def r6_vectors():
    r = SplitMix(99)
    lines = ["# password salt udata hash (hex; '-' for empty)"]
    pws = [b"", b"user", b"owner", "pässwörd".encode(), b"x" * 127, b"y" * 200]
    for i in range(24):
        pw = pws[i] if i < len(pws) else r.bytes(r.below(140))
        salt = r.bytes(8)
        udata = r.bytes(48) if i % 2 else b""
        lines.append(f"{pw.hex() or '-'} {salt.hex()} {udata.hex() or '-'} {r6_hash(pw, salt, udata).hex()}")
    with open("r6_vectors.txt", "w") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    hash_vectors()
    cipher_vectors()
    r6_vectors()
