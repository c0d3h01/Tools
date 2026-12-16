#!/usr/bin/env python3
"""Writes huge_zeros.txt: digests of 5 GiB + 3 zero bytes (slow, ~1 min)."""
import hashlib
import zlib

names = ["md5", "sha1", "sha224", "sha256", "sha384", "sha512", "sha512_256"]
hs = {n: hashlib.new(n) for n in names}
crc = 0
chunk = bytes(1 << 20)
for _ in range(5 << 10):
    for h in hs.values():
        h.update(chunk)
    crc = zlib.crc32(chunk, crc)
for h in hs.values():
    h.update(bytes(3))
crc = zlib.crc32(bytes(3), crc)
with open("huge_zeros.txt", "w") as f:
    f.write("# digests of 5 * 2^30 + 3 zero bytes, from python3 hashlib/zlib\n")
    for n in names:
        f.write(f"{n} {hs[n].hexdigest()}\n")
    f.write(f"crc32 {crc:08x}\n")
