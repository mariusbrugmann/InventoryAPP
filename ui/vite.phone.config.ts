import { defineConfig } from "vite";

// The page a phone opens. Fixed file names and relative URLs: the desktop app serves these
// files under /p/{token}/.
export default defineConfig({
  root: "phone",
  base: "./",
  publicDir: false,
  build: {
    outDir: "../dist-phone",
    emptyOutDir: true,
    target: ["safari15", "chrome87"],
    assetsInlineLimit: 0,
    modulePreload: false,
    rolldownOptions: {
      output: {
        codeSplitting: false,
        entryFileNames: "scan.js",
        assetFileNames: (a) => (a.names[0]?.endsWith(".css") ? "scan.css" : "[name][extname]"),
      },
    },
  },
});
