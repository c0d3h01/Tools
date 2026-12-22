/*
 * Addresses of the engine files that `npm run vendor` copies from npm
 * packages: pdf.js, qpdf, fonts and OCR language data. Each folder's name
 * ends in a hash of its contents, so browsers can keep the files for good and
 * still get new ones as soon as a deploy changes them.
 */

/** Folder name to folder name with its hash, such as qpdf → qpdf.1a2b3c4d5e. */
const FOLDERS: Record<string, string> = typeof __VENDOR_FOLDERS__ === "undefined" ? {} : __VENDOR_FOLDERS__;

/** The address of a file such as `ocr/eng.traineddata.gz`, or of a folder ending in `/`. */
export function vendorUrl(path: string): string {
  const slash = path.indexOf("/");
  const folder = path.slice(0, slash);
  return `/vendor/${FOLDERS[folder] ?? folder}${path.slice(slash)}`;
}
