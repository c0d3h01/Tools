// JavaScript side of the Tools core. It loads the WebAssembly module and
// turns each call into the small binary format that crates/wasm/src/value.rs
// reads. No dependencies; runs in browsers, Web Workers and Node.

const utf8 = new TextEncoder();
const fromUtf8 = new TextDecoder();

/** An error from the core. `kind` is stable; `details` holds its fields. */
export class CoreError extends Error {
  constructor(answer) {
    super(answer.message ?? "Tools core error");
    this.name = "CoreError";
    this.kind = answer.kind ?? "unknown";
    this.details = answer;
  }
}

/* ------------------------------------------------------------ codec */

/**
 * Bytes `s` takes as UTF-8: exact for long text, an upper bound for short. A
 * surrogate pair takes 4, and a lone half is written as U+FFFD, which takes 3.
 */
function textSize(s) {
  if (s.length < 1024) return s.length * 3;
  let n = s.length;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c < 0x80) continue;
    if (c < 0x800) n += 1;
    else if (c < 0xd800 || c > 0xdfff) n += 2;
    else if (c < 0xdc00 && (s.charCodeAt(i + 1) & 0xfc00) === 0xdc00) {
      n += 2;
      i++;
    } else n += 2;
  }
  return n;
}

function measure(v) {
  if (v === null || v === undefined || typeof v === "boolean") return 1;
  if (typeof v === "number") return 9;
  if (typeof v === "string") return 5 + textSize(v);
  if (v instanceof Uint8Array) return 5 + v.length;
  if (Array.isArray(v)) return v.reduce((n, x) => n + measure(x), 5);
  if (typeof v === "object") {
    let n = 5;
    for (const [k, x] of Object.entries(v)) if (x !== undefined) n += 4 + k.length * 3 + measure(x);
    return n;
  }
  throw new TypeError(`Can't send a ${typeof v} to the Tools core`);
}

function writeValue(v, view, bytes, at) {
  const str = (s, tag) => {
    if (tag !== undefined) bytes[at++] = tag;
    const { written } = utf8.encodeInto(s, bytes.subarray(at + 4));
    view.setUint32(at, written, true);
    return at + 4 + written;
  };
  if (v === null || v === undefined) bytes[at++] = 0;
  else if (v === false) bytes[at++] = 1;
  else if (v === true) bytes[at++] = 2;
  else if (typeof v === "number") {
    bytes[at++] = 3;
    view.setFloat64(at, v, true);
    at += 8;
  } else if (typeof v === "string") at = str(v, 4);
  else if (v instanceof Uint8Array) {
    bytes[at++] = 5;
    view.setUint32(at, v.length, true);
    bytes.set(v, at + 4);
    at += 4 + v.length;
  } else if (Array.isArray(v)) {
    bytes[at++] = 6;
    view.setUint32(at, v.length, true);
    at += 4;
    for (const x of v) at = writeValue(x, view, bytes, at);
  } else {
    const entries = Object.entries(v).filter(([, x]) => x !== undefined);
    bytes[at++] = 7;
    view.setUint32(at, entries.length, true);
    at += 4;
    for (const [k, x] of entries) {
      at = str(k);
      at = writeValue(x, view, bytes, at);
    }
  }
  return at;
}

/** Encodes a value; exported for tests. */
export function encodeValue(v) {
  const bytes = new Uint8Array(measure(v));
  const end = writeValue(v, new DataView(bytes.buffer), bytes, 0);
  return bytes.subarray(0, end);
}

/**
 * Decodes a value; byte strings come back as copies, safe to keep. `bytes`
 * may be a view of module memory, where an answer can point at large byte
 * strings by address.
 */
export function decodeValue(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 0;
  const len = () => {
    const n = view.getUint32(at, true);
    at += 4;
    return n;
  };
  const read = () => {
    const tag = bytes[at++];
    switch (tag) {
      case 0:
        return null;
      case 1:
        return false;
      case 2:
        return true;
      case 3: {
        const n = view.getFloat64(at, true);
        at += 8;
        return n;
      }
      case 4: {
        const n = len();
        const s = fromUtf8.decode(bytes.subarray(at, at + n));
        at += n;
        return s;
      }
      case 5: {
        const n = len();
        const b = bytes.slice(at, at + n);
        at += n;
        return b;
      }
      case 6: {
        const n = len();
        const list = new Array(n);
        for (let i = 0; i < n; i++) list[i] = read();
        return list;
      }
      case 7: {
        const n = len();
        const map = {};
        for (let i = 0; i < n; i++) {
          const k = len();
          const key = fromUtf8.decode(bytes.subarray(at, at + k));
          at += k;
          map[key] = read();
        }
        return map;
      }
      case 8: {
        const ptr = len();
        return new Uint8Array(bytes.buffer, ptr, len()).slice();
      }
      default:
        throw new Error(`Unreadable answer from the Tools core (tag ${tag})`);
    }
  };
  const v = read();
  if (at !== bytes.length) throw new Error("Unreadable answer from the Tools core (trailing bytes)");
  return v;
}

/* ------------------------------------------------------------ module */

/**
 * One loaded module. The site keeps three: the main core, which every tool
 * loads, the PDF module (tools-core-pdf.wasm), loaded only by tools that
 * draw PDF pages, and the OCR module (tools-core-ocr.wasm), loaded only by
 * the tools that recognise text.
 */
export function createCore() {
  let exports_ = null;
  let loading = null;

  /**
   * Loads the module once. `source` is a URL, a Response, bytes, or a
   * compiled WebAssembly.Module. Safe to call again; later calls reuse the
   * first load.
   */
  function init(source) {
    if (exports_) return Promise.resolve();
    loading ??= (async () => {
      let instance;
      if (source instanceof WebAssembly.Module) instance = await WebAssembly.instantiate(source, {});
      else if (source instanceof Uint8Array || source instanceof ArrayBuffer) ({ instance } = await WebAssembly.instantiate(source, {}));
      else {
        const response = source instanceof Response ? source : await fetch(source);
        if (!response.ok) throw new Error(`Couldn't load the Tools core (${response.status})`);
        // Streaming compiles while the file downloads and lets the browser
        // cache the compiled code. It needs the right Content-Type.
        const type = response.headers.get("content-type")?.split(";")[0].trim().toLowerCase();
        ({ instance } =
          type === "application/wasm" && WebAssembly.instantiateStreaming
            ? await WebAssembly.instantiateStreaming(response, {})
            : await WebAssembly.instantiate(await response.arrayBuffer(), {}));
      }
      exports_ = instance.exports;
    })().catch((e) => {
      loading = null;
      throw e;
    });
    return loading;
  }

  const ready = () => exports_ !== null;

  /** Runs one operation synchronously. `init` must have finished first. */
  function call(op, args = {}) {
    const x = exports_;
    if (!x) throw new Error("The Tools core isn't loaded yet. Await init() first.");
    // The request is written straight into module memory, and the core reads
    // it in place, so a large file is copied once on the way in. Addresses
    // are unsigned; `>>> 0` keeps those above 2 GiB positive.
    const request = [op, args];
    const size = measure(request);
    const ptr = x.tc_alloc(size) >>> 0;
    let status;
    try {
      const memory = x.memory.buffer;
      const end = writeValue(request, new DataView(memory), new Uint8Array(memory), ptr);
      status = x.tc_call(ptr, end - ptr);
    } finally {
      x.tc_free(ptr, size);
    }
    // Look at memory again after the call: it may have grown and moved.
    const answer = decodeValue(new Uint8Array(x.memory.buffer, x.tc_result_ptr() >>> 0, x.tc_result_len()));
    x.tc_result_clear();
    if (status !== 0) throw new CoreError(answer);
    return answer;
  }

  return { init, ready, call };
}

/** The main core, for callers that need only one module. */
const main = createCore();
export const init = main.init;
export const ready = main.ready;
export const call = main.call;
