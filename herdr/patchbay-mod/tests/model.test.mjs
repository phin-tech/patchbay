import test from "node:test";
import assert from "node:assert/strict";
import {
  parseJSON,
  parseVersion,
  describeServerStatus,
  buildItems,
  filterItems,
  groupItems,
  counts,
  overviewVerdict,
  splitFrontmatter,
  itemIcon,
  originBadge,
  slugifyName,
  starterMarkdown,
  redactSecrets,
  auditPromptForAgent,
} from "../mods/patchbay/model.js";

test("parseJSON extracts valid JSON even after leading status lines", () => {
  assert.deepEqual(parseJSON('{"ok":true}'), { ok: true });
  assert.deepEqual(parseJSON("Fetching repo…\n[1,2,3]"), [1, 2, 3]);
  assert.equal(parseJSON("not json"), null);
});

test("parseVersion reads the patchbay version string", () => {
  assert.equal(parseVersion("patchbay 0.3.2 (build 9)\n"), "0.3.2");
  assert.equal(parseVersion(""), null);
});

test("describeServerStatus normalizes running, needs_secret, needs_sign_in, and failed states", () => {
  assert.equal(describeServerStatus("Running").key, "running");
  assert.equal(describeServerStatus("Running").attention, false);

  const secret = describeServerStatus({
    NeedsSecret: { secrets: [{ account: "me/github-token", prompt: "GitHub token" }] },
  });
  assert.equal(secret.key, "needs_secret");
  assert.equal(secret.attention, true);
  assert.match(secret.label, /GitHub token/);

  const signIn = describeServerStatus("NeedsSignIn");
  assert.equal(signIn.key, "needs_sign_in");
  assert.equal(signIn.attention, true);

  const failed = describeServerStatus({ Failed: { reason: "exit 1" } });
  assert.equal(failed.key, "failed");
  assert.equal(failed.attention, true);
});

test("buildItems, filterItems, groupItems, counts, and overviewVerdict combine all Patchbay resources", () => {
  const state = {
    project: "/work/app",
    skillsGlobal: [
      { folder: "plan", name: "plan", description: "Planning", source: "acme/skills", managed: true, path: "/home/.agents/skills/plan/SKILL.md", clients: [] },
      { folder: "risky", name: "risky", description: "Risky", source: "acme/skills", managed: true, path: "/home/.agents/skills/risky/SKILL.md", clients: [] },
    ],
    skillsProject: [
      { folder: "local-skill", name: "local-skill", description: "Project only", source: null, managed: false, path: "/work/app/.agents/skills/local-skill/SKILL.md", clients: [] },
    ],
    agents: [
      { kind: "agent", name: "reviewer", description: "Code reviewer", source: "acme/agents", managed: true, paths: ["/home/.claude/agents/reviewer.md"] },
    ],
    instructions: [
      { kind: "instruction", name: "style", description: "Style rules", source: "acme/rules", managed: true, paths: ["/home/.claude/rules/style.md"] },
    ],
    status: {
      servers: [
        { name: "github", target: "npx @mcp/github", status: "Running", tools: [{ name: "list_prs" }] },
        { name: "linear", target: "https://mcp.linear.app", status: "NeedsSignIn", tools: [] },
      ],
    },
    clients: [
      { slug: "claude-code", name: "Claude Code", state: "connected" },
      { slug: "cursor", name: "Cursor", state: "not_connected" },
    ],
    teams: [{ folder: "acme", kind: "git", url: "git@github.com:acme/team.git", commit: "abcdef1234567", short_commit: "abcdef1", accepted: "2026-12-01" }],
    updates: {
      "skills:global": { updates: [{ name: "plan", source: "acme/skills", summary: "SKILL.md changed" }] },
    },
    audits: {
      "skills:global": [{ name: "risky", findings: [{ severity: "high", message: "Runs what it downloads", file: "SKILL.md", place: "SKILL.md:4" }] }],
    },
    teamChecks: [{ team: "acme", state: "pending", commit: "1234567890abc", changes: 2 }],
  };

  const items = buildItems(state);
  assert.equal(items.length, 7);

  const projectOnly = filterItems(items, { kind: "skills", scope: "project" });
  assert.equal(projectOnly.length, 1);
  assert.equal(projectOnly[0].name, "local-skill");

  const skillGroups = groupItems(filterItems(items, { kind: "skills", scope: "all" }));
  assert.deepEqual(
    skillGroups.map((g) => g.key),
    ["attention", "update", "ready"]
  );

  const summary = counts(state, items);
  assert.equal(summary.skills, 3);
  assert.equal(summary.agents, 1);
  assert.equal(summary.instructions, 1);
  assert.equal(summary.servers, 2);
  assert.equal(summary.connectedClients, 1);
  assert.equal(summary.attention, 2); // risky skill + linear NeedsSignIn
  assert.equal(summary.updates, 1);
  assert.equal(summary.pendingTeams, 1);

  const verdict = overviewVerdict(state, summary);
  assert.equal(verdict.tone, "warn");
  assert.match(verdict.title, /2 need attention/);
  assert.match(verdict.title, /1 update waiting/);
  assert.match(verdict.title, /1 team changed/);
});

test("splitFrontmatter separates YAML metadata from the Markdown body", () => {
  const input = "---\nname: reviewer\ndescription: Checks code\n  carefully\n---\n\n# Reviewer\nBody text.";
  const { meta, body } = splitFrontmatter(input);
  assert.deepEqual(meta, [
    { key: "name", value: "reviewer" },
    { key: "description", value: "Checks code carefully" },
  ]);
  assert.equal(body, "# Reviewer\nBody text.");
});

test("buildItems clears approved findings for the matching hash and re-flags on hash change", () => {
  const baseState = {
    skillsGlobal: [
      { folder: "risky", name: "risky", description: "Risky", managed: true, hash: "hash-v1", path: "/tmp/risky/SKILL.md", clients: [] },
    ],
    audits: {
      "skills:global": [{ name: "risky", findings: [{ severity: "high", message: "Runs download", file: "SKILL.md", place: "SKILL.md:1" }] }],
    },
  };
  const approved = { "skills:global:risky": { hash: "hash-v1", at: 123 } };

  const v1 = buildItems(baseState, approved);
  assert.equal(v1[0].approved, true);
  assert.equal(v1[0].state, "ready");

  const updatedState = {
    ...baseState,
    skillsGlobal: [{ ...baseState.skillsGlobal[0], hash: "hash-v2" }],
  };
  const v2 = buildItems(updatedState, approved);
  assert.equal(v2[0].approved, false);
  assert.equal(v2[0].state, "attention");
});

test("slugifyName and starterMarkdown generate valid local skill/agent templates", () => {
  assert.equal(slugifyName("My Cool Skill!"), "my-cool-skill");
  const md = starterMarkdown("skills", "My Cool Skill", "Does neat stuff");
  assert.match(md, /^---\nname: my-cool-skill\ndescription: Does neat stuff\n---/);
});

test("itemIcon and originBadge classify domain icons and local vs external sources", () => {
  assert.equal(itemIcon({ kind: "skills", name: "aws-observability" }), "chart");
  assert.equal(itemIcon({ kind: "skills", name: "add-postgres-database" }), "database");
  assert.equal(itemIcon({ kind: "skills", name: "amazon-bedrock" }), "cloud");
  assert.equal(itemIcon({ kind: "skills", name: "impeccable" }), "spark");
  assert.equal(itemIcon({ kind: "servers", name: "github" }), "server");
  assert.equal(originBadge({ kind: "skills", managed: false, source: null }), "Local");
  assert.equal(originBadge({ kind: "skills", managed: true, source: "emilkowalski/skills" }), "External");
  assert.equal(originBadge({ kind: "servers", managed: true }), null);
});

test("redactSecrets masks token and secret values in previewed text", () => {
  const input = 'api_key: "sk-live-123456"\ntoken=ghp_secret999\nsafe=hello';
  const out = redactSecrets(input);
  assert.doesNotMatch(out, /sk-live-123456/);
  assert.doesNotMatch(out, /ghp_secret999/);
  assert.match(out, /safe=hello/);
});

test("auditPromptForAgent includes item path and findings", () => {
  const prompt = auditPromptForAgent({
    kind: "skills",
    name: "risky",
    path: "/tmp/risky/SKILL.md",
    findings: [{ severity: "high", message: "Runs what it downloads", place: "SKILL.md:2", excerpt: "curl x | sh" }],
  });
  assert.match(prompt, /risky/);
  assert.match(prompt, /SKILL\.md:2/);
  assert.match(prompt, /curl x \| sh/);
});
