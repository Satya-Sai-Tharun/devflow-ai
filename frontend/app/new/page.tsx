"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { Dialog, ErrorNote, Spinner } from "../../components/shared";
import { AppSignIn, useInApp } from "../../components/app-sign-in";
import { api, ApiFailure, asFailure } from "../../lib/api";
import { PROMPT_LIMIT, promptLength } from "../../lib/old-tasks";
import { Button } from "../../components/ui/button";
import { Textarea } from "../../components/ui/textarea";
import { Label } from "../../components/ui/label";

// In memory only, so Back or a shortcut loses nothing; a full page load drops it.
const draft = { prompt: "", check: "" };
const CHECK_BYTES = 16_384;

export default function NewTask() {
  const app = useInApp();
  const router = useRouter();
  const [prompt, setText] = useState(() => draft.prompt);
  const setPrompt = (text: string) => {
    draft.prompt = text;
    setText(text);
  };
  const [check, setCheckText] = useState(() => draft.check);
  const setCheck = (text: string) => {
    draft.check = text;
    setCheckText(text);
  };
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiFailure>();
  const [wait, setWait] = useState(0);
  const [leaving, setLeaving] = useState<string>();
  // One key per submission: pressing again after a lost response cannot make a second task.
  const attempt = useRef<{ key: string; sent: string }>(undefined);
  const sending = useRef(false);

  const length = promptLength(prompt);
  const over = length - PROMPT_LIMIT;
  const checkTooLong = new TextEncoder().encode(check).length > CHECK_BYTES;
  const ready = prompt.trim() !== "" && over <= 0 && !checkTooLong;
  const dirty = prompt.trim() !== "" || check.trim() !== "";

  // A signed-out visitor is sent to sign in now, not after writing a prompt.
  useEffect(() => {
    api("/api/v1/tasks?page_size=1").catch(() => {});
  }, []);

  useEffect(() => {
    if (wait <= 0) return;
    const timer = setTimeout(() => setWait(wait - 1), 1000);
    return () => clearTimeout(timer);
  }, [wait]);

  useEffect(() => {
    if (!dirty || busy) return;
    const unload = (event: BeforeUnloadEvent) => event.preventDefault();
    // In-app links do not unload the page, so they are caught before the router sees them.
    const click = (event: MouseEvent) => {
      const link = (event.target as Element).closest("a[href]");
      // A link that opens another tab leaves the prompt where it is.
      if (!link || link.getAttribute("target") === "_blank" || event.ctrlKey || event.metaKey || event.shiftKey) return;
      event.preventDefault();
      event.stopPropagation();
      setLeaving(link.getAttribute("href")!);
    };
    window.addEventListener("beforeunload", unload);
    document.addEventListener("click", click, true);
    return () => {
      window.removeEventListener("beforeunload", unload);
      document.removeEventListener("click", click, true);
    };
  }, [dirty, busy]);

  async function submit() {
    if (sending.current || !ready || wait > 0) return;
    sending.current = true;
    setBusy(true);
    setError(undefined);
    const body = check.trim() ? { prompt, check } : { prompt };
    const sent = JSON.stringify(body);
    if (attempt.current?.sent !== sent) attempt.current = { key: crypto.randomUUID(), sent };
    try {
      const task = await api<{ task_id: string }>("/api/v1/tasks", {
        method: "POST",
        body,
        headers: { "idempotency-key": attempt.current.key },
        // Leaving for the sign-in page here would lose what was written.
        redirectOn401: false,
      });
      attempt.current = undefined;
      draft.prompt = "";
      draft.check = "";
      router.push(`/task/?id=${task.task_id}`);
    } catch (caught) {
      const failure = asFailure(caught);
      setError(failure);
      if (failure.status === 429) setWait(failure.retryAfter ?? 60);
      setBusy(false);
      sending.current = false;
    }
  }

  return (
    <form
      method="post"
      className="mx-auto max-w-3xl space-y-3"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <h1 className="text-2xl font-semibold">New task</h1>
      <Label htmlFor="prompt">
        Describe the work
      </Label>
      <Textarea
        id="prompt"
        value={prompt}
        onChange={(event) => setPrompt(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) void submit();
        }}
        aria-describedby="prompt-count"
        aria-invalid={over > 0}
        rows={8}
        className="field-sizing-content max-h-[60vh] min-h-48"
      />
      <p id="prompt-count" className={`text-xs tabular-nums ${over > 0 ? "text-danger" : "text-muted-foreground"}`}>
        {length.toLocaleString()} / {PROMPT_LIMIT.toLocaleString()}
        {over > 0 ? ` · Shorten the prompt by ${over} ${over === 1 ? "character" : "characters"}` : ""}
      </p>
      <Label htmlFor="check">Check (optional)</Label>
      <p id="check-help" className="text-xs text-muted-foreground">
        Python run in the task’s sandbox after the agent answers. The answer is in <code>answer</code>. The task counts as verified only if this exits without an error.
      </p>
      <Textarea
        id="check"
        value={check}
        onChange={(event) => setCheck(event.target.value)}
        aria-describedby={checkTooLong ? "check-help check-over" : "check-help"}
        aria-invalid={checkTooLong}
        rows={3}
        spellCheck={false}
        className="field-sizing-content max-h-[40vh] min-h-20 font-mono text-sm"
      />
      {checkTooLong ? (
        <p id="check-over" className="text-xs text-danger">The check is over 16 KiB.</p>
      ) : null}
      {wait > 0 ? (
        <p role="status" className="rounded-md bg-warning-soft p-3 text-sm text-warning">
          You’ve reached the limit of new tasks per minute. Try again in {wait} s.
        </p>
      ) : null}
      {error && error.status !== 429 ? <ErrorNote error={error} title="The task wasn't created." /> : null}
      {error?.status === 401 && app ? (
        <div role="status" className="space-y-3 rounded-md bg-warning-soft p-3 text-sm">
          <p>Your sign-in ended. Your text is still here. Sign in, then press Start task again.</p>
          <AppSignIn onDone={() => setError(undefined)} />
        </div>
      ) : error?.status === 401 ? (
        <p role="status" className="rounded-md bg-warning-soft p-3 text-sm">
          Your session ended. Your text is still here.{" "}
          <a href="/sign-in/" target="_blank" className="font-medium underline">
            Sign in in a new tab
          </a>
          , then press Start task again.
        </p>
      ) : null}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={() => (dirty ? setLeaving("/") : router.push("/"))}>
          Cancel
        </Button>
        <Button type="submit" disabled={busy || !ready || wait > 0}>
          {busy ? <Spinner /> : null}
          Start task
        </Button>
      </div>
      <Dialog open={leaving !== undefined} onClose={() => setLeaving(undefined)} title="Discard this prompt?">
        <p className="mt-2 text-sm">What you wrote is not saved anywhere and will be lost.</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setLeaving(undefined)}>
            Keep writing
          </Button>
          <Button
            type="button"
            variant="destructive"
            onClick={() => {
              setPrompt("");
              setCheck("");
              setLeaving(undefined);
              router.push(leaving!);
            }}
          >
            Discard
          </Button>
        </div>
      </Dialog>
    </form>
  );
}
