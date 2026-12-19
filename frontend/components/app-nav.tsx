"use client";

import { ListTodo, Plus, Settings } from "lucide-react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { SignOut } from "./sign-out";
import { button } from "./ui";

const ITEMS = [
  { href: "/", label: "Tasks", Icon: ListTodo },
  { href: "/new/", label: "New task", Icon: Plus },
  { href: "/settings/", label: "Settings", Icon: Settings },
];

const bare = (path: string) => path.replace(/\/+$/, "");

/** Bottom bar on phones, icon rail on tablets, sidebar on desktops. */
export function AppNav() {
  const path = bare(usePathname());
  if (path === "/sign-in") return null;

  return (
    <nav
      aria-label="Main"
      className="fixed inset-x-0 bottom-0 z-10 border-t border-sidebar-border bg-sidebar pb-[env(safe-area-inset-bottom)] text-sidebar-foreground md:sticky md:top-0 md:flex md:h-dvh md:flex-col md:w-18 md:shrink-0 md:border-t-0 md:border-r md:pb-0 lg:w-60"
    >
      <p className="hidden px-4 py-4 font-semibold lg:block">DevFlow AI</p>
      <ul className="flex justify-around gap-2 p-2 md:flex-col md:justify-start">
        {ITEMS.map(({ href, label, Icon }) => {
          const active = path === bare(href);
          return (
            <li key={href} className="flex-1 md:flex-none">
              <Link
                href={href}
                aria-current={active ? "page" : undefined}
                className={`flex min-h-11 flex-col items-center justify-center gap-1 rounded-md border-l-3 px-1 text-center text-xs font-medium lg:flex-row lg:justify-start lg:gap-3 lg:px-3 lg:text-sm ${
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
      <div className="mt-auto hidden p-2 lg:block">
        <SignOut className={`${button.ghost} w-full justify-start`} />
      </div>
    </nav>
  );
}
