import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { CommandsForm } from "../../components/commands-form";
import { ProviderForm } from "../../components/provider-form";
import { EngineError } from "../../lib/engine";
import { folderProblem, sentTo, step, testProblem } from "./steps";

const engine = (code: ConstructorParameters<typeof EngineError>[0]) => new EngineError(code, "message", null);
const provider = { id: "p", name: "Anthropic", base_url: "https://api.anthropic.com", default_model: "m" };

it("the_steps_lead_to_a_project", () => {
  const ready = { git: true, providers: [], folder: null };
  expect(step({ ...ready, git: false })).toBe("git");
  expect(step(ready)).toBe("provider");
  // A provider that was saved but has no model yet was not finished.
  expect(step({ ...ready, providers: [{ ...provider, default_model: null }] })).toBe("provider");
  expect(step({ ...ready, providers: [provider] })).toBe("folder");
  expect(step({ ...ready, providers: [provider], folder: "/code/my-app" })).toBe("commands");
});

it("closing_halfway_comes_back_to_the_same_step", () => {
  // The step is worked out from what is saved, so nothing else has to be remembered.
  const left = { git: true, providers: [provider], folder: "/code/my-app" };
  expect(step(left)).toBe(step(JSON.parse(JSON.stringify(left))));
});

describe("a problem with the provider", () => {
  it("a_refused_key_says_so_and_keeps_the_form", () => {
    expect(testProblem("anthropic", engine("provider_auth"))).toContain("refused this key");
    // The form is still there, and no saved key is ever put back into it.
    const form = renderToStaticMarkup(<ProviderForm unfinished={provider} onDone={() => {}} />);
    expect(form).toContain('type="password"');
    expect(form).toContain('value=""');
  });

  it("ollama_without_a_model_explains_what_to_do", () => {
    expect(testProblem("ollama", engine("provider_rejected"))).toContain("ollama pull");
  });

  it("ollama_not_running_explains_what_to_do", () => {
    expect(testProblem("ollama", engine("provider_unavailable"))).toContain("Start Ollama");
  });
});

it.each([
  ["not_a_repository", "git init"],
  ["no_commits", "commit"],
  ["git_missing", "Install Git"],
] as const)("a folder with %s says what to do", (code, part) => {
  expect(folderProblem(engine(code))).toContain(part);
});

it("the_last_step_names_where_code_is_sent", () => {
  expect(sentTo(provider)).toBe("Your code is sent to Anthropic while a task runs.");
  const local = { ...provider, name: "Ollama", base_url: "http://localhost:11434/v1" };
  expect(sentTo(local)).toBe("Nothing leaves this computer.");
  const form = renderToStaticMarkup(<CommandsForm setup="npm ci" checks={[]} provider={provider} onSave={() => {}} />);
  expect(form).toContain("without asking again");
  expect(form).toContain("sent to Anthropic");
  expect(form).toContain('value="npm ci"');
});
