// Icon texture rasterization lives with the shared atlas implementation in
// textTexture.ts; this module re-exports the pure cache/bucket helpers so the
// WebGL icon pipeline has a stable, testable entry point.
export {
  IconTextureCache,
  MAX_ICON_CACHE_BYTES,
  pickIconBucket,
  resolveSvgMarkup,
  type IconCachedCanvas,
} from "./textTexture";
