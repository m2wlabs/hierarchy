import type { NextConfig } from "next";

const isProd = process.env.NODE_ENV === "production";
const internalHost = process.env.TAURI_DEV_HOST || "localhost";

const nextConfig: NextConfig = {
  // Tauri has no Node.js server, so the frontend must be a static export.
  output: "export",
  images: {
    unoptimized: true,
  },
  // Make asset URLs resolve when the Tauri window loads the dev server.
  assetPrefix: isProd ? undefined : `http://${internalHost}:3000`,
  turbopack: {
    rules: {
      "*.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
