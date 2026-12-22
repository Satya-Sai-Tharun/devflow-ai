"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { CommandsForm } from "../../components/commands-form";
import { ProviderForm } from "../../components/provider-form";
import { Button } from "../../components/ui/button";
import { call, EngineError, pickFolder } from "../../lib/engine";
import type { AppStatus, FolderInfo, ProviderView } from "../../lib/engine-types";
import { folderProblem, step, type Step } from "./steps";

// The folder chosen in step 2, kept until the project is added.
const FOLDER = "devflow-welcome-folder";
const NUMBER: Record<Step, number> = { git: 0, provider: 1, folder: 2, commands: 3 };

export default function Welcome() {
  const router = useRouter();
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [providers, setProviders] = useState<ProviderView[]>([]);
  const [folder, setFolder] = useState<FolderInfo | null>(null);
  const [problem, setProblem] = useState("");

  const open = useCallback(async (path: string) => {
    setProblem("");
    try {
      setFolder(await call("inspect_folder", { path }));
      localStorage.setItem(FOLDER, path);
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      localStorage.removeItem(FOLDER);
      setProblem(folderProblem(error));
    }
  }, []);

  const load = useCallback(async () => {
    try {
      setStatus(await call("app_status"));
      setProviders(await call("list_providers"));
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(error.message);
    }
  }, []);

  useEffect(() => {
    void Promise.resolve().then(async () => {
      await load();
      const path = localStorage.getItem(FOLDER);
      if (path) await open(path);
    });
  }, [load, open]);

  if (!status) return <p role={problem ? "alert" : "status"}>{problem || "Loading…"}</p>;
  const now = step({ git: status.git_version !== null, providers, folder: folder?.root ?? null });
  const provider = providers.find((p) => p.default_model);

  return (
    <div className="space-y-4">
      <h1 className="text-2xl font-semibold">Welcome to DevFlow</h1>
      {now !== "git" && <p className="text-sm text-muted-foreground">Step {NUMBER[now]} of 3</p>}
      {now === "git" && (
        <>
          <h2 className="text-lg font-semibold">Install Git</h2>
          <p>DevFlow works on a copy of your project, which Git makes. Install it from git-scm.com, then check again.</p>
          <Button onClick={() => void load()}>Check again</Button>
        </>
      )}
      {now === "provider" && (
        <>
          <h2 className="text-lg font-semibold">Where should the model run?</h2>
          <ProviderForm unfinished={providers[0]} onDone={() => void load()} />
        </>
      )}
      {now === "folder" && (
        <>
          <h2 className="text-lg font-semibold">Open a project</h2>
          <p>Choose a folder that is a Git repository.</p>
          <Button onClick={() => void pickFolder().then((path) => { if (path) void open(path); })}>Choose a folder</Button>
        </>
      )}
      {now === "commands" && folder && provider && (
        <>
          <h2 className="text-lg font-semibold">Check the commands for {folder.name}</h2>
          <CommandsForm
            setup={folder.setup}
            checks={folder.checks}
            provider={provider}
            onSave={async (setup, checks, container) => {
              try {
                await call("add_project", {
                  project: {
                    id: "",
                    name: folder.name,
                    path: folder.root,
                    provider_id: provider.id,
                    model: null,
                    setup_command: setup,
                    ...container,
                    created_at: 0,
                    last_opened_at: 0,
                    checks,
                  },
                });
                localStorage.removeItem(FOLDER);
                router.push("/");
              } catch (error) {
                if (!(error instanceof EngineError)) throw error;
                setProblem(error.message);
              }
            }}
          />
          <Button
            variant="ghost"
            onClick={() => {
              localStorage.removeItem(FOLDER);
              setFolder(null);
            }}
          >
            Choose another folder
          </Button>
        </>
      )}
      {problem && (
        <p role="alert" className="text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}
