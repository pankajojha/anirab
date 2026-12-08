import { cloudflare } from "@cloudflare/vite-plugin";
import { defineConfig } from "vite";

// The static site is prerendered by `make build-site` into crates/site/dist;
// scripts/prepare-assets.mjs copies it into public/ with a `_headers` file.
// Vite copies public/ unchanged as the client build, which becomes the
// Worker's Static Assets.
export default defineConfig({
  publicDir: "public",
  plugins: [cloudflare()],
});
