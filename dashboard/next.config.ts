import type { NextConfig } from "next";

// Production is a static export that the EasyDB binary serves itself. During development,
// `next dev` passes API calls to a running EasyDB dashboard port.
const target = process.env.EASYDB_DASHBOARD ?? "http://localhost:8080";
const config: NextConfig =
  process.env.NODE_ENV === "development"
    ? { rewrites: async () => ["/v1/:path*", "/session"].map((source) => ({ source, destination: target + source })) }
    : { output: "export" };
export default config;
