"use client";

import Link from "next/link";
import { useSearchParams } from "next/navigation";
import { Suspense } from "react";
import { SkeletonRows } from "../../components/shared";
import { TaskView } from "./task-view";

function Selected() {
  const id = useSearchParams().get("id") ?? "";
  // The ID goes into request paths, so only the shape the API issues is accepted.
  if (!/^task_[0-9a-f]{32}$/.test(id)) return <NotFound />;
  // Keyed, so following a retry link starts from nothing.
  return <TaskView key={id} id={id} missing={<NotFound />} />;
}

function NotFound() {
  return (
    <div className="space-y-3">
      <h1 className="text-2xl font-semibold">Task not found.</h1>
      <p>It doesn’t exist, or you don’t have access.</p>
      <Link href="/" className="inline-flex min-h-11 items-center underline">
        Back to tasks
      </Link>
    </div>
  );
}

export default function TaskPage() {
  return (
    <Suspense fallback={<SkeletonRows rows={3} />}>
      <Selected />
    </Suspense>
  );
}
