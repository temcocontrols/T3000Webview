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
  function buildShell() {
    const body = document.body;
    const page = document.getElementById("page");
    if (!page) return;

    const d = body.dataset;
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
      html += `
        <a class="device-chip" href="devices.html">
          <span class="dot"></span>
          <span class="names"><b>TSTAT-11 #1028</b><span>192.168.1.66 · online</span></span>
          ${svg("down", 12)}
        </a>`;
    } else {
      html += `<div class="titles"><b>${d.title || "T3000"}</b>${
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
        return;
      }

      if (e.target.closest("[data-sheet-open]")) {
        document.body.classList.add("sheet-open");
        return;
      }
      if (e.target.closest("[data-sheet-close]") || e.target.classList.contains("scrim")) {
        document.body.classList.remove("sheet-open");
      }
    });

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
