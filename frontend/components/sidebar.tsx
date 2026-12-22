"use client";

// The projects, and how many of their tasks wait for the user.
import { Menu, Plus, Settings } from "lucide-react";
import Link from "next/link";
import { usePathname, useSearchParams } from "next/navigation";
import { Suspense, useEffect, useRef, useState } from "react";
import { call } from "../lib/engine";
import type { ProjectView } from "../lib/engine-types";
import { clean } from "../lib/text";

const EVERY_MS = 2000;
const item = "flex min-h-11 items-center gap-2 rounded-md border-l-3 px-3 text-sm font-medium";
const look = (active: boolean) => (active ? `${item} border-brand-strong bg-sidebar-accent` : `${item} border-transparent hover:bg-sidebar-accent`);
const bare = (path: string) => path.replace(/\/+$/, "") || "/";

type Waiting = Pick<ProjectView, "id" | "name" | "waiting">;

/** What to tell the user when a task starts to wait. No command text: a notification can be read by anyone nearby. */
export const newlyWaiting = (before: Waiting[] | undefined, now: Waiting[]) =>
  before
    ? now
        .filter((project) => project.waiting > (before.find((p) => p.id === project.id)?.waiting ?? 0))
        .map((project) => `${clean(project.name)} needs you`)
    : [];

/** Only when the window is not in front, where the user would not see it. */
async function notify(titles: string[]) {
  if (!titles.length || document.hasFocus() || typeof Notification === "undefined") return;
  if (Notification.permission === "default") await Notification.requestPermission();
  if (Notification.permission === "granted") titles.forEach((title) => new Notification(title));
}

export function SidebarView({
  projects,
  path,
  chosen,
}: {
  projects: Pick<ProjectView, "id" | "name" | "waiting">[];
  path: string;
  chosen: string | null;
}) {
  return (
    <>
      <p className="px-3 pt-2 text-sm font-semibold text-muted-foreground">Projects</p>
      <ul className="p-2">
        {projects.map((project) => (
          <li key={project.id}>
            <Link
              href={`/?project=${encodeURIComponent(project.id)}`}
              aria-current={chosen === project.id ? "page" : undefined}
              className={look(chosen === project.id)}
            >
              <span className="min-w-0 flex-1 truncate">{project.name}</span>
              {project.waiting > 0 && (
                <span className="rounded-full bg-brand px-2 text-xs text-brand-foreground">
                  <span aria-hidden="true">{project.waiting}</span>
                  <span className="sr-only">
                    {project.waiting === 1 ? "1 task needs you" : `${project.waiting} tasks need you`}
                  </span>
                </span>
              )}
            </Link>
          </li>
        ))}
      </ul>
      <ul className="mt-auto p-2">
        <li>
          <Link href="/welcome/" className={look(path === "/welcome")}>
            <Plus aria-hidden="true" className="size-5" />
            Open project
          </Link>
        </li>
        <li>
          <Link href="/settings/" aria-current={path === "/settings" ? "page" : undefined} className={look(path === "/settings")}>
            <Settings aria-hidden="true" className="size-5" />
            Settings
          </Link>
        </li>
      </ul>
    </>
  );
}

function Live() {
  const path = bare(usePathname());
  const chosen = useSearchParams().get("project");
  const [projects, setProjects] = useState<ProjectView[]>([]);
  const [open, setOpen] = useState(false);
  const shown = useRef(path);

  useEffect(() => {
    // Asked again and again, so that what the terminal does shows up too.
    let before: ProjectView[] | undefined;
    const load = () =>
      void call("list_projects").then((now) => {
        void notify(newlyWaiting(before, now));
        before = now;
        setProjects(now);
      }, () => {});
    load();
    const timer = setInterval(load, EVERY_MS);
    return () => clearInterval(timer);
  }, []);

  // After a navigation, not on first load, focus moves to the page title.
  useEffect(() => {
    if (shown.current === path) return;
    shown.current = path;
    const main = document.querySelector("main");
    const target = main?.querySelector("h1") ?? main;
    target?.setAttribute("tabindex", "-1");
    target?.focus();
  }, [path]);

  return (
    <nav
      aria-label="Main"
      className="border-b border-sidebar-border bg-sidebar text-sidebar-foreground md:sticky md:top-0 md:flex md:h-dvh md:w-60 md:shrink-0 md:flex-col md:border-r md:border-b-0"
    >
      <div className="flex items-center justify-between px-3 py-2">
        <p className="font-semibold">DevFlow AI</p>
        <button type="button" aria-expanded={open} className="min-h-11 rounded-md px-3 md:hidden" onClick={() => setOpen(!open)}>
          <Menu aria-hidden="true" className="size-5" />
          <span className="sr-only">Menu</span>
        </button>
      </div>
      <div className={`${open ? "block" : "hidden"} md:flex md:flex-1 md:flex-col md:overflow-auto`} onClick={() => setOpen(false)}>
        <SidebarView projects={projects} path={path} chosen={chosen} />
      </div>
    </nav>
  );
}

export function Sidebar() {
  // The query string is only known in the browser.
  return (
    <Suspense fallback={null}>
      <Live />
    </Suspense>
  );
}
