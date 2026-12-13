import type { NextConfig } from "next";

const config: NextConfig = {
  reactStrictMode: true,
  // The 3D view is a Rust engine with its own lifecycle; the dev overlay badge only gets in its way.
  devIndicators: false,
};

export default config;
