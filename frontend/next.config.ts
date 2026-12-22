import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // The window loads these files; there is no server.
  output: "export",
  trailingSlash: true,
  // Next would otherwise write its own AGENTS.md here; the repository has one already.
  agentRules: false,
  experimental: { agentUpgrade: false },
  turbopack: {
    rules: { "*.css": { loaders: ["@tailwindcss/turbopack"], as: "*.css" } },
  },
};

export default nextConfig;
