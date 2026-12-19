"use client";

import { useInApp } from "../../components/app-sign-in";
import { Tokens } from "./tokens";

/** Managing tokens needs a website session, which the desktop app does not have. */
export function WebTokens() {
  return useInApp() ? null : <Tokens />;
}
