"use client";

import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import { ProviderCard } from "../../components/provider-card";
import { ProviderForm } from "../../components/provider-form";
import { Dialog } from "../../components/shared";
import { Button } from "../../components/ui/button";
import { Input } from "../../components/ui/input";
import { Label } from "../../components/ui/label";
import { call, EngineError, pickSaveFile } from "../../lib/engine";
import type { AppStatus, ProviderView, Settings } from "../../lib/engine-types";
import { Appearance } from "./appearance";
import { dollars, microusd } from "./values";

export default function SettingsPage() {
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [providers, setProviders] = useState<ProviderView[]>([]);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [adding, setAdding] = useState(false);
  const [erasing, setErasing] = useState(false);
  const router = useRouter();
  const [report, setReport] = useState("");
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState("");

  const attempt = useCallback(async (work: () => Promise<void>) => {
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
        setProviders(await call("list_providers"));
        setSettings(await call("get_settings"));
        setStatus(await call("app_status"));
      }),
    [attempt],
  );

  useEffect(() => {
    void Promise.resolve().then(load);
  }, [load]);

  const keep = (change: Partial<Settings>) =>
    void attempt(async () => {
      if (!settings) return;
      setSettings(await call("save_settings", { settings: { ...settings, ...change } }));
      setSaid("Saved.");
    });

  return (
    <div className="space-y-8">
      <h1 className="text-2xl font-semibold">Settings</h1>
      {said && <p role="status">{said}</p>}
      {problem && (
        <p role="alert" className="text-destructive">
          {problem}
        </p>
      )}

      <section aria-labelledby="providers" className="space-y-3">
        <h2 id="providers" className="text-lg font-semibold">Providers</h2>
        {providers.map((provider) => (
          <ProviderCard key={provider.id} provider={provider} onChanged={() => void load()} />
        ))}
        {adding ? (
          <ProviderForm
            onDone={() => {
              setAdding(false);
              void load();
            }}
          />
        ) : (
          <Button variant="outline" onClick={() => setAdding(true)}>
            Add a provider
          </Button>
        )}
      </section>

      {settings && (
        <section aria-labelledby="limits" className="max-w-prose space-y-3">
          <h2 id="limits" className="text-lg font-semibold">Limits for new tasks</h2>
          <div>
            <Label htmlFor="cost">Cost in US dollars (empty for no limit)</Label>
            <Input
              id="cost"
              inputMode="decimal"
              key={`cost-${settings.cost_limit_microusd}`}
              defaultValue={settings.cost_limit_microusd === null ? "" : dollars(settings.cost_limit_microusd)}
              onBlur={(event) => {
                const value = microusd(event.target.value);
                if (value === undefined) setProblem("Enter an amount above 0, or nothing.");
                else if (value !== settings.cost_limit_microusd) keep({ cost_limit_microusd: value });
              }}
            />
          </div>
          <div>
            <Label htmlFor="tokens">Tokens</Label>
            <Input
              id="tokens"
              type="number"
              min={1}
              key={`tokens-${settings.token_limit}`}
              defaultValue={settings.token_limit}
              onBlur={(event) => {
                const value = Math.round(Number(event.target.value));
                if (value !== settings.token_limit) keep({ token_limit: value });
              }}
            />
          </div>
          <div>
            <Label htmlFor="running">Tasks at the same time</Label>
            <Input
              id="running"
              type="number"
              min={1}
              key={`running-${settings.max_running}`}
              defaultValue={settings.max_running}
              onBlur={(event) => {
                const value = Math.round(Number(event.target.value));
                if (value !== settings.max_running) keep({ max_running: value });
              }}
            />
          </div>
          <label className="flex min-h-11 items-center gap-2">
            <input
              type="checkbox"
              checked={settings.check_for_updates}
              onChange={(event) => keep({ check_for_updates: event.target.checked })}
            />
            Check for updates (nothing is sent until you turn this on)
          </label>
        </section>
      )}

      <Appearance />

      {status && (
        <section aria-labelledby="data" className="max-w-prose space-y-3">
          <h2 id="data" className="text-lg font-semibold">Data</h2>
          <p className="font-mono text-sm break-all">{status.data_folder}</p>
          <p>{(status.data_bytes / 1_048_576).toFixed(1)} MB</p>
          <Button variant="outline" onClick={() => void attempt(async () => setReport(await call("preview_diagnostics")))}>
            Create diagnostics file
          </Button>
          {report && (
            <>
              <p>This is all the file holds. It has no key, prompt or reply.</p>
              <pre tabIndex={0} className="max-h-64 overflow-auto rounded-md bg-muted p-3 font-mono text-xs whitespace-pre-wrap">{report}</pre>
              <Button
                variant="outline"
                onClick={() =>
                  void attempt(async () => {
                    const path = await pickSaveFile("devflow-diagnostics.txt");
                    if (path) {
                      await call("save_diagnostics", { path });
                      setSaid("Saved the diagnostics file.");
                    }
                  })
                }
              >
                Save…
              </Button>
            </>
          )}
          <div>
            <Button variant="destructive" onClick={() => setErasing(true)}>
              Delete all DevFlow data
            </Button>
          </div>
          <Dialog open={erasing} onClose={() => setErasing(false)} title="Delete all DevFlow data?">
            <p className="mt-2 text-sm">
              This removes every task, project, provider and key, and the tasks&apos; copies and branches. Your project folders and the
              branches you kept stay. It cannot be undone.
            </p>
            <div className="mt-6 flex justify-end gap-2">
              <Button variant="outline" onClick={() => setErasing(false)}>
                Go back
              </Button>
              <Button
                variant="destructive"
                onClick={() => {
                  setErasing(false);
                  void attempt(async () => {
                    await call("delete_all_data");
                    router.push("/welcome/");
                  });
                }}
              >
                Delete everything
              </Button>
            </div>
          </Dialog>
          <p className="text-sm text-muted-foreground">DevFlow {status.version}</p>
        </section>
      )}
    </div>
  );
}
