/* Stands in for src/engine/vendored.ts: the data files sit next to the engine's code, wherever that is hosted. */
export function vendorUrl(path: string): string {
  return new URL(`./data/${path}`, import.meta.url).href;
}
