// Pure data model, parsing, grouping, filtering, and shell helpers for the Patchbay Herdr mod.
// No Herdr or GPUI imports here so unit tests run directly in Node.

export const NOT_RUN = -1;
export const KINDS = ["skills", "agents", "instructions", "servers"];
export const SCOPES = ["all", "project", "global"];

// Resolves the `patchbay` binary across PATH and standard macOS install locations.
export const FIND_PATCHBAY = `
find_patchbay() {
  if command -v patchbay >/dev/null 2>&1; then
    command -v patchbay
    return 0
  fi
  for p in \
    "/Applications/Patchbay.app/Contents/MacOS/patchbay" \
    "$HOME/Applications/Patchbay.app/Contents/MacOS/patchbay" \
    "/opt/homebrew/bin/patchbay" \
    "/usr/local/bin/patchbay" \
    "$HOME/.local/bin/patchbay"
  do
    if [ -x "$p" ]; then
      printf '%s\\n' "$p"
      return 0
    fi
  done
  return 127
}
`;

// Resolves the active space's project root from $1: prefers an ancestor with .agents/skills,
// skills-lock.json, or .git, falling back to $1 itself; returns exit 1 when $1 is $HOME or /.
export const FIND_PROJECT_SCRIPT = `
d="$1"
[ -n "$d" ] || exit 1
[ -d "$d" ] || exit 1
home_real="$(cd "$HOME" 2>/dev/null && pwd -P)"
cur="$(cd "$d" 2>/dev/null && pwd -P)" || exit 1
[ "$cur" = "/" ] || [ "$cur" = "$home_real" ] && exit 1
start="$cur"
git_root=""
while [ -n "$cur" ] && [ "$cur" != "/" ] && [ "$cur" != "$home_real" ]; do
  if [ -d "$cur/.agents/skills" ] || [ -f "$cur/skills-lock.json" ]; then
    printf '%s\\n' "$cur"
    exit 0
  fi
  if [ -z "$git_root" ] && [ -e "$cur/.git" ]; then
    git_root="$cur"
  fi
  parent="$(dirname "$cur")"
  [ "$parent" = "$cur" ] && break
  cur="$parent"
done
if [ -n "$git_root" ]; then
  printf '%s\\n' "$git_root"
else
  printf '%s\\n' "$start"
fi
exit 0
`;

// Reads up to 60 KiB of a UTF-8 file at $1 for inline preview.
export const READ_PREVIEW_SCRIPT = `
p="$1"
[ -f "$p" ] || exit 2
head -c 61440 "$p"
`;

export function parseJSON(text) {
  if (!text || typeof text !== "string") return null;
  const trimmed = text.trim();
  if (!trimmed) return null;
  try {
    return JSON.parse(trimmed);
  } catch {
    // Some commands may print a leading status line before the JSON payload; find the first { or [.
    const obj = trimmed.indexOf("{");
    const arr = trimmed.indexOf("[");
    let start = -1;
    if (obj >= 0 && arr >= 0) start = Math.min(obj, arr);
    else start = Math.max(obj, arr);
    if (start <= 0) return null;
    try {
      return JSON.parse(trimmed.slice(start));
    } catch {
      return null;
    }
  }
}

export function lastLine(text) {
  if (!text) return "";
  const lines = String(text)
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  return lines.length ? lines[lines.length - 1] : "";
}

export function failure(result, fallback) {
  const err = lastLine(result?.stderr) || lastLine(result?.stdout);
  return err || `${fallback} failed (exit ${result?.code ?? "?"})`;
}

export function parseVersion(stdout) {
  const m = String(stdout ?? "").match(/patchbay\s+([^\s]+)/i);
  return m ? m[1] : null;
}

// Normalizes gateway server status objects from `/patchbay/status` JSON.
export function describeServerStatus(status) {
  if (!status) return { key: "idle", label: "Idle", attention: false };
  if (typeof status === "string") {
    const lower = status.toLowerCase();
    if (lower === "running") return { key: "running", label: "Running", attention: false };
    if (lower === "starting") return { key: "starting", label: "Starting", attention: false };
    if (lower === "off") return { key: "off", label: "Off", attention: false };
    if (lower === "needssignin" || lower === "needs_sign_in") {
      return { key: "needs_sign_in", label: "Needs sign-in", attention: true };
    }
    return { key: lower, label: status, attention: false };
  }
  if (typeof status === "object") {
    if (status.NeedsSecret || status.needs_secret) {
      const secrets = status.NeedsSecret?.secrets ?? status.needs_secret?.secrets ?? [];
      const names = secrets.map((s) => s.prompt || s.account).filter(Boolean);
      return {
        key: "needs_secret",
        label: names.length ? `Needs ${names.join(", ")}` : "Needs key",
        attention: true,
        secrets,
      };
    }
    if (status.Failed || status.failed) {
      const reason = status.Failed?.reason ?? status.failed?.reason ?? "failed";
      return { key: "failed", label: `Failed: ${reason}`, attention: true };
    }
    if ("NeedsSignIn" in status || "needs_sign_in" in status) {
      return { key: "needs_sign_in", label: "Needs sign-in", attention: true };
    }
  }
  return { key: "idle", label: "Idle", attention: false };
}

// Builds a unified list of Library rows across skills (global + project), agents, instructions, and servers.
// `approved` maps item.id -> { hash, at }; an approval only clears findings while item.hash matches.
export function buildItems(state, approved = {}) {
  const items = [];
  const updates = state?.updates ?? {};
  const audits = state?.audits ?? {};

  const auditMap = (list) => {
    const map = new Map();
    for (const entry of list ?? []) {
      if (entry?.name) map.set(entry.name, entry.findings ?? []);
    }
    return map;
  };
  const updateMap = (obj) => {
    const map = new Map();
    for (const entry of obj?.updates ?? []) {
      if (entry?.name) map.set(entry.name, entry);
    }
    return map;
  };

  const addSkills = (scope, list) => {
    const uMap = updateMap(updates[`skills:${scope}`]);
    const aMap = auditMap(audits[`skills:${scope}`]);
    for (const s of list ?? []) {
      const id = `skills:${scope}:${s.folder || s.name}`;
      const update = uMap.get(s.name) ?? null;
      const findings = aMap.get(s.name) ?? [];
      const hash = s.hash || null;
      const isApproved = Boolean(findings.length > 0 && hash && approved?.[id]?.hash === hash);
      items.push({
        id,
        kind: "skills",
        scope,
        name: s.name,
        folder: s.folder || s.name,
        description: s.description || "",
        source: s.source || null,
        managed: Boolean(s.managed),
        hash,
        approved: isApproved,
        path: s.path || null,
        clients: s.clients ?? [],
        update,
        findings,
        state: rowState({ findings, update, approved: isApproved }),
      });
    }
  };

  addSkills("global", state?.skillsGlobal);
  if (state?.project) addSkills("project", state?.skillsProject);

  const addDefinitions = (kind, list) => {
    const uMap = updateMap(updates[kind]);
    const aMap = auditMap(audits[kind]);
    for (const d of list ?? []) {
      const id = `${kind}:global:${d.name}`;
      const update = uMap.get(d.name) ?? null;
      const findings = aMap.get(d.name) ?? [];
      const paths = d.paths ?? [];
      const hash = d.hash || null;
      const isApproved = Boolean(findings.length > 0 && hash && approved?.[id]?.hash === hash);
      items.push({
        id,
        kind,
        scope: "global",
        name: d.name,
        description: d.description || "",
        source: d.source || null,
        managed: Boolean(d.managed),
        hash,
        approved: isApproved,
        path: paths[0] || null,
        paths,
        update,
        findings,
        state: rowState({ findings, update, approved: isApproved }),
      });
    }
  };

  addDefinitions("agents", state?.agents);
  addDefinitions("instructions", state?.instructions);

  for (const srv of state?.status?.servers ?? []) {
    const st = describeServerStatus(srv.status);
    const toolCount = Array.isArray(srv.tools) ? srv.tools.length : 0;
    items.push({
      id: `servers:global:${srv.name}`,
      kind: "servers",
      scope: "global",
      name: srv.name,
      description: srv.target || "",
      source: srv.layer || null,
      managed: true,
      path: state?.status?.manifest || null,
      serverStatus: st,
      toolCount,
      rawServer: srv,
      findings: [],
      update: null,
      state: st.attention ? "attention" : st.key === "off" ? "disabled" : "ready",
    });
  }

  return items;
}

export function rowState({ findings = [], update = null, approved = false }) {
  if (findings.length > 0 && !approved) return "attention";
  if (update) return "update";
  return "ready";
}

export function slugifyName(name) {
  return String(name ?? "")
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[.-]+|[.-]+$/g, "");
}

export function starterMarkdown(kind, name, description = "") {
  const slug = slugifyName(name) || "new-item";
  const desc = String(description ?? "").trim() || `Describe what ${slug} does.`;
  if (kind === "skills") {
    return `---\nname: ${slug}\ndescription: ${desc}\n---\n\n# ${slug}\n\nWrite instructions for agents using this skill.\n`;
  }
  if (kind === "agents") {
    return `---\nname: ${slug}\ndescription: ${desc}\n---\n\nYou are ${slug}. Describe your role, rules, and output format.\n`;
  }
  return `# ${slug}\n\n${desc}\n`;
}

export function filterItems(items, { kind = "skills", scope = "all", query = "" } = {}) {
  const q = String(query ?? "").trim().toLowerCase();
  return items.filter((item) => {
    if (kind && item.kind !== kind) return false;
    if (kind === "skills" && scope !== "all" && item.scope !== scope) return false;
    if (!q) return true;
    const hay = `${item.name} ${item.description ?? ""} ${item.source ?? ""}`.toLowerCase();
    return hay.includes(q);
  });
}

const GROUP_ORDER = [
  { key: "attention", label: "Needs attention" },
  { key: "update", label: "Updates available" },
  { key: "ready", label: "Ready" },
  { key: "disabled", label: "Off" },
];

export function groupItems(items) {
  const buckets = new Map();
  for (const g of GROUP_ORDER) buckets.set(g.key, []);
  for (const item of items) {
    const key = buckets.has(item.state) ? item.state : "ready";
    buckets.get(key).push(item);
  }
  return GROUP_ORDER.map((g) => ({
    key: g.key,
    label: g.label,
    items: buckets.get(g.key),
  })).filter((g) => g.items.length > 0);
}

export function counts(state, items) {
  const all = items ?? buildItems(state);
  const byKind = { skills: 0, agents: 0, instructions: 0, servers: 0 };
  let attention = 0;
  let updates = 0;
  for (const item of all) {
    if (item.kind in byKind) byKind[item.kind] += 1;
    if (item.state === "attention") attention += 1;
    if (item.state === "update") updates += 1;
  }
  const clients = state?.clients ?? [];
  const connectedClients = clients.filter((c) => c.state === "connected").length;
  const teams = state?.teams ?? [];
  const pendingTeams = (state?.teamChecks ?? []).filter((t) => t.state === "pending").length;
  return {
    ...byKind,
    clients: clients.length,
    connectedClients,
    teams: teams.length,
    pendingTeams,
    attention,
    updates,
  };
}

export function overviewVerdict(state, summary) {
  if (state?.missingBinary) {
    return {
      tone: "error",
      title: "Patchbay CLI not found",
      detail: "Install Patchbay (brew install --cask phin-tech/tap/patchbay) so `patchbay` is on PATH.",
    };
  }
  if (state?.loading && !state?.loadedOnce) {
    return { tone: "working", title: "Loading Patchbay…", detail: "Reading servers, skills, agents, instructions, clients and teams." };
  }
  const issues = [];
  if (summary.attention > 0) issues.push(`${summary.attention} need attention`);
  if (summary.updates > 0) issues.push(`${summary.updates} update${summary.updates === 1 ? "" : "s"} waiting`);
  if (summary.pendingTeams > 0) issues.push(`${summary.pendingTeams} team${summary.pendingTeams === 1 ? "" : "s"} changed`);
  if (state?.gatewayOffline) issues.push("gateway offline");

  if (issues.length > 0) {
    return {
      tone: summary.attention > 0 || state?.gatewayOffline ? "warn" : "info",
      title: issues.join(" · "),
      detail: state?.gatewayOffline
        ? "Open Patchbay or run `patchbay serve` to inspect live MCP servers."
        : "Review items below or run an update.",
    };
  }
  return {
    tone: "ok",
    title: "Everything is ready",
    detail: `${summary.skills} skills · ${summary.agents} agents · ${summary.instructions} instructions · ${summary.servers} servers`,
  };
}

// Splits leading YAML frontmatter (`---\n...\n---`) from Markdown body so Markdown parsers
// don't render the frontmatter block as a giant Setext H2 heading.
export function splitFrontmatter(text) {
  const raw = String(text ?? "");
  const match = raw.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)([\s\S]*)$/);
  if (!match) return { meta: [], body: raw.trim() };
  const meta = [];
  let current = null;
  for (const line of match[1].split(/\r?\n/)) {
    const kv = line.match(/^([A-Za-z0-9_-]+)\s*:\s*(.*)$/);
    if (kv) {
      current = { key: kv[1].trim(), value: kv[2].trim().replace(/^["']|["']$/g, "") };
      meta.push(current);
    } else if (current && /^\s+/.test(line) && line.trim()) {
      current.value = current.value ? `${current.value} ${line.trim()}` : line.trim();
    }
  }
  return { meta: meta.filter((m) => m.value), body: match[2].trim() };
}

// Redacts token/secret/key values in previewed text so secrets are never shown in plain text.
export function redactSecrets(text) {
  if (!text) return "";
  return String(text).replace(
    /((?:token|secret|api[_-]?key|password|authorization)\s*[:=]\s*["']?)([^\s"',}]+)/gi,
    "$1••••••••"
  );
}

export function auditPromptForAgent(item) {
  const target = item.path ? `${item.name} (${item.path})` : item.name;
  const lines = [
    `Please audit the Patchbay ${item.kind.replace(/s$/, "")} "${target}" before I rely on it.`,
  ];
  if (item.findings && item.findings.length > 0) {
    lines.push("Patchbay's audit flagged:");
    for (const f of item.findings.slice(0, 8)) {
      lines.push(`- [${f.severity}] ${f.message} (${f.place || f.file})${f.excerpt ? `: ${f.excerpt}` : ""}`);
    }
  }
  lines.push("Inspect the files, explain any risks, and tell me whether it is safe to keep or update.");
  return lines.join("\n");
}

// Chooses a contextual monochrome icon name for a Library item so lists scan faster.
export function itemIcon(item) {
  if (!item) return "code";
  if (item.kind === "servers") return "server";
  if (item.kind === "agents") return "bot";
  if (item.kind === "instructions") return "book";
  const hay = `${item.name ?? ""} ${item.description ?? ""}`.toLowerCase();
  if (/observab|metric|telemetry|monitor|trace|chart|billing|cost/.test(hay)) return "chart";
  if (/postgres|database|sqlite|dynamo|redis|sql|storage|aurora/.test(hay)) return "database";
  if (/aws|bedrock|cloud|lambda|eks|ecs|sagemaker|cdk|iam|serverless/.test(hay)) return "cloud";
  if (/design|animate|impeccable|hig|apple|swift|macos|ui|ux|lottie|motion|feel/.test(hay)) return "spark";
  if (/security|audit|auth|shield|guard|review/.test(hay)) return "shield";
  return "code";
}

// Origin metadata badge label for Ready cards: Local, External, or null.
export function originBadge(item) {
  if (!item || item.kind === "servers") return null;
  if (item.scope === "project" || !item.managed || !item.source) return "Local";
  if (item.source.startsWith("/") || item.source.startsWith(".")) return "Local";
  return "External";
}

export function ago(timestampMs) {
  if (!timestampMs) return "";
  const sec = Math.max(0, Math.floor((Date.now() - timestampMs) / 1000));
  if (sec < 5) return "just now";
  if (sec < 60) return `${sec}s ago`;
  const min = Math.floor(sec / 60);
  if (min < 60) return `${min}m ago`;
  return `${Math.floor(min / 60)}h ago`;
}
