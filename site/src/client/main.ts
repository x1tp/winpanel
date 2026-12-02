// windows-apps.co.uk — client interactions (no framework, no tracking).

const $ = <T extends Element = HTMLElement>(sel: string, root: ParentNode = document) =>
  root.querySelector<T>(sel);
const $$ = <T extends Element = HTMLElement>(sel: string, root: ParentNode = document) =>
  Array.from(root.querySelectorAll<T>(sel));

const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");
const SVG_NS = "http://www.w3.org/2000/svg";

function icon(id: string, cls = "ic"): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", cls);
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(SVG_NS, "use");
  use.setAttribute("href", `#${id}`);
  svg.appendChild(use);
  return svg;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: { className?: string; text?: string; attrs?: Record<string, string> } = {},
  ...children: (Node | string | null | false)[]
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (props.className) node.className = props.className;
  if (props.text) node.textContent = props.text;
  if (props.attrs) for (const [k, v] of Object.entries(props.attrs)) node.setAttribute(k, v);
  for (const c of children) if (c) node.append(c);
  return node;
}

/* ------------------------------------------------------------------ Theme */

const THEME_KEY = "wa-theme";
const root = document.documentElement;
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");

function storedTheme(): "light" | "dark" | null {
  try {
    const t = localStorage.getItem(THEME_KEY);
    return t === "light" || t === "dark" ? t : null;
  } catch {
    return null;
  }
}

function currentTheme(): "light" | "dark" {
  const t = root.getAttribute("data-theme");
  if (t === "light" || t === "dark") return t;
  return darkQuery.matches ? "dark" : "light";
}

function applyTheme(theme: "light" | "dark") {
  root.setAttribute("data-theme", theme);
  const btn = $<HTMLButtonElement>("#theme-toggle");
  if (btn) {
    const next = theme === "dark" ? "light" : "dark";
    btn.setAttribute("aria-label", `Switch to ${next} theme`);
    btn.title = `Switch to ${next} theme`;
  }
}

function initTheme() {
  let preference = storedTheme();
  applyTheme(currentTheme());
  $("#theme-toggle")?.addEventListener("click", () => {
    const next = currentTheme() === "dark" ? "light" : "dark";
    preference = next;
    applyTheme(next);
    try {
      localStorage.setItem(THEME_KEY, next);
    } catch {
      /* storage unavailable: theme still applies for this page view */
    }
  });
  darkQuery.addEventListener("change", (e) => {
    if (!preference) applyTheme(e.matches ? "dark" : "light");
  });
  window.addEventListener("storage", (e) => {
    if (e.key !== THEME_KEY && e.key !== null) return;
    preference = storedTheme();
    applyTheme(preference ?? (darkQuery.matches ? "dark" : "light"));
  });
}

/* ------------------------------------------------------------- Nav / menu */

function initNav() {
  const toggle = $<HTMLButtonElement>("#nav-toggle");
  const nav = $("#site-nav");
  if (toggle && nav) {
    const setOpen = (open: boolean) => {
      nav.classList.toggle("is-open", open);
      toggle.setAttribute("aria-expanded", String(open));
      toggle.setAttribute("aria-label", open ? "Close menu" : "Open menu");
      const use = toggle.querySelector("use");
      use?.setAttribute("href", open ? "#i-close" : "#i-menu");
    };
    const mobile = window.matchMedia("(max-width: 760px)");
    toggle.addEventListener("click", () => {
      const open = !nav.classList.contains("is-open");
      setOpen(open);
      if (open) $("a", nav)?.focus();
    });
    mobile.addEventListener("change", () => setOpen(false));
    nav.addEventListener("click", (e) => {
      const link = (e.target as Element).closest<HTMLAnchorElement>("a");
      if (!link || !mobile.matches) return;
      setOpen(false);
      const target = document.getElementById(link.hash.slice(1));
      if (!target) return;
      target.tabIndex = -1;
      target.focus({ preventScroll: true });
    });
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && nav.classList.contains("is-open") && !$("dialog[open]")) {
        setOpen(false);
        toggle.focus();
      }
    });
  }

  // Highlight the section in view.
  const links = $$<HTMLAnchorElement>(".site-nav a");
  const map = new Map<string, HTMLAnchorElement>();
  for (const a of links) map.set(a.hash.slice(1), a);
  const groups: Record<string, string> = { apps: "apps", winpanel: "apps", search: "apps", clearspace: "apps", architecture: "architecture", downloads: "downloads" };
  const sections = Object.keys(groups).map((id) => document.getElementById(id)).filter(Boolean) as HTMLElement[];
  if (!("IntersectionObserver" in window) || sections.length === 0) return;
  const visible = new Map<string, number>();
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) visible.set(e.target.id, e.isIntersecting ? e.intersectionRatio : 0);
      let best = "";
      let bestRatio = 0;
      for (const [id, r] of visible) if (r > bestRatio) { best = id; bestRatio = r; }
      const active = best ? groups[best] : "";
      for (const [id, a] of map) {
        if (id === active) a.setAttribute("aria-current", "true");
        else a.removeAttribute("aria-current");
      }
    },
    { rootMargin: "-40% 0px -45% 0px", threshold: [0, 0.01, 0.25, 0.5, 1] },
  );
  sections.forEach((s) => io.observe(s));
}

/* ------------------------------------------------------------------ Tabs */

type TabsApi = { select: (tab: HTMLElement, focus?: boolean) => void; tabs: HTMLElement[] };

function initTabs(list: HTMLElement, onChange?: (tab: HTMLElement) => void): TabsApi {
  const tabs = $$<HTMLElement>(':scope > [role="tab"]', list);
  const select = (tab: HTMLElement, focus = false) => {
    const changed = tab.getAttribute("aria-selected") !== "true";
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute("aria-selected", String(on));
      t.tabIndex = on ? 0 : -1;
      const panel = document.getElementById(t.getAttribute("aria-controls") ?? "");
      if (panel) panel.hidden = !on;
    }
    if (focus) tab.focus({ preventScroll: true });
    if (focus || list.getAttribute("aria-orientation") !== "vertical") {
      tab.scrollIntoView({ block: "nearest", inline: "nearest", behavior: reducedMotion.matches ? "auto" : "smooth" });
    }
    if (changed) onChange?.(tab);
  };
  for (const t of tabs) t.addEventListener("click", () => select(t));
  list.addEventListener("keydown", (e) => {
    const i = tabs.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    let n = -1;
    switch (e.key) {
      case "ArrowRight":
        if (list.getAttribute("aria-orientation") === "vertical") return;
        n = (i + 1) % tabs.length;
        break;
      case "ArrowDown":
        if (list.getAttribute("aria-orientation") !== "vertical") return;
        n = (i + 1) % tabs.length;
        break;
      case "ArrowLeft":
        if (list.getAttribute("aria-orientation") === "vertical") return;
        n = (i - 1 + tabs.length) % tabs.length;
        break;
      case "ArrowUp":
        if (list.getAttribute("aria-orientation") !== "vertical") return;
        n = (i - 1 + tabs.length) % tabs.length;
        break;
      case "Home":
        n = 0;
        break;
      case "End":
        n = tabs.length - 1;
        break;
      default:
        return;
    }
    e.preventDefault();
    select(tabs[n], true);
  });
  return { select, tabs };
}

/** Radio groups (segmented controls, monitor pickers) with roving tabindex. */
function initRadioGroup(group: HTMLElement, onChange?: (btn: HTMLElement) => void) {
  const radios = $$<HTMLElement>('[role="radio"]', group);
  const select = (r: HTMLElement, focus = false) => {
    for (const x of radios) {
      const on = x === r;
      x.setAttribute("aria-checked", String(on));
      x.tabIndex = on ? 0 : -1;
    }
    if (focus) r.focus();
    onChange?.(r);
  };
  for (const r of radios) r.addEventListener("click", () => select(r));
  group.addEventListener("keydown", (e) => {
    const i = radios.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    let n = -1;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") n = (i + 1) % radios.length;
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") n = (i - 1 + radios.length) % radios.length;
    else return;
    e.preventDefault();
    select(radios[n], true);
  });
}

function initSwitch(btn: HTMLElement, onChange?: (on: boolean) => void) {
  btn.addEventListener("click", () => {
    const on = btn.getAttribute("aria-checked") !== "true";
    btn.setAttribute("aria-checked", String(on));
    onChange?.(on);
  });
}

/* --------------------------------------------------------------- Showcase */

let appTabs: TabsApi | null = null;

function initShowcase() {
  const leaveDisplay = initDisplay();
  const leaveClearspace = initClearspace();
  const syncSticks = () => {
    const visible = $("#tab-winpanel")?.getAttribute("aria-selected") === "true"
      && $("#wpt-devices")?.getAttribute("aria-selected") === "true";
    if (visible && !document.hidden && !reducedMotion.matches) startSticks();
    else stopSticks();
  };
  reducedMotion.addEventListener("change", syncSticks);
  document.addEventListener("visibilitychange", syncSticks);

  const list = $("#app-tabs");
  if (list) appTabs = initTabs(list, (tab) => {
    if (tab.id !== "tab-winpanel") leaveDisplay?.();
    if (tab.id !== "tab-clearspace") leaveClearspace?.();
    syncSticks();
  });
  const wpNav = $("#wp-nav");
  if (wpNav) {
    const narrow = window.matchMedia("(max-width: 860px)");
    const syncOrientation = () => wpNav.setAttribute("aria-orientation", narrow.matches ? "horizontal" : "vertical");
    syncOrientation();
    narrow.addEventListener("change", syncOrientation);
    initTabs(wpNav, (tab) => {
      if (tab.id !== "wpt-display") leaveDisplay?.();
      syncSticks();
    });
  }

  for (const b of $$("[data-goto-app]")) {
    b.addEventListener("click", () => {
      const target = document.getElementById(b.dataset.gotoApp ?? "");
      if (target && appTabs) appTabs.select(target, true);
    });
  }

  for (const g of $$('.monitors, .segmented[role="radiogroup"]:not(.desk-switch)')) initRadioGroup(g);

  initSound();
  initStreamline();
  initSystem();
  initSearchShots();
}

/* Display: 15-second safe revert */
function initDisplay() {
  const pane = $("#wpp-display");
  const apply = $<HTMLButtonElement>("#display-apply");
  const status = $("#display-status");
  const scrim = $<HTMLDialogElement>("#revert-dialog");
  const count = $("#revert-count");
  const bar = $("#revert-bar");
  const keep = $<HTMLButtonElement>("#revert-keep");
  const revert = $<HTMLButtonElement>("#revert-now");
  if (!pane || !apply || !status || !scrim || !count || !bar || !keep || !revert) return;

  const controls = $$<HTMLElement>("[data-display]", pane);
  const snapshot = () =>
    controls.map((c) => (c instanceof HTMLSelectElement ? String(c.selectedIndex) : c.getAttribute("aria-checked") ?? ""));
  const restore = (vals: string[]) =>
    controls.forEach((c, i) => {
      if (c instanceof HTMLSelectElement) c.selectedIndex = Number(vals[i]);
      else c.setAttribute("aria-checked", vals[i]);
    });

  let committed = snapshot();
  let timer = 0;
  let deadline = 0;
  let progress: Animation | undefined;

  const setStatus = (text: string, cls = "") => {
    status.textContent = text;
    status.className = `pane-status ${cls}`.trim();
  };
  const refreshPending = () => {
    const pending = snapshot().some((v, i) => v !== committed[i]);
    setStatus(pending ? "Changes pending — Apply to preview them" : "No pending changes", pending ? "is-warn" : "");
  };

  controls.forEach((c) => {
    if (c instanceof HTMLSelectElement) c.addEventListener("change", refreshPending);
    else initSwitch(c, refreshPending);
  });

  const close = (kept: boolean) => {
    if (!scrim.open) return;
    window.clearInterval(timer);
    progress?.cancel();
    scrim.close();
    if (kept && performance.now() < deadline) {
      committed = snapshot();
      setStatus("Settings kept", "is-ok");
    } else {
      restore(committed);
      setStatus("Reverted to previous settings", "is-ok");
    }
    if (apply.getClientRects().length) apply.focus({ preventScroll: true });
  };

  apply.addEventListener("click", () => {
    if (scrim.open) return;
    count.textContent = "15";
    scrim.showModal();
    deadline = performance.now() + 15_000;
    if (!reducedMotion.matches) {
      progress = bar.animate([{ transform: "scaleX(1)" }, { transform: "scaleX(0)" }], { duration: 15_000, fill: "forwards" });
    }
    timer = window.setInterval(() => {
      const remaining = Math.ceil((deadline - performance.now()) / 1000);
      if (remaining <= 0) close(false);
      else if (count.textContent !== String(remaining)) count.textContent = String(remaining);
    }, 100);
  });
  keep.addEventListener("click", () => close(true));
  revert.addEventListener("click", () => close(false));
  scrim.addEventListener("cancel", (e) => {
    e.preventDefault();
    close(false);
  });
  return () => close(false);
}

/* Sound: live mixer values */
function initSound() {
  for (const input of $$<HTMLInputElement>('#wpp-sound input[type="range"]')) {
    const out = input.parentElement?.querySelector("output");
    const sync = () => {
      input.style.setProperty("--pct", `${input.value}%`);
      if (out) out.textContent = input.value;
    };
    input.addEventListener("input", sync);
    sync();
  }
}

/* Streamline: baselines + undo */
function initStreamline() {
  const toggles = $$<HTMLElement>("[data-stream]");
  const apply = $<HTMLButtonElement>("#stream-apply");
  const undo = $<HTMLButtonElement>("#stream-undo");
  const status = $("#stream-status");
  const toast = $("#stream-toast");
  const toastText = $("#stream-toast-text");
  if (!apply || !undo || !status || !toast || !toastText) return;

  const read = () => toggles.map((t) => t.getAttribute("aria-checked") === "true");
  let committed = read();
  let baseline: boolean[] | null = null;
  let toastTimer = 0;

  const showToast = (title: string, text: string) => {
    const strong = toast.querySelector("strong");
    if (strong) strong.textContent = title;
    toastText.textContent = text;
    toast.hidden = false;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => (toast.hidden = true), 4200);
  };

  const refresh = () => {
    const n = read().filter((v, i) => v !== committed[i]).length;
    apply.disabled = n === 0;
    status.className = `pane-status ${n ? "is-warn" : ""}`.trim();
    status.textContent = n ? `${n} pending change${n > 1 ? "s" : ""}` : baseline ? "Applied · undo available" : "No pending changes";
  };

  toggles.forEach((t) => initSwitch(t, refresh));

  apply.addEventListener("click", () => {
    const now = read();
    const n = now.filter((v, i) => v !== committed[i]).length;
    baseline = committed;
    committed = now;
    undo.hidden = false;
    refresh();
    showToast("Baseline saved", `${n} previous value${n > 1 ? "s" : ""} captured before applying. Export as .reg any time.`);
  });

  undo.addEventListener("click", () => {
    if (!baseline) return;
    toggles.forEach((t, i) => t.setAttribute("aria-checked", String(baseline![i])));
    committed = baseline;
    baseline = null;
    undo.hidden = true;
    refresh();
    toggles[0]?.focus({ preventScroll: true });
    showToast("Restored", "Settings rolled back to the saved baseline.");
  });
}

/* System: elevation explainer */
function initSystem() {
  const btn = $<HTMLButtonElement>("#hosts-edit");
  const note = $("#elev-note");
  if (!btn || !note) return;
  btn.setAttribute("aria-expanded", "false");
  btn.setAttribute("aria-controls", "elev-note");
  btn.addEventListener("click", () => {
    const open = note.hidden;
    note.hidden = !open;
    btn.setAttribute("aria-expanded", String(open));
  });
}

/* Devices: illustrative stick drift */
let stickTimer = 0;
function startSticks() {
  if (stickTimer || reducedMotion.matches) return;
  const l = $("#stick-l");
  const r = $("#stick-r");
  const out = { lx: $("#lx"), ly: $("#ly"), rx: $("#rx"), ry: $("#ry") };
  if (!l || !r) return;
  let t = 0;
  const fmt = (v: number) => `${v < 0 ? "−" : "+"}${Math.abs(v).toFixed(3)}`;
  stickTimer = window.setInterval(() => {
    t += 0.12;
    const lx = Math.sin(t * 1.3) * 0.02 + (Math.random() - 0.5) * 0.01;
    const ly = Math.cos(t * 0.9) * 0.015 + (Math.random() - 0.5) * 0.01;
    // Right stick shows a drift bias outside the dead zone.
    const rx = 0.06 + Math.sin(t * 0.7) * 0.025 + (Math.random() - 0.5) * 0.012;
    const ry = 0.05 + Math.cos(t * 0.6) * 0.02 + (Math.random() - 0.5) * 0.012;
    const px = 49; // radius in px
    l.style.transform = `translate(${lx * px * 6}px, ${ly * px * 6}px)`;
    r.style.transform = `translate(${rx * px * 6}px, ${ry * px * 6}px)`;
    if (out.lx) out.lx.textContent = fmt(lx);
    if (out.ly) out.ly.textContent = fmt(-ly);
    if (out.rx) out.rx.textContent = fmt(rx);
    if (out.ry) out.ry.textContent = fmt(-ry);
  }, 120);
}
function stopSticks() {
  window.clearInterval(stickTimer);
  stickTimer = 0;
}

/* Search: real screenshot states */
function initSearchShots() {
  const group = $(".desk-switch");
  const edge = $<HTMLImageElement>("#shot-edge");
  const empty = $<HTMLImageElement>("#shot-empty");
  if (!group || !edge || !empty) return;
  initRadioGroup(group, (btn) => {
    const showEdge = btn.dataset.shot === "edge";
    edge.hidden = !showEdge;
    empty.hidden = showEdge;
  });
}

/* ------------------------------------------------------------- Clearspace */

type CsFile = {
  id: string;
  name: string;
  path: string;
  bytes: number;
  kind: "large" | "temp";
  protected?: boolean;
  changed?: boolean; // simulated: modified since scan
};

const GB = 1024 ** 3;
const MB = 1024 ** 2;

const CS_FILES: CsFile[] = [
  { id: "f1", name: "dev-disk.vhdx", path: "C:\\Users\\you\\Documents\\VMs\\dev-disk.vhdx", bytes: 12.4 * GB, kind: "large" },
  { id: "f2", name: "windows-install.iso", path: "C:\\Users\\you\\Downloads\\windows-install.iso", bytes: 5.42 * GB, kind: "large" },
  { id: "f3", name: "capture-2026-11-28.mp4", path: "C:\\Users\\you\\Videos\\Captures\\capture-2026-11-28.mp4", bytes: 3.17 * GB, kind: "large" },
  { id: "f4", name: "project-archive.zip", path: "C:\\Users\\you\\Downloads\\project-archive.zip", bytes: 1.86 * GB, kind: "large" },
  { id: "f5", name: "resources.pak", path: "C:\\Users\\you\\AppData\\Local\\Programs\\Editor\\resources.pak", bytes: 0.41 * GB, kind: "large", protected: true },
  { id: "f6", name: "render-cache.bin", path: "C:\\Users\\you\\AppData\\Local\\Temp\\render-cache.bin", bytes: 812 * MB, kind: "temp", changed: true },
  { id: "f7", name: "installer-7f3a.tmp", path: "C:\\Users\\you\\AppData\\Local\\Temp\\installer-7f3a.tmp", bytes: 214 * MB, kind: "temp" },
  { id: "f8", name: "crashdump-0412.dmp", path: "C:\\Users\\you\\AppData\\Local\\Temp\\crashdump-0412.dmp", bytes: 96 * MB, kind: "temp" },
];

const CS_FOLDERS = [
  { name: "Documents", bytes: 18.9 * GB },
  { name: "Downloads", bytes: 11.3 * GB },
  { name: "Videos", bytes: 7.6 * GB },
  { name: "AppData\\Local\\Temp", bytes: 1.4 * GB },
  { name: "Pictures", bytes: 1.1 * GB },
  { name: "AppData\\Local\\Programs", bytes: 0.9 * GB, protected: true },
];

function fmtBytes(b: number): string {
  if (b >= GB) return `${(b / GB).toFixed(b >= 10 * GB ? 1 : 2)} GB`;
  if (b >= MB) return `${Math.round(b / MB)} MB`;
  return `${Math.round(b / 1024)} KB`;
}

function initClearspace() {
  const folderList = $("#cs-folder-list");
  const fileList = $("#cs-file-list");
  const status = $("#cs-status");
  const scanBtn = $<HTMLButtonElement>("#cs-scan");
  const scanLabel = $("#cs-scan-label");
  const exportBtn = $<HTMLButtonElement>("#cs-export");
  const selectedOut = $("#cs-selected");
  const review = $<HTMLButtonElement>("#cs-review");
  const dialog = $<HTMLDialogElement>("#cs-dialog");
  const verifyList = $("#cs-verify-list");
  const confirm = $<HTMLButtonElement>("#cs-confirm");
  const cancel = $<HTMLButtonElement>("#cs-cancel");
  if (!folderList || !fileList || !status || !scanBtn || !scanLabel || !exportBtn || !selectedOut || !review || !dialog || !verifyList || !confirm || !cancel) return;

  let files = CS_FILES.slice();
  let shown = files.length;
  let scanning = false;
  let scanTimer = 0;
  const movedFiles = new Set<string>();
  const selected = new Set<string>();

  const setStatus = (pill: string, pillCls: string, text: string) => {
    status.replaceChildren(el("span", { className: `pill ${pillCls}`, text: pill }), el("span", { className: "num", text }));
  };

  const renderFolders = (fraction: number) => {
    const max = CS_FOLDERS[0].bytes;
    folderList.replaceChildren(
      ...CS_FOLDERS.map((f) => {
        const bytes = f.bytes * fraction;
        const bar = el("span");
        bar.style.width = `${Math.max(2, (bytes / max) * 100)}%`;
        return el(
          "li",
          { className: f.protected ? "f-protected" : "" },
          el(
            "div",
            { className: "f-top" },
            el("span", { className: "f-name" }, icon("i-folder"), f.name, f.protected ? el("span", { className: "tag tag-lock", text: "Protected" }) : null),
            el("span", { className: "f-size num", text: fmtBytes(bytes) }),
          ),
          el("div", { className: "f-bar" }, bar),
        );
      }),
    );
  };

  const updateSelection = () => {
    const sel = files.filter((f) => selected.has(f.id));
    const total = sel.reduce((s, f) => s + f.bytes, 0);
    selectedOut.textContent = sel.length ? `${sel.length} selected · ${fmtBytes(total)}` : "Nothing selected";
    review.disabled = sel.length === 0 || scanning;
  };

  const renderFiles = () => {
    const visible = files.slice(0, shown);
    fileList.replaceChildren(
      ...visible.map((f) => {
        const cb = el("input", { className: "fl-check", attrs: { type: "checkbox", id: `cs-${f.id}` } }) as HTMLInputElement;
        cb.checked = selected.has(f.id);
        cb.disabled = !!f.protected || scanning;
        if (f.protected) cb.setAttribute("aria-describedby", `cs-${f.id}-lock`);
        cb.addEventListener("change", () => {
          if (cb.checked) selected.add(f.id);
          else selected.delete(f.id);
          updateSelection();
        });
        const label = el(
          "label",
          { attrs: { for: `cs-${f.id}` } },
          icon("i-file"),
          el(
            "span",
            { className: "r-text" },
            el(
              "span",
              { className: "r-name" },
              f.name,
              f.kind === "temp" ? el("span", { className: "tag tag-temp", text: "Temp · >24h" }) : null,
              f.protected ? el("span", { className: "tag tag-lock", attrs: { id: `cs-${f.id}-lock` }, text: "Program folder · protected" }) : null,
            ),
            el("span", { className: "r-path", text: f.path }),
          ),
          el("span", { className: "r-size num", text: fmtBytes(f.bytes) }),
        );
        return el("li", { className: `cs-row${f.protected ? " is-protected" : ""}` }, cb, label);
      }),
    );
    updateSelection();
  };

  const finishScan = (cancelled: boolean) => {
    window.clearInterval(scanTimer);
    scanning = false;
    exportBtn.disabled = false;
    scanLabel.textContent = "Rescan";
    if (cancelled) {
      setStatus("Partial scan", "pill-warn", `Cancelled. Showing ${shown} sample results from the incomplete scan.`);
      renderFolders(shown / Math.max(1, files.length));
    } else {
      setStatus("Scan complete", "pill-ok", `${(128406 - movedFiles.size).toLocaleString("en-GB")} files · 3 skipped (links & placeholders)`);
      renderFolders(1);
    }
    renderFiles();
  };

  const startScan = () => {
    scanning = true;
    exportBtn.disabled = true;
    selected.clear();
    files = CS_FILES.filter((f) => !movedFiles.has(f.id)).map((f) => ({ ...f, changed: false }));
    shown = 0;
    scanLabel.textContent = "Cancel";
    setStatus("Scanning…", "pill-run", "Starting scan");
    renderFolders(0.02);
    renderFiles();
    const step = reducedMotion.matches ? 600 : 260;
    scanTimer = window.setInterval(() => {
      shown = Math.min(files.length, shown + 1);
      const total = 128406 - movedFiles.size;
      const scanned = Math.floor(total * shown / files.length);
      setStatus("Scanning…", "pill-run", `${scanned.toLocaleString("en-GB")} files · cancel any time for partial results`);
      renderFolders(shown / files.length);
      renderFiles();
      if (shown >= files.length) finishScan(false);
    }, step);
  };

  scanBtn.addEventListener("click", () => (scanning ? finishScan(true) : startScan()));

  exportBtn.addEventListener("click", () => {
    if (scanning) return;
    const partial = shown < files.length;
    setStatus("Report preview", partial ? "pill-warn" : "pill-ok",
      `clearspace-report.json · ${shown} sample results${partial ? " · partial scan" : ""} · simulated export`);
  });

  // Review dialog
  let reviewRun = 0;
  const openDialog = () => {
    if (dialog.open || review.disabled) return;
    const sel = files.filter((f) => selected.has(f.id));
    verifyList.replaceChildren(
      ...sel.map((f) =>
        el(
          "li",
          { className: "verify-item", attrs: { "data-id": f.id } },
          el("div", { className: "v-top" }, el("strong", { text: f.name }), el("span", { className: "num", text: fmtBytes(f.bytes) })),
          el("span", { className: "v-path", text: f.path }),
        ),
      ),
    );
    confirm.disabled = false;
    confirm.hidden = false;
    cancel.textContent = "Cancel";
    dialog.showModal();
  };
  const closeDialog = () => {
    if (!dialog.open) return;
    reviewRun += 1;
    dialog.close();
    if (scanBtn.getClientRects().length) {
      (review.disabled ? scanBtn : review).focus({ preventScroll: true });
    }
  };

  const CHECKS = ["Path", "Link attributes", "Size", "Modified time"];

  confirm.addEventListener("click", async () => {
    if (!dialog.open || confirm.disabled) return;
    const run = ++reviewRun;
    confirm.disabled = true;
    cancel.focus();
    const items = $$<HTMLElement>(".verify-item", verifyList);
    const delay = (ms: number) => new Promise((r) => setTimeout(r, reducedMotion.matches ? 0 : ms));
    const moved: string[] = [];
    for (const item of items) {
      const f = files.find((x) => x.id === item.dataset.id);
      if (!f) continue;
      const checks = el("ul", { className: "verify-checks" });
      item.append(checks);
      let ok = true;
      for (const c of CHECKS) {
        await delay(140);
        if (run !== reviewRun) return;
        const fail = !!f.changed && (c === "Size" || c === "Modified time");
        const li = el("li", { className: fail ? "bad" : "ok" }, icon(fail ? "i-close" : "i-check"), c);
        checks.append(li);
        if (fail) ok = false;
      }
      await delay(120);
      if (run !== reviewRun) return;
      item.append(
        el("div", {
          className: `v-result ${ok ? "ok" : "bad"}`,
          text: ok ? "Moved to Recycle Bin (IFileOperation) · restorable" : "Refused — file changed since the scan. Rescan to review it again.",
        }),
      );
      if (ok) moved.push(f.id);
    }
    shown -= moved.length;
    for (const id of moved) {
      movedFiles.add(id);
      selected.delete(id);
    }
    files = files.filter((f) => !movedFiles.has(f.id));
    renderFiles();
    confirm.hidden = true;
    cancel.textContent = "Done";
    cancel.focus();
    const refused = items.length - moved.length;
    setStatus(
      "Cleanup finished",
      refused ? "pill-warn" : "pill-ok",
      `${moved.length} moved to Recycle Bin${refused ? ` · ${refused} refused` : ""} · empty the Recycle Bin yourself to free space`,
    );
  });

  review.addEventListener("click", openDialog);
  cancel.addEventListener("click", closeDialog);
  let backdropPress = false;
  dialog.addEventListener("pointerdown", (e) => {
    backdropPress = e.target === dialog;
  });
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    closeDialog();
  });
  dialog.addEventListener("click", (e) => {
    if (backdropPress && e.target === dialog) closeDialog();
    backdropPress = false;
  });

  renderFolders(1);
  renderFiles();
  return () => {
    closeDialog();
    if (scanning) finishScan(true);
  };
}

/* ------------------------------------------------------------------ Copy */

async function copyText(text: string, isCurrent: () => boolean): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    if (!isCurrent()) return false;
    const focus = document.activeElement;
    const ta = el("textarea", { attrs: { readonly: "", "aria-hidden": "true" } });
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.top = "0";
    ta.style.opacity = "0";
    document.body.append(ta);
    ta.select();
    let ok = false;
    try {
      ok = document.execCommand("copy");
    } catch {
      ok = false;
    }
    ta.remove();
    if (focus instanceof HTMLElement) focus.focus({ preventScroll: true });
    return ok;
  }
}

function initCopy() {
  const live = el("div", { className: "visually-hidden", attrs: { role: "status", "aria-live": "polite" } });
  document.body.append(live);
  for (const btn of $$<HTMLButtonElement>("[data-copy-target]")) {
    const label = btn.querySelector("span");
    const original = label?.textContent ?? "Copy";
    const use = btn.querySelector("use");
    let t = 0;
    let request = 0;
    btn.addEventListener("click", async () => {
      const src = document.getElementById(btn.dataset.copyTarget ?? "");
      if (!src) return;
      const id = ++request;
      const isCurrent = () => id === request;
      const ok = await copyText((src.textContent ?? "").trim(), isCurrent);
      if (!isCurrent()) return;
      if (label) label.textContent = ok ? "Copied" : "Press Ctrl+C";
      btn.classList.toggle("is-copied", ok);
      use?.setAttribute("href", ok ? "#i-check" : "#i-copy");
      live.textContent = ok ? `${original.replace("Copy ", "")} copied to clipboard` : "Copy failed — select the text and press Ctrl+C";
      if (!ok) {
        const range = document.createRange();
        range.selectNodeContents(src);
        const s = window.getSelection();
        s?.removeAllRanges();
        s?.addRange(range);
      }
      window.clearTimeout(t);
      t = window.setTimeout(() => {
        if (label) label.textContent = original;
        btn.classList.remove("is-copied");
        use?.setAttribute("href", "#i-copy");
      }, 2000);
    });
  }
}

/* ------------------------------------------------------------------ Boot */

function boot() {
  initTheme();
  initNav();
  initShowcase();
  initCopy();
  const year = $("#year");
  if (year) year.textContent = String(new Date().getFullYear());
}

if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot);
else boot();
