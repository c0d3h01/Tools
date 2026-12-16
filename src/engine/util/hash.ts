import { core } from "../core";

/*
 * Checksums for the Hash tool. SHA digests use the browser's Web Crypto,
 * which is fastest for large files; MD5 and CRC32 are not in Web Crypto, so
 * Tools' Rust core computes them. The core must be loaded first, as it is
 * before every tool runs.
 */

export type HashAlgo = "md5" | "sha1" | "sha256" | "sha384" | "sha512" | "crc32";

export const HASH_LABEL: Record<HashAlgo, string> = {
  md5: "MD5",
  sha1: "SHA-1",
  sha256: "SHA-256",
  sha384: "SHA-384",
  sha512: "SHA-512",
  crc32: "CRC32",
};

/** Hex length of each digest, used to tell which algorithm an expected value is for. */
export const HASH_HEX_LENGTH: Record<HashAlgo, number> = { md5: 32, sha1: 40, sha256: 64, sha384: 96, sha512: 128, crc32: 8 };

const toHex = (b: Uint8Array) => Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");

const SUBTLE: Partial<Record<HashAlgo, string>> = { sha1: "SHA-1", sha256: "SHA-256", sha384: "SHA-384", sha512: "SHA-512" };

export async function digestHex(algo: HashAlgo, bytes: Uint8Array): Promise<string> {
  if (algo === "md5" || algo === "crc32") return core<string>("hash.digest", { algo, bytes });
  const buf = await crypto.subtle.digest(SUBTLE[algo]!, bytes as BufferSource);
  return toHex(new Uint8Array(buf));
}

/**
 * Reads a pasted checksum: the longest hex run of a digest length, so lines
 * like "e3b0c4…  file.iso" or "SHA256 (file.iso) = e3b0c4…" both work.
 */
export function parseExpected(input: string): string | null {
  const lengths = new Set(Object.values(HASH_HEX_LENGTH));
  let best: string | null = null;
  for (const m of input.matchAll(/[0-9a-f]+/gi)) if (lengths.has(m[0].length) && m[0].length > (best?.length ?? 0)) best = m[0];
  return best?.toLowerCase() ?? null;
}
