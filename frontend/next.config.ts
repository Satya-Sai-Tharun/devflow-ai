import type { NextConfig } from "next";

const dev = process.env.NODE_ENV === "development";

const nextConfig: NextConfig = {
  // The API serves the exported files; `next dev` instead forwards /api/ to it.
  ...(dev
    ? {
        // Next's own slash redirect would also catch /api/, so only the pages get one, as in production.
        skipTrailingSlashRedirect: true,
        redirects: async () =>
          ["/sign-in", "/new", "/task", "/settings", "/connect"].map((path) => ({ source: path, destination: `${path}/`, permanent: false })),
        rewrites: async () => [{ source: "/api/:path*", destination: "http://127.0.0.1:8000/api/:path*" }],
      }
    : { output: "export" }),
  trailingSlash: true,
  // Next would otherwise write its own AGENTS.md here; the repository has one already.
  agentRules: false,
  experimental: { agentUpgrade: false },
  turbopack: {
    rules: { "*.css": { loaders: ["@tailwindcss/turbopack"], as: "*.css" } },
  },
};

export default nextConfig;
