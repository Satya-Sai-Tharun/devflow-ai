// What the first start shows. It follows from what is saved, so closing halfway
// and coming back lands on the same step.
import type { EngineError } from "../../lib/engine";
import type { Provider } from "../../lib/engine-types";

export type Step = "git" | "provider" | "folder" | "commands";

export function step(known: {
  git: boolean;
  providers: Pick<Provider, "default_model">[];
  folder: string | null;
}): Step {
  if (!known.git) return "git";
  if (!known.providers.some((provider) => provider.default_model)) return "provider";
  return known.folder ? "commands" : "folder";
}

/** What to say when a provider does not answer the test. */
export function testProblem(preset: string, error: EngineError): string {
  if (error.code === "provider_auth") return "The provider refused this key. Check it and enter it again.";
  if (preset === "ollama" && error.code === "provider_unavailable") {
    return "Ollama is not answering. Start Ollama, then test again.";
  }
  if (preset === "ollama" && error.code === "provider_rejected") {
    return "Ollama has no model yet. Download one, for example with: ollama pull qwen3:8b. Then test again.";
  }
  return error.message;
}

/** What to say when a folder cannot be used. */
export function folderProblem(error: EngineError): string {
  switch (error.code) {
    case "not_a_repository":
      return "This folder is not a Git repository. Run git init in it, add your files and commit once.";
    case "no_commits":
      return "This repository has no commit yet. Make one commit, then choose it again.";
    case "git_missing":
      return "Git was not found. Install Git, then choose the folder again.";
    default:
      return error.message;
  }
}

/** Whether the code leaves this computer, and to whom. */
export function sentTo(provider: Pick<Provider, "name" | "base_url">): string {
  const host = URL.canParse(provider.base_url) ? new URL(provider.base_url).hostname : "";
  return ["localhost", "127.0.0.1", "[::1]"].includes(host)
    ? "Nothing leaves this computer."
    : `Your code is sent to ${provider.name} while a task runs.`;
}
