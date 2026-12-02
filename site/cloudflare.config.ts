import { defineConfig, bindings } from "cf/config";

export default defineConfig({
  worker: {
    name: "windows-apps",
    compatibilityDate: "2026-12-01",
    entrypoint: "./src/index.ts",
    observability: {
      enabled: true,
    },
    assets: {
      htmlHandling: "auto-trailing-slash",
      notFoundHandling: "404-page",
      runWorkerFirst: true,
    },
    domains: [
      "windows-apps.co.uk",
      "www.windows-apps.co.uk",
    ],
    env: {
      ASSETS: bindings.assets(),
    },
  },
});
