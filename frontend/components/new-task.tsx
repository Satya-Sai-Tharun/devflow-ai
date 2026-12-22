"use client";

// The box where a task is described and started (Design-system.md § 2.3).
import { call, EngineError } from "../lib/engine";
import type { NewRequest, ProviderView, Task } from "../lib/engine-types";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Label } from "./ui/label";
import { Textarea } from "./ui/textarea";

export const BOX = "new-task";

export type Started = { task: Task } | { problem: string };

/** Starts one task at a time: a second press while the first is on its way does nothing. */
export function starter() {
  let busy = false;
  return async (request: NewRequest): Promise<Started | null> => {
    if (busy) return null;
    busy = true;
    try {
      return { task: await call("create_task", request) };
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      return { problem: error.message };
    } finally {
      busy = false;
    }
  };
}

/** The text stays unless a task was made from it. */
export const textAfter = (text: string, result: Started | null) => (result && "task" in result ? "" : text);

const uncommitted = (files: number) =>
  files === 1
    ? "1 file has uncommitted changes. It will not be part of the task."
    : `${files} files have uncommitted changes. They will not be part of the task.`;

export function NewTaskView(props: {
  text: string;
  onText: (text: string) => void;
  providers: Pick<ProviderView, "id" | "name">[];
  provider: string;
  onProvider: (id: string) => void;
  model: string;
  modelDefault?: string;
  onModel: (model: string) => void;
  limit: string;
  limitDefault?: string;
  onLimit: (limit: string) => void;
  dirty: number;
  busy: boolean;
  problem: string;
  onStart: () => void;
}) {
  return (
    <form
      className="space-y-3 rounded-lg border bg-card p-4"
      onSubmit={(event) => {
        event.preventDefault();
        props.onStart();
      }}
    >
      <Label htmlFor={BOX}>What should change?</Label>
      <Textarea
        id={BOX}
        rows={4}
        value={props.text}
        onChange={(event) => props.onText(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) {
            event.preventDefault();
            props.onStart();
          }
        }}
      />
      <div className="flex flex-wrap items-end gap-3">
        <div className="space-y-1">
          <Label htmlFor="new-task-provider">Provider</Label>
          <select
            id="new-task-provider"
            className="h-11 rounded-md border bg-background px-2 text-sm"
            value={props.provider}
            onChange={(event) => props.onProvider(event.target.value)}
          >
            {props.providers.map((provider) => (
              <option key={provider.id} value={provider.id}>
                {provider.name}
              </option>
            ))}
          </select>
        </div>
        <div className="space-y-1">
          <Label htmlFor="new-task-model">Model</Label>
          <Input id="new-task-model" value={props.model} placeholder={props.modelDefault} onChange={(event) => props.onModel(event.target.value)} />
        </div>
        <div className="w-28 space-y-1">
          <Label htmlFor="new-task-limit">Limit, US$</Label>
          <Input id="new-task-limit" inputMode="decimal" value={props.limit} placeholder={props.limitDefault} onChange={(event) => props.onLimit(event.target.value)} />
        </div>
        <Button type="submit" className="ml-auto" disabled={props.busy || !props.text.trim()}>
          Start
        </Button>
      </div>
      {props.problem && (
        <p role="alert" className="text-sm text-danger">
          {props.problem}
        </p>
      )}
      {props.dirty > 0 && <p className="rounded-md bg-warning-soft p-3 text-sm text-warning">{uncommitted(props.dirty)}</p>}
    </form>
  );
}
