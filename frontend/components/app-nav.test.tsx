import { renderToStaticMarkup } from "react-dom/server";
import { expect, test, vi } from "vitest";
import { AppNav } from "./app-nav";

let path = "/";
vi.mock("next/navigation", () => ({ usePathname: () => path, useRouter: () => ({ push: vi.fn() }) }));
vi.mock("next/link", () => ({ default: (props: React.ComponentProps<"a">) => <a {...props} /> }));

const current = (html: string) => [...html.matchAll(/<a [^>]*aria-current="page"[^>]*>/g)].map((m) => /href="([^"]*)"/.exec(m[0])![1]);

test("links the four screens and marks only the current one", () => {
  path = "/settings/";
  const html = renderToStaticMarkup(<AppNav />);
  expect([...html.matchAll(/href="([^"]*)"/g)].map((m) => m[1])).toEqual(["/", "/new/", "/files/", "/settings/"]);
  expect(current(html)).toEqual(["/settings/"]);
});

test("marks nothing on a task page and is absent on sign-in", () => {
  path = "/task/";
  expect(current(renderToStaticMarkup(<AppNav />))).toEqual([]);
  path = "/sign-in/";
  expect(renderToStaticMarkup(<AppNav />)).toBe("");
});
