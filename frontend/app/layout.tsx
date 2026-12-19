import type { Metadata } from "next";
import { AppNav } from "../components/app-nav";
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
      <body className="md:flex">
        <AppNav />
        <main className="min-w-0 flex-1 p-4 pb-24 max-md:has-data-action-bar:pb-48 md:p-6">{children}</main>
      </body>
    </html>
  );
}
