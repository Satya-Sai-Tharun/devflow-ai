"use client";

// One saved provider: its address, a new key, a test and removal. A stored key
// is never sent back to the window, so there is nothing of it to show.
import { useState } from "react";
import { keyNeeded } from "../app/settings/values";
import { testProblem } from "../app/welcome/steps";
import { call, EngineError } from "../lib/engine";
import { presets, type ProviderView } from "../lib/engine-types";
import { Button } from "./ui/button";
import { Dialog, DialogContent, DialogTitle } from "./ui/dialog";
import { Input } from "./ui/input";
import { Label } from "./ui/label";

export function ProviderCard({ provider, onChanged }: { provider: ProviderView; onChanged: () => void }) {
  const [url, setUrl] = useState(provider.base_url);
  const [key, setKey] = useState("");
  const [said, setSaid] = useState("");
  const [problem, setProblem] = useState("");
  const [asking, setAsking] = useState(false);
  const preset = presets.find((p) => p.base_url === provider.base_url)?.id ?? "other";

  const attempt = async (work: () => Promise<void>) => {
    setSaid("");
    setProblem("");
    try {
      await work();
    } catch (error) {
      if (!(error instanceof EngineError)) throw error;
      setProblem(testProblem(preset, error));
    }
    onChanged();
  };

  const save = () =>
    attempt(async () => {
      if (keyNeeded(provider, url, key)) {
        setProblem("This is another server. Enter its key: the stored one is not sent to it.");
        return;
      }
      await call("save_provider", { provider: { ...provider, base_url: url }, key: key || undefined });
      setKey("");
      setSaid("Saved.");
    });

  return (
    <section aria-label={provider.name} className="max-w-prose space-y-3 rounded-md border bg-card p-4">
      <h3 className="font-semibold">{provider.name}</h3>
      <form
        className="space-y-3"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <div>
          <Label htmlFor={`url-${provider.id}`}>Server address</Label>
          <Input id={`url-${provider.id}`} type="url" required value={url} onChange={(event) => setUrl(event.target.value)} />
        </div>
        {provider.needs_key && (
          <div>
            <Label htmlFor={`key-${provider.id}`}>New API key</Label>
            <Input
              id={`key-${provider.id}`}
              type="password"
              autoComplete="off"
              value={key}
              onChange={(event) => setKey(event.target.value)}
            />
            <p className="mt-1 text-sm text-muted-foreground">
              {provider.has_key ? "A key is stored. Leave this empty to keep it." : "No key is stored."}
            </p>
          </div>
        )}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="outline">
            Save
          </Button>
          <Button
            variant="outline"
            onClick={() =>
              void attempt(async () => {
                const models = await call("test_provider", { provider_id: provider.id });
                setSaid(`Connected. ${models.length} model(s).`);
              })
            }
          >
            Test
          </Button>
          <Button variant="destructive-outline" onClick={() => setAsking(true)}>
            Remove…
          </Button>
        </div>
      </form>
      {said && <p role="status">{said}</p>}
      {problem && (
        <p role="alert" className="text-destructive">
          {problem}
        </p>
      )}
      <Dialog open={asking} onOpenChange={setAsking}>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle className="font-semibold">Remove {provider.name}?</DialogTitle>
          <p className="my-3">Its key is deleted from your keychain. Tasks that used it keep their history.</p>
          <div className="flex gap-2">
            <Button
              variant="destructive"
              onClick={() => {
                setAsking(false);
                void attempt(async () => void (await call("delete_provider", { provider_id: provider.id })));
              }}
            >
              Remove
            </Button>
            <Button variant="outline" onClick={() => setAsking(false)}>
              Cancel
            </Button>
          </div>
        </DialogContent>
      </Dialog>
    </section>
  );
}
