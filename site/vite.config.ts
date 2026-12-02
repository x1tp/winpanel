import { defineConfig } from "vite";
import { cloudflare } from "@cloudflare/vite-plugin";

export default defineConfig({
  plugins: [cloudflare()],
  build: {
    // Keep Vite's hashed bundles out of public/assets so they can be cached immutably.
    assetsDir: "_app",
  },
});
