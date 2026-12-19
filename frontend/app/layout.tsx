import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = { title: "DevFlow AI" };

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    // theme.js sets the `dark` class before React hydrates.
    <html lang="en" suppressHydrationWarning>
      <head>
        {/* eslint-disable-next-line @next/next/no-sync-scripts */}
        <script src="/theme.js" />
      </head>
      <body>{children}</body>
    </html>
  );
}
