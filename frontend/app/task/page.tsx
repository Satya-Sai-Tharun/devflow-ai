"use client";

import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { SkeletonRows } from "../../components/shared";
import { TaskView } from "./task-view";

function Selected() {
  const id = useSearchParams().get("id") ?? "";
  // Keyed, so that another task starts from nothing.
  return <TaskView key={id} id={id} />;
}

export default function TaskPage() {
  // The query string is only known in the browser.
  return (
    <Suspense fallback={<SkeletonRows rows={3} />}>
      <Selected />
    </Suspense>
  );
}
