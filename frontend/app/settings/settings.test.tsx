import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { move } from "../../components/commands-form";
import { ProviderCard } from "../../components/provider-card";
import { SidebarView } from "../../components/sidebar";
import { EngineError } from "../../lib/engine";
import type { ProviderView } from "../../lib/engine-types";
import { MovedFolder, RemoveText, Rules } from "../project/parts";
import { dollars, keyNeeded, microusd } from "./values";

const provider: ProviderView = {
  id: "p",
  kind: "anthropic",
  name: "Anthropic",
  base_url: "https://api.anthropic.com",
  needs_key: true,
  has_key: true,
  default_model: "m",
  last_checked_at: null,
  last_check_error: null,
  created_at: 0,
};

it("projects_show_how_many_tasks_wait", () => {
  const html = renderToStaticMarkup(
    <SidebarView
      path="/"
      chosen="a"
      projects={[
        { id: "a", name: "my-app", waiting: 2 },
        { id: "b", name: "website", waiting: 0 },
      ]}
    />,
  );
  expect(html).toContain("2 tasks need you");
  expect(html.match(/need you/g)).toHaveLength(1);
  expect(html).toContain("Open project");
  expect(html).toContain("Settings");
});

it("commands_can_be_added_moved_and_removed", () => {
  expect(move(["a", "b", "c"], 2, -1)).toEqual(["a", "c", "b"]);
  expect(move(["a", "b"], 0, -1)).toEqual(["a", "b"]);
  expect(move(["a", "b"], 1, 1)).toEqual(["a", "b"]);
});

it("an_always_allowed_command_can_be_removed", () => {
  const rule = { id: "r", project_id: "a", command: "make lint", created_at: 0 };
  const html = renderToStaticMarkup(<Rules rules={[rule]} onRemove={() => {}} />);
  expect(html).toContain("make lint");
  expect(html).toContain('aria-label="Stop always allowing make lint"');
});

describe("keys", () => {
  it("replacing_a_key_never_shows_the_old_one", () => {
    const html = renderToStaticMarkup(<ProviderCard provider={provider} onChanged={() => {}} />);
    expect(html).toContain("A key is stored");
    expect(html).toContain('value=""');
    expect(html).toContain('type="password"');
  });

  it("changing_the_address_asks_for_the_key", () => {
    expect(keyNeeded(provider, provider.base_url, "")).toBe(false);
    expect(keyNeeded(provider, "https://api.anthropic.com/v2", "")).toBe(false);
    expect(keyNeeded(provider, "https://elsewhere.example", "")).toBe(true);
    expect(keyNeeded(provider, "https://elsewhere.example", "sk")).toBe(false);
    expect(keyNeeded({ ...provider, needs_key: false }, "https://elsewhere.example", "")).toBe(false);
  });
});

it("removing_a_project_says_what_is_kept", () => {
  expect(renderToStaticMarkup(<RemoveText name="my-app" />)).toContain("Your folder is not changed.");
});

it("a_moved_folder_is_reported_and_can_be_chosen_again", () => {
  const html = renderToStaticMarkup(
    <MovedFolder error={new EngineError("invalid_input", "This folder cannot be read.", null)} onChoose={() => {}} />,
  );
  expect(html).toContain('role="alert"');
  expect(html).toContain("Choose the folder again");
});

it("money is typed in dollars", () => {
  expect(microusd("2.50")).toBe(2_500_000);
  expect(microusd("")).toBeNull();
  expect(microusd("-1")).toBeUndefined();
  expect(dollars(2_000_000)).toBe("2.00");
});
