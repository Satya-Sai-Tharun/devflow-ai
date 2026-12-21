"use client";

import { FileText, ListTodo, Plus, Settings } from "lucide-react";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { SignOut } from "./sign-out";

const ITEMS = [
  { href: "/", label: "Tasks", Icon: ListTodo },
  { href: "/new/", label: "New task", Icon: Plus },
  { href: "/files/", label: "Files", Icon: FileText },
  { href: "/settings/", label: "Settings", Icon: Settings },
];

const bare = (path: string) => path.replace(/\/+$/, "");

/** Bottom bar on phones, icon rail on tablets, sidebar on desktops. */
export function AppNav() {
  const path = bare(usePathname());
  const router = useRouter();
  const [collapsed, setCollapsed] = useState(false);
  const shown = useRef(path);

  useEffect(() => {
    if (path === "/sign-in") return;
    // Modifiers only, so nothing fires while typing (WCAG 2.1.4). None of these acts on a task.
    const shortcut = (event: KeyboardEvent) => {
      // In a field these keys type: Option+N is ñ on a Mac, and Ctrl+B moves the cursor.
      if ((event.target as Element).closest("input, textarea, [contenteditable]")) return;
      if (event.altKey && !event.ctrlKey && !event.metaKey && event.code === "KeyN") router.push("/new/");
      else if ((event.ctrlKey || event.metaKey) && !event.altKey && event.code === "KeyB") setCollapsed((was) => !was);
      else return;
      event.preventDefault();
    };
    window.addEventListener("keydown", shortcut);
    return () => window.removeEventListener("keydown", shortcut);
  }, [path, router]);

  // After a navigation, not on first load, focus moves to the page title.
  useEffect(() => {
    if (shown.current === path) return;
    shown.current = path;
    const main = document.querySelector("main");
    const target = main?.querySelector("h1") ?? main;
    target?.setAttribute("tabindex", "-1");
    target?.focus();
  }, [path]);

  if (path === "/sign-in") return null;
  const wide = (classes: string) => (collapsed ? "" : classes);

  return (
    <nav
      aria-label="Main"
      className={`fixed inset-x-0 bottom-0 z-10 border-t border-sidebar-border bg-sidebar pb-[env(safe-area-inset-bottom)] text-sidebar-foreground md:sticky md:top-0 md:flex md:h-dvh md:flex-col md:w-18 md:shrink-0 md:border-t-0 md:border-r md:pb-0 ${wide("lg:w-60")}`}
    >
      <p className={`hidden px-4 py-4 font-semibold ${wide("lg:block")}`}>DevFlow AI</p>
      <ul className="flex justify-around gap-2 p-2 md:flex-col md:justify-start">
        {ITEMS.map(({ href, label, Icon }) => {
          const active = path === bare(href);
          return (
            <li key={href} className="flex-1 md:flex-none">
              <Link
                href={href}
                aria-current={active ? "page" : undefined}
                className={`flex min-h-11 flex-col items-center justify-center gap-1 rounded-md border-l-3 px-1 text-center text-xs font-medium ${wide("lg:flex-row lg:justify-start lg:gap-3 lg:px-3 lg:text-sm")} ${
                  active ? "border-brand-strong bg-sidebar-accent" : "border-transparent hover:bg-sidebar-accent"
                }`}
              >
                <Icon aria-hidden="true" className="size-5" />
                {label}
              </Link>
            </li>
          );
        })}
      </ul>
      <div className={`mt-auto hidden p-2 ${wide("lg:block")}`}>
        <SignOut variant="ghost" className="w-full justify-start" />
      </div>
    </nav>
  );
}
