"use client";

import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useCallback, useEffect, useState } from "react";
import { CommandsForm } from "../../components/commands-form";
import { Button } from "../../components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "../../components/ui/dialog";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { call, EngineError, pickFolder } from "../../lib/engine";
import type { CommandRule, Project, ProjectView, ProviderView } from "../../lib/engine-types";
import { MovedFolder, RemoveText, Rules } from "./parts";

function Settings() {
  const id = useSearchParams().get("id") ?? "";
  const router = useRouter();
  const [project, setProject] = useState<ProjectView | null>(null);
  const [providers, setProviders] = useState<ProviderView[]>([]);
  const [rules, setRules] = useState<CommandRule[]>([]);
  const [moved, setMoved] = useState<EngineError | null>(null);
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState("");
  const [removing, setRemoving] = useState(false);

  const attempt = useCallback(async (work: () => Promise<void>) => {
    setSaid("");
    setProblem("");
    try {
      await work();
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(error.message);
    }
  }, []);

  const load = useCallback(
    () =>
      attempt(async () => {
        const found = (await call("list_projects")).find((p) => p.id === id);
        if (!found) throw new EngineError("not_found", "There is no such project.", null);
        setProject(found);
        setProviders(await call("list_providers"));
        setRules(await call("list_rules", { project_id: id }));
        try {
          await call("inspect_folder", { path: found.path });
          setMoved(null);
        } catch (error) {
          if (!(error instanceof EngineError)) throw error;
          setMoved(error);
        }
      }),
    [attempt, id],
  );

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

  if (!project) return <p role={problem ? "alert" : "status"}>{problem || "Loading…"}</p>;

  const save = (change: Partial<Project>) =>
    attempt(async () => {
      await call("update_project", { project: { ...project, ...change } });
      await load();
      setSaid("Saved.");
    });

  return (
    <div className="space-y-6">
      <h1 className="text-2xl font-semibold">{project.name}</h1>
      <p className="font-mono text-sm break-all">{project.path}</p>
      {moved && <MovedFolder error={moved} onChoose={() => void pickFolder().then((path) => { if (path) void save({ path }); })} />}
      {said && <p role="status">{said}</p>}
      {problem && (
        <p role="alert" className="text-destructive">
          {problem}
        </p>
      )}

      <section aria-labelledby="commands">
        <h2 id="commands" className="mb-2 text-lg font-semibold">Commands</h2>
        <CommandsForm
          key={project.id}
          saveLabel="Save commands"
          setup={project.setup_command}
          checks={project.checks}
          image={project.container_image}
          network={project.container_network}
          provider={providers.find((p) => p.id === project.provider_id) ?? providers[0] ?? { name: "your provider", base_url: "" }}
          onSave={(setup_command, checks, container) => void save({ setup_command, checks, ...container })}
        />
      </section>

      <section aria-labelledby="model" className="max-w-prose space-y-2">
        <h2 id="model" className="text-lg font-semibold">Model</h2>
        <div>
          <Label htmlFor="provider">Provider</Label>
          <select
            id="provider"
            className="h-11 w-full rounded-sm border border-input bg-card px-3"
            value={project.provider_id ?? ""}
            onChange={(event) => void save({ provider_id: event.target.value || null, model: null })}
          >
            <option value="">The only one</option>
            {providers.map((p) => (
              <option key={p.id} value={p.id}>
                {p.name}
              </option>
            ))}
          </select>
        </div>
        <div>
          <Label htmlFor="model-name">Model (empty for the provider&apos;s default)</Label>
          <Input
            id="model-name"
            key={project.model ?? ""}
            defaultValue={project.model ?? ""}
            onBlur={(event) => {
              const model = event.target.value.trim() || null;
              if (model !== project.model) void save({ model });
            }}
          />
        </div>
      </section>

      <section aria-labelledby="allowed" className="max-w-prose space-y-2">
        <h2 id="allowed" className="text-lg font-semibold">Always allowed</h2>
        <Rules
          rules={rules}
          onRemove={(rule_id) =>
            void attempt(async () => {
              await call("delete_rule", { rule_id });
              setRules(await call("list_rules", { project_id: id }));
            })
          }
        />
      </section>

      <Button variant="destructive-outline" onClick={() => setRemoving(true)}>
        Remove project…
      </Button>
      <Dialog open={removing} onOpenChange={setRemoving}>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle className="font-semibold">Remove {project.name}?</DialogTitle>
          <RemoveText name={project.name} />
          <div className="flex gap-2">
            <Button
              variant="destructive"
              onClick={() => {
                setRemoving(false);
                void attempt(async () => {
                  await call("remove_project", { project_id: id });
                  router.push("/");
                });
              }}
            >
              Remove
            </Button>
            <Button variant="outline" onClick={() => setRemoving(false)}>
              Cancel
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </div>
  );
}

export default function Page() {
  return (
    <Suspense fallback={<p role="status">Loading…</p>}>
      <Settings />
    </Suspense>
  );
}
