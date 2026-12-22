/// <reference types="astro/client" />

/** Full git SHA of the build, set in astro.config.mjs (empty if unknown). */
declare const __BUILD_COMMIT__: string;

/** Hashed names of the folders in public/vendor, set in astro.config.mjs. */
declare const __VENDOR_FOLDERS__: Record<string, string>;

interface ImportMetaEnv {
  readonly PUBLIC_SITE_URL?: string;
}

interface ImportMeta {
  readonly env: ImportMetaEnv;
}
