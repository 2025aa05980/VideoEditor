import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Everything is bundled locally; no CDN, no remote fonts.
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    host: "127.0.0.1",
    // The UI imports the user guide, screenshots, licences and brand file
    // from the repository root; allow exactly those, nothing else outside app/.
    fs: { allow: [".", "../docs", "../THIRD_PARTY_LICENSES.md", "../brand.json"] },
  },
  build: { target: ["safari15", "chrome105"], sourcemap: false, assetsInlineLimit: 0 },
  test: {
    environment: "jsdom",
    globals: false,
    include: ["src/**/*.test.ts", "src/**/*.test.tsx"],
    setupFiles: ["src/test/setup.ts"],
  },
} as any);
