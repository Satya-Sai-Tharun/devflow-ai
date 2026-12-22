"use client";

// The tasks of one project, with the new-task box on top (Design-system.md § 2.3).
import { Settings as Gear } from "lucide-react";
import Link from "next/link";
import { useRouter, useSearchParams } from "next/navigation";
import { Suspense, useEffect, useState } from "react";
import { BOX, NewTaskView, starter, textAfter } from "../components/new-task";
import { SkeletonRows } from "../components/shared";
import { TaskLine } from "../components/task-row";
import { Button } from "../components/ui/button";
import { call } from "../lib/engine";
import type { ProjectView, ProviderView } from "../lib/engine-types";
import { sortTasks, watchTasks, type TaskRow } from "../lib/tasks";
import { clean } from "../lib/text";
import { dollars, microusd } from "./settings/values";

const EXAMPLES = [
  "Find a function without tests and add them.",
  "Fix the warnings the build shows.",
  "Write a README section that explains how to run the tests.",
];

function Project({ project }: { project: ProjectView }) {
  const router = useRouter();
  const [start] = useState(starter);
  const [text, setText] = useState("");
  const [providers, setProviders] = useState<ProviderView[]>([]);
  const [chosen, setChosen] = useState("");
  const [model, setModel] = useState("");
  const [limit, setLimit] = useState("");
  const [limitDefault, setLimitDefault] = useState("");
  const [folder, setFolder] = useState<{ branch: string | null; dirty_files: number }>({ branch: null, dirty_files: 0 });
  const [rows, setRows] = useState<TaskRow[]>();
  const [problem, setProblem] = useState("");
  const [listProblem, setListProblem] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const failed = (error: Error) => setProblem(error.message);
    void call("list_providers").then(setProviders, failed);
    void call("get_settings").then((s) => setLimitDefault(s.cost_limit_microusd ? dollars(s.cost_limit_microusd) : "none"), failed);
    // Looked at again when the window comes back: files may have been committed meanwhile.
    const inspect = () => void call("inspect_folder", { path: project.path }).then(setFolder, failed);
    inspect();
    window.addEventListener("focus", inspect);
    return () => window.removeEventListener("focus", inspect);
  }, [project.path]);

  useEffect(
    () =>
      watchTasks(
        project.id,
        (found) => {
          setRows(found);
          setListProblem("");
        },
        setListProblem,
      ),
    [project.id],
  );

  useEffect(() => {
    const keys = (event: KeyboardEvent) => {
      if (event.key.toLowerCase() === "n" && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        document.getElementById(BOX)?.focus();
      }
    };
    window.addEventListener("keydown", keys);
    return () => window.removeEventListener("keydown", keys);
  }, []);

  const provider = providers.find((p) => p.id === (chosen || project.provider_id)) ?? providers[0];

  async function send() {
    const cost = microusd(limit);
    if (cost === undefined) return setProblem("Enter the limit as an amount in dollars, or leave it empty.");
    if (!text.trim()) return;
    setProblem("");
    setBusy(true);
    const result = await start({
      project_id: project.id,
      prompt: text,
      provider_id: provider?.id,
      model: model.trim() || undefined,
      cost_limit_microusd: cost ?? undefined,
    });
    if (!result) return;
    setBusy(false);
    setText((now) => textAfter(now, result));
    if ("problem" in result) setProblem(result.problem);
    else router.push(`/task/?id=${encodeURIComponent(result.task.id)}`);
  }

  const gear = `/project/?id=${encodeURIComponent(project.id)}`;
  return (
    <div className="mx-auto max-w-4xl space-y-4">
      <div className="flex items-center gap-3">
        <h1 className="mr-auto truncate text-2xl font-semibold">{clean(project.name)}</h1>
        {folder.branch && <span className="truncate font-mono text-sm text-muted-foreground">{clean(folder.branch)}</span>}
        <Button asChild variant="ghost">
          <Link href={gear}>
            <Gear aria-hidden="true" className="size-5" />
            <span className="sr-only">Project settings</span>
          </Link>
        </Button>
      </div>

      <NewTaskView
        text={text}
        onText={setText}
        providers={providers}
        provider={provider?.id ?? ""}
        onProvider={setChosen}
        model={model}
        modelDefault={(provider?.id === project.provider_id ? project.model : null) ?? provider?.default_model ?? ""}
        onModel={setModel}
        limit={limit}
        limitDefault={limitDefault}
        onLimit={setLimit}
        dirty={folder.dirty_files}
        busy={busy}
        problem={problem}
        onStart={() => void send()}
      />

      {listProblem && (
        <p role="alert" className="text-sm text-danger">
          {listProblem}
        </p>
      )}
      {!rows && !listProblem && <SkeletonRows rows={4} />}
      {rows?.length === 0 && (
        <div className="space-y-2">
          <p className="text-muted-foreground">Describe a change to get started.</p>
          {EXAMPLES.map((example) => (
            <Button key={example} type="button" variant="outline" className="mr-2 h-auto whitespace-normal" onClick={() => setText(example)}>
              {example}
            </Button>
          ))}
        </div>
      )}
      {rows?.length ? (
        <ul className="divide-y rounded-lg border bg-card">
          {sortTasks(rows).map((task) => (
            <li key={task.id}>
              <TaskLine task={task} continued={rows.some((other) => other.parent_id === task.id)} />
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

function Tasks() {
  const wanted = useSearchParams().get("project");
  const router = useRouter();
  const [projects, setProjects] = useState<ProjectView[]>();
  const [problem, setProblem] = useState("");

  useEffect(() => {
    void (async () => {
      try {
        // Without a provider and a project there is nothing to show yet.
        if (!(await call("app_status")).setup_done) return router.replace("/welcome/");
        setProjects(await call("list_projects"));
      } catch (error) {
        setProblem(error instanceof Error ? error.message : String(error));
      }
    })();
  }, [router, wanted]);

  const project = projects?.find((p) => p.id === wanted) ?? projects?.[0];
  if (project) return <Project key={project.id} project={project} />;
  return problem ? <p role="alert">{problem}</p> : <SkeletonRows rows={4} />;
}

export default function Page() {
  // The query string is only known in the browser.
  return (
    <Suspense fallback={null}>
      <Tasks />
    </Suspense>
  );
}
