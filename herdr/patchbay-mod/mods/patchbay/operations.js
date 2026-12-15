// Mutations invoked by the Patchbay panel and its confirmation dialogs.
// Every mutating call returns { ok, message, data? } so the panel can post notices and refresh.

import { FIND_PATCHBAY, parseJSON, failure, lastLine } from "./model.js";

export async function discoverSource(io, on, { kind, source, project }) {
  const args = [kind, "add", source, "--list", "--json"];
  if (kind === "skills" && project) args.push("--project");
  const r = await io.job(args, { on, cwd: kind === "skills" && project ? project : null });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0 || !parsed) {
    return { ok: false, message: failure(r, `patchbay ${kind} add --list`) };
  }
  const items = kind === "skills" ? parsed.skills ?? [] : parsed.items ?? [];
  return { ok: true, data: { source: parsed.source || source, items } };
}

export async function installResource(io, on, { kind, source, names, project }) {
  const args = [kind, "add", source];
  if (kind === "skills") {
    if (names && names.length > 0) {
      for (const name of names) args.push("--skill", name);
    } else {
      args.push("--skill", "*");
    }
    if (project) args.push("--project");
  } else {
    if (names && names.length > 0) {
      for (const name of names) args.push("--name", name);
    } else {
      args.push("--name", "*");
    }
  }
  const r = await io.job(args, { on, cwd: kind === "skills" && project ? project : null });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay ${kind} add`) };
  return { ok: true, message: lastLine(r.stdout) || `Installed from ${source}.` };
}

export async function updateResource(io, on, { kind, names = [], project = null }) {
  const args = [kind, "update", ...names];
  if (kind === "skills" && project) args.push("--project");
  const r = await io.job(args, { on, cwd: kind === "skills" && project ? project : null });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay ${kind} update`) };
  return { ok: true, message: lastLine(r.stdout) || `Updated ${kind}.` };
}

export async function removeResource(io, on, { kind, name, project = null, force = false }) {
  const args = [kind, "remove", name];
  if (kind === "skills" && force) args.push("--force");
  if (kind === "skills" && project) args.push("--project");
  const r = await io.run(args, { on, cwd: kind === "skills" && project ? project : null });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay ${kind} remove`) };
  return { ok: true, message: lastLine(r.stdout) || `Removed ${name}.` };
}

export async function takeOverSkills(io, on, { names = [], all = false, project = null }) {
  const args = ["skills", "take-over"];
  if (all) args.push("--all");
  else args.push(...names);
  if (project) args.push("--project");
  args.push("--json");
  const r = await io.run(args, { on, cwd: project || null });
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay skills take-over") };
  const parsed = parseJSON(r.stdout);
  if (parsed && Array.isArray(parsed.taken)) {
    const taken = parsed.taken.length;
    const skipped = Array.isArray(parsed.skipped) ? parsed.skipped : [];
    if (taken === 0 && skipped.length > 0) {
      const first = skipped[0];
      const why = first?.reason ? `${first.name}: ${first.reason}` : first?.name || "skipped";
      return {
        ok: false,
        message: `Could not adopt ${skipped.length} skill${skipped.length === 1 ? "" : "s"} (${why}).`,
      };
    }
    if (taken === 0) {
      return { ok: true, message: "Every skill is already managed by Patchbay." };
    }
    const suffix = skipped.length > 0 ? ` (${skipped.length} skipped)` : "";
    return {
      ok: true,
      message: `Adopted ${taken} skill${taken === 1 ? "" : "s"} into Patchbay${suffix}.`,
    };
  }
  return { ok: true, message: lastLine(r.stdout) || "Adopted skills into Patchbay." };
}

export async function toggleClient(io, on, { slug, connect }) {
  const cmd = connect ? "connect" : "disconnect";
  const r = await io.run([cmd, slug], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay ${cmd} ${slug}`) };
  return { ok: true, message: lastLine(r.stdout) || `${connect ? "Connected" : "Disconnected"} ${slug}.` };
}

export async function restartServer(io, on, name = null) {
  const args = name ? ["restart", name] : ["restart"];
  const r = await io.job(args, { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay ${args.join(" ")}`) };
  return { ok: true, message: lastLine(r.stdout) || (name ? `Restarted ${name}.` : "Reloaded gateway.") };
}

export async function signInServer(io, on, name) {
  // Detached job so browser OAuth sign-in is not cut off by Herdr's 30s exec timeout.
  const r = await io.job(["sign-in", name], { on, timeoutMs: 300000 });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay sign-in ${name}`) };
  return { ok: true, message: lastLine(r.stdout) || `Signed in to ${name}.` };
}

export async function signOutServer(io, on, name) {
  const r = await io.run(["sign-out", name], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay sign-out ${name}`) };
  return { ok: true, message: lastLine(r.stdout) || `Signed out of ${name}.` };
}

export async function setSecret(io, on, { account, value }) {
  // Pass the secret over stdin to `patchbay secret <account>` so it never appears in patchbay's argv.
  const script = `
${FIND_PATCHBAY}
bin="$(find_patchbay)" || exit 127
printf '%s\\n' "$2" | "$bin" secret "$1"
`;
  const r = await io.sh(script, [account, value], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay secret ${account}`) };
  return { ok: true, message: `Saved Keychain secret ${account} and reloaded gateway.` };
}

export async function addServer(io, on, { name, snippet }) {
  const args = ["server", "add"];
  if (name) args.push("--name", name);
  args.push(snippet, "--json");
  const r = await io.run(args, { on });
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay server add") };
  const parsed = parseJSON(r.stdout);
  const added = parsed?.added?.join(", ") || name || "server";
  return { ok: true, message: `Added ${added} and reloaded gateway.` };
}

export async function removeServer(io, on, name) {
  const r = await io.run(["server", "remove", name, "--json"], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay server remove ${name}`) };
  return { ok: true, message: `Removed server ${name} and reloaded gateway.` };
}

export async function previewImportServers(io, on) {
  const r = await io.run(["import", "--json"], { on });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0 || !parsed) return { ok: false, message: failure(r, "patchbay import") };
  return { ok: true, data: parsed };
}

export async function adoptAllServers(io, on) {
  const r = await io.run(["import", "--apply", "--json"], { on });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay import --apply") };
  const n = parsed?.adopted?.length ?? 0;
  return {
    ok: true,
    message: n > 0 ? `Adopted ${n} server${n === 1 ? "" : "s"} into Patchbay.` : "No new servers to adopt.",
  };
}

export async function createLocalItem(io, on, { kind, slug, content, project = null }) {
  const script = `
kind="$1"; slug="$2"; project="$3"
case "$kind" in
  skills)
    base="\${project:+$project/.agents/skills}"
    base="\${base:-$HOME/.agents/skills}"
    dir="$base/$slug"
    target="$dir/SKILL.md"
    ;;
  agents)
    dir="$HOME/.claude/agents"
    target="$dir/$slug.md"
    ;;
  instructions)
    dir="$HOME/.claude/rules"
    target="$dir/$slug.md"
    ;;
  *) exit 2 ;;
esac
[ -e "$target" ] && { printf '%s already exists\\n' "$target" >&2; exit 1; }
mkdir -p "$dir" || exit 1
printf '%s' "$4" > "$target" || exit 1
printf '%s\\n' "$target"
`;
  const r = await io.sh(script, [kind, slug, project || "", content], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `create ${kind} ${slug}`) };
  return { ok: true, path: r.stdout.trim(), message: `Created ${slug}.` };
}

export async function saveTextFile(io, on, path, content) {
  const script = `
target="$1"
dir="$(dirname "$target")"
mkdir -p "$dir" || exit 1
tmp="$target.tmp.$$"
printf '%s' "$2" > "$tmp" && mv "$tmp" "$target"
`;
  const r = await io.sh(script, [path, content], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `save ${path}`) };
  return { ok: true, message: `Saved ${path.split("/").pop()}.` };
}

export async function approveAudit(io, on, { key, hash }) {
  const r = await io.run(["audit", "approve", key, hash, "--json"], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay audit approve") };
  return { ok: true, message: "Approved for this version (re-audits on update)." };
}

export async function revokeAudit(io, on, key) {
  const r = await io.run(["audit", "revoke", key, "--json"], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay audit revoke") };
  return { ok: true, message: "Revoked audit approval." };
}

export async function previewTeamUpdate(io, on, team) {
  const r = await io.job(["teams", "update", team, "--json"], { on });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0 || !parsed) {
    return { ok: false, message: failure(r, `patchbay teams update ${team}`) };
  }
  return { ok: true, data: parsed };
}

export async function acceptTeamUpdate(io, on, { team, commit }) {
  const r = await io.job(["teams", "update", team, "--accept", commit], { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay teams update ${team}`) };
  return { ok: true, message: lastLine(r.stdout) || `Accepted ${team} at ${commit.slice(0, 7)}.` };
}

export async function previewTeamAdd(io, on, { url, branch, name }) {
  const args = ["teams", "add", url, "--json"];
  if (branch) args.push("--branch", branch);
  if (name) args.push("--name", name);
  const r = await io.job(args, { on });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0 || !parsed) {
    return { ok: false, message: failure(r, `patchbay teams add ${url}`) };
  }
  return { ok: true, data: parsed };
}

export async function acceptTeamAdd(io, on, { url, branch, name, commit }) {
  const args = ["teams", "add", url, "--accept", commit];
  if (branch) args.push("--branch", branch);
  if (name) args.push("--name", name);
  const r = await io.job(args, { on });
  if (r.code !== 0) return { ok: false, message: failure(r, `patchbay teams add ${url}`) };
  return { ok: true, message: lastLine(r.stdout) || `Subscribed to ${name || url}.` };
}

export async function initTeamRepo(io, on, { folder, name }) {
  const args = ["teams", "init"];
  if (folder) args.push(folder);
  if (name) args.push("--name", name);
  args.push("--json");
  const r = await io.run(args, { on });
  const parsed = parseJSON(r.stdout);
  if (r.code !== 0) return { ok: false, message: failure(r, "patchbay teams init") };
  return {
    ok: true,
    data: parsed,
    message: parsed?.path ? `Initialized team repo “${parsed.name}” in ${parsed.path}.` : "Initialized team repository.",
  };
}
