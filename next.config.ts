import type { NextConfig } from "next";

const isProd = process.env.NODE_ENV === "production";
// The Hub dev console is only a page when explicitly enabled; otherwise
// Next never treats app/dev/hub/page.hub.tsx as a route.
const hubDev = process.env.NEXT_PUBLIC_HUB_DEV === "1";
const internalHost = process.env.TAURI_DEV_HOST || "localhost";

const nextConfig: NextConfig = {
  // Tauri has no Node.js server, so the frontend must be a static export.
  output: "export",
  images: {
    unoptimized: true,
  },
  // Make asset URLs resolve when the Tauri window loads the dev server.
  assetPrefix: isProd ? undefined : `http://${internalHost}:3000`,
  ...(hubDev ? { pageExtensions: ["tsx", "ts", "jsx", "js", "hub.tsx"] } : {}),
  turbopack: {
    rules: {
      // Only app/globals.css uses Tailwind (@import "tailwindcss"); scoping
      // the loader keeps plain stylesheets in app/styles/ out of
      // @tailwindcss/turbopack so they cannot be corrupted on hot reload.
      "globals.css": {
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
