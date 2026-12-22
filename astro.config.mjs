import { execSync } from "node:child_process";
import { readFileSync } from "node:fs";
import svelte from "@astrojs/svelte";
import { defineConfig } from "astro/config";

// The commit this build was made from: Workers Builds provides it, and local
// builds ask git. Shown in the footer next to the package.json version.
function buildCommit() {
  if (process.env.WORKERS_CI_COMMIT_SHA) return process.env.WORKERS_CI_COMMIT_SHA;
  try {
    return execSync("git rev-parse HEAD", { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
  } catch {
    return "";
  }
}

// Written by `npm run vendor`, which has to run before a build.
function vendorFolders() {
  try {
    return JSON.parse(readFileSync(new URL("public/vendor/folders.json", import.meta.url), "utf8"));
  } catch {
    throw new Error("Engine assets are missing. Run `npm run vendor` first.");
  }
}

// Tools is a fully static site. Every page is prerendered and served as a
// Cloudflare Workers static asset; the only server code is worker/index.ts,
// which handles /api/* (see wrangler.jsonc).
export default defineConfig({
  site: process.env.PUBLIC_SITE_URL || "https://tools.harshalsawant.com",
  output: "static",
  trailingSlash: "ignore",
  build: {
    format: "directory",
    assets: "_assets",
  },
  integrations: [svelte()],
  markdown: { syntaxHighlight: false },
  // Astro hashes every inline script and style it renders (island
  // bootstraps, the theme script) into a per-page CSP <meta>. Headers that a
  // meta tag cannot carry (frame-ancestors) live in public/_headers.
  security: {
    csp: {
      algorithm: "SHA-256",
      directives: [
        "default-src 'self'",
        "base-uri 'self'",
        "object-src 'none'",
        "form-action 'self'",
        "manifest-src 'self'",
        "font-src 'self' data:",
        "img-src 'self' data: blob:",
        // pdf.js, qpdf and OCR run in workers from this origin, and OCR
        // language data is served by this site too.
        "worker-src 'self' blob:",
        "connect-src 'self'",
        "frame-src 'none'",
      ],
      scriptDirective: {
        resources: ["'self'", "'wasm-unsafe-eval'"],
      },
      styleDirective: {
        // Inline style attributes carry layout values (stack gaps, page sizes).
        resources: ["'self'", { resource: "'unsafe-inline'", kind: "attribute" }],
      },
    },
  },
  vite: {
    // Cargo writes thousands of files here; the dev server has no use for them.
    server: { watch: { ignored: ["**/core/target/**"] } },
    define: {
      __BUILD_COMMIT__: JSON.stringify(buildCommit()),
      __VENDOR_FOLDERS__: JSON.stringify(vendorFolders()),
    },
    worker: {
      format: "es",
      // Name files as the page build does, so a WebAssembly module used by
      // both a worker and the page is one file, downloaded once.
      rollupOptions: { output: { assetFileNames: "_assets/[name].[hash][extname]" } },
    },
    optimizeDeps: {
      exclude: ["@neslinesli93/qpdf-wasm"],
    },
    build: {
      target: "es2022",
      chunkSizeWarningLimit: 1500,
    },
  },
});
