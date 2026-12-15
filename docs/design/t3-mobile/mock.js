/* ───────────────────────────────────────────────────────────────────────────
   T3 Mobile — mock shell
   Builds the app bar and the bottom tab bar on every page so the layout is
   defined once, keeps the light/dark choice across pages, and wires the small
   interactions a review needs (switches, chips, bottom sheet).

   Page contract (attributes on <body>):
     data-tab="/inputs"        which bottom tab is active
     data-title="Inputs"       app-bar title
     data-subtitle="12 points" app-bar subtitle
     data-back="home.html"     shows a back button (omit on tab roots)
     data-chip="1"             app bar shows the device chip instead of a title
     data-alarm="2"            alarm count badge (bell + More tab)
   ─────────────────────────────────────────────────────────────────────────── */
(() => {
  const THEME_KEY = "t3mock-theme";

  const ICONS = {
    home: '<path d="M3 9.5L10 3l7 6.5V17H3z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/>',
    inputs: '<path d="M4 5h12M4 10h12M4 15h8" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>',
    outputs: '<path d="M10 3v14M6 7h8M6 13h8" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>',
    variables: '<path d="M5 15V7m5 8V4m5 11v-5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>',
    more: '<path d="M4 6h12M4 10h12M4 14h12" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/>',
    back: '<path d="M12 4l-6 6 6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
    bell: '<path d="M10 2.6a5 5 0 00-5 5v3l-1.4 2.4a.6.6 0 00.5.9h11.8a.6.6 0 00.5-.9L15 10.6v-3a5 5 0 00-5-5zM8 16a2 2 0 004 0" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    kebab: '<circle cx="4" cy="10" r="1.7" fill="currentColor"/><circle cx="10" cy="10" r="1.7" fill="currentColor"/><circle cx="16" cy="10" r="1.7" fill="currentColor"/>',
    sun: '<circle cx="10" cy="10" r="3.6" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10 2.4v2M10 15.6v2M2.4 10h2M15.6 10h2M4.6 4.6l1.4 1.4M14 14l1.4 1.4M15.4 4.6L14 6M6 14l-1.4 1.4" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>',
    moon: '<path d="M15.5 12.4A6.2 6.2 0 018 4.6a6.6 6.6 0 107.5 7.8z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/>',
    chev: '<path d="M8 4l6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/>',
    down: '<path d="M2 4l4 4 4-4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>',
  };

  const TABS = [
    { id: "home", label: "Home", href: "home.html", icon: "home" },
    { id: "inputs", label: "Inputs", href: "inputs.html", icon: "inputs" },
    { id: "outputs", label: "Outputs", href: "outputs.html", icon: "outputs" },
    { id: "variables", label: "Variables", href: "variables.html", icon: "variables" },
    { id: "more", label: "More", href: "more.html", icon: "more" },
  ];

  const svg = (name, size = 20) =>
    `<svg width="${size}" height="${size}" viewBox="0 0 20 20" aria-hidden="true">${ICONS[name] || ""}</svg>`;

  /* ── theme ───────────────────────────────────────────────────────────── */
  function applyTheme(value) {
    document.documentElement.dataset.theme = value;
    try { localStorage.setItem(THEME_KEY, value); } catch (_) { /* file:// may block */ }
  }

  function initialTheme() {
    const url = new URLSearchParams(location.search).get("theme");
    if (url) return url;
    try { return localStorage.getItem(THEME_KEY) || "light"; } catch (_) { return "light"; }
  }

  /* ── shell ───────────────────────────────────────────────────────────── */
  /* a link can seed the page it opens: unit.html#name=kW|code=36 */
  function readSeed() {
    let raw = "";
    try {
      raw = decodeURIComponent(location.hash.replace(/^#/, ""));
    } catch (_) {
      raw = location.hash.replace(/^#/, "");
    }
    const map = {};
    if (raw.indexOf("=") > 0) {
      raw.split("|").forEach((pair) => {
        const eq = pair.indexOf("=");
        if (eq > 0) map[pair.slice(0, eq)] = pair.slice(eq + 1);
      });
    }
    return { raw, map };
  }

  function buildShell() {
    const body = document.body;
    const page = document.getElementById("page");
    if (!page) return;

    const d = body.dataset;
    const seed = readSeed().map;
    const alarms = Number(d.alarm || 0);
    const shell = document.createElement("div");
    shell.className = "shell";

    /* app bar */
    const bar = document.createElement("header");
    bar.className = d.chip === "1" ? "appbar appbar-unified" : "appbar";
    let html = "";
    if (d.back) {
      html += `<a class="icon-btn" href="${d.back}" aria-label="Back">${svg("back", 18)}</a>`;
    }
    if (d.chip === "1") {
      const chipName = seed.device || "TSTAT-11 #1028";
      const chipMeta = seed.ip ? `${seed.ip} · online` : "192.168.1.66 · online";
      html += `
        <a class="device-chip" href="devices.html#device=${encodeURIComponent(chipName)}|ip=${encodeURIComponent(
          seed.ip || "192.168.1.66"
        )}">
          <span class="dot"></span>
          <span class="names"><b>${chipName}</b><span>${chipMeta}</span></span>
          ${svg("down", 12)}
        </a>`;
    } else {
      const seededTitle = d.titleFrom ? seed[d.titleFrom] : "";
      html += `<div class="titles"><b>${seededTitle || d.title || "T3000"}</b>${
        d.subtitle ? `<span>${d.subtitle}</span>` : ""
      }</div>`;
    }
    const actions = `<a class="icon-btn" href="alarms.html" aria-label="Alarms"${
      alarms ? ` style="position:relative"` : ""
    }>${svg("bell")}${alarms ? `<span class="badge">${alarms}</span>` : ""}</a>` +
      `<button class="icon-btn" type="button" data-theme-toggle aria-label="Theme"></button>` +
      `<a class="icon-btn" href="more.html" aria-label="More">${svg("kebab")}</a>`;
    html += d.chip === "1" ? `<div class="appbar-actions">${actions}</div>` : actions;
    bar.innerHTML = html;

    /* tab bar */
    const tabs = document.createElement("nav");
    tabs.className = "tabbar";
    tabs.innerHTML = TABS.map((t) => {
      const active = d.tab === t.id;
      const badge =
        t.id === "more" && alarms ? `<span class="badge">${alarms}</span>` : "";
      return `<a class="tab" href="${t.href}"${
        active ? ' aria-selected="true"' : ' aria-selected="false"'
      }>${svg(t.icon)}${t.label}${badge}</a>`;
    }).join("");

    shell.appendChild(bar);
    shell.appendChild(page);
    shell.appendChild(tabs);
    body.insertBefore(shell, body.firstChild);

    paintThemeButton();
  }

  function paintThemeButton() {
    const btn = document.querySelector("[data-theme-toggle]");
    if (!btn) return;
    const dark = document.documentElement.dataset.theme === "dark";
    btn.innerHTML = svg(dark ? "sun" : "moon", 18);
    btn.setAttribute("aria-label", dark ? "Switch to light theme" : "Switch to dark theme");
  }

  /* ── interactions ────────────────────────────────────────────────────── */
  function wire() {
    /* A link carries the row's values into the page it opens:
       href="unit.html#title=Custom 3 · kW|name=kW" → [data-fill-field="name"] */
    function applyFill(root, spec) {
      if (!root || !spec) return;
      spec.split("|").forEach((pair) => {
        const eq = pair.indexOf("=");
        if (eq < 0) return;
        const key = pair.slice(0, eq);
        const value = pair.slice(eq + 1);
        root.querySelectorAll(`[data-fill-field="${key}"]`).forEach((el) => {
          if (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.tagName === "SELECT") {
            el.value = value;
          } else {
            el.textContent = value;
          }
        });
      });
    }

    const seed = readSeed();
    if (seed.raw.indexOf("=") > 0) applyFill(document, seed.raw);

    /* a page can be held read-only by the record it opened:
       <main data-lock-field="builtin"> + #builtin=1 */
    const lockHost = document.querySelector("[data-lock-field]");
    const lockValue = lockHost ? seed.map[lockHost.dataset.lockField] : undefined;
    const lockDefault = lockHost && lockValue === undefined && lockHost.hasAttribute("data-lock-default");
    if (lockHost && (lockValue === "1" || lockDefault)) {
      lockHost.classList.add("is-locked");
      lockHost.querySelectorAll("input, select, textarea").forEach((el) => {
        el.disabled = true;
      });
      lockHost.querySelectorAll(".switch").forEach((el) => el.setAttribute("aria-disabled", "true"));
      lockHost.querySelectorAll(".btn.primary").forEach((el) => {
        el.setAttribute("aria-disabled", "true");
        el.setAttribute("tabindex", "-1");
      });
    }

    /* the device list marks whichever device the page arrived with */
    const deviceCards = document.querySelectorAll("[data-device]");
    if (deviceCards.length) {
      deviceCards.forEach((card) => {
        const isSel = seed.map.device
          ? card.dataset.device === seed.map.device
          : card.hasAttribute("data-current");
        card.classList.toggle("current", isSel);
        const pill = card.querySelector("[data-pill]");
        if (pill) {
          pill.textContent = isSel ? "Selected" : card.dataset.type || "";
          pill.className = isSel ? "pill info" : card.dataset.pill || "pill neutral";
        }
      });
    }

    /* fill the summary from the row the page ships with */
    const initialRow = document.querySelector('.opt[aria-selected="true"]');
    const initialPicker = document.querySelector("[data-range-picker]");
    if (initialRow && initialPicker) {
      paintRange(initialPicker, {
        row: initialRow,
        mode: initialRow.closest("[data-tab-panel]").getAttribute("data-tab-panel"),
        code: Number(initialRow.getAttribute("data-code")),
        name: initialRow.getAttribute("data-name"),
        ok: true,
      });
    }

    document.addEventListener("click", (e) => {
      const themeBtn = e.target.closest("[data-theme-toggle]");
      if (themeBtn) {
        applyTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
        paintThemeButton();
        return;
      }

      const sw = e.target.closest('.switch[role="switch"]');
      if (sw) {
        e.preventDefault();
        e.stopPropagation();
        sw.setAttribute(
          "aria-checked",
          sw.getAttribute("aria-checked") === "true" ? "false" : "true"
        );
        return;
      }

      const chip = e.target.closest(".chips .chip");
      if (chip) {
        chip.parentElement
          .querySelectorAll(".chip")
          .forEach((c) => c.setAttribute("aria-pressed", "false"));
        chip.setAttribute("aria-pressed", "true");
        if (chip.hasAttribute("data-chip-filter")) applyFilters();
        return;
      }

      const tab = e.target.closest(".tabstrip .tab-btn");
      if (tab) {
        showTab(tab.getAttribute("data-tab-for"));
        return;
      }

      const step = e.target.closest("[data-range-step]");
      if (step) {
        stepRange(Number(step.getAttribute("data-range-step")));
        return;
      }

      const action = e.target.closest("[data-action]");
      if (action) {
        runAction(action);
        return;
      }

      const simStep = e.target.closest("[data-sim-step]");
      if (simStep) {
        adjustSim(Number(simStep.getAttribute("data-sim-step")));
        return;
      }
      const simMode = e.target.closest("[data-sim-mode]");
      if (simMode) {
        cycleSimMode();
        return;
      }

      const opt = e.target.closest(".opt-list .opt");
      if (opt) {
        const list = opt.closest(".opt-list");
        list.querySelectorAll(".opt").forEach((o) => o.setAttribute("aria-selected", "false"));
        opt.setAttribute("aria-selected", "true");
        const picker = opt.closest("[data-range-picker]");
        if (picker) {
          const mode = opt.closest("[data-tab-panel]").getAttribute("data-tab-panel");
          paintRange(picker, {
            row: opt,
            mode,
            code: Number(opt.getAttribute("data-code")),
            name: opt.getAttribute("data-name"),
            ok: true,
          });
        }
      }
    });

    /* ── range picker: the number box, the tabs and the rows are one state ── */
    function showTab(name) {
      document.querySelectorAll("[data-tab-panel]").forEach((p) => {
        p.hidden = p.getAttribute("data-tab-panel") !== name;
      });
      document.querySelectorAll(".tabstrip .tab-btn").forEach((t) => {
        t.setAttribute("aria-selected", String(t.getAttribute("data-tab-for") === name));
      });
      const box = document.querySelector("[data-filter]");
      if (box && box.value.trim()) filterPanels(box.value);
    }

    /* analog codes are shown as code + 30, same as the PC */
    function shownCode(mode, code) {
      return mode === "analog" && code > 0 ? code + 30 : code;
    }

    function paintRange(picker, state) {
      const { row, mode, code, name, ok, fromInput } = state;
      const shown = state.shown !== undefined ? state.shown : shownCode(mode, code);
      const num = picker.querySelector("[data-range-number]");
      if (num && !fromInput) {
        num.value = String(shown);
        num.classList.remove("bump");
        void num.offsetWidth;
        num.classList.add("bump");
      }

      const nameEl = picker.querySelector("[data-range-name]");
      const catEl = picker.querySelector("[data-range-cat]");
      const modeEl = picker.querySelector("[data-range-mode]");
      const unitEl = picker.querySelector("[data-range-unit]");
      const storedEl = picker.querySelector("[data-range-stored]");
      const shownEl = picker.querySelector("[data-range-shown]");
      const applyEl = picker.querySelector("[data-range-apply]");

      let cat = "";
      let unit = "";
      if (ok && row) {
        let g = row.previousElementSibling;
        while (g && !g.classList.contains("opt-group")) g = g.previousElementSibling;
        if (g) cat = (g.firstChild.textContent || "").trim();
        unit = row.getAttribute("data-unit") || "";
        if (mode === "analog" && code >= 1 && code <= 10) unit = code % 2 === 0 ? "°F" : "°C";
      }

      if (nameEl) {
        nameEl.textContent = ok && name ? name : `No range for ${shown}`;
        nameEl.classList.toggle("bad", !ok);
      }
      if (catEl) catEl.textContent = ok ? cat : "Pick a row below, or type a valid number";
      if (modeEl) {
        modeEl.textContent = ok ? (mode === "analog" ? "Analog" : "Digital") : "—";
        modeEl.className = ok ? "pill info" : "pill bad";
      }
      if (unitEl) {
        unitEl.textContent = unit;
        unitEl.hidden = !unit;
      }
      if (storedEl) storedEl.textContent = ok ? String(code) : "—";
      if (shownEl) shownEl.textContent = String(shown);
      if (applyEl) applyEl.textContent = ok ? `Apply · ${shown}` : "Apply";

      const all = rangeNumbers();
      const at = all.indexOf(shown);
      const prev = picker.querySelector('[data-range-step="-1"]');
      const next = picker.querySelector('[data-range-step="1"]');
      if (prev) prev.disabled = at === 0;
      if (next) next.disabled = at === all.length - 1;

      picker.dataset.mode = mode;
      picker.dataset.code = String(code);
    }

    /* every display number the tables define, in order — used by the stepper */
    function rangeNumbers() {
      const list = [];
      document.querySelectorAll("[data-tab-panel]").forEach((panel) => {
        const mode = panel.getAttribute("data-tab-panel");
        panel.querySelectorAll(".opt").forEach((o) => {
          list.push(shownCode(mode, Number(o.getAttribute("data-code"))));
          const alt = o.getAttribute("data-alt-code");
          if (alt) list.push(shownCode(mode, Number(alt)));
        });
      });
      return [...new Set(list)].sort((a, b) => a - b);
    }

    function stepRange(delta) {
      const num = document.querySelector("[data-range-number]");
      if (!num) return;
      const all = rangeNumbers();
      const current = parseInt(num.value, 10);
      let next;
      if (isNaN(current)) {
        next = delta > 0 ? all[0] : all[all.length - 1];
      } else {
        const i = all.indexOf(current);
        if (i === -1) {
          next = delta > 0 ? all.find((n) => n > current) : [...all].reverse().find((n) => n < current);
        } else {
          next = all[Math.min(all.length - 1, Math.max(0, i + delta))];
        }
      }
      if (next === undefined) return;
      num.value = String(next);
      selectByNumber(String(next));
    }

    function clearSelection(picker) {
      picker.querySelectorAll(".opt").forEach((o) => o.setAttribute("aria-selected", "false"));
    }

    function selectByNumber(value) {
      const picker = document.querySelector("[data-range-picker]");
      if (!picker) return;
      const text = String(value).trim();
      if (text === "") return;
      const n = parseInt(text, 10);
      if (isNaN(n) || n < 0) return;

      let mode = null;
      let code = null;
      if (n === 0 || (n >= 1 && n <= 30) || (n >= 101 && n <= 104)) [mode, code] = ["digital", n];
      else if (n >= 31 && n <= 69) [mode, code] = ["analog", n - 30];

      if (!mode) {
        clearSelection(picker);
        paintRange(picker, { mode: "digital", code: n, name: "", ok: false, shown: n, fromInput: true });
        return;
      }

      showTab(mode);
      const row = picker.querySelector(
        `[data-tab-panel="${mode}"] .opt[data-code="${code}"],` +
          `[data-tab-panel="${mode}"] .opt[data-alt-code="${code}"]`
      );
      picker.querySelectorAll(".opt").forEach((o) => o.setAttribute("aria-selected", String(o === row)));
      paintRange(picker, {
        row,
        mode,
        code,
        name: row ? row.getAttribute("data-name") : "",
        ok: !!row,
        shown: n,
        fromInput: true,
      });
      if (row && typeof row.scrollIntoView === "function") {
        const view = picker.getBoundingClientRect();
        const box = row.getBoundingClientRect();
        if (box.top < view.top + 110 || box.bottom > view.bottom - 90) {
          row.scrollIntoView({ block: "center", behavior: "smooth" });
        }
      }
    }

    /* generic button action: busy label, then a result line */
    function runAction(btn) {
      if (btn.dataset.busy) return;
      const done = btn.getAttribute("data-action-done") || "";
      const during = btn.getAttribute("data-action-message") || "";
      const result = document.querySelector("[data-action-result]");
      btn.dataset.busy = "1";
      btn.dataset.label = btn.textContent;
      btn.disabled = true;
      btn.classList.add("is-busy");
      btn.textContent = btn.getAttribute("data-action") || "Working…";
      if (result && during) {
        result.hidden = false;
        result.textContent = during;
      }
      setTimeout(() => {
        btn.disabled = false;
        btn.classList.remove("is-busy");
        btn.textContent = btn.dataset.label;
        delete btn.dataset.busy;
        if (result) {
          result.hidden = false;
          result.textContent = done;
        }
      }, 1400);
    }

    /* ── Tstat10 panel preview ─────────────────────────────────────────── */
    const simModes = ["Auto", "Heat", "Cool"];
    let simSetpoint = 23;
    let simMode = 0;

    function paintSim() {
      const sp = document.querySelector("[data-sim-setpoint]");
      const mode = document.querySelector("[data-sim-mode-label]");
      if (sp) sp.textContent = simSetpoint.toFixed(1);
      if (mode) mode.textContent = simModes[simMode];
    }

    function adjustSim(delta) {
      simSetpoint = Math.min(30, Math.max(16, Math.round((simSetpoint + delta * 0.5) * 10) / 10));
      paintSim();
    }

    function cycleSimMode() {
      simMode = (simMode + 1) % simModes.length;
      paintSim();
    }

    paintSim();

    /* the search box filters the rows of the panel on screen */
    function filterPanels(value) {
      const q = value.trim().toLowerCase();
      document.querySelectorAll("[data-tab-panel]").forEach((panel) => {
        if (panel.hidden && q !== "") return;
        panel.querySelectorAll(".opt").forEach((o) => {
          o.hidden = q !== "" && !o.textContent.toLowerCase().includes(q);
        });
        panel.querySelectorAll(".opt-group").forEach((g) => {
          let el = g.nextElementSibling;
          let any = false;
          while (el && !el.classList.contains("opt-group")) {
            if (el.classList.contains("opt") && !el.hidden) any = true;
            el = el.nextElementSibling;
          }
          g.hidden = q !== "" && !any;
        });
      });
    }

    document.addEventListener("input", (e) => {
      const rangeBox = e.target.closest("[data-range-number]");
      if (rangeBox) {
        selectByNumber(rangeBox.value);
        return;
      }
      const box = e.target.closest("[data-filter]");
      if (box) {
        filterPanels(box.value);
        applyFilters();
      }
    });

    /* list filters: the pressed chip's scope + the search text, together */
    function applyFilters() {
      const box = document.querySelector("[data-filter]");
      const q = (box ? box.value : "").trim().toLowerCase();
      const chip = document.querySelector(".chips .chip[aria-pressed='true']");
      const scope = (chip && chip.getAttribute("data-chip-filter")) || "all";
      document.querySelectorAll("[data-filter-item]").forEach((el) => {
        const state = el.getAttribute("data-state") || "";
        const inScope = scope === "all" || state.split(" ").includes(scope);
        const matches = q === "" || el.textContent.toLowerCase().includes(q);
        el.hidden = !(inScope && matches);
      });
    }

    /* gallery can push the theme into the frames */
    window.addEventListener("message", (ev) => {
      if (ev.data && ev.data.type === "t3mock-theme") {
        applyTheme(ev.data.value);
        paintThemeButton();
      }
    });
  }

  document.documentElement.dataset.theme = initialTheme();
  document.addEventListener("DOMContentLoaded", () => {
    buildShell();
    wire();
    paintIcons();
  });

  /* ── plain icon set ──────────────────────────────────────────────────────
     The pages mark a row with a short token ("IN1", "AL", "TR" …). Those are
     replaced by a single-colour outline icon, so no list shows a coloured
     letter tile — one icon family, one stroke weight, currentColor only.      */
  const GLYPH = {
    analog: '<path d="M2.5 10.5h3l2-6 3 11 2.5-8 1.5 3h3" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    sliders: '<path d="M3 6.5h14M3 13.5h14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><circle cx="7" cy="6.5" r="1.8" fill="currentColor"/><circle cx="13" cy="13.5" r="1.8" fill="currentColor"/>',
    variable: '<path d="M7.5 4H5v12h2.5M12.5 4H15v12h-2.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    bell: '<path d="M10 2.8a5 5 0 00-5 5v3l-1.3 2.3a.6.6 0 00.5.9h11.6a.6.6 0 00.5-.9L15 10.8v-3a5 5 0 00-5-5zM8 16a2 2 0 004 0" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    chart: '<path d="M3 16.5V3.5M3 16.5h14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M6.5 13l3-4 3 2.5 3.5-5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    code: '<path d="M7.5 6.5L4 10l3.5 3.5M12.5 6.5L16 10l-3.5 3.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/>',
    calendar: '<rect x="3.5" y="5" width="13" height="11" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M3.5 8.5h13M7 3.2v3.2M13 3.2v3.2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
    chip: '<rect x="6" y="6" width="8" height="8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10 2.6v2.2M10 15.2v2.2M2.6 10h2.2M15.2 10h2.2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
    network: '<circle cx="10" cy="10" r="7" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M3.2 10h13.6M10 3c2 2 3 4.3 3 7s-1 5-3 7c-2-2-3-4.3-3-7s1-5 3-7z" fill="none" stroke="currentColor" stroke-width="1.4"/>',
    gear: '<circle cx="10" cy="10" r="2.7" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M10 2.8v2.1M10 15.1v2.1M2.8 10h2.1M15.1 10h2.1M4.9 4.9l1.5 1.5M13.6 13.6l1.5 1.5M15.1 4.9l-1.5 1.5M6.4 13.6l-1.5 1.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>',
    layout: '<rect x="3.5" y="3.5" width="5.5" height="5.5" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="11" y="3.5" width="5.5" height="5.5" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="3.5" y="11" width="5.5" height="5.5" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="11" y="11" width="5.5" height="5.5" rx="1.2" fill="none" stroke="currentColor" stroke-width="1.6"/>',
    alert: '<path d="M10 3.2l7 13.2H3z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M10 8v3.6" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><circle cx="10" cy="13.9" r=".95" fill="currentColor"/>',
    check: '<path d="M4.5 10.5l3.6 3.6 7.4-8" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>',
    list: '<path d="M4 6.5h12M4 10h12M4 13.5h8.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
    flag: '<path d="M5 3.5v13" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M5 4.6h9l-2.1 3 2.1 3H5z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/>',
    tag: '<path d="M4 4h7l5 5-7 7-5-5z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><circle cx="7.5" cy="7.5" r="1.2" fill="currentColor"/>',
    user: '<circle cx="10" cy="7.2" r="3" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M4.6 16.4c.7-3.1 2.9-4.7 5.4-4.7s4.7 1.6 5.4 4.7" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/>',
    pin: '<path d="M10 3.4c2.8 0 5 2.2 5 4.9 0 3.3-5 8.1-5 8.1s-5-4.8-5-8.1c0-2.7 2.2-4.9 5-4.9z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><circle cx="10" cy="8.3" r="1.7" fill="none" stroke="currentColor" stroke-width="1.5"/>',
    gauge: '<path d="M3.6 14.4a7.2 7.2 0 1112.8 0" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><path d="M10 13.2l3-4.2" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/><circle cx="10" cy="13.4" r="1.1" fill="currentColor"/>',
    screen: '<rect x="3.2" y="4.6" width="13.6" height="10.8" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M6.4 8h4.2M6.4 11h7.2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>',
    spark: '<path d="M10 3.6l1.5 3.9 3.9 1.5-3.9 1.5L10 14.4l-1.5-3.9L4.6 9l3.9-1.5z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/><path d="M15.2 13.4l.7 1.7 1.7.7-1.7.7-.7 1.7-.7-1.7-1.7-.7 1.7-.7z" fill="currentColor"/>',
    server: '<rect x="3.4" y="4.2" width="13.2" height="4.9" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="3.4" y="10.9" width="13.2" height="4.9" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="6.4" cy="6.6" r=".9" fill="currentColor"/><circle cx="6.4" cy="13.3" r=".9" fill="currentColor"/>',
    frame: '<rect x="3.4" y="3.6" width="13.2" height="12.8" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M3.4 8.3h13.2M8.4 8.3v8.1" fill="none" stroke="currentColor" stroke-width="1.5"/>',
    image: '<rect x="3.2" y="4.4" width="13.6" height="11.2" rx="2" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="7.2" cy="8.2" r="1.3" fill="currentColor"/><path d="M4.2 14.2l3.9-3.9 2.8 2.5 2.3-1.9 2.6 2.4" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>',
    table: '<rect x="3.4" y="4.4" width="13.2" height="11.2" rx="1.8" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M3.4 8h13.2M3.4 12.2h13.2M8.6 8v7.6" fill="none" stroke="currentColor" stroke-width="1.5"/>',
  };

  function glyphFor(token) {
    const t = String(token || "").trim().toUpperCase();
    if (!t) return null;
    if (t === "!" || t === "AL") return t === "!" ? "alert" : "bell";
    if (t === "✓") return "check";
    if (t.startsWith("IN")) return "analog";
    if (t.startsWith("OUT")) return "sliders";
    if (t.startsWith("VAR")) return "variable";
    if (t.startsWith("HD")) return "calendar";
    return ({
      TR: "chart", PR: "code", SC: "calendar", DV: "chip",
      NW: "network", ST: "gear", MK: "layout",
      TL: "list", HF: "flag", TG: "tag", US: "user",
      PL: "sliders", BP: "pin", TB: "table", CU: "analog", AT: "check",
      HV: "gauge", SM: "screen", AI: "spark", MC: "server",
      DH: "frame", GR: "image",
    })[t] || null;
  }

  function paintIcons() {
    document.querySelectorAll(".lead, .mi, .alarm .ico").forEach((el) => {
      if (el.querySelector("svg")) return;
      const key = glyphFor(el.textContent);
      if (!key) return;
      el.classList.add("plain");
      el.innerHTML = `<svg width="20" height="20" viewBox="0 0 20 20" aria-hidden="true">${GLYPH[key]}</svg>`;
    });
  }
})();
