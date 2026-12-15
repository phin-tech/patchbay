// Reads Patchbay state (servers, clients, skills, agents, instructions, teams, checks, audits, previews)
// via `patchbay ... --json`. No GPUI or Herdr imports so it can be tested against fake runners.

import {
  FIND_PROJECT_SCRIPT,
  READ_PREVIEW_SCRIPT,
  parseJSON,
  parseVersion,
  failure,
  redactSecrets,
} from "./model.js";

export async function findProject(io, on, folders) {
  for (const folder of folders ?? []) {
    if (!folder) continue;
    const r = await io.sh(FIND_PROJECT_SCRIPT, [folder], { on });
    if (r.code === 0 && r.stdout.trim()) return r.stdout.trim();
  }
  return null;
}

export async function loadSnapshot(io, on, project, progress = () => {}) {
  const out = {
    version: null,
    missingBinary: false,
    gatewayOffline: false,
    status: null,
    clients: [],
    skillsGlobal: [],
    skillsProject: [],
    agents: [],
    instructions: [],
    teams: [],
    approvals: {},
    errors: {},
  };

  const versionRes = await io.run(["--version"], { on });
  if (versionRes.code === 127) {
    out.missingBinary = true;
    progress({ ...out });
    return out;
  }
  out.version = parseVersion(versionRes.stdout);

  const tasks = [
    ["status", () => io.run(["status", "--json"], { on })],
    ["clients", () => io.run(["clients", "--json"], { on })],
    ["skillsGlobal", () => io.run(["skills", "list", "--json"], { on })],
    ["agents", () => io.run(["agents", "list", "--json"], { on })],
    ["instructions", () => io.run(["instructions", "list", "--json"], { on })],
    ["teams", () => io.run(["teams", "list", "--json"], { on })],
    ["approvals", () => io.run(["audit", "approvals", "--json"], { on })],
  ];
  if (project) {
    tasks.push(["skillsProject", () => io.run(["skills", "list", "--project", "--json"], { on, cwd: project })]);
  }

  await Promise.all(
    tasks.map(async ([key, runFn]) => {
      try {
        const r = await runFn();
        if (r.code === 127) {
          out.missingBinary = true;
          return;
        }
        if (key === "status" && r.code !== 0) {
          out.gatewayOffline = true;
          out.status = { servers: [], problems: [] };
          return;
        }
        const parsed = parseJSON(r.stdout);
        if (r.code !== 0 || parsed == null) {
          out.errors[key] = failure(r, `patchbay ${key}`);
          return;
        }
        out[key] = parsed;
      } catch (err) {
        out.errors[key] = String(err?.message ?? err);
      } finally {
        progress({ ...out, errors: { ...out.errors } });
      }
    })
  );

  return out;
}

export async function loadChecks(io, on, project) {
  const updates = {};
  let teamChecks = [];
  const runs = [
    ["skills:global", () => io.job(["skills", "check", "--json"], { on })],
    ["agents", () => io.job(["agents", "check", "--json"], { on })],
    ["instructions", () => io.job(["instructions", "check", "--json"], { on })],
    ["teams", () => io.job(["teams", "check", "--json"], { on })],
  ];
  if (project) {
    runs.push(["skills:project", () => io.job(["skills", "check", "--project", "--json"], { on, cwd: project })]);
  }

  await Promise.all(
    runs.map(async ([key, fn]) => {
      const r = await fn();
      const parsed = parseJSON(r.stdout);
      if (r.code !== 0 || parsed == null) return;
      if (key === "teams") {
        teamChecks = Array.isArray(parsed) ? parsed : [];
      } else {
        updates[key] = parsed;
      }
    })
  );

  return { updates, teamChecks };
}

export async function loadAudits(io, on, project) {
  const audits = {};
  const runs = [
    ["skills:global", () => io.run(["skills", "audit", "--json"], { on })],
    ["agents", () => io.run(["agents", "audit", "--json"], { on })],
    ["instructions", () => io.run(["instructions", "audit", "--json"], { on })],
  ];
  if (project) {
    runs.push(["skills:project", () => io.run(["skills", "audit", "--project", "--json"], { on, cwd: project })]);
  }

  await Promise.all(
    runs.map(async ([key, fn]) => {
      const r = await fn();
      const parsed = parseJSON(r.stdout);
      if (r.code === 0 && Array.isArray(parsed)) audits[key] = parsed;
    })
  );

  return audits;
}

export async function loadPreview(io, on, item) {
  if (!item) return null;
  if (item.kind === "servers") {
    const srv = item.rawServer ?? {};
    const tools = Array.isArray(srv.tools) ? srv.tools.map((t) => t.name || t).filter(Boolean) : [];
    const lines = [
      `# ${item.name}`,
      "",
      `- **Status:** ${item.serverStatus?.label ?? "Unknown"}`,
      srv.target ? `- **Target:** \`${srv.target}\`` : null,
      srv.layer ? `- **Layer:** ${srv.layer}` : null,
      `- **Tools:** ${tools.length}`,
    ].filter(Boolean);
    if (tools.length > 0) {
      lines.push("", "## Tools", ...tools.slice(0, 40).map((t) => `- \`${t}\``));
      if (tools.length > 40) lines.push(`- … and ${tools.length - 40} more`);
    }
    return { text: redactSecrets(lines.join("\n")) };
  }

  if (!item.path) {
    return { error: "No file path recorded for this item." };
  }
  const r = await io.sh(READ_PREVIEW_SCRIPT, [item.path], { on });
  if (r.code !== 0) {
    return { error: failure(r, `read ${item.path}`) };
  }
  return { text: redactSecrets(r.stdout), path: item.path };
}
