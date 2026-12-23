import { defineConfig } from "vite";

// The window loads the built files itself, so every address must be relative to the page.
export default defineConfig({
  base: "./",
  build: { target: "es2023", chunkSizeWarningLimit: 2000 },
});
