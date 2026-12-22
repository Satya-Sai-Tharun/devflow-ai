"use client";

// Choosing where models come from, testing it, and choosing a model. Used by the
// first start and by the settings.
import { useState } from "react";
import { testProblem } from "../app/welcome/steps";
import { call, EngineError } from "../lib/engine";
import { presets, type ModelInfo, type Provider } from "../lib/engine-types";
import { Button } from "./ui/button";
import { Input } from "./ui/input";
import { Label } from "./ui/label";

const OTHER = "other";

export function ProviderForm({
  unfinished,
  onDone,
}: {
  /** A provider saved before without a finished test, so that no second one is made. */
  unfinished?: Pick<Provider, "id" | "name" | "base_url">;
  onDone: () => void;
}) {
  const [preset, setPreset] = useState<string>(
    presets.find((p) => p.base_url === unfinished?.base_url)?.id ?? "anthropic",
  );
  const [url, setUrl] = useState("");
  const [key, setKey] = useState("");
  const [saved, setSaved] = useState<Provider | null>(null);
  const [models, setModels] = useState<ModelInfo[]>([]);
  const [model, setModel] = useState("");
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const chosen = presets.find((p) => p.id === preset);
  const needsKey = chosen?.needs_key ?? true;

  const change = (next: string) => {
    setPreset(next);
    setModels([]);
    setProblem("");
    setKey("");
  };

  const attempt = async (work: () => Promise<void>) => {
    setBusy(true);
    setProblem("");
    try {
      await work();
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(testProblem(preset, error));
    } finally {
      setBusy(false);
    }
  };

  const test = () =>
    attempt(async () => {
      setModels([]);
      const provider: Provider = {
        id: saved?.id ?? unfinished?.id ?? "",
        kind: chosen?.kind ?? "openai_compatible",
        name: chosen?.name ?? new URL(url).hostname,
        base_url: chosen?.base_url ?? url,
        needs_key: needsKey && (chosen !== undefined || key !== ""),
        default_model: null,
        last_checked_at: null,
        last_check_error: null,
        created_at: 0,
      };
      const next = await call("save_provider", { provider, key: key || undefined });
      setSaved(next);
      // The key is in the keychain now and is not kept here.
      setKey("");
      const found = await call("test_provider", { provider_id: next.id });
      setModels(found);
      setModel(found[0]?.id ?? "");
    });

  const finish = () =>
    attempt(async () => {
      if (!saved) return;
      const current = (await call("list_providers")).find((p) => p.id === saved.id);
      await call("save_provider", { provider: { ...(current ?? saved), default_model: model } });
      onDone();
    });

  const choice = (id: string, name: string) => (
    <label key={id} className="flex min-h-11 items-center gap-2">
      <input type="radio" name="preset" value={id} checked={preset === id} onChange={() => change(id)} />
      {name}
    </label>
  );

  return (
    <form
      className="max-w-prose space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        void (models.length ? finish() : test());
      }}
    >
      <fieldset>
        <legend className="font-medium">With a provider, using my API key</legend>
        <div className="flex flex-wrap gap-x-4">{presets.filter((p) => p.needs_key).map((p) => choice(p.id, p.name))}</div>
      </fieldset>
      <fieldset>
        <legend className="font-medium">On this computer, free</legend>
        <div className="flex flex-wrap gap-x-4">{presets.filter((p) => !p.needs_key).map((p) => choice(p.id, p.name))}</div>
      </fieldset>
      <fieldset>
        <legend className="sr-only">Something else</legend>
        {choice(OTHER, "Another compatible server")}
      </fieldset>

      {preset === OTHER && (
        <div>
          <Label htmlFor="url">Server address</Label>
          <Input id="url" type="url" required value={url} onChange={(event) => setUrl(event.target.value)} />
        </div>
      )}
      {needsKey && (
        <div>
          <Label htmlFor="key">API key{preset === OTHER ? " (if it needs one)" : ""}</Label>
          <Input
            id="key"
            type="password"
            autoComplete="off"
            value={key}
            onChange={(event) => setKey(event.target.value)}
            aria-describedby="key-note"
          />
          <p id="key-note" className="mt-1 text-sm text-muted-foreground">
            Stored in your system keychain. Sent only to {chosen?.name ?? "this server"}.
          </p>
          {chosen?.key_page && (
            <Button variant="ghost" onClick={() => void call("open_key_page", { preset })}>
              Get a key (opens browser)
            </Button>
          )}
        </div>
      )}

      {problem && (
        <p role="alert" className="text-destructive">
          {problem}
        </p>
      )}

      {models.length === 0 ? (
        <Button type="submit" disabled={busy}>
          {busy ? "Testing…" : "Test"}
        </Button>
      ) : (
        <>
          <p role="status">Connected.</p>
          <div>
            <Label htmlFor="model">Model</Label>
            <select
              id="model"
              className="h-11 w-full rounded-sm border border-input bg-card px-3"
              value={model}
              onChange={(event) => setModel(event.target.value)}
            >
              {models.map((m) => (
                <option key={m.id} value={m.id}>
                  {m.name || m.id}
                </option>
              ))}
            </select>
          </div>
          <Button type="submit" disabled={busy || !model}>
            Continue
          </Button>
        </>
      )}
    </form>
  );
}
