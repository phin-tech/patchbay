// Patchbay beside your agents: MCP servers, skills (global and project), agent definitions,
// standing instructions, AI clients, and team subscriptions in Herdr.
// Roles (props.role): default panel; "toggle" (tab-bar button); dialogs: "install", "remove",
// "audit", "team-update", "team-add".

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, TextareaState, Textarea, TextView } from "gpui-base";
import {
  exec,
  hc,
  run,
  spaces,
  agents as herdrAgents,
  focused,
  shared,
  setShared,
  theme,
  settings,
  layout,
  window as herdrWindow,
  checking,
  openOverlay,
  closeOverlay,
  nextCommand,
  readTextFile,
  pickFolder,
  props as blockProps,
} from "herdr";
import {
  NOT_RUN,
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
  auditPromptForAgent,
  ago,
} from "./model.js";
import { createRunner } from "./jobs.js";
import { createChannel } from "./channel.js";
import { findProject, loadSnapshot, loadChecks, loadAudits, loadPreview } from "./loader.js";
import {
  discoverSource,
  installResource,
  updateResource,
  removeResource,
  takeOverSkills,
  toggleClient,
  restartServer,
  signInServer,
  signOutServer,
  setSecret,
  addServer,
  removeServer,
  previewImportServers,
  adoptAllServers,
  createLocalItem,
  saveTextFile,
  approveAudit,
  revokeAudit,
  previewTeamUpdate,
  acceptTeamUpdate,
  previewTeamAdd,
  acceptTeamAdd,
  initTeamRepo,
} from "./operations.js";
import { VERSION } from "./version.js";

const PANEL_ID = "patchbay-panel";
const BADGE_KEY = "patchbay.badge.v1";
const APPROVED_KEY = "patchbay.approved.v1";

function approvedMap() {
  const raw = shared(APPROVED_KEY);
  return raw && typeof raw === "object" ? raw : {};
}

function setApproval(itemId, hash) {
  const next = { ...approvedMap() };
  if (hash) next[itemId] = { hash, at: Date.now() };
  else delete next[itemId];
  setShared(APPROVED_KEY, next);
}
const POLL_MS = 20000;
const CHECK_EVERY_MS = 10 * 60 * 1000;
const NOTICE_MS = 4500;
const PROBLEM_MS = 8500;

const PATHS = 'PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"; export PATH';

const runner = createRunner({
  execSh: (script, args, opt = {}) =>
    exec("sh", ["-c", `${PATHS}\n${script}`, "patchbay-mod", ...(args ?? [])], {
      on: opt.on ?? null,
      cwd: opt.cwd ?? undefined,
    }).catch((e) => ({ code: NOT_RUN, stdout: "", stderr: String(e?.message ?? e) })),
  readText: (path, on) => readTextFile(path, { on: on ?? null }),
});

const channel = createChannel({ shared, setShared });

const later = (cx, fn) =>
  cx.spawn(async (cx) => {
    await cx.sleep(0);
    return fn(cx);
  });

const activeSpace = () => spaces().find((s) => s.active) ?? null;

function fontSizes() {
  const b = Number(settings()?.ui_font_size) || 13;
  return {
    dialog: b + 2,
    title: b + 1,
    body: b,
    button: b - 0.5,
    secondary: b - 1,
    label: b - 1.5,
  };
}

const monoFont = () => settings()?.font_family || "Menlo";
const stopProp = (_e, cx) => cx.stop_propagation();
const markIcon = (size, color) => svg("mods/patchbay/mark.svg").size(size).flex_none().text_color(color);
const uiIcon = (name, size, color) => svg(`mods/patchbay/icons/${name}.svg`).size(size).flex_none().text_color(color);
const dot = (color, size = 7) => div().w(size).h(size).flex_none().rounded_full().bg(color);

function findNode(node, id) {
  if (!node || typeof node !== "object") return null;
  if (node.id === id) return node;
  for (const child of node.children ?? []) {
    const found = findNode(child, id);
    if (found) return found;
  }
  return null;
}

function isPanelOpen() {
  const node = findNode(layout(), PANEL_ID);
  return Boolean(node && !node.hidden);
}

function noticeExpired(n) {
  if (!n) return true;
  const ttl = n.kind === "warn" || n.kind === "error" ? PROBLEM_MS : NOTICE_MS;
  return Date.now() - n.at > ttl;
}

// Semantic palette derived from Herdr's active theme: deeper navy-slate surface in dark mode,
// amber for warnings/attention, emerald for ready/connected, and indigo for primary CTAs & active nav.
function isDarkColor(hex) {
  const m = String(hex ?? "").match(/^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i);
  if (!m) return true;
  const r = parseInt(m[1], 16), g = parseInt(m[2], 16), b = parseInt(m[3], 16);
  return 0.299 * r + 0.587 * g + 0.114 * b < 128;
}

function palette(t) {
  const dark = isDarkColor(t.surface);
  if (dark) {
    return {
      dark: true,
      bg: "#0e121d",
      chrome: "#111624",
      card: "#151b2b",
      cardHover: "#1b2338",
      cardSelected: "#1e2740",
      border: "#252e46",
      borderStrong: "#323f60",
      inputBg: "#111624",
      indigo: "#6366f1",
      indigoText: "#a5b4fc",
      indigoBg: "#6366f124",
      indigoBorder: "#6366f155",
      amber: "#f59e0b",
      amberText: "#fbbf24",
      amberBg: "#f59e0b1c",
      amberBorder: "#f59e0b55",
      emerald: "#10b981",
      emeraldText: "#34d399",
      emeraldBg: "#10b9811c",
      emeraldBorder: "#10b9814d",
      tagBg: "#1e2538",
      tagBorder: "#2e3854",
      fg: t.foreground,
      muted: t.muted,
      dim: t.dim,
    };
  }
  return {
    dark: false,
    bg: t.surface,
    chrome: t.chrome,
    card: t.raised,
    cardHover: t.hover,
    cardSelected: t.selected,
    border: t.border,
    borderStrong: t.border,
    inputBg: t.background,
    indigo: "#4f46e5",
    indigoText: "#4338ca",
    indigoBg: "#4f46e518",
    indigoBorder: "#4f46e544",
    amber: "#d97706",
    amberText: "#b45309",
    amberBg: "#f59e0b1a",
    amberBorder: "#d9770655",
    emerald: "#059669",
    emeraldText: "#047857",
    emeraldBg: "#10b9811a",
    emeraldBorder: "#05966944",
    tagBg: t.selected,
    tagBorder: t.border,
    fg: t.foreground,
    muted: t.muted,
    dim: t.dim,
  };
}

function primaryBtn(id, label, t, onClick, opts = {}) {
  const s = fontSizes();
  const pal = palette(t);
  return h_flex()
    .id(id)
    .h(opts.h ?? 28)
    .px(opts.px ?? 11)
    .gap(5)
    .flex_none()
    .items_center()
    .rounded(6)
    .bg(pal.indigo)
    .text_size(s.button)
    .font_semibold()
    .text_color("#ffffff")
    .cursor_pointer()
    .hover((st) => st.opacity(0.9))
    .active((st) => st.opacity(0.75))
    .on_mouse_down("left", stopProp)
    .on_click(onClick)
    .when(Boolean(opts.icon), (el) => el.child(uiIcon(opts.icon, 13, "#ffffff")))
    .child(label);
}

function amberBtn(id, label, t, onClick, opts = {}) {
  const s = fontSizes();
  const pal = palette(t);
  return h_flex()
    .id(id)
    .h(opts.h ?? 28)
    .px(opts.px ?? 10)
    .gap(5)
    .flex_none()
    .items_center()
    .rounded(6)
    .bg(pal.amberBg)
    .border_1()
    .border_color(pal.amberBorder)
    .text_size(s.button)
    .font_medium()
    .text_color(pal.amberText)
    .cursor_pointer()
    .hover((st) => st.opacity(0.88))
    .active((st) => st.opacity(0.72))
    .on_mouse_down("left", stopProp)
    .on_click(onClick)
    .when(Boolean(opts.icon), (el) => el.child(uiIcon(opts.icon, 13, pal.amberText)))
    .child(label);
}

function secondaryBtn(id, label, t, onClick, opts = {}) {
  const s = fontSizes();
  const pal = palette(t);
  const fg = opts.color ?? pal.fg;
  return h_flex()
    .id(id)
    .h(opts.h ?? 28)
    .px(opts.px ?? 10)
    .gap(5)
    .flex_none()
    .items_center()
    .rounded(6)
    .when(!opts.quiet, (el) => el.bg(pal.card).border_1().border_color(pal.borderStrong))
    .text_size(s.button)
    .text_color(fg)
    .cursor_pointer()
    .hover((st) => st.bg(pal.cardHover))
    .active((st) => st.bg(pal.cardSelected))
    .on_mouse_down("left", stopProp)
    .on_click(onClick)
    .when(Boolean(opts.icon), (el) => el.child(uiIcon(opts.icon, 13, fg)))
    .child(label);
}

function disabledBtn(id, label, t, opts = {}) {
  const s = fontSizes();
  const pal = palette(t);
  return h_flex()
    .id(id)
    .h(opts.h ?? 28)
    .px(opts.px ?? 10)
    .gap(5)
    .flex_none()
    .items_center()
    .rounded(6)
    .border_1()
    .border_color(pal.border)
    .text_size(s.button)
    .text_color(pal.muted)
    .when(Boolean(opts.spin), (el) => el.child(uiIcon("ring", 13, pal.muted).spin(900)))
    .child(label);
}

function pill(text, t, opts = {}) {
  const s = fontSizes();
  const pal = palette(t);
  return h_flex()
    .h(20)
    .px(7)
    .gap(4)
    .flex_none()
    .items_center()
    .rounded(10)
    .bg(opts.bg ?? pal.tagBg)
    .when(Boolean(opts.border), (el) => el.border_1().border_color(opts.border))
    .text_size(s.label)
    .text_color(opts.fg ?? pal.muted)
    .when(Boolean(opts.dotColor), (el) => el.child(dot(opts.dotColor, 5)))
    .when(Boolean(opts.icon), (el) => el.child(uiIcon(opts.icon, 11, opts.fg ?? pal.muted)))
    .child(text);
}

function segmented(t, id, options, value, onPick) {
  const s = fontSizes();
  const pal = palette(t);
  return h_flex()
    .id(id)
    .p(2)
    .gap(2)
    .rounded(7)
    .bg(pal.inputBg)
    .border_1()
    .border_color(pal.border)
    .children(
      options.map((opt) => {
        const active = opt.value === value;
        return h_flex()
          .id(`${id}-${opt.value}`)
          .h(22)
          .px(8)
          .items_center()
          .rounded(5)
          .when(active, (el) =>
            el.bg(pal.cardSelected).border_1().border_color(pal.borderStrong).font_semibold().text_color(pal.fg)
          )
          .when(!active, (el) => el.text_color(pal.muted).hover((st) => st.bg(pal.cardHover)))
          .text_size(s.secondary)
          .cursor_pointer()
          .on_mouse_down("left", stopProp)
          .on_click((_e, cx) => onPick(opt.value, cx))
          .child(opt.label);
      })
    );
}

export default class PatchbayMod extends View {
  init(initialProps, cx) {
    const p = blockProps() ?? initialProps ?? {};
    this.role = p.role ?? "panel";
    this.handle = cx.focus_handle();

    if (this.role === "toggle") return;
    if (this.role === "install") {
      this.initInstall(p, cx);
      return;
    }
    if (this.role === "team-update") {
      this.initTeamUpdate(p, cx);
      return;
    }
    if (this.role === "team-add") {
      this.initTeamAdd(p, cx);
      return;
    }
    if (this.role === "team-init") {
      this.initTeamInit(p, cx);
      return;
    }
    if (this.role === "reader") {
      this.initReader(p, cx);
      return;
    }
    if (this.role === "create-local") {
      this.initCreateLocal(p, cx);
      return;
    }
    if (this.role === "server-add") {
      this.initServerAdd(p, cx);
      return;
    }
    if (this.role === "secret-set") {
      this.initSecretSet(p, cx);
      return;
    }
    if (this.role === "import-servers") {
      this.initImportServers(p, cx);
      return;
    }
    if (this.role === "remove" || this.role === "audit") {
      return;
    }

    // Main panel state
    this.tab = "overview"; // overview | library | clients | teams
    this.kind = "skills"; // skills | agents | instructions | servers
    this.scope = "all"; // all | project | global
    this.query = "";
    this.selectedId = null;
    this.preview = null;
    this.previewLoading = false;
    this.busy = false;
    this.busyLabel = "";
    this.checkingUpdates = false;
    this.pollingPaused = false;
    this.lastLoadedAt = 0;
    this.lastCheckedAt = 0;
    this.contextKey = "";
    this.state = {
      version: null,
      missingBinary: false,
      gatewayOffline: false,
      loading: false,
      loadedOnce: false,
      machine: null,
      project: null,
      status: null,
      clients: [],
      skillsGlobal: [],
      skillsProject: [],
      agents: [],
      instructions: [],
      teams: [],
      updates: {},
      audits: {},
      approvals: {},
      teamChecks: [],
      errors: {},
    };

    this.searchInput = InputState.new({ value: "", placeholder: "Filter skills & MCPs…" });
    this.searchInput.on("change", (_e, cx) => {
      this.query = this.searchInput.value();
      cx.notify();
    });

    if (checking()) return;

    cx.spawn(async (cx) => {
      for (;;) {
        const cmd = await nextCommand();
        if (cmd === "focus") this.handle.focus();
        if (cmd === "refresh") this.refresh(cx, { force: true });
        cx.notify();
      }
    });

    cx.timer.every(POLL_MS, (cx) => {
      if (herdrWindow()?.visible === false) {
        this.pollingPaused = true;
        return;
      }
      if (!isPanelOpen()) return;
      this.refresh(cx);
    });

    this.refresh(cx, { force: true, withAudit: true });
  }

  // ---- Main panel data lifecycle ----

  currentContext() {
    const sp = activeSpace();
    const foc = focused();
    const machine = sp?.machine ?? null;
    const folders = [foc?.cwd, sp?.folder].filter(Boolean);
    return { machine, folders, key: `${machine ?? "local"}::${folders[0] ?? ""}` };
  }

  machineIO(cx) {
    const io = runner.session();
    return {
      sh: (...a) => io.sh(...a),
      run: (...a) => io.run(...a),
      job: (args, opt = {}) => io.job(args, { ...opt, sleep: (ms) => cx.sleep(ms) }),
    };
  }

  refresh(cx, opts = {}) {
    if (this.state.loading && !opts.force) return;
    const { machine, folders, key } = this.currentContext();
    this.contextKey = key;
    this.state.loading = true;
    this.state.machine = machine;
    cx.notify();

    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      try {
        const project = await findProject(io, machine, folders);
        this.state.project = project;
        if (!project && this.scope === "project") this.scope = "all";

        const snap = await loadSnapshot(io, machine, project, (partial) => {
          Object.assign(this.state, partial);
          cx.notify();
        });
        Object.assign(this.state, snap, { loadedOnce: true });
        this.lastLoadedAt = Date.now();

        if (!snap.missingBinary && (opts.withAudit || !this.state.audits["skills:global"])) {
          this.state.audits = await loadAudits(io, machine, project);
        }

        const shouldCheck =
          !snap.missingBinary &&
          (opts.withCheck || (this.lastCheckedAt > 0 && Date.now() - this.lastCheckedAt > CHECK_EVERY_MS));
        if (shouldCheck) {
          this.checkingUpdates = true;
          cx.notify();
          const checked = await loadChecks(io, machine, project);
          this.state.updates = checked.updates;
          this.state.teamChecks = checked.teamChecks;
          this.lastCheckedAt = Date.now();
          this.checkingUpdates = false;
        }

        const mergedApprovals = { ...approvedMap(), ...(this.state.approvals ?? {}) };
        const summary = counts(this.state, buildItems(this.state, mergedApprovals));
        setShared(BADGE_KEY, {
          attention: summary.attention + summary.pendingTeams,
          updates: summary.updates,
        });
      } finally {
        this.state.loading = false;
        cx.notify();
      }
    });
  }

  runChecks(cx) {
    if (this.checkingUpdates || this.state.missingBinary) return;
    this.checkingUpdates = true;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      try {
        const checked = await loadChecks(io, this.state.machine, this.state.project);
        this.state.updates = checked.updates;
        this.state.teamChecks = checked.teamChecks;
        this.lastCheckedAt = Date.now();
        const mergedApprovals = { ...approvedMap(), ...(this.state.approvals ?? {}) };
        const summary = counts(this.state, buildItems(this.state, mergedApprovals));
        setShared(BADGE_KEY, {
          attention: summary.attention + summary.pendingTeams,
          updates: summary.updates,
        });
        channel.postNotice(
          "info",
          summary.updates + summary.pendingTeams > 0
            ? `${summary.updates} updates and ${summary.pendingTeams} team changes available.`
            : "Everything is up to date."
        );
      } catch (e) {
        channel.postNotice("error", String(e?.message ?? e));
      } finally {
        this.checkingUpdates = false;
        cx.notify();
      }
    });
  }

  runAudit(cx) {
    if (this.busy || this.state.missingBinary) return;
    this.busy = true;
    this.busyLabel = "Auditing…";
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      try {
        this.state.audits = await loadAudits(io, this.state.machine, this.state.project);
        const summary = counts(this.state);
        channel.postNotice(
          summary.attention > 0 ? "warn" : "info",
          summary.attention > 0
            ? `${summary.attention} item(s) have findings to read.`
            : "Audit finished: no known patterns flagged."
        );
      } catch (e) {
        channel.postNotice("error", String(e?.message ?? e));
      } finally {
        this.busy = false;
        this.busyLabel = "";
        cx.notify();
      }
    });
  }

  selectItem(item, cx) {
    if (this.selectedId === item.id) {
      this.selectedId = null;
      this.preview = null;
      cx.notify();
      return;
    }
    this.selectedId = item.id;
    this.preview = null;
    this.previewLoading = true;
    cx.notify();

    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await loadPreview(io, this.state.machine, item);
      if (this.selectedId === item.id) {
        this.preview = res;
        this.previewLoading = false;
        cx.notify();
      }
    });
  }

  updateAllSkills(cx) {
    const scope = this.state.project ? this.scope : "global";
    const label = scope === "project" ? "Updating project skills…" : "Updating all skills…";
    this.runMutation(cx, label, async (io) => {
      const messages = [];
      let ok = true;
      if (scope !== "project") {
        const res = await updateResource(io, this.state.machine, { kind: "skills", names: [], project: null });
        if (!res.ok) ok = false;
        messages.push(res.message);
      }
      if (this.state.project && scope !== "global") {
        const res = await updateResource(io, this.state.machine, {
          kind: "skills",
          names: [],
          project: this.state.project,
        });
        if (!res.ok) ok = false;
        messages.push(res.message);
      }
      return { ok, message: messages.filter(Boolean).join(" · ") || "Updated skills." };
    });
  }

  runMutation(cx, label, fn) {
    if (this.busy) return;
    this.busy = true;
    this.busyLabel = label;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      channel.acquire(this.state.machine);
      try {
        const res = await fn(io);
        channel.postNotice(res.ok ? "info" : "error", res.message);
      } catch (e) {
        channel.postNotice("error", String(e?.message ?? e));
      } finally {
        channel.release(this.state.machine);
        this.busy = false;
        this.busyLabel = "";
        this.refresh(cx, { force: true, withAudit: true });
      }
    });
  }

  processChannelRequest(cx) {
    const req = channel.peekRequest();
    if (!req) return;
    channel.clearRequest(req.id);
    if (req.type === "refresh") {
      this.refresh(cx, { force: true, withAudit: true });
      return;
    }
    if (req.type === "audit-approve") {
      setApproval(req.key, req.hash);
      this.runMutation(cx, `Approving ${req.name}…`, (io) =>
        approveAudit(io, this.state.machine, { key: req.key, hash: req.hash })
      );
      return;
    }
    if (req.type === "audit-revoke") {
      setApproval(req.key, null);
      this.runMutation(cx, `Revoking approval…`, (io) => revokeAudit(io, this.state.machine, req.key));
      return;
    }
    if (req.type === "remove") {
      if (req.kind === "servers") {
        this.runMutation(cx, `Removing server ${req.name}…`, (io) => removeServer(io, this.state.machine, req.name));
        return;
      }
      this.runMutation(cx, `Removing ${req.name}…`, (io) =>
        removeResource(io, this.state.machine, {
          kind: req.kind,
          name: req.name,
          project: req.scope === "project" ? this.state.project : null,
          force: Boolean(req.force),
        })
      );
      return;
    }
    if (req.type === "team-accept") {
      this.runMutation(cx, `Accepting ${req.team}…`, (io) =>
        acceptTeamUpdate(io, this.state.machine, { team: req.team, commit: req.commit })
      );
      return;
    }
    if (req.type === "team-add-accept") {
      this.runMutation(cx, `Adding ${req.name || req.url}…`, (io) =>
        acceptTeamAdd(io, this.state.machine, req)
      );
    }
  }

  // ---- Overlay initializers ----

  initInstall(p, cx) {
    this.installKind = p?.kind && p.kind !== "servers" ? p.kind : "skills";
    this.installScope = p?.project ? "project" : "global";
    this.installProject = p?.project ?? null;
    this.installMachine = p?.machine ?? null;
    this.sourceText = "";
    this.discovering = false;
    this.installing = false;
    this.discovered = null;
    this.selectedNames = new Set();
    this.installError = null;
    this.sourceInput = InputState.new({ value: "", placeholder: "owner/repo or git URL" });
    this.sourceInput.on("change", (_e, cx) => {
      this.sourceText = this.sourceInput.value();
      cx.notify();
    });
    this.sourceInput.on("submit", (_e, cx) => this.fetchInstallSource(cx));
    this.sourceInput.focus();
  }

  fetchInstallSource(cx) {
    const source = this.sourceText.trim();
    if (!source || this.discovering) return;
    this.discovering = true;
    this.installError = null;
    this.discovered = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await discoverSource(io, this.installMachine, {
        kind: this.installKind,
        source,
        project: this.installScope === "project" ? this.installProject : null,
      });
      this.discovering = false;
      if (!res.ok) {
        this.installError = res.message;
      } else {
        this.discovered = res.data;
        this.selectedNames = new Set((res.data.items ?? []).map((i) => i.name));
      }
      cx.notify();
    });
  }

  confirmInstall(cx) {
    if (!this.discovered || this.installing || this.selectedNames.size === 0) return;
    this.installing = true;
    this.installError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await installResource(io, this.installMachine, {
        kind: this.installKind,
        source: this.sourceText.trim(),
        names: [...this.selectedNames],
        project: this.installScope === "project" ? this.installProject : null,
      });
      this.installing = false;
      if (!res.ok) {
        this.installError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  initImportServers(p, cx) {
    this.impMachine = p?.machine ?? null;
    this.impLoading = true;
    this.impBusy = false;
    this.impError = null;
    this.impServers = [];
    if (checking()) return;
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await previewImportServers(io, this.impMachine);
      this.impLoading = false;
      if (!res.ok) this.impError = res.message;
      else this.impServers = res.data?.servers ?? [];
      cx.notify();
    });
  }

  submitImportServers(cx) {
    if (this.impBusy) return;
    this.impBusy = true;
    this.impError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await adoptAllServers(io, this.impMachine);
      this.impBusy = false;
      if (!res.ok) {
        this.impError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  initTeamUpdate(p, cx) {
    this.teamName = p?.team ?? "";
    this.teamMachine = p?.machine ?? null;
    this.teamLoading = true;
    this.teamError = null;
    this.teamPreview = null;
    if (checking()) return;
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await previewTeamUpdate(io, this.teamMachine, this.teamName);
      this.teamLoading = false;
      if (!res.ok) this.teamError = res.message;
      else this.teamPreview = res.data;
      cx.notify();
    });
  }

  initTeamAdd(p, _cx) {
    this.teamMachine = p?.machine ?? null;
    this.teamUrl = "";
    this.teamBranch = "";
    this.teamLoading = false;
    this.teamError = null;
    this.teamPreview = null;
    this.urlInput = InputState.new({ value: "", placeholder: "git@github.com:org/team-patchbay.git" });
    this.urlInput.on("change", (_e, cx) => {
      this.teamUrl = this.urlInput.value();
      cx.notify();
    });
    this.urlInput.on("submit", (_e, cx) => this.fetchTeamAdd(cx));
    this.urlInput.focus();
  }

  initTeamInit(p, _cx) {
    this.initMachine = p?.machine ?? null;
    this.initFolder = p?.folder ?? "";
    this.initName = "";
    this.initBusy = false;
    this.initError = null;
    this.folderInput = InputState.new({ value: this.initFolder, placeholder: "/path/to/acme-patchbay-team" });
    this.folderInput.on("change", (_e, cx) => {
      this.initFolder = this.folderInput.value();
      cx.notify();
    });
    this.nameInput = InputState.new({ value: "", placeholder: "Team name (optional)" });
    this.nameInput.on("change", (_e, cx) => {
      this.initName = this.nameInput.value();
      cx.notify();
    });
    this.nameInput.on("submit", (_e, cx) => this.submitTeamInit(cx));
    this.folderInput.focus();
  }

  browseInitFolder(cx) {
    cx.spawn(async (cx) => {
      const picked = await pickFolder({ prompt: "Choose folder" }).catch(() => null);
      if (picked) {
        this.initFolder = picked;
        this.folderInput.set_value(picked);
        cx.notify();
      }
    });
  }

  submitTeamInit(cx) {
    const folder = this.initFolder.trim();
    if (!folder || this.initBusy) return;
    this.initBusy = true;
    this.initError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await initTeamRepo(io, this.initMachine, {
        folder,
        name: this.initName.trim() || null,
      });
      this.initBusy = false;
      if (!res.ok) {
        this.initError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      closeOverlay(blockProps()?.overlay);
    });
  }

  initReader(p, cx) {
    this.readerItem = p?.item ?? {};
    this.readerMachine = p?.machine ?? null;
    this.readerPath = p?.path ?? this.readerItem.path ?? null;
    this.readerMode = p?.edit ? "edit" : "read";
    this.readerLoading = true;
    this.readerSaving = false;
    this.readerError = null;
    this.readerText = "";
    this.editorState = TextareaState.new({ value: "", rows: 24, placeholder: "File content…" });
    this.editorState.on("change", (_e, cx) => {
      this.readerText = this.editorState.value();
      cx.notify();
    });
    if (checking()) return;
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      let text = "";
      if (this.readerPath) {
        const res = await loadPreview(io, this.readerMachine, { kind: "file", path: this.readerPath });
        if (res?.error) this.readerError = res.error;
        else text = res?.text ?? "";
      } else {
        const res = await loadPreview(io, this.readerMachine, this.readerItem);
        if (res?.error) this.readerError = res.error;
        else text = res?.text ?? "";
      }
      this.readerText = text;
      this.editorState.set_value(text);
      this.readerLoading = false;
      cx.notify();
    });
  }

  saveReader(cx) {
    if (!this.readerPath || this.readerSaving) return;
    this.readerSaving = true;
    this.readerError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await saveTextFile(io, this.readerMachine, this.readerPath, this.readerText);
      if (!res.ok) {
        this.readerError = res.message;
        this.readerSaving = false;
        cx.notify();
        return;
      }
      if (this.readerPath.endsWith("patchbay.toml")) {
        await restartServer(io, this.readerMachine, null);
      }
      this.readerSaving = false;
      this.readerMode = "read";
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      cx.notify();
    });
  }

  initCreateLocal(p, _cx) {
    this.createKind = p?.kind && p.kind !== "servers" ? p.kind : "skills";
    this.createProject = p?.project ?? null;
    this.createScope = p?.scope === "project" && p?.project ? "project" : "global";
    this.createMachine = p?.machine ?? null;
    this.createName = "";
    this.createDesc = "";
    this.createBusy = false;
    this.createError = null;
    this.createNameInput = InputState.new({ value: "", placeholder: "my-skill-name" });
    this.createNameInput.on("change", (_e, cx) => {
      this.createName = this.createNameInput.value();
      cx.notify();
    });
    this.createDescInput = InputState.new({ value: "", placeholder: "Short description" });
    this.createDescInput.on("change", (_e, cx) => {
      this.createDesc = this.createDescInput.value();
      cx.notify();
    });
    this.createDescInput.on("submit", (_e, cx) => this.submitCreateLocal(cx));
    this.createNameInput.focus();
  }

  submitCreateLocal(cx) {
    const slug = slugifyName(this.createName);
    if (!slug || this.createBusy) return;
    this.createBusy = true;
    this.createError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const content = starterMarkdown(this.createKind, slug, this.createDesc);
      const res = await createLocalItem(io, this.createMachine, {
        kind: this.createKind,
        slug,
        content,
        project: this.createKind === "skills" && this.createScope === "project" ? this.createProject : null,
      });
      this.createBusy = false;
      if (!res.ok) {
        this.createError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
      openOverlay({
        mod: "patchbay",
        kind: "window",
        key: "patchbay-reader",
        width: 760,
        height: 640,
        props: {
          role: "reader",
          item: { name: slug, kind: this.createKind, path: res.path },
          path: res.path,
          machine: this.createMachine,
          edit: true,
        },
      });
    });
  }

  initServerAdd(p, _cx) {
    this.srvMachine = p?.machine ?? null;
    this.srvName = "";
    this.srvSnippet = "";
    this.srvBearer = "";
    this.srvBusy = false;
    this.srvError = null;
    this.srvNameInput = InputState.new({ value: "", placeholder: "Server name (optional for JSON/TOML)" });
    this.srvNameInput.on("change", (_e, cx) => {
      this.srvName = this.srvNameInput.value();
      cx.notify();
    });
    this.srvSnippetInput = TextareaState.new({
      value: "",
      rows: 5,
      placeholder: "Paste a server URL, npx command, Claude Desktop JSON block, or `claude mcp add …`",
    });
    this.srvSnippetInput.on("change", (_e, cx) => {
      this.srvSnippet = this.srvSnippetInput.value();
      cx.notify();
    });
    this.srvBearerInput = InputState.new({
      value: "",
      placeholder: "Optional Bearer token (stored in Keychain, never in patchbay.toml)",
    });
    this.srvBearerInput.on("change", (_e, cx) => {
      this.srvBearer = this.srvBearerInput.value();
      cx.notify();
    });
    this.srvSnippetInput.focus();
  }

  submitServerAdd(cx) {
    let snippet = this.srvSnippet.trim();
    if (!snippet || this.srvBusy) return;
    const bearer = this.srvBearer.trim();
    const rawName = this.srvName.trim();
    // When given a bare URL + Bearer token, wrap as TOML so Patchbay extracts the token into Keychain automatically.
    if (bearer && /^https?:\/\/\S+$/i.test(snippet)) {
      const fallbackName = snippet
        .replace(/^https?:\/\//i, "")
        .split(/[/:]/)[0]
        .replace(/^mcp\./i, "")
        .split(".")[0];
      const slug = slugifyName(rawName || fallbackName) || "server";
      const escapedUrl = snippet.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
      const escapedToken = bearer.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
      snippet = `[servers.${slug}]\nurl = "${escapedUrl}"\nheaders = { Authorization = "Bearer ${escapedToken}" }`;
    }
    this.srvBusy = true;
    this.srvError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await addServer(io, this.srvMachine, {
        name: rawName || null,
        snippet,
      });
      this.srvBusy = false;
      if (!res.ok) {
        this.srvError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  initImportServers(p, cx) {
    this.impMachine = p?.machine ?? null;
    this.impLoading = true;
    this.impBusy = false;
    this.impError = null;
    this.impServers = [];
    if (checking()) return;
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await previewImportServers(io, this.impMachine);
      this.impLoading = false;
      if (!res.ok) this.impError = res.message;
      else this.impServers = res.data?.servers ?? [];
      cx.notify();
    });
  }

  submitImportServers(cx) {
    if (this.impBusy) return;
    this.impBusy = true;
    this.impError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await adoptAllServers(io, this.impMachine);
      this.impBusy = false;
      if (!res.ok) {
        this.impError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  initSecretSet(p, _cx) {
    this.secMachine = p?.machine ?? null;
    this.secServer = p?.server ?? "";
    this.secPrompt = p?.prompt ?? "";
    this.secAccount = p?.account || (this.secServer ? `me/${slugifyName(this.secServer)}-token` : "me/");
    this.secValue = "";
    this.secBusy = false;
    this.secError = null;
    this.secAccountInput = InputState.new({ value: this.secAccount, placeholder: "me/server-token" });
    this.secAccountInput.on("change", (_e, cx) => {
      this.secAccount = this.secAccountInput.value();
      cx.notify();
    });
    this.secValueInput = InputState.new({ value: "", placeholder: "Paste secret or Bearer token…" });
    this.secValueInput.on("change", (_e, cx) => {
      this.secValue = this.secValueInput.value();
      cx.notify();
    });
    this.secValueInput.on("submit", (_e, cx) => this.submitSecretSet(cx));
    this.secValueInput.focus();
  }

  submitSecretSet(cx) {
    const account = this.secAccount.trim();
    const value = this.secValue.trim();
    if (!account || !value || this.secBusy) return;
    this.secBusy = true;
    this.secError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await setSecret(io, this.secMachine, { account, value });
      this.secBusy = false;
      if (!res.ok) {
        this.secError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  initImportServers(p, cx) {
    this.impMachine = p?.machine ?? null;
    this.impLoading = true;
    this.impBusy = false;
    this.impError = null;
    this.impServers = [];
    if (checking()) return;
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await previewImportServers(io, this.impMachine);
      this.impLoading = false;
      if (!res.ok) this.impError = res.message;
      else this.impServers = res.data?.servers ?? [];
      cx.notify();
    });
  }

  submitImportServers(cx) {
    if (this.impBusy) return;
    this.impBusy = true;
    this.impError = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await adoptAllServers(io, this.impMachine);
      this.impBusy = false;
      if (!res.ok) {
        this.impError = res.message;
        cx.notify();
        return;
      }
      channel.postNotice("info", res.message);
      channel.sendRequest({ type: "refresh" });
      closeOverlay(blockProps()?.overlay);
    });
  }

  fetchTeamAdd(cx) {
    const url = this.teamUrl.trim();
    if (!url || this.teamLoading) return;
    this.teamLoading = true;
    this.teamError = null;
    this.teamPreview = null;
    cx.notify();
    cx.spawn(async (cx) => {
      const io = this.machineIO(cx);
      const res = await previewTeamAdd(io, this.teamMachine, { url, branch: this.teamBranch.trim() || null });
      this.teamLoading = false;
      if (!res.ok) this.teamError = res.message;
      else this.teamPreview = res.data;
      cx.notify();
    });
  }

  // ---- Rendering ----

  render(cx) {
    if (this.role === "toggle") return this.renderToggle();
    if (this.role === "install") return this.renderInstallDialog(cx);
    if (this.role === "remove") return this.renderRemoveDialog();
    if (this.role === "audit") return this.renderAuditDialog(cx);
    if (this.role === "team-update") return this.renderTeamUpdateDialog();
    if (this.role === "team-add") return this.renderTeamAddDialog(cx);
    if (this.role === "team-init") return this.renderTeamInitDialog(cx);
    if (this.role === "reader") return this.renderReaderWindow(cx);
    if (this.role === "create-local") return this.renderCreateLocalDialog(cx);
    if (this.role === "server-add") return this.renderServerAddDialog(cx);
    if (this.role === "secret-set") return this.renderSecretSetDialog(cx);
    if (this.role === "import-servers") return this.renderImportServersDialog(cx);
    return this.renderPanel(cx);
  }

  renderToggle() {
    const t = theme();
    const pal = palette(t);
    const open = isPanelOpen();
    const badge = shared(BADGE_KEY);
    const attention = Number(badge?.attention ?? 0);
    const updates = Number(badge?.updates ?? 0);
    const side = blockProps()?.side === "left" ? "left" : "right";

    // Match sheet-tabs' panelButton exactly: 38px bottom-aligned row, h(28), px(9), rounded(7), text_size(12.5).
    return h_flex()
      .size_full()
      .items_end()
      .when(side === "right", (el) => el.justify_end().pr(12))
      .when(side === "left", (el) => el.justify_start().pl(12))
      .bg(t.chrome)
      .child(
        h_flex()
          .h(38)
          .items_center()
          .child(
            h_flex()
              .id("patchbay-toggle-btn")
              .h(28)
              .px(9)
              .gap(6)
              .flex_none()
              .items_center()
              .rounded(7)
              .text_size(12.5)
              .when(open, (el) => el.bg(t.selected).text_color(t.foreground))
              .when(!open, (el) => el.text_color(t.muted).hover((st) => st.bg(t.hover).text_color(t.foreground)))
              .cursor_pointer()
              .on_mouse_down("left", stopProp)
              .on_click(() => run("layout.toggle", { id: PANEL_ID }))
              .child(markIcon(14, open ? pal.indigoText : t.muted))
              .child("Patchbay")
              .when(attention > 0, (el) => el.child(dot(pal.amber, 5)))
              .when(attention === 0 && updates > 0, (el) => el.child(dot(pal.indigo, 5)))
          )
      );
  }

  renderPanel(cx) {
    const t = theme();
    const pal = palette(t);
    const s = fontSizes();

    // Resume polling or react to space/cwd changes or dialog requests outside render().
    if (!checking()) {
      const ctx = this.currentContext();
      if (this.pollingPaused && herdrWindow()?.visible !== false) {
        this.pollingPaused = false;
        later(cx, (cx) => this.refresh(cx));
      } else if (this.contextKey && ctx.key !== this.contextKey && !this.state.loading) {
        later(cx, (cx) => this.refresh(cx));
      }
      if (channel.peekRequest()) {
        later(cx, (cx) => this.processChannelRequest(cx));
      }
    }

    const items = buildItems(this.state, { ...approvedMap(), ...(this.state.approvals ?? {}) });
    const summary = counts(this.state, items);
    const verdict = overviewVerdict(this.state, summary);
    const notice = channel.notice();
    const showNotice = Boolean(this.busyLabel || (notice && !noticeExpired(notice)));

    const folderLabel = this.state.project
      ? this.state.project.split("/").pop()
      : this.state.machine || "Global";

    const scopeSwitch = this.state.project
      ? segmented(
          t,
          "pb-header-scope",
          [
            { value: "all", label: "All" },
            { value: "project", label: "Project" },
            { value: "global", label: "Global" },
          ],
          this.scope,
          (next, cx) => {
            this.scope = next;
            if (this.tab === "overview") {
              this.tab = "library";
              this.kind = "skills";
            }
            cx.notify();
          }
        )
      : null;

    const mainTabs = [
      { value: "overview", label: "Overview" },
      { value: "library", label: "Library" },
      { value: "clients", label: "Clients" },
      { value: "teams", label: "Teams" },
    ];

    return v_flex()
      .id("patchbay-root")
      .track_focus(this.handle)
      .on_key_down((e, _cx) => {
        if ((e.key === "k" || e.key === "f") && (e.modifiers?.platform || e.modifiers?.control)) {
          this.tab = "library";
          this.searchInput.focus();
        }
      })
      .size_full()
      .bg(pal.bg)
      .text_color(pal.fg)
      .text_size(s.body)
      .child(
        // 44px Header: Herdr · Patchbay Plugin · v0.3.2 · Active + refresh / settings / close
        h_flex()
          .h(44)
          .px(12)
          .gap(8)
          .flex_none()
          .items_center()
          .justify_between()
          .bg(pal.chrome)
          .border_b_1()
          .border_color(pal.border)
          .child(
            h_flex()
              .gap(7)
              .min_w(0)
              .items_center()
              .child(markIcon(16, pal.indigoText))
              .child(div().font_semibold().text_size(s.title).text_color(pal.fg).child("Herdr"))
              .child(
                div()
                  .text_size(s.secondary)
                  .text_color(pal.muted)
                  .truncate()
                  .child(`Patchbay Plugin · v${this.state.version || VERSION}`)
              )
              .child(
                this.state.gatewayOffline
                  ? pill("Offline", t, {
                      bg: pal.amberBg,
                      border: pal.amberBorder,
                      fg: pal.amberText,
                      dotColor: pal.amber,
                    })
                  : pill("Active", t, {
                      bg: pal.tagBg,
                      border: pal.tagBorder,
                      fg: pal.muted,
                      dotColor: pal.emerald,
                    })
              )
          )
          .child(
            h_flex()
              .gap(2)
              .flex_none()
              .items_center()
              .child(
                h_flex()
                  .id("pb-refresh")
                  .w(26)
                  .h(26)
                  .items_center()
                  .justify_center()
                  .rounded(6)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover))
                  .on_mouse_down("left", stopProp)
                  .on_click((_e, cx) => this.refresh(cx, { force: true, withAudit: true }))
                  .child(
                    this.state.loading
                      ? uiIcon("ring", 14, pal.muted).spin(900)
                      : uiIcon("refresh", 14, pal.muted)
                  )
              )
              .child(
                h_flex()
                  .id("pb-settings")
                  .w(26)
                  .h(26)
                  .items_center()
                  .justify_center()
                  .rounded(6)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover))
                  .on_mouse_down("left", stopProp)
                  .on_click(() => run("app.settings"))
                  .child(uiIcon("settings", 14, pal.muted))
              )
              .child(
                h_flex()
                  .id("pb-close")
                  .w(26)
                  .h(26)
                  .items_center()
                  .justify_center()
                  .rounded(6)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover))
                  .on_mouse_down("left", stopProp)
                  .on_click(() => run("layout.hide", { id: PANEL_ID }))
                  .child(uiIcon("close", 14, pal.muted))
              )
          )
      )
      .child(
        // Underline top-level tabs: Overview · Library · Clients · Teams
        h_flex()
          .h(36)
          .px(12)
          .gap(4)
          .flex_none()
          .items_end()
          .bg(pal.chrome)
          .border_b_1()
          .border_color(pal.border)
          .children(
            mainTabs.map((mt) => {
              const active = this.tab === mt.value;
              return h_flex()
                .id(`pb-utab-${mt.value}`)
                .h(32)
                .px(10)
                .items_center()
                .rounded_t(6)
                .text_size(s.secondary)
                .cursor_pointer()
                .when(active, (el) =>
                  el
                    .bg(pal.indigoBg)
                    .border_b_2()
                    .border_color(pal.indigo)
                    .font_semibold()
                    .text_color(pal.fg)
                )
                .when(!active, (el) =>
                  el.text_color(pal.muted).hover((st) => st.bg(pal.cardHover).text_color(pal.fg))
                )
                .on_mouse_down("left", stopProp)
                .on_click((_e, cx) => {
                  this.tab = mt.value;
                  cx.notify();
                })
                .child(mt.label);
            })
          )
      )
      .when(Boolean(scopeSwitch), (el) =>
        el.child(
          // Single consolidated Scope bar
          h_flex()
            .px(12)
            .py(7)
            .gap(8)
            .flex_none()
            .items_center()
            .justify_between()
            .bg(pal.bg)
            .border_b_1()
            .border_color(pal.border)
            .child(
              div()
                .text_size(s.secondary)
                .text_color(pal.muted)
                .truncate()
                .child(`Scope: ${folderLabel}`)
            )
            .child(scopeSwitch)
        )
      )
      .when(showNotice, (el) => {
        const isErr = notice?.kind === "error";
        const isWarn = notice?.kind === "warn";
        const fg = this.busyLabel ? pal.muted : isErr ? "#f87171" : isWarn ? pal.amberText : pal.emeraldText;
        return el.child(
          h_flex()
            .px(12)
            .py(7)
            .gap(8)
            .flex_none()
            .items_start()
            .bg(pal.card)
            .border_b_1()
            .border_color(isErr ? "#f8717155" : isWarn ? pal.amberBorder : pal.border)
            .text_size(s.secondary)
            .text_color(fg)
            .when(Boolean(this.busyLabel), (row) => row.child(uiIcon("ring", 13, pal.muted).spin(900)))
            .child(div().flex_1().min_w(0).child(this.busyLabel || notice?.text || ""))
            .when(!this.busyLabel, (row) =>
              row.child(
                h_flex()
                  .id("pb-notice-dismiss")
                  .w(18)
                  .h(18)
                  .flex_none()
                  .items_center()
                  .justify_center()
                  .rounded(4)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover))
                  .on_mouse_down("left", stopProp)
                  .on_click((_e, cx) => {
                    channel.clearNotice();
                    cx.notify();
                  })
                  .child(uiIcon("close", 11, pal.muted))
              )
            )
        );
      })
      .child(
        v_flex()
          .flex_1()
          .min_h(0)
          .when(this.tab === "overview", (el) => el.child(this.renderOverview(t, s, summary, verdict, items, cx)))
          .when(this.tab === "library", (el) => el.child(this.renderLibrary(t, s, items, summary, cx)))
          .when(this.tab === "clients", (el) => el.child(this.renderClients(t, s, cx)))
          .when(this.tab === "teams", (el) => el.child(this.renderTeams(t, s, cx)))
      )
      .child(
        // Footer with live refresh icon & emerald connection indicator
        h_flex()
          .h(34)
          .px(12)
          .flex_none()
          .items_center()
          .justify_between()
          .bg(pal.chrome)
          .border_t_1()
          .border_color(pal.border)
          .text_size(s.label)
          .text_color(pal.muted)
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .child(uiIcon("refresh", 11, pal.dim))
              .child(this.lastLoadedAt ? `Updated ${ago(this.lastLoadedAt)}` : `Patchbay mod v${VERSION}`)
          )
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .child(
                dot(
                  this.state.gatewayOffline ? pal.amber : summary.connectedClients > 0 ? pal.emerald : pal.dim,
                  6
                )
              )
              .child(
                this.state.gatewayOffline
                  ? "Gateway offline"
                  : `${summary.connectedClients}/${summary.clients} clients connected`
              )
          )
      );
  }

  renderOverview(t, s, summary, verdict, items, cx) {
    const pal = palette(t);
    const toneColor =
      verdict.tone === "error" || verdict.tone === "warn"
        ? pal.amber
        : verdict.tone === "ok"
          ? pal.emerald
          : pal.indigo;

    const tile = (id, label, value, sub, onClick) =>
      v_flex()
        .id(id)
        .flex_1()
        .min_w(100)
        .p(10)
        .gap(2)
        .rounded(8)
        .bg(pal.card)
        .border_1()
        .border_color(pal.border)
        .cursor_pointer()
        .hover((st) => st.bg(pal.cardHover).border_color(pal.borderStrong))
        .on_mouse_down("left", stopProp)
        .on_click(onClick)
        .child(div().text_size(s.label).text_color(pal.muted).child(label))
        .child(div().text_size(s.dialog).font_semibold().text_color(pal.fg).child(String(value)))
        .when(Boolean(sub), (el) => el.child(div().text_size(s.label).text_color(pal.dim).truncate().child(sub)));

    const waiting = items.filter((i) => i.state === "attention" || i.state === "update");

    return v_flex()
      .id("pb-overview-scroll")
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .p(12)
      .gap(12)
      .child(
        // Verdict card
        v_flex()
          .p(12)
          .gap(8)
          .rounded(8)
          .bg(pal.card)
          .border_1()
          .border_color(pal.border)
          .child(
            h_flex()
              .gap(8)
              .items_center()
              .child(dot(toneColor, 8))
              .child(div().font_semibold().text_size(s.title).child(verdict.title))
          )
          .child(div().text_size(s.secondary).text_color(pal.muted).child(verdict.detail))
          .when(!this.state.missingBinary, (el) =>
            el.child(
              h_flex()
                .pt(4)
                .gap(6)
                .flex_wrap()
                .child(
                  this.checkingUpdates
                    ? disabledBtn("pb-check-busy", "Checking…", t, { spin: true })
                    : secondaryBtn("pb-check-updates", "Check updates", t, (_e, cx) => this.runChecks(cx), {
                        icon: "refresh",
                      })
                )
                .child(
                  this.busy
                    ? disabledBtn("pb-upd-all-busy", "Updating…", t, { spin: true })
                    : summary.updates > 0
                      ? amberBtn(
                          "pb-ov-update-skills",
                          `Update all (${summary.updates})`,
                          t,
                          (_e, cx) => this.updateAllSkills(cx),
                          { icon: "warning" }
                        )
                      : secondaryBtn("pb-ov-update-skills", "Update all", t, (_e, cx) => this.updateAllSkills(cx), {
                          icon: "refresh",
                        })
                )
                .child(
                  secondaryBtn("pb-run-audit", "Audit", t, (_e, cx) => this.runAudit(cx), { icon: "shield" })
                )
                .child(
                  primaryBtn(
                    "pb-quick-install",
                    "Install",
                    t,
                    () =>
                      openOverlay({
                        mod: "patchbay",
                        kind: "dialog",
                        width: 460,
                        props: {
                          role: "install",
                          kind: "skills",
                          project: this.state.project,
                          machine: this.state.machine,
                        },
                      }),
                    { icon: "plus" }
                  )
                )
            )
          )
      )
      .child(
        // 2x3 Count grid
        v_flex()
          .gap(8)
          .child(
            h_flex()
              .gap(8)
              .child(
                tile("tile-skills", "Skills", summary.skills, this.state.project ? "Global + Project" : "Global", (_e, cx) => {
                  this.tab = "library";
                  this.kind = "skills";
                  cx.notify();
                })
              )
              .child(
                tile("tile-agents", "Agents", summary.agents, "Definitions", (_e, cx) => {
                  this.tab = "library";
                  this.kind = "agents";
                  cx.notify();
                })
              )
              .child(
                tile("tile-instructions", "Instructions", summary.instructions, "Rules & blocks", (_e, cx) => {
                  this.tab = "library";
                  this.kind = "instructions";
                  cx.notify();
                })
              )
          )
          .child(
            h_flex()
              .gap(8)
              .child(
                tile("tile-servers", "Servers", summary.servers, this.state.gatewayOffline ? "Offline" : "Gateway", (_e, cx) => {
                  this.tab = "library";
                  this.kind = "servers";
                  cx.notify();
                })
              )
              .child(
                tile("tile-clients", "Clients", `${summary.connectedClients}/${summary.clients}`, "Connected", (_e, cx) => {
                  this.tab = "clients";
                  cx.notify();
                })
              )
              .child(
                tile(
                  "tile-teams",
                  "Teams",
                  summary.teams,
                  summary.pendingTeams > 0 ? `${summary.pendingTeams} pending` : "Subscribed",
                  (_e, cx) => {
                    this.tab = "teams";
                    cx.notify();
                  }
                )
              )
          )
      )
      .when(waiting.length > 0, (el) =>
        el.child(
          v_flex()
            .gap(6)
            .child(
              h_flex()
                .gap(7)
                .items_center()
                .child(dot(pal.amber, 7))
                .child(div().text_size(s.secondary).font_semibold().text_color(pal.muted).child("Needs attention"))
                .child(
                  pill(String(waiting.length), t, {
                    bg: pal.amberBg,
                    border: pal.amberBorder,
                    fg: pal.amberText,
                  })
                )
            )
            .children(
              waiting.slice(0, 8).map((item) =>
                h_flex()
                  .id(`ov-${item.id}`)
                  .px(10)
                  .py(8)
                  .gap(8)
                  .items_center()
                  .rounded(8)
                  .bg(pal.card)
                  .border_1()
                  .border_color(pal.border)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover).border_color(pal.borderStrong))
                  .on_mouse_down("left", stopProp)
                  .on_click((_e, cx) => {
                    this.tab = "library";
                    this.kind = item.kind;
                    this.selectItem(item, cx);
                  })
                  .child(uiIcon(itemIcon(item), 14, pal.muted))
                  .child(div().flex_1().truncate().font_medium().child(item.name))
                  .child(
                    pill(
                      item.findings?.length
                        ? `${item.findings.length} warn`
                        : item.update
                          ? "Update"
                          : item.serverStatus?.label || "Attention",
                      t,
                      {
                        bg: pal.amberBg,
                        border: pal.amberBorder,
                        fg: pal.amberText,
                        icon: "warning",
                      }
                    )
                  )
              )
            )
        )
      );
  }

  renderLibrary(t, s, allItems, summary, cx) {
    const pal = palette(t);
    const filtered = filterItems(allItems, {
      kind: this.kind,
      scope: this.state.project ? this.scope : "all",
      query: this.query,
    });
    const groups = groupItems(filtered);
    const updateCount = filtered.filter((i) => Boolean(i.update)).length;
    const unmanagedCount =
      this.kind === "skills" ? filtered.filter((i) => !i.managed).length : 0;

    const kindOptions = [
      { value: "skills", label: this.kind === "skills" ? `Skills (${filtered.length})` : "Skills" },
      { value: "agents", label: this.kind === "agents" ? `Agents (${filtered.length})` : "Agents" },
      { value: "instructions", label: this.kind === "instructions" ? `Rules (${filtered.length})` : "Rules" },
      { value: "servers", label: this.kind === "servers" ? `Servers (${filtered.length})` : "Servers" },
    ];

    return v_flex()
      .flex_1()
      .min_h(0)
      .child(
        // Toolbar: contextual sub-tabs + amber Update all + solid indigo Install + full-width search
        v_flex()
          .px(12)
          .py(10)
          .gap(8)
          .flex_none()
          .border_b_1()
          .border_color(pal.border)
          .child(
            h_flex()
              .gap(6)
              .items_center()
              .justify_between()
              .flex_wrap()
              .child(
                segmented(t, "pb-kind-tabs", kindOptions, this.kind, (next, cx) => {
                  this.kind = next;
                  this.selectedId = null;
                  this.preview = null;
                  cx.notify();
                })
              )
              .when(this.kind === "servers", (el) =>
                el.child(
                  h_flex()
                    .gap(6)
                    .items_center()
                    .when(!this.state.gatewayOffline, (row) =>
                      row.child(
                        this.busy
                          ? disabledBtn("pb-srv-reload-busy", "Restarting…", t, { h: 26, px: 8, spin: true })
                          : secondaryBtn(
                              "pb-srv-reload-all",
                              "Restart all",
                              t,
                              (_e, cx) =>
                                this.runMutation(cx, "Restarting servers…", (io) =>
                                  restartServer(io, this.state.machine)
                                ),
                              { h: 26, px: 8, icon: "refresh" }
                            )
                      )
                    )
                    .child(
                      secondaryBtn(
                        "pb-srv-adopt",
                        "Adopt",
                        t,
                        () =>
                          openOverlay({
                            mod: "patchbay",
                            kind: "dialog",
                            width: 480,
                            props: { role: "import-servers", machine: this.state.machine },
                          }),
                        { h: 26, px: 8 }
                      )
                    )
                    .child(
                      secondaryBtn(
                        "pb-srv-secret",
                        "Set key",
                        t,
                        () =>
                          openOverlay({
                            mod: "patchbay",
                            kind: "dialog",
                            width: 460,
                            props: { role: "secret-set", machine: this.state.machine },
                          }),
                        { h: 26, px: 8, icon: "shield" }
                      )
                    )
                    .child(
                      primaryBtn(
                        "pb-srv-add",
                        "Add server",
                        t,
                        () =>
                          openOverlay({
                            mod: "patchbay",
                            kind: "dialog",
                            width: 480,
                            props: { role: "server-add", machine: this.state.machine },
                          }),
                        { h: 26, px: 9, icon: "plus" }
                      )
                    )
                )
              )
              .when(this.kind !== "servers", (el) =>
                el.child(
                  h_flex()
                    .gap(6)
                    .items_center()
                    .when(this.kind === "skills", (row) =>
                      row
                        .when(unmanagedCount > 0, (r) =>
                          r.child(
                            secondaryBtn(
                              "pb-lib-adopt-all",
                              `Adopt all (${unmanagedCount})`,
                              t,
                              (_e, cx) =>
                                this.runMutation(cx, "Adopting skills…", async (io) => {
                                  if (this.scope === "project") {
                                    return takeOverSkills(io, this.state.machine, {
                                      all: true,
                                      project: this.state.project,
                                    });
                                  }
                                  const globalRes = await takeOverSkills(io, this.state.machine, {
                                    all: true,
                                    project: null,
                                  });
                                  const hasProjectUnmanaged =
                                    this.scope === "all" &&
                                    this.state.project &&
                                    (this.state.projectSkills || []).some((s) => !s.managed);
                                  if (!hasProjectUnmanaged) return globalRes;
                                  const projectRes = await takeOverSkills(io, this.state.machine, {
                                    all: true,
                                    project: this.state.project,
                                  });
                                  if (!globalRes.ok) return globalRes;
                                  if (!projectRes.ok) return projectRes;
                                  return {
                                    ok: true,
                                    message: `${globalRes.message} ${projectRes.message}`,
                                  };
                                }),
                              { h: 26, px: 8 }
                            )
                          )
                        )
                        .child(
                          this.busy
                            ? disabledBtn("pb-lib-upd-busy", "Updating…", t, { h: 26, px: 8, spin: true })
                            : updateCount > 0
                              ? amberBtn(
                                  "pb-lib-upd-all",
                                  `Update all (${updateCount})`,
                                  t,
                                  (_e, cx) => this.updateAllSkills(cx),
                                  { h: 26, px: 8, icon: "warning" }
                                )
                              : secondaryBtn("pb-lib-upd-all", "Update all", t, (_e, cx) => this.updateAllSkills(cx), {
                                  h: 26,
                                  px: 8,
                                })
                        )
                    )
                    .child(
                      secondaryBtn(
                        "pb-lib-new",
                        "New",
                        t,
                        () =>
                          openOverlay({
                            mod: "patchbay",
                            kind: "dialog",
                            width: 440,
                            props: {
                              role: "create-local",
                              kind: this.kind,
                              scope: this.scope,
                              project: this.state.project,
                              machine: this.state.machine,
                            },
                          }),
                        { h: 26, px: 8, icon: "edit" }
                      )
                    )
                    .child(
                      primaryBtn(
                        "pb-lib-install",
                        "Install",
                        t,
                        () =>
                          openOverlay({
                            mod: "patchbay",
                            kind: "dialog",
                            width: 460,
                            props: {
                              role: "install",
                              kind: this.kind,
                              project: this.state.project,
                              machine: this.state.machine,
                            },
                          }),
                        { h: 26, px: 9, icon: "plus" }
                      )
                    )
                )
              )
          )
          .child(
            // Full-width search bar with leading icon & ⌘K hint
            h_flex()
              .h(30)
              .px(9)
              .gap(7)
              .items_center()
              .rounded(7)
              .bg(pal.inputBg)
              .border_1()
              .border_color(pal.border)
              .child(uiIcon("search", 13, pal.dim))
              .child(
                Input.new(this.searchInput)
                  .flex_1()
                  .h(26)
                  .text_size(s.secondary)
                  .text_color(pal.fg)
              )
              .child(div().flex_none().text_size(s.label).text_color(pal.dim).child("⌘K"))
          )
      )
      .child(
        v_flex()
          .id("pb-lib-scroll")
          .flex_1()
          .min_h(0)
          .overflow_y_scrollbar()
          .p(12)
          .gap(14)
          .when(groups.length === 0, (el) =>
            el.child(
              div()
                .p(16)
                .text_size(s.secondary)
                .text_color(pal.dim)
                .child(
                  this.kind === "servers" && this.state.gatewayOffline
                    ? "Patchbay's gateway isn't running. Open Patchbay or run `patchbay serve`."
                    : `No ${this.kind} match.`
                )
            )
          )
          .children(
            groups.map((group) => {
              const gColor =
                group.key === "attention"
                  ? pal.amber
                  : group.key === "update"
                    ? pal.indigo
                    : group.key === "ready"
                      ? pal.emerald
                      : pal.dim;
              const gPill =
                group.key === "attention"
                  ? { bg: pal.amberBg, border: pal.amberBorder, fg: pal.amberText }
                  : group.key === "update"
                    ? { bg: pal.indigoBg, border: pal.indigoBorder, fg: pal.indigoText }
                    : group.key === "ready"
                      ? { bg: pal.emeraldBg, border: pal.emeraldBorder, fg: pal.emeraldText }
                      : { bg: pal.tagBg, border: pal.tagBorder, fg: pal.muted };
              return v_flex()
                .gap(6)
                .child(
                  h_flex()
                    .px(2)
                    .gap(7)
                    .items_center()
                    .child(dot(gColor, 7))
                    .child(div().text_size(s.secondary).font_medium().text_color(pal.muted).child(group.label))
                    .child(pill(String(group.items.length), t, gPill))
                )
                .children(
                  group.items.map((item) => {
                    const isSelected = item.id === this.selectedId;
                    const origin = originBadge(item);
                    const iconName = itemIcon(item);
                    const warnCount = item.findings?.length ?? 0;
                    const warnText =
                      warnCount > 0 && item.update
                        ? `${warnCount} warn · Update`
                        : warnCount > 0
                          ? `${warnCount} warn`
                          : item.serverStatus?.label || "Attention";

                    return v_flex()
                      .rounded(8)
                      .border_1()
                      .border_color(isSelected ? pal.indigo : pal.border)
                      .bg(isSelected ? pal.cardSelected : pal.card)
                      .child(
                        h_flex()
                          .id(`row-${item.id}`)
                          .px(11)
                          .py(9)
                          .gap(9)
                          .items_center()
                          .cursor_pointer()
                          .hover((st) => st.bg(isSelected ? pal.cardSelected : pal.cardHover))
                          .on_mouse_down("left", stopProp)
                          .on_click((_e, cx) => this.selectItem(item, cx))
                          .child(uiIcon(iconName, 15, item.state === "attention" ? pal.muted : pal.dim))
                          .child(
                            v_flex()
                              .flex_1()
                              .min_w(0)
                              .gap(2)
                              .child(
                                h_flex()
                                  .gap(6)
                                  .items_center()
                                  .child(div().font_semibold().text_color(pal.fg).truncate().child(item.name))
                                  .when(item.scope === "project", (row) =>
                                    row.child(pill("Project", t, { bg: pal.indigoBg, border: pal.indigoBorder, fg: pal.indigoText }))
                                  )
                              )
                              .when(Boolean(item.description || item.source), (col) =>
                                col.child(
                                  div()
                                    .text_size(s.label)
                                    .text_color(pal.muted)
                                    .truncate()
                                    .child(item.description || item.source)
                                )
                              )
                          )
                          // Right-side semantic pills & direct inline actions
                          .when(item.state === "attention", (row) =>
                            row
                              .child(
                                pill(warnText, t, {
                                  bg: pal.amberBg,
                                  border: pal.amberBorder,
                                  fg: pal.amberText,
                                  icon: "warning",
                                })
                              )
                              .when(item.kind === "servers" && item.serverStatus?.key === "needs_secret", (r) => {
                                const first = item.serverStatus?.secrets?.[0] ?? {};
                                return r.child(
                                  primaryBtn(
                                    `setkey-${item.id}`,
                                    "Set key",
                                    t,
                                    (_e, cx) => {
                                      cx.stop_propagation();
                                      openOverlay({
                                        mod: "patchbay",
                                        kind: "dialog",
                                        width: 440,
                                        props: {
                                          role: "secret-set",
                                          server: item.name,
                                          account: first.account || "",
                                          prompt: first.prompt || "",
                                          machine: this.state.machine,
                                        },
                                      });
                                    },
                                    { h: 24, px: 8 }
                                  )
                                );
                              })
                              .when(item.kind === "servers" && item.serverStatus?.key === "needs_sign_in", (r) =>
                                r.child(
                                  primaryBtn(
                                    `signin-${item.id}`,
                                    "Sign in",
                                    t,
                                    (_e, cx) => {
                                      cx.stop_propagation();
                                      this.runMutation(cx, `Signing in to ${item.name}…`, (io) =>
                                        signInServer(io, this.state.machine, item.name)
                                      );
                                    },
                                    { h: 24, px: 8 }
                                  )
                                )
                              )
                              .when(item.kind === "servers" && item.serverStatus?.key === "failed", (r) =>
                                r.child(
                                  secondaryBtn(
                                    `rst-${item.id}`,
                                    "Restart",
                                    t,
                                    (_e, cx) => {
                                      cx.stop_propagation();
                                      this.runMutation(cx, `Restarting ${item.name}…`, (io) =>
                                        restartServer(io, this.state.machine, item.name)
                                      );
                                    },
                                    { h: 24, px: 8 }
                                  )
                                )
                              )
                              .when(item.kind !== "servers" && Boolean(item.update), (r) =>
                                r.child(
                                  secondaryBtn(
                                    `upd-${item.id}`,
                                    "Update",
                                    t,
                                    (_e, cx) => {
                                      cx.stop_propagation();
                                      this.runMutation(cx, `Updating ${item.name}…`, (io) =>
                                        updateResource(io, this.state.machine, {
                                          kind: item.kind,
                                          names: [item.name],
                                          project: item.scope === "project" ? this.state.project : null,
                                        })
                                      );
                                    },
                                    { h: 24, px: 8 }
                                  )
                                )
                              )
                              .when(item.kind !== "servers" && !item.update, (r) =>
                                r.child(
                                  secondaryBtn(
                                    `fix-${item.id}`,
                                    "Audit",
                                    t,
                                    (_e, cx) => {
                                      cx.stop_propagation();
                                      openOverlay({
                                        mod: "patchbay",
                                        kind: "dialog",
                                        width: 440,
                                        props: { role: "audit", item },
                                      });
                                    },
                                    { h: 24, px: 8 }
                                  )
                                )
                              )
                          )
                          .when(item.state === "update", (row) =>
                            row.child(
                              secondaryBtn(
                                `upd-${item.id}`,
                                "Update",
                                t,
                                (_e, cx) => {
                                  cx.stop_propagation();
                                  this.runMutation(cx, `Updating ${item.name}…`, (io) =>
                                    updateResource(io, this.state.machine, {
                                      kind: item.kind,
                                      names: [item.name],
                                      project: item.scope === "project" ? this.state.project : null,
                                    })
                                  );
                                },
                                { h: 24, px: 8 }
                              )
                            )
                          )
                          .when(item.state === "ready", (row) =>
                            row
                              .child(
                                pill(
                                  item.kind === "servers"
                                    ? item.toolCount > 0
                                      ? `Ready · ${item.toolCount} tools`
                                      : "Ready · MCP"
                                    : "Ready",
                                  t,
                                  {
                                    bg: pal.emeraldBg,
                                    border: pal.emeraldBorder,
                                    fg: pal.emeraldText,
                                  }
                                )
                              )
                              .when(Boolean(origin), (r) =>
                                r.child(
                                  pill(origin, t, {
                                    bg: pal.tagBg,
                                    border: pal.tagBorder,
                                    fg: pal.muted,
                                  })
                                )
                              )
                          )
                          .child(
                            h_flex()
                              .id(`row-exp-${item.id}`)
                              .w(24)
                              .h(24)
                              .flex_none()
                              .items_center()
                              .justify_center()
                              .rounded(5)
                              .cursor_pointer()
                              .hover((st) => st.bg(pal.cardSelected))
                              .on_mouse_down("left", stopProp)
                              .on_click((_e, cx) => {
                                cx.stop_propagation();
                                openOverlay({
                                  mod: "patchbay",
                                  kind: "window",
                                  key: "patchbay-reader",
                                  width: 760,
                                  height: 640,
                                  props: {
                                    role: "reader",
                                    item,
                                    path: item.kind === "servers" ? null : item.path,
                                    machine: this.state.machine,
                                  },
                                });
                              })
                              .child(uiIcon("expand", 13, pal.dim))
                          )
                          .when(item.kind === "skills" || item.kind === "servers" || item.managed, (row) =>
                            row.child(
                              h_flex()
                                .id(`row-rm-${item.id}`)
                                .w(24)
                                .h(24)
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .rounded(5)
                                .cursor_pointer()
                                .hover((st) => st.bg(pal.cardSelected))
                                .on_mouse_down("left", stopProp)
                                .on_click((_e, cx) => {
                                  cx.stop_propagation();
                                  openOverlay({
                                    mod: "patchbay",
                                    kind: "dialog",
                                    width: 400,
                                    props: {
                                      role: "remove",
                                      kind: item.kind,
                                      name: item.name,
                                      scope: item.scope,
                                      managed: item.managed,
                                    },
                                  });
                                })
                                .child(uiIcon("trash", 13, pal.dim))
                            )
                          )
                      )
                      .when(isSelected, (card) => card.child(this.renderInlinePreview(t, s, item, cx)));
                  })
                );
            })
          )
      );
  }

  renderInlinePreview(t, s, item, cx) {
    const pal = palette(t);
    return v_flex()
      .p(10)
      .gap(8)
      .border_t_1()
      .border_color(pal.border)
      .bg(pal.bg)
      .when(item.findings?.length > 0, (el) =>
        el.child(
          v_flex()
            .p(8)
            .gap(4)
            .rounded(6)
            .bg(pal.amberBg)
            .border_1()
            .border_color(pal.amberBorder)
            .child(
              div()
                .text_size(s.secondary)
                .font_semibold()
                .text_color(pal.amberText)
                .child(`Audit findings (${item.findings.length})`)
            )
            .children(
              item.findings.slice(0, 5).map((f) =>
                div()
                  .text_size(s.label)
                  .text_color(pal.fg)
                  .child(`[${f.severity}] ${f.message} (${f.place || f.file})`)
              )
            )
        )
      )
      .when(this.previewLoading, (el) =>
        el.child(
          h_flex()
            .gap(6)
            .items_center()
            .text_size(s.secondary)
            .text_color(t.muted)
            .child(uiIcon("ring", 12, t.muted).spin(900))
            .child("Loading preview…")
        )
      )
      .when(!this.previewLoading && Boolean(this.preview?.error), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.blocked).child(this.preview.error))
      )
      .when(!this.previewLoading && Boolean(this.preview?.text), (el) => {
        const { meta, body } = splitFrontmatter(this.preview.text);
        return el.child(
          v_flex()
            .gap(8)
            .when(meta.length > 0, (col) =>
              col.child(
                v_flex()
                  .p(8)
                  .gap(4)
                  .rounded(6)
                  .bg(t.raised)
                  .border_1()
                  .border_color(t.border)
                  .children(
                    meta.map((entry) =>
                      h_flex()
                        .gap(6)
                        .items_start()
                        .text_size(s.label)
                        .child(div().flex_none().font_semibold().text_color(t.dim).child(`${entry.key}:`))
                        .child(div().flex_1().min_w(0).text_color(t.muted).child(entry.value))
                    )
                  )
              )
            )
            .when(Boolean(body), (col) =>
              col.child(
                v_flex()
                  .max_h(220)
                  .overflow_y_scrollbar()
                  .p(10)
                  .rounded(6)
                  .bg(t.background)
                  .border_1()
                  .border_color(t.border)
                  .text_size(s.secondary)
                  .text_color(t.foreground)
                  .child(TextView.markdown(`prev-${item.id}`, body).raw_html(false))
              )
            )
        );
      })
      .when(item.kind === "servers", (el) => {
        const isUrl = /^https?:\/\//i.test(item.rawServer?.target ?? "");
        const needsSignIn = item.serverStatus?.key === "needs_sign_in";
        return el.child(
          h_flex()
            .gap(6)
            .flex_wrap()
            .child(
              secondaryBtn(
                `srv-act-rst-${item.id}`,
                "Restart",
                t,
                (_e, cx) =>
                  this.runMutation(cx, `Restarting ${item.name}…`, (io) =>
                    restartServer(io, this.state.machine, item.name)
                  ),
                { h: 24, px: 8, icon: "refresh" }
              )
            )
            .child(
              secondaryBtn(
                `srv-act-key-${item.id}`,
                "Set key",
                t,
                () => {
                  const first = item.serverStatus?.secrets?.[0] ?? {};
                  openOverlay({
                    mod: "patchbay",
                    kind: "dialog",
                    width: 440,
                    props: {
                      role: "secret-set",
                      server: item.name,
                      account: first.account || "",
                      prompt: first.prompt || "",
                      machine: this.state.machine,
                    },
                  });
                },
                { h: 24, px: 8, icon: "shield" }
              )
            )
            .when(Boolean(item.path), (row) =>
              row.child(
                secondaryBtn(
                  `srv-act-edit-${item.id}`,
                  "Edit manifest",
                  t,
                  () =>
                    openOverlay({
                      mod: "patchbay",
                      kind: "window",
                      key: "patchbay-reader",
                      width: 760,
                      height: 640,
                      props: {
                        role: "reader",
                        item,
                        path: item.path,
                        machine: this.state.machine,
                        edit: true,
                      },
                    }),
                  { h: 24, px: 8, icon: "edit" }
                )
              )
            )
            .child(
              secondaryBtn(
                `srv-act-rm-${item.id}`,
                "Remove",
                t,
                () =>
                  openOverlay({
                    mod: "patchbay",
                    kind: "dialog",
                    width: 400,
                    props: {
                      role: "remove",
                      kind: "servers",
                      name: item.name,
                      managed: true,
                    },
                  }),
                { h: 24, px: 8, icon: "trash", color: "#f87171" }
              )
            )
            .when(isUrl || needsSignIn, (row) =>
              row
                .child(
                  secondaryBtn(
                    `srv-act-signin-${item.id}`,
                    needsSignIn ? "Sign in" : "Re-sign in",
                    t,
                    (_e, cx) =>
                      this.runMutation(cx, `Signing in to ${item.name}…`, (io) =>
                        signInServer(io, this.state.machine, item.name)
                      ),
                    { h: 24, px: 8 }
                  )
                )
                .child(
                  secondaryBtn(
                    `srv-act-signout-${item.id}`,
                    "Sign out",
                    t,
                    (_e, cx) =>
                      this.runMutation(cx, `Signing out of ${item.name}…`, (io) =>
                        signOutServer(io, this.state.machine, item.name)
                      ),
                    { h: 24, px: 8, color: t.muted }
                  )
                )
            )
        );
      })
      .when(item.kind !== "servers", (el) =>
        el.child(
          h_flex()
            .gap(6)
            .flex_wrap()
            .child(
              secondaryBtn(
                `act-exp-${item.id}`,
                "Expand",
                t,
                () =>
                  openOverlay({
                    mod: "patchbay",
                    kind: "window",
                    key: "patchbay-reader",
                    width: 760,
                    height: 640,
                    props: {
                      role: "reader",
                      item,
                      path: item.path,
                      machine: this.state.machine,
                    },
                  }),
                { h: 24, px: 8, icon: "expand" }
              )
            )
            .child(
              secondaryBtn(
                `srv-act-key-${item.id}`,
                "Set key",
                t,
                () => {
                  const first = item.serverStatus?.secrets?.[0] ?? {};
                  openOverlay({
                    mod: "patchbay",
                    kind: "dialog",
                    width: 440,
                    props: {
                      role: "secret-set",
                      server: item.name,
                      account: first.account || "",
                      prompt: first.prompt || "",
                      machine: this.state.machine,
                    },
                  });
                },
                { h: 24, px: 8, icon: "shield" }
              )
            )
            .when(Boolean(item.path), (row) =>
              row.child(
                secondaryBtn(
                  `act-edit-${item.id}`,
                  "Edit",
                  t,
                  () =>
                    openOverlay({
                      mod: "patchbay",
                      kind: "window",
                      key: "patchbay-reader",
                      width: 760,
                      height: 640,
                      props: {
                        role: "reader",
                        item,
                        path: item.path,
                        machine: this.state.machine,
                        edit: true,
                      },
                    }),
                  { h: 24, px: 8, icon: "edit" }
                )
              )
            )
            .when(item.kind === "skills" && !item.managed, (row) =>
              row.child(
                secondaryBtn(
                  `act-adopt-${item.id}`,
                  "Adopt",
                  t,
                  (_e, cx) =>
                    this.runMutation(cx, `Adopting ${item.name}…`, (io) =>
                      takeOverSkills(io, this.state.machine, {
                        names: [item.folder || item.name],
                        project: item.scope === "project" ? this.state.project : null,
                      })
                    ),
                  { h: 24, px: 8, icon: "check" }
                )
              )
            )
            .when(item.managed, (row) =>
              row.child(
                secondaryBtn(
                  `act-upd-${item.id}`,
                  "Update",
                  t,
                  (_e, cx) =>
                    this.runMutation(cx, `Updating ${item.name}…`, (io) =>
                      updateResource(io, this.state.machine, {
                        kind: item.kind,
                        names: [item.name],
                        project: item.scope === "project" ? this.state.project : null,
                      })
                    ),
                  { h: 24, px: 8 }
                )
              )
            )
            .child(
              secondaryBtn(
                `act-audit-${item.id}`,
                "Audit",
                t,
                () =>
                  openOverlay({
                    mod: "patchbay",
                    kind: "dialog",
                    width: 440,
                    props: { role: "audit", item },
                  }),
                { h: 24, px: 8, icon: "shield" }
              )
            )
            .when((item.findings?.length ?? 0) > 0 && Boolean(item.hash) && !item.approved, (row) =>
              row.child(
                secondaryBtn(
                  `act-approve-${item.id}`,
                  "Approve",
                  t,
                  (_e, cx) =>
                    this.runMutation(cx, `Approving ${item.name}…`, (io) =>
                      approveAudit(io, this.state.machine, { key: item.id, hash: item.hash })
                    ),
                  { h: 24, px: 8, icon: "check", color: pal.emeraldText }
                )
              )
            )
            .when(Boolean(item.approved), (row) =>
              row.child(
                secondaryBtn(
                  `act-revoke-${item.id}`,
                  "Revoke",
                  t,
                  (_e, cx) =>
                    this.runMutation(cx, `Revoking approval…`, (io) =>
                      revokeAudit(io, this.state.machine, item.id)
                    ),
                  { h: 24, px: 8, color: pal.amberText }
                )
              )
            )
            .when(item.kind === "skills" || item.managed, (row) =>
              row.child(
                secondaryBtn(
                  `act-rm-${item.id}`,
                  "Remove",
                  t,
                  () =>
                    openOverlay({
                      mod: "patchbay",
                      kind: "dialog",
                      width: 400,
                      props: {
                        role: "remove",
                        kind: item.kind,
                        name: item.name,
                        scope: item.scope,
                        managed: item.managed,
                      },
                    }),
                  { h: 24, px: 8, icon: "trash", color: "#f87171" }
                )
              )
            )
        )
      );
  }

  renderClients(t, s, cx) {
    const pal = palette(t);
    const clients = this.state.clients ?? [];
    const unconnected = clients.filter((c) => c.state === "not_connected");
    return v_flex()
      .id("pb-clients-scroll")
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .p(12)
      .gap(8)
      .when(unconnected.length > 0, (el) =>
        el.child(
          h_flex()
            .gap(6)
            .items_center()
            .justify_between()
            .child(
              div()
                .text_size(s.secondary)
                .text_color(pal.muted)
                .child(`${unconnected.length} installed client${unconnected.length === 1 ? "" : "s"} not connected`)
            )
            .child(
              primaryBtn(
                "cli-connect-all",
                `Connect all (${unconnected.length})`,
                t,
                (_e, cx) =>
                  this.runMutation(cx, "Connecting clients…", async (io) => {
                    let connectedCount = 0;
                    for (const c of unconnected) {
                      const res = await toggleClient(io, this.state.machine, { slug: c.slug, connect: true });
                      if (res.ok) connectedCount += 1;
                    }
                    return {
                      ok: true,
                      message: `Connected ${connectedCount} client${connectedCount === 1 ? "" : "s"} to Patchbay.`,
                    };
                  }),
                { h: 26, px: 9 }
              )
            )
        )
      )
      .when(clients.length === 0, (el) =>
        el.child(div().text_size(s.secondary).text_color(pal.dim).child("No clients reported."))
      )
      .children(
        clients.map((c) => {
          const connected = c.state === "connected";
          const installed = c.state !== "not_installed";
          return h_flex()
            .id(`cli-${c.slug}`)
            .px(11)
            .py(9)
            .gap(9)
            .items_center()
            .rounded(8)
            .bg(pal.card)
            .border_1()
            .border_color(pal.border)
            .child(dot(connected ? pal.emerald : installed ? pal.muted : pal.dim, 7))
            .child(
              v_flex()
                .flex_1()
                .min_w(0)
                .child(div().font_semibold().truncate().child(c.name))
                .child(
                  div()
                    .text_size(s.label)
                    .text_color(pal.muted)
                    .child(
                      connected ? "Connected to gateway" : installed ? "Installed, not connected" : "Not detected"
                    )
                )
            )
            .when(connected, (row) =>
              row.child(pill("Connected", t, { bg: pal.emeraldBg, border: pal.emeraldBorder, fg: pal.emeraldText }))
            )
            .when(installed, (row) =>
              row.child(
                secondaryBtn(
                  `cli-btn-${c.slug}`,
                  connected ? "Disconnect" : "Connect",
                  t,
                  (_e, cx) =>
                    this.runMutation(cx, `${connected ? "Disconnecting" : "Connecting"} ${c.name}…`, (io) =>
                      toggleClient(io, this.state.machine, { slug: c.slug, connect: !connected })
                    ),
                  { h: 24, px: 9 }
                )
              )
            );
        })
      );
  }

  renderTeams(t, s, cx) {
    const pal = palette(t);
    const teams = this.state.teams ?? [];
    const checkMap = new Map((this.state.teamChecks ?? []).map((c) => [c.team, c]));

    return v_flex()
      .id("pb-teams-scroll")
      .flex_1()
      .min_h(0)
      .overflow_y_scrollbar()
      .p(12)
      .gap(10)
      .child(
        h_flex()
          .gap(6)
          .items_center()
          .child(
            this.checkingUpdates
              ? disabledBtn("pb-teams-checking", "Checking…", t, { spin: true })
              : secondaryBtn("pb-teams-check", "Check teams", t, (_e, cx) => this.runChecks(cx), { icon: "refresh" })
          )
          .child(
            primaryBtn(
              "pb-teams-add",
              "Add team",
              t,
              () =>
                openOverlay({
                  mod: "patchbay",
                  kind: "dialog",
                  width: 460,
                  props: { role: "team-add", machine: this.state.machine },
                }),
              { icon: "plus" }
            )
          )
          .child(
            secondaryBtn("pb-teams-init", "Init repo", t, () =>
              openOverlay({
                mod: "patchbay",
                kind: "dialog",
                width: 460,
                props: { role: "team-init", machine: this.state.machine, folder: this.state.project || "" },
              })
            )
          )
      )
      .when(teams.length === 0, (el) =>
        el.child(
          div()
            .p(12)
            .rounded(8)
            .bg(pal.card)
            .border_1()
            .border_color(pal.border)
            .text_size(s.secondary)
            .text_color(pal.muted)
            .child("No team subscriptions yet. Add a team's git repository or initialize a new one.")
        )
      )
      .children(
        teams.map((team) => {
          const chk = checkMap.get(team.folder);
          const pending = chk?.state === "pending";
          return v_flex()
            .id(`team-${team.folder}`)
            .p(11)
            .gap(6)
            .rounded(8)
            .bg(pal.card)
            .border_1()
            .border_color(pending ? pal.amberBorder : pal.border)
            .child(
              h_flex()
                .gap(8)
                .items_center()
                .justify_between()
                .child(
                  h_flex()
                    .gap(6)
                    .items_center()
                    .child(dot(pending ? pal.amber : pal.emerald, 7))
                    .child(div().font_semibold().child(team.folder))
                    .when(team.kind === "litellm", (row) => row.child(pill("LiteLLM", t)))
                )
                .child(pill(team.short_commit || "?", t))
            )
            .child(div().text_size(s.label).text_color(pal.muted).truncate().child(team.url))
            .child(
              h_flex()
                .items_center()
                .justify_between()
                .child(div().text_size(s.label).text_color(pal.dim).child(`Accepted ${team.accepted}`))
                .when(pending, (row) =>
                  row.child(
                    primaryBtn(
                      `team-rev-${team.folder}`,
                      "Review & Accept",
                      t,
                      () =>
                        openOverlay({
                          mod: "patchbay",
                          kind: "dialog",
                          width: 480,
                          props: { role: "team-update", team: team.folder, machine: this.state.machine },
                        }),
                      { h: 24, px: 9 }
                    )
                  )
                )
            );
        })
      );
  }

  // ---- Overlays ----

  renderInstallDialog(cx) {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const items = this.discovered?.items ?? [];

    return v_flex()
      .id("pb-dlg-install")
      .w_full()
      .p(16)
      .gap(12)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child("Install from Git"))
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .child(
            segmented(
              t,
              "pb-inst-kind",
              [
                { value: "skills", label: "Skills" },
                { value: "agents", label: "Agents" },
                { value: "instructions", label: "Instructions" },
              ],
              this.installKind,
              (next, cx) => {
                this.installKind = next;
                this.discovered = null;
                cx.notify();
              }
            )
          )
          .when(this.installKind === "skills" && Boolean(this.installProject), (el) =>
            el.child(
              segmented(
                t,
                "pb-inst-scope",
                [
                  { value: "global", label: "Global" },
                  { value: "project", label: "Project" },
                ],
                this.installScope,
                (next, cx) => {
                  this.installScope = next;
                  cx.notify();
                }
              )
            )
          )
      )
      .child(
        h_flex()
          .gap(6)
          .child(
            Input.new(this.sourceInput)
              .flex_1()
              .h(32)
              .px(10)
              .rounded(7)
              .border_1()
              .border_color(t.input)
              .bg(t.background)
              .text_size(s.body)
              .text_color(t.foreground)
          )
          .child(
            this.discovering
              ? disabledBtn("pb-inst-fetching", "Fetching…", t, { h: 32, spin: true })
              : secondaryBtn("pb-inst-fetch", "Preview", t, (_e, cx) => this.fetchInstallSource(cx), { h: 32 })
          )
      )
      .when(Boolean(this.installError), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.blocked).child(this.installError))
      )
      .when(items.length > 0, (el) =>
        el.child(
          v_flex()
            .max_h(240)
            .overflow_y_scrollbar()
            .gap(6)
            .children(
              items.map((item) => {
                const picked = this.selectedNames.has(item.name);
                const findings = item.findings ?? [];
                return v_flex()
                  .id(`pick-${item.name}`)
                  .p(8)
                  .gap(4)
                  .rounded(6)
                  .bg(picked ? t.selected : t.raised)
                  .border_1()
                  .border_color(findings.length > 0 ? t.blocked : picked ? t.accent : t.border)
                  .cursor_pointer()
                  .on_mouse_down("left", stopProp)
                  .on_click((_e, cx) => {
                    if (picked) this.selectedNames.delete(item.name);
                    else this.selectedNames.add(item.name);
                    cx.notify();
                  })
                  .child(
                    h_flex()
                      .gap(8)
                      .items_center()
                      .child(div().font_semibold().flex_1().truncate().child(item.name))
                      .when(findings.length > 0, (row) =>
                        row.child(pill(`${findings.length} audit warning${findings.length === 1 ? "" : "s"}`, t, { fg: t.blocked }))
                      )
                  )
                  .when(Boolean(item.description), (col) =>
                    col.child(div().text_size(s.label).text_color(t.muted).child(item.description))
                  )
                  .when(findings.length > 0, (col) =>
                    col.children(
                      findings.slice(0, 3).map((f) =>
                        div()
                          .text_size(s.label)
                          .text_color(t.blocked)
                          .child(`• [${f.severity}] ${f.message} (${f.place || f.file})`)
                      )
                    )
                  );
              })
            )
        )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-inst-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .child(
            this.installing
              ? disabledBtn("pb-inst-busy", "Installing…", t, { spin: true })
              : this.discovered && this.selectedNames.size > 0
                ? primaryBtn("pb-inst-go", `Install (${this.selectedNames.size})`, t, (_e, cx) =>
                    this.confirmInstall(cx)
                  )
                : disabledBtn("pb-inst-none", "Install", t)
          )
      );
  }

  renderRemoveDialog() {
    const t = theme();
    const s = fontSizes();
    const p = blockProps() ?? {};
    const isLocalSkill = p.kind === "skills" && !p.managed;
    const scopeText = p.scope === "project" ? "this project" : "~/.agents/skills";
    return v_flex()
      .id("pb-dlg-remove")
      .w_full()
      .p(16)
      .gap(12)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(div().text_size(s.dialog).font_semibold().child(`Remove ${p.name}?`))
      .child(
        div()
          .text_size(s.secondary)
          .text_color(t.muted)
          .child(
            isLocalSkill
              ? `${p.name} is a local skill not tracked in the lock. Removing it will delete its folder from ${scopeText} and any client skills folders.`
              : `This removes ${p.name} from Patchbay and every client where Patchbay installed it.`
          )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-rm-cancel", "Cancel", t, () => closeOverlay(p.overlay)))
          .child(
            primaryBtn("pb-rm-ok", "Remove", t, () => {
              channel.sendRequest({
                type: "remove",
                kind: p.kind,
                name: p.name,
                scope: p.scope,
                force: isLocalSkill,
              });
              closeOverlay(p.overlay);
            })
          )
      );
  }

  renderAuditDialog(cx) {
    const t = theme();
    const pal = palette(t);
    const s = fontSizes();
    const p = blockProps() ?? {};
    const item = p.item ?? {};
    const findings = item.findings ?? [];
    const liveAgents = herdrAgents();
    const targetAgent = liveAgents.find((a) => a.focused) ?? liveAgents[0] ?? null;
    const isApproved = Boolean(
      item.approved || (item.hash && approvedMap()[item.id]?.hash === item.hash)
    );

    return v_flex()
      .id("pb-dlg-audit")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child(`Audit: ${item.name}`))
          .when(isApproved, (row) =>
            row.child(
              pill("Approved for this version", t, {
                bg: pal.emeraldBg,
                border: pal.emeraldBorder,
                fg: pal.emeraldText,
                icon: "check",
              })
            )
          )
      )
      .when(findings.length === 0, (el) =>
        el.child(
          div()
            .text_size(s.secondary)
            .text_color(t.muted)
            .child("Patchbay's pattern check found no known warnings. You can still ask an agent to review the files.")
        )
      )
      .when(findings.length > 0, (el) =>
        el.child(
          v_flex()
            .max_h(220)
            .overflow_y_scrollbar()
            .gap(6)
            .children(
              findings.map((f, idx) =>
                v_flex()
                  .id(`aud-${idx}`)
                  .p(8)
                  .gap(2)
                  .rounded(6)
                  .bg(pal.card)
                  .border_1()
                  .border_color(pal.amberBorder)
                  .child(
                    div()
                      .text_size(s.secondary)
                      .font_semibold()
                      .text_color(pal.amberText)
                      .child(`[${f.severity}] ${f.message}`)
                  )
                  .child(div().text_size(s.label).text_color(t.dim).child(f.place || f.file || ""))
                  .when(Boolean(f.excerpt), (col) =>
                    col.child(
                      div()
                        .font_family(monoFont())
                        .text_size(s.label)
                        .text_color(t.foreground)
                        .child(f.excerpt)
                    )
                  )
              )
            )
        )
      )
      .when(findings.length > 0 && Boolean(item.hash), (el) =>
        el.child(
          div()
            .text_size(s.label)
            .text_color(t.dim)
            .child("Approving pins this version's content hash. Any future update or edit automatically re-flags it for audit.")
        )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .flex_wrap()
          .child(secondaryBtn("pb-aud-close", "Close", t, () => closeOverlay(p.overlay)))
          .when(findings.length > 0 && Boolean(item.hash) && !isApproved, (row) =>
            row.child(
              secondaryBtn(
                "pb-aud-approve",
                "Approve this version",
                t,
                (_e, cx) => {
                  channel.sendRequest({ type: "audit-approve", key: item.id, hash: item.hash, name: item.name });
                  cx.notify();
                  closeOverlay(p.overlay);
                },
                { icon: "check", color: pal.emeraldText }
              )
            )
          )
          .when(isApproved, (row) =>
            row.child(
              secondaryBtn(
                "pb-aud-revoke",
                "Revoke approval",
                t,
                (_e, cx) => {
                  channel.sendRequest({ type: "audit-revoke", key: item.id, name: item.name });
                  cx.notify();
                  closeOverlay(p.overlay);
                },
                { color: pal.amberText }
              )
            )
          )
          .when(Boolean(targetAgent), (row) =>
            row.child(
              primaryBtn("pb-aud-handoff", `Ask ${targetAgent.program?.name || "agent"} to audit`, t, () => {
                const prompt = auditPromptForAgent(item);
                hc(["send", targetAgent.address, prompt]).catch(() => {});
                run("agent.focus", { terminal: targetAgent.address });
                closeOverlay(p.overlay);
              })
            )
          )
      );
  }

  renderTeamUpdateDialog() {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const prev = this.teamPreview;

    return v_flex()
      .id("pb-dlg-team-upd")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(div().text_size(s.dialog).font_semibold().child(`Team update: ${this.teamName}`))
      .when(this.teamLoading, (el) =>
        el.child(
          h_flex()
            .gap(6)
            .items_center()
            .child(uiIcon("ring", 13, t.muted).spin(900))
            .child("Fetching pending changes…")
        )
      )
      .when(Boolean(this.teamError), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.blocked).child(this.teamError))
      )
      .when(Boolean(prev && prev.up_to_date), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.muted).child("This team is already up to date."))
      )
      .when(Boolean(prev && !prev.up_to_date), (el) =>
        el.child(
          v_flex()
            .gap(6)
            .child(div().text_size(s.label).text_color(t.dim).child(`Commit ${prev.commit}`))
            .child(
              v_flex()
                .max_h(240)
                .overflow_y_scrollbar()
                .p(8)
                .rounded(6)
                .bg(t.background)
                .border_1()
                .border_color(t.border)
                .font_family(monoFont())
                .text_size(s.label)
                .child(prev.report || "No manifest changes.")
            )
        )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-tu-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .when(Boolean(prev && !prev.up_to_date && prev.commit), (row) =>
            row.child(
              primaryBtn("pb-tu-accept", `Accept ${prev.short_commit || ""}`, t, () => {
                channel.sendRequest({ type: "team-accept", team: this.teamName, commit: prev.commit });
                closeOverlay(overlay);
              })
            )
          )
      );
  }

  renderTeamAddDialog(cx) {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const prev = this.teamPreview;

    return v_flex()
      .id("pb-dlg-team-add")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(div().text_size(s.dialog).font_semibold().child("Subscribe to a team repository"))
      .child(
        h_flex()
          .gap(6)
          .child(
            Input.new(this.urlInput)
              .flex_1()
              .h(32)
              .px(10)
              .rounded(7)
              .border_1()
              .border_color(t.input)
              .bg(t.background)
              .text_size(s.body)
              .text_color(t.foreground)
          )
          .child(
            this.teamLoading
              ? disabledBtn("pb-ta-loading", "Fetching…", t, { h: 32, spin: true })
              : secondaryBtn("pb-ta-fetch", "Preview", t, (_e, cx) => this.fetchTeamAdd(cx), { h: 32 })
          )
      )
      .when(Boolean(this.teamError), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.blocked).child(this.teamError))
      )
      .when(Boolean(prev), (el) =>
        el.child(
          v_flex()
            .gap(6)
            .child(div().text_size(s.label).text_color(t.dim).child(`${prev.name} · commit ${prev.short_commit}`))
            .child(
              v_flex()
                .max_h(220)
                .overflow_y_scrollbar()
                .p(8)
                .rounded(6)
                .bg(t.background)
                .border_1()
                .border_color(t.border)
                .font_family(monoFont())
                .text_size(s.label)
                .child(prev.report || "")
            )
        )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-ta-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .when(Boolean(prev?.commit), (row) =>
            row.child(
              primaryBtn("pb-ta-accept", `Subscribe & Accept`, t, () => {
                channel.sendRequest({
                  type: "team-add-accept",
                  url: this.teamUrl.trim(),
                  branch: this.teamBranch.trim() || null,
                  name: prev.name,
                  commit: prev.commit,
                });
                closeOverlay(overlay);
              })
            )
          )
      );
  }

  renderTeamInitDialog(cx) {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const isLocal = !this.initMachine;

    return v_flex()
      .id("pb-dlg-team-init")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child("Init team repository"))
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .child(
        div()
          .text_size(s.secondary)
          .text_color(t.muted)
          .child("Creates patchbay.toml, skills/, agents/, rules/, README.md, and initializes git.")
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Folder"))
      .child(
        h_flex()
          .gap(6)
          .child(
            Input.new(this.folderInput)
              .flex_1()
              .h(32)
              .px(10)
              .rounded(7)
              .border_1()
              .border_color(t.input)
              .bg(t.background)
              .text_size(s.body)
              .text_color(t.foreground)
          )
          .when(isLocal, (row) =>
            row.child(secondaryBtn("pb-ti-browse", "Browse…", t, (_e, cx) => this.browseInitFolder(cx), { h: 32 }))
          )
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Team name"))
      .child(
        Input.new(this.nameInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .when(Boolean(this.initError), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.blocked).child(this.initError))
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-ti-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .child(
            this.initBusy
              ? disabledBtn("pb-ti-busy", "Creating…", t, { spin: true })
              : this.initFolder.trim()
                ? primaryBtn("pb-ti-go", "Initialize", t, (_e, cx) => this.submitTeamInit(cx))
                : disabledBtn("pb-ti-none", "Initialize", t)
          )
      );
  }

  renderReaderWindow(cx) {
    const t = theme();
    const pal = palette(t);
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const item = this.readerItem ?? {};
    const { meta, body } = splitFrontmatter(this.readerText);
    const canEdit = Boolean(this.readerPath);

    return v_flex()
      .id("pb-win-reader")
      .size_full()
      .bg(pal.bg)
      .text_color(pal.fg)
      .child(
        // Draggable window header (controls stop propagation)
        h_flex()
          .h(46)
          .px(14)
          .gap(8)
          .flex_none()
          .items_center()
          .justify_between()
          .bg(pal.chrome)
          .border_b_1()
          .border_color(pal.border)
          .child(
            h_flex()
              .gap(8)
              .min_w(0)
              .items_center()
              .child(uiIcon(itemIcon(item), 15, pal.indigoText))
              .child(div().font_semibold().text_size(s.title).truncate().child(item.name || "Preview"))
              .when(Boolean(this.readerPath), (row) =>
                row.child(div().text_size(s.label).text_color(pal.dim).truncate().child(this.readerPath))
              )
          )
          .child(
            h_flex()
              .gap(6)
              .flex_none()
              .items_center()
              .when((item.findings?.length ?? 0) > 0 && Boolean(item.hash) && !item.approved, (row) =>
                row.child(
                  secondaryBtn(
                    "pb-rdr-approve",
                    "Approve",
                    t,
                    (_e, cx) => {
                      channel.sendRequest({
                        type: "audit-approve",
                        key: item.id,
                        hash: item.hash,
                        name: item.name,
                      });
                      this.readerItem = { ...item, approved: true };
                      cx.notify();
                    },
                    { h: 26, px: 9, icon: "check", color: pal.emeraldText }
                  )
                )
              )
              .when(Boolean(item.approved), (row) =>
                row.child(
                  secondaryBtn(
                    "pb-rdr-revoke",
                    "Revoke",
                    t,
                    (_e, cx) => {
                      channel.sendRequest({
                        type: "audit-revoke",
                        key: item.id,
                        name: item.name,
                      });
                      this.readerItem = { ...item, approved: false };
                      cx.notify();
                    },
                    { h: 26, px: 9, color: pal.amberText }
                  )
                )
              )
              .when(canEdit && this.readerMode === "read", (row) =>
                row.child(
                  secondaryBtn(
                    "pb-rdr-edit",
                    "Edit",
                    t,
                    (_e, cx) => {
                      this.readerMode = "edit";
                      this.editorState.set_value(this.readerText);
                      cx.notify();
                    },
                    { h: 26, px: 9, icon: "edit" }
                  )
                )
              )
              .when(canEdit && this.readerMode === "edit", (row) =>
                row
                  .child(
                    secondaryBtn(
                      "pb-rdr-cancel",
                      "Preview",
                      t,
                      (_e, cx) => {
                        this.readerMode = "read";
                        cx.notify();
                      },
                      { h: 26, px: 9 }
                    )
                  )
                  .child(
                    this.readerSaving
                      ? disabledBtn("pb-rdr-saving", "Saving…", t, { h: 26, px: 9, spin: true })
                      : primaryBtn("pb-rdr-save", "Save", t, (_e, cx) => this.saveReader(cx), {
                          h: 26,
                          px: 10,
                          icon: "check",
                        })
                  )
              )
              .child(
                h_flex()
                  .id("pb-rdr-close")
                  .w(26)
                  .h(26)
                  .items_center()
                  .justify_center()
                  .rounded(6)
                  .cursor_pointer()
                  .hover((st) => st.bg(pal.cardHover))
                  .on_mouse_down("left", stopProp)
                  .on_click(() => closeOverlay(overlay))
                  .child(uiIcon("close", 14, pal.muted))
              )
          )
      )
      .when(Boolean(this.readerError), (el) =>
        el.child(
          div()
            .px(14)
            .py(8)
            .bg(pal.card)
            .border_b_1()
            .border_color("#f8717155")
            .text_size(s.secondary)
            .text_color("#f87171")
            .child(this.readerError)
        )
      )
      .when(this.readerLoading, (el) =>
        el.child(
          h_flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(8)
            .text_color(pal.muted)
            .child(uiIcon("ring", 15, pal.muted).spin(900))
            .child("Loading…")
        )
      )
      .when(!this.readerLoading && this.readerMode === "edit", (el) =>
        el.child(
          v_flex()
            .flex_1()
            .min_h(0)
            .p(12)
            .child(
              Textarea.new(this.editorState)
                .flex_1()
                .w_full()
                .p(10)
                .rounded(8)
                .bg(pal.inputBg)
                .border_1()
                .border_color(pal.borderStrong)
                .font_family(monoFont())
                .text_size(s.secondary)
                .text_color(pal.fg)
            )
        )
      )
      .when(!this.readerLoading && this.readerMode === "read", (el) =>
        el.child(
          v_flex()
            .id("pb-rdr-scroll")
            .flex_1()
            .min_h(0)
            .overflow_y_scrollbar()
            .p(16)
            .gap(12)
            .when(meta.length > 0, (col) =>
              col.child(
                v_flex()
                  .p(10)
                  .gap(5)
                  .rounded(8)
                  .bg(pal.card)
                  .border_1()
                  .border_color(pal.border)
                  .children(
                    meta.map((entry) =>
                      h_flex()
                        .gap(8)
                        .items_start()
                        .text_size(s.secondary)
                        .child(div().flex_none().font_semibold().text_color(pal.dim).child(`${entry.key}:`))
                        .child(div().flex_1().min_w(0).text_color(pal.muted).child(entry.value))
                    )
                  )
              )
            )
            .child(
              v_flex()
                .p(14)
                .rounded(8)
                .bg(pal.card)
                .border_1()
                .border_color(pal.border)
                .text_size(s.body)
                .text_color(pal.fg)
                .child(TextView.markdown(`rdr-${item.id || "doc"}`, body || this.readerText || "(Empty)").raw_html(false))
            )
        )
      );
  }

  renderCreateLocalDialog(cx) {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const slug = slugifyName(this.createName);

    return v_flex()
      .id("pb-dlg-create")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child("Create local item"))
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .child(
            segmented(
              t,
              "pb-cr-kind",
              [
                { value: "skills", label: "Skill" },
                { value: "agents", label: "Agent" },
                { value: "instructions", label: "Rule" },
              ],
              this.createKind,
              (next, cx) => {
                this.createKind = next;
                cx.notify();
              }
            )
          )
          .when(this.createKind === "skills" && Boolean(this.createProject), (el) =>
            el.child(
              segmented(
                t,
                "pb-cr-scope",
                [
                  { value: "global", label: "Global" },
                  { value: "project", label: "Project" },
                ],
                this.createScope,
                (next, cx) => {
                  this.createScope = next;
                  cx.notify();
                }
              )
            )
          )
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Name"))
      .child(
        Input.new(this.createNameInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Description"))
      .child(
        Input.new(this.createDescInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .when(Boolean(this.createError), (el) =>
        el.child(div().text_size(s.secondary).text_color("#f87171").child(this.createError))
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-cr-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .child(
            this.createBusy
              ? disabledBtn("pb-cr-busy", "Creating…", t, { spin: true })
              : slug
                ? primaryBtn("pb-cr-go", "Create & Edit", t, (_e, cx) => this.submitCreateLocal(cx))
                : disabledBtn("pb-cr-none", "Create & Edit", t)
          )
      );
  }

  renderServerAddDialog(cx) {
    const t = theme();
    const s = fontSizes();
    const overlay = blockProps()?.overlay;

    return v_flex()
      .id("pb-dlg-srv-add")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child("Add MCP server"))
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Name (optional)"))
      .child(
        Input.new(this.srvNameInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .child(div().text_size(s.label).text_color(t.dim).child("URL, command, or config JSON/TOML"))
      .child(
        Textarea.new(this.srvSnippetInput)
          .w_full()
          .h(110)
          .p(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .font_family(monoFont())
          .text_size(s.secondary)
          .text_color(t.foreground)
      )
      .child(
        div()
          .text_size(s.label)
          .text_color(t.dim)
          .child("Bearer token (optional — stored in Keychain and referenced as ${secret:<name>-token})")
      )
      .child(
        Input.new(this.srvBearerInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .when(Boolean(this.srvError), (el) =>
        el.child(div().text_size(s.secondary).text_color("#f87171").child(this.srvError))
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-sa-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .child(
            this.srvBusy
              ? disabledBtn("pb-sa-busy", "Adding…", t, { spin: true })
              : this.srvSnippet.trim()
                ? primaryBtn("pb-sa-go", "Add server", t, (_e, cx) => this.submitServerAdd(cx))
                : disabledBtn("pb-sa-none", "Add server", t)
          )
      );
  }

  renderSecretSetDialog(cx) {
    const t = theme();
    const pal = palette(t);
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const rawAccount = this.secAccount.trim();
    const secretName = rawAccount.includes("/") ? rawAccount.split("/").slice(1).join("/") : rawAccount || "my-token";

    return v_flex()
      .id("pb-dlg-secret")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(
            div()
              .text_size(s.dialog)
              .font_semibold()
              .child(this.secServer ? `Keychain secret: ${this.secServer}` : "Set Keychain secret")
          )
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .when(Boolean(this.secPrompt), (el) =>
        el.child(div().text_size(s.secondary).text_color(t.muted).child(this.secPrompt))
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Keychain account (e.g. me/my-token)"))
      .child(
        Input.new(this.secAccountInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .font_family(monoFont())
          .text_size(s.secondary)
          .text_color(t.foreground)
      )
      .child(div().text_size(s.label).text_color(t.dim).child("Secret / Bearer token value"))
      .child(
        Input.new(this.secValueInput)
          .w_full()
          .h(32)
          .px(10)
          .rounded(7)
          .border_1()
          .border_color(t.input)
          .bg(t.background)
          .text_size(s.body)
          .text_color(t.foreground)
      )
      .child(
        v_flex()
          .p(9)
          .gap(4)
          .rounded(7)
          .bg(pal.card)
          .border_1()
          .border_color(pal.border)
          .child(div().text_size(s.label).font_semibold().text_color(pal.muted).child("How to reference in patchbay.toml"))
          .child(
            div()
              .font_family(monoFont())
              .text_size(s.label)
              .text_color(pal.fg)
              .child(`headers = { Authorization = "Bearer \${secret:${secretName}}" }`)
          )
          .child(
            div()
              .font_family(monoFont())
              .text_size(s.label)
              .text_color(pal.muted)
              .child(`env = { API_TOKEN = "secret:${secretName}" }`)
          )
      )
      .when(Boolean(this.secError), (el) =>
        el.child(div().text_size(s.secondary).text_color("#f87171").child(this.secError))
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-sec-cancel", "Cancel", t, () => closeOverlay(overlay)))
          .child(
            this.secBusy
              ? disabledBtn("pb-sec-busy", "Saving…", t, { spin: true })
              : this.secAccount.trim() && this.secValue.trim()
                ? primaryBtn("pb-sec-go", "Save to Keychain", t, (_e, cx) => this.submitSecretSet(cx))
                : disabledBtn("pb-sec-none", "Save to Keychain", t)
          )
      );
  }

  renderImportServersDialog(cx) {
    const t = theme();
    const pal = palette(t);
    const s = fontSizes();
    const overlay = blockProps()?.overlay;
    const adoptable = this.impServers.filter((srv) => !srv.already_in_patchbay);

    return v_flex()
      .id("pb-dlg-import")
      .w_full()
      .p(16)
      .gap(10)
      .bg(t.popover)
      .text_color(t.foreground)
      .child(
        h_flex()
          .items_center()
          .justify_between()
          .child(div().text_size(s.dialog).font_semibold().child("Adopt servers from AI clients"))
          .child(div().text_size(s.label).text_color(t.dim).child("Esc"))
      )
      .when(this.impLoading, (el) =>
        el.child(
          h_flex()
            .gap(6)
            .items_center()
            .text_color(t.muted)
            .child(uiIcon("ring", 13, t.muted).spin(900))
            .child("Scanning AI client configs…")
        )
      )
      .when(Boolean(this.impError), (el) =>
        el.child(div().text_size(s.secondary).text_color("#f87171").child(this.impError))
      )
      .when(!this.impLoading && !this.impError && this.impServers.length === 0, (el) =>
        el.child(
          div()
            .text_size(s.secondary)
            .text_color(t.muted)
            .child("No unmanaged MCP servers found in your AI clients.")
        )
      )
      .when(!this.impLoading && this.impServers.length > 0, (el) =>
        el.child(
          v_flex()
            .max_h(240)
            .overflow_y_scrollbar()
            .gap(6)
            .children(
              this.impServers.map((srv) =>
                v_flex()
                  .id(`imp-${srv.name}`)
                  .p(8)
                  .gap(2)
                  .rounded(6)
                  .bg(pal.card)
                  .border_1()
                  .border_color(pal.border)
                  .child(
                    h_flex()
                      .gap(6)
                      .items_center()
                      .justify_between()
                      .child(div().font_semibold().child(srv.name))
                      .child(
                        srv.already_in_patchbay
                          ? pill("Already in Patchbay", t)
                          : pill((srv.clients ?? []).join(", ") || "Client", t, {
                              bg: pal.indigoBg,
                              border: pal.indigoBorder,
                              fg: pal.indigoText,
                            })
                      )
                  )
                  .when(Boolean(srv.target), (col) =>
                    col.child(div().font_family(monoFont()).text_size(s.label).text_color(t.dim).truncate().child(srv.target))
                  )
              )
            )
        )
      )
      .child(
        h_flex()
          .pt(6)
          .gap(8)
          .justify_end()
          .child(secondaryBtn("pb-imp-cancel", "Close", t, () => closeOverlay(overlay)))
          .when(adoptable.length > 0, (row) =>
            row.child(
              this.impBusy
                ? disabledBtn("pb-imp-busy", "Adopting…", t, { spin: true })
                : primaryBtn("pb-imp-go", `Adopt all (${adoptable.length})`, t, (_e, cx) =>
                    this.submitImportServers(cx)
                  )
            )
          )
      );
  }
}
