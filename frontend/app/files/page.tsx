"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { Dialog, ErrorNote, SkeletonRows, Spinner } from "../../components/shared";
import { Button } from "../../components/ui/button";
import { Card } from "../../components/ui/card";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { api, ApiFailure, asFailure } from "../../lib/api";
import type { components } from "../../lib/api-types";
import { clean } from "../../lib/text";
import { fullTime } from "../../lib/time";

type WorkspaceFile = components["schemas"]["WorkspaceFile"];

const URL = "/api/v1/files";
const LIMIT = 1024 * 1024;

const refused = (message: string) => new ApiFailure(0, "invalid_file", message);

/** The file's text. A binary file fails here rather than arriving as replacement characters. */
async function textOf(file: File): Promise<string> {
  if (file.size > LIMIT) throw refused(`${clean(file.name)} is over 1 MiB.`);
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
  } catch {
    throw refused(`${clean(file.name)} is not UTF-8 text.`);
  }
}

const size = (bytes: number) => (bytes < 1024 ? `${bytes} B` : `${Math.round(bytes / 1024)} KiB`);

export default function Files() {
  const [files, setFiles] = useState<WorkspaceFile[]>();
  const [loadError, setLoadError] = useState<ApiFailure>();
  const [error, setError] = useState<ApiFailure>();
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState<WorkspaceFile>();
  const heading = useRef<HTMLHeadingElement>(null);
  const deleted = useRef(false);

  // Deleting removes the button the dialog would give focus back to.
  useEffect(() => {
    if (!deleted.current || deleting) return;
    deleted.current = false;
    heading.current?.focus();
  }, [files, deleting]);

  const load = useCallback(async () => {
    try {
      const { items } = await api<{ items: WorkspaceFile[] }>(URL);
      setFiles(items);
      setLoadError(undefined);
    } catch (failure) {
      setLoadError(asFailure(failure));
    }
  }, []);
  // eslint-disable-next-line react-hooks/set-state-in-effect -- state is set after the request answers
  useEffect(() => void load(), [load]);

  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    setError(undefined);
    try {
      await work();
    } catch (failure) {
      setError(asFailure(failure));
    } finally {
      await load();
      setBusy(false);
    }
  };

  const upload = (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const form = event.currentTarget;
    const chosen = new FormData(form).getAll("files") as File[];
    void run(async () => {
      // One after another, so a refusal names its file and the ones before it are kept.
      for (const file of chosen) {
        await api(URL, { method: "POST", body: { name: file.name, content: await textOf(file) } });
      }
      form.reset();
    });
  };

  // The dialog closes once the row is gone, so focus is not handed back to a removed button.
  const remove = (file: WorkspaceFile) =>
    void run(async () => {
      try {
        await api(`${URL}/${file.file_id}`, { method: "DELETE" });
        await load();
        deleted.current = true;
      } finally {
        setDeleting(undefined);
      }
    });

  return (
    <div className="mx-auto max-w-3xl space-y-4">
      <h1 ref={heading} tabIndex={-1} className="text-2xl font-semibold">
        Files
      </h1>
      <p className="text-sm text-muted-foreground">
        Tasks can search these. Text files up to 1 MiB each; uploading a name again replaces it.
      </p>

      <form onSubmit={upload} className="flex flex-wrap items-end gap-2">
        <Label className="min-w-0 flex-1">
          Add files
          <Input name="files" type="file" multiple required className="mt-1 py-2" />
        </Label>
        <Button type="submit" disabled={busy}>
          {busy ? <Spinner /> : null}
          Upload
        </Button>
      </form>
      {error ? <ErrorNote error={error} /> : null}

      {loadError ? (
        <ErrorNote error={loadError} title="Could not load files" onRetry={() => void load()} />
      ) : !files ? (
        <SkeletonRows rows={3} />
      ) : files.length === 0 ? (
        <p className="text-sm text-muted-foreground">No files yet.</p>
      ) : (
        <ul className="space-y-2">
          {files.map((file) => (
            <Card asChild key={file.file_id} className="flex flex-wrap items-center justify-between gap-2">
              <li>
                <div className="min-w-0">
                  <p className="font-medium break-words">{clean(file.name)}</p>
                  <p className="text-sm text-muted-foreground">
                    {size(file.size_bytes)} · Uploaded {fullTime(file.created_at)}
                  </p>
                </div>
                <Button variant="destructive-outline" aria-label={`Delete ${clean(file.name)}`} onClick={() => setDeleting(file)}>
                  Delete
                </Button>
              </li>
            </Card>
          ))}
        </ul>
      )}

      <Dialog open={deleting !== undefined} onClose={() => setDeleting(undefined)} title="Delete file">
        {deleting ? (
          <div className="mt-3 space-y-3">
            <p className="text-sm break-words">
              Delete {clean(deleting.name)}? Tasks will no longer find it. A finished task may still quote it.
            </p>
            <div className="flex justify-end gap-2">
              <Button variant="outline" onClick={() => setDeleting(undefined)}>
                Cancel
              </Button>
              <Button variant="destructive" disabled={busy} onClick={() => remove(deleting)}>
                Delete
              </Button>
            </div>
          </div>
        ) : null}
      </Dialog>
    </div>
  );
}
