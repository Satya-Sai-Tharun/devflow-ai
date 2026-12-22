"use client";

import { useEffect, useState } from "react";
import { DiffView } from "../../components/diff-view";
import { changesTests } from "../../lib/diff";
import { call, EngineError } from "../../lib/engine";
import type { ChangeStatus, FileDiff, Task } from "../../lib/engine-types";
import { clean } from "../../lib/text";
import type { Activity } from "./activity";

/** Differs when the files may have changed: after each tool call, and when the change is decided. */
export const diffVersion = (activity: Activity, status: ChangeStatus | undefined) =>
  `${activity.lines.filter((line) => line.kind === "tool" && line.status !== null).length} ${status ?? ""}`;

/** The task that goes on from this one. */
export const followUpOf = (tasks: Pick<Task, "id" | "parent_id">[], id: string) => tasks.find((task) => task.parent_id === id)?.id;

export function ChangesView({
  files,
  open,
  file,
  onOpen,
}: {
  files: string[];
  open: string;
  file: FileDiff | undefined;
  onOpen: (path: string) => void;
}) {
  if (!files.length) return <p className="text-muted-foreground">Nothing was changed.</p>;
  return (
    <div className="flex flex-col gap-3 md:flex-row">
      <ul className="max-h-[60vh] shrink-0 overflow-auto md:w-64">
        {files.map((path) => (
          <li key={path}>
            <button
              type="button"
              aria-current={open === path}
              className={`min-h-8 w-full rounded-md px-2 text-left font-mono text-[13px] break-all hover:bg-accent ${open === path ? "bg-accent" : ""}`}
              onClick={() => onOpen(path)}
            >
              {clean(path)}
              {changesTests(path) && (
                <span className="ml-2 rounded-sm bg-warning-soft px-1 font-sans text-xs whitespace-nowrap text-warning">Test changed</span>
              )}
            </button>
          </li>
        ))}
      </ul>
      <div className="min-w-0 flex-1">{file && <DiffView key={file.path} file={file} />}</div>
    </div>
  );
}

/** `version` changes when the agent changed something, so that the diff is read again. */
export function Changes({ taskId, version, onCount }: { taskId: string; version: string; onCount: (files: number) => void }) {
  const [files, setFiles] = useState<string[]>();
  const [chosen, setChosen] = useState("");
  const [file, setFile] = useState<FileDiff>();
  const [problem, setProblem] = useState("");
  const open = files?.includes(chosen) ? chosen : (files?.[0] ?? "");

  useEffect(() => {
    let stale = false;
    const failed = (error: EngineError) => !stale && setProblem(error.message);
    void call("get_diff", { task_id: taskId }).then((found) => {
      if (stale) return;
      setProblem("");
      setFiles(found.map((f) => f.path));
      onCount(found.length);
    }, failed);
    return () => {
      stale = true;
    };
  }, [taskId, version, onCount]);

  useEffect(() => {
    if (!open) return;
    let stale = false;
    void call("get_diff", { task_id: taskId, path: open }).then(
      (found) => !stale && setFile(found[0]),
      (error: EngineError) => !stale && setProblem(error.message),
    );
    return () => {
      stale = true;
    };
  }, [taskId, open, version]);

  if (problem) return <p role="alert" className="text-sm text-danger">{problem}</p>;
  if (!files) return <p role="status">Loading…</p>;
  return <ChangesView files={files} open={open} file={file?.path === open ? file : undefined} onOpen={setChosen} />;
}
