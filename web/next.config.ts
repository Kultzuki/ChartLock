import { PHASE_DEVELOPMENT_SERVER } from "next/constants";
import type { NextConfig } from "next";

// Keep production builds from replacing chunks in a running dev server.
const nextConfig = (phase: string): NextConfig => ({
  distDir: process.env.CHARTLOCK_WEB_BUILD === "connected" ? ".next-connected" : phase === PHASE_DEVELOPMENT_SERVER ? ".next" : ".next-production",
  devIndicators: false,
  reactStrictMode: true,
});

export default nextConfig;
