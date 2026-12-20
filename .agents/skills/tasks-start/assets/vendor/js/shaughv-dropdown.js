/* SHAUGHV frosted dropdown. Native selects remain the form source of truth. */
(() => {
  "use strict";
  if (window.ShaughvDropdown) return;
  const instances = new WeakMap();
  let serial = 0;
  const tokens = ["accent", "foreground", "surface", "space", "radius", "width", "max-height", "font", "font-size"];
  const style = document.createElement("style");
  style.dataset.shaughvDropdown = "";
  style.textContent = `
  .shaughv-dropdown-native { position:absolute!important; width:1px!important; height:1px!important; min-height:0!important; padding:0!important; margin:-1px!important; overflow:hidden!important; clip-path:inset(50%)!important; white-space:nowrap!important; border:0!important; }
  .shaughv-dropdown { display:inline-block; vertical-align:middle; width:var(--dropdown-width,auto); min-width:min(12rem,100%); max-width:100%; }
  .shaughv-dropdown[hidden] { display:none!important; }
  .shaughv-dropdown-trigger,.shaughv-dropdown-menu { --sd-surface:var(--dropdown-surface,Canvas); --sd-ink:var(--dropdown-foreground,CanvasText); --sd-accent:var(--dropdown-accent,#5b8a5b); --sd-radius:var(--dropdown-radius,12px); --sd-space:var(--dropdown-space,13px); box-sizing:border-box; color:var(--sd-ink); font-family:var(--dropdown-font,inherit); font-size:var(--dropdown-font-size,inherit); line-height:1.5; letter-spacing:inherit; text-transform:none; text-align:start; border:1px solid color-mix(in srgb,var(--sd-surface) 85%,transparent); background:linear-gradient(145deg,color-mix(in srgb,var(--sd-surface) 65%,transparent),color-mix(in srgb,var(--sd-surface) 8%,transparent) 65%),color-mix(in srgb,var(--sd-surface) 32%,transparent); box-shadow:inset 0 1px 0 #ffffffa8,inset 0 -1px 0 #ffffff2b,0 3px 9px #283c3b08,0 1px 2px #283c3b0a; backdrop-filter:blur(18px) saturate(1.5); -webkit-backdrop-filter:blur(18px) saturate(1.5); }
  .shaughv-dropdown-trigger { position:relative; isolation:isolate; display:flex; align-items:center; justify-content:space-between; gap:12px; width:100%; min-height:44px; margin:0; padding:var(--sd-space) 17px; border-radius:calc(var(--sd-radius) + 4px); cursor:pointer; touch-action:manipulation; transition:box-shadow .18s; box-shadow:inset 0 1px 0 light-dark(#ffffffa8,#ffffff40),inset 0 -1px 0 light-dark(#ffffff2b,#ffffff12),0 3px 9px #283c3b08,0 1px 2px #283c3b0a; }
  .shaughv-dropdown-trigger:hover,.shaughv-dropdown-trigger[aria-expanded=true] { box-shadow:inset 0 1px 0 #ffffffcc,inset 0 -1px 0 #ffffff2b,0 0 0 1px #ffffff25,0 6px 18px #20343324; box-shadow:inset 0 1px 0 light-dark(#ffffffcc,#ffffff59),inset 0 -1px 0 light-dark(#ffffff2b,#ffffff12),0 0 0 1px light-dark(#ffffff25,#ffffff12),0 6px 18px #20343324; }
  .shaughv-dropdown-trigger:focus-visible { outline:2px solid var(--sd-accent); outline-offset:4px; }
  .shaughv-dropdown-trigger:disabled { opacity:.45; cursor:not-allowed; }
  .shaughv-dropdown-trigger[aria-invalid=true] { outline:2px solid var(--sd-accent); outline-offset:3px; }
  .shaughv-dropdown-value { overflow:hidden; text-overflow:ellipsis; white-space:nowrap; min-width:0; }
  .shaughv-dropdown-chevron { flex:none; width:16px; height:16px; transition:transform .18s cubic-bezier(.2,.8,.2,1); }
  [aria-expanded=true]>.shaughv-dropdown-chevron { transform:rotate(180deg); }
  .shaughv-dropdown-menu { position:fixed; inset:auto; margin:0; padding:9px; border-radius:calc(var(--sd-radius) + 8px); z-index:2147483000; max-width:calc(100vw - 16px); overflow:auto; overscroll-behavior:contain; scrollbar-width:thin; isolation:isolate; backdrop-filter:blur(24px) saturate(1.6); -webkit-backdrop-filter:blur(24px) saturate(1.6); box-shadow:inset 0 1px 0 #ffffffc7,inset 1px 0 0 #ffffff47,inset 0 -1px 0 #ffffff38,0 2px 4px #2437350a,0 16px 36px -10px #20343330,0 40px 65px -35px #20343330; }
  .shaughv-dropdown-menu:not([hidden]) { animation:shaughv-dropdown-reveal .18s cubic-bezier(.2,.8,.2,1); }
  .shaughv-dropdown-menu[hidden] { display:none!important; }
  .shaughv-dropdown-trigger::before,.shaughv-dropdown-menu::before { content:''; position:absolute; inset:0; border-radius:inherit; pointer-events:none; opacity:.045; z-index:-1; background-image:url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='160' height='160'%3E%3Cfilter id='n'%3E%3CfeTurbulence type='fractalNoise' baseFrequency='.87' numOctaves='3' stitchTiles='stitch'/%3E%3C/filter%3E%3Crect width='100%25' height='100%25' opacity='.75' filter='url(%23n)'/%3E%3C/svg%3E"); }
  .shaughv-dropdown-option { box-sizing:border-box; display:flex; align-items:center; justify-content:space-between; gap:12px; min-height:44px; padding:max(6px,calc(var(--sd-space) - 3px)) 12px; border-radius:999px; font:inherit; cursor:pointer; overflow-wrap:anywhere; }
  .shaughv-dropdown-option[data-active] { background:color-mix(in srgb,var(--sd-surface) 52%,transparent); box-shadow:inset 0 1px 0 #ffffff40; }
  .shaughv-dropdown-option[aria-selected=true] { font-weight:600; }
  .shaughv-dropdown-check { display:grid; place-items:center; flex:none; width:22px; height:22px; border-radius:50%; color:var(--sd-accent); background:color-mix(in srgb,var(--sd-accent) 12%,transparent); opacity:0; }
  [aria-selected=true]>.shaughv-dropdown-check { opacity:1; }
  .shaughv-dropdown-option[aria-disabled=true] { opacity:.4; cursor:not-allowed; }
  .shaughv-dropdown-group-label { padding:8px 12px; font-size:.8em; opacity:.7; }
  .shaughv-dropdown-error { display:block; margin-top:8px; font-size:.85em; }
  .shaughv-dropdown-error[hidden] { display:none; }
  @keyframes shaughv-dropdown-reveal { from { opacity:0; translate:0 -4px; } to { opacity:1; translate:0 0; } }
  @media(prefers-reduced-motion:reduce) { .shaughv-dropdown-trigger,.shaughv-dropdown-chevron { transition:none; } .shaughv-dropdown-menu:not([hidden]) { animation:none; } }
  @supports not (backdrop-filter:blur(1px)) { .shaughv-dropdown-trigger,.shaughv-dropdown-menu { background:var(--sd-surface); } }
  @media(forced-colors:active) { .shaughv-dropdown-trigger,.shaughv-dropdown-menu { background:Canvas; color:CanvasText; border:1px solid ButtonText; box-shadow:none; } .shaughv-dropdown-option[data-active] { outline:2px solid Highlight; outline-offset:-2px; } .shaughv-dropdown-check { color:Highlight; } }
  `;
  document.head.append(style);
  const ensureStyle = () => { if (!style.isConnected) document.head.append(style); };
  const eligible = select => select instanceof HTMLSelectElement && !select.multiple && select.size <= 1 && select.dataset.dropdown !== "native";
  const element = (tag, className, text) => { const el = document.createElement(tag); el.className = className; if (text != null) el.textContent = text; return el; };
  function enhance(select) {
    ensureStyle();
    if (instances.has(select)) return instances.get(select);
    if (!eligible(select)) return null;
    const id = `shaughv-dropdown-${++serial}`;
    const original = { tabindex: select.getAttribute("tabindex"), hidden: select.getAttribute("aria-hidden"), class: select.classList.contains("shaughv-dropdown-native") };
    const abort = new AbortController(), signal = abort.signal;
    const on = (target, type, handler, options = {}) => target.addEventListener(type, handler, { ...options, signal });
    const wrapper = element("span", "shaughv-dropdown"), button = element("button", "shaughv-dropdown-trigger");
    const value = element("span", "shaughv-dropdown-value"); value.id = `${id}-value`;
    const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    chevron.setAttribute("viewBox", "0 0 20 20"); chevron.setAttribute("width", "16"); chevron.setAttribute("height", "16"); chevron.setAttribute("aria-hidden", "true"); chevron.classList.add("shaughv-dropdown-chevron");
    const path = document.createElementNS(chevron.namespaceURI, "path"); path.setAttribute("d", "m5 7.5 5 5 5-5"); path.setAttribute("fill", "none"); path.setAttribute("stroke", "currentColor"); path.setAttribute("stroke-width", "1.5"); chevron.append(path);
    button.type = "button"; button.id = `${id}-trigger`; button.setAttribute("role", "combobox"); button.setAttribute("aria-haspopup", "listbox"); button.setAttribute("aria-expanded", "false"); button.setAttribute("aria-controls", `${id}-menu`); button.append(value, chevron);
    const menu = element("div", "shaughv-dropdown-menu"); menu.id = `${id}-menu`; menu.setAttribute("role", "listbox"); menu.hidden = true;
    const error = element("span", "shaughv-dropdown-error"); error.id = `${id}-error`; error.setAttribute("role", "status"); error.hidden = true;
    wrapper.append(button, error); select.after(wrapper);
    select.classList.add("shaughv-dropdown-native"); select.tabIndex = -1; select.setAttribute("aria-hidden", "true");
    let opened = false, destroyed = false, active = -1, buffer = "", typedAt = 0, resetTimer = 0;
    let rows = [], generatedLabels = [];
    const disabled = option => option.disabled || option.parentElement?.disabled;
    const available = index => rows[index] && !disabled(select.options[index]);
    function theme() {
      const computed = getComputedStyle(select);
      wrapper.hidden = select.hidden || computed.display === "none";
      for (const key of tokens) for (const node of [wrapper, menu]) {
        const token = computed.getPropertyValue(`--dropdown-${key}`);
        if (token) node.style.setProperty(`--dropdown-${key}`, token); else node.style.removeProperty(`--dropdown-${key}`);
      }
      for (const node of [wrapper, menu]) {
        node.style.fontFamily = `var(--dropdown-font, ${computed.fontFamily})`;
        node.style.fontSize = `var(--dropdown-font-size, ${computed.fontSize})`;
        node.style.fontWeight = computed.fontWeight; node.style.fontStyle = computed.fontStyle;
        node.style.letterSpacing = computed.letterSpacing;
        node.style.colorScheme = computed.colorScheme; node.style.direction = computed.direction;
      }
    }
    function label() {
      const labels = [...(select.labels || [])];
      const ids = select.getAttribute("aria-labelledby") || labels.filter(item => !item.contains(wrapper)).map((item, i) => {
        if (!item.id) { item.id = `${id}-label-${i}`; generatedLabels.push([item, item.id]); }
        return item.id;
      }).join(" ");
      const implicit = labels.filter(item => item.contains(wrapper)).map(item => {
        const copy = item.cloneNode(true);
        copy.querySelectorAll('select,button,input,textarea,.shaughv-dropdown').forEach(control => control.remove());
        return copy.textContent.trim();
      }).join(" ");
      const name = select.getAttribute("aria-label") || implicit;
      if (ids) { button.setAttribute("aria-labelledby", ids); menu.setAttribute("aria-labelledby", ids); button.removeAttribute("aria-label"); }
      else { button.removeAttribute("aria-labelledby"); menu.removeAttribute("aria-labelledby"); button.setAttribute("aria-label", name || select.title || select.name || "Choose an option"); menu.setAttribute("aria-label", name || select.title || select.name || "Options"); }
      const description = [select.getAttribute("aria-describedby"), !error.hidden && error.id].filter(Boolean).join(" ");
      if (description) button.setAttribute("aria-describedby", description); else button.removeAttribute("aria-describedby");
    }
    function setActive(index, scroll = true) {
      active = available(index) ? index : rows.findIndex((_, i) => available(i));
      rows.forEach((row, i) => row?.toggleAttribute("data-active", i === active));
      if (opened && rows[active]) { button.setAttribute("aria-activedescendant", rows[active].id); if (scroll) rows[active].scrollIntoView({ block: "nearest" }); }
      else button.removeAttribute("aria-activedescendant");
    }
    function position() {
      if (!opened) return;
      const rect = button.getBoundingClientRect(), view = window.visualViewport;
      const left = view?.offsetLeft || 0, top = view?.offsetTop || 0, width = view?.width || innerWidth, height = view?.height || innerHeight;
      const max = parseFloat(getComputedStyle(menu).getPropertyValue("--dropdown-max-height")) || 320;
      const below = top + height - rect.bottom - 20, above = rect.top - top - 20;
      const flip = below < Math.min(max, menu.scrollHeight) && above > below;
      menu.style.width = `${Math.min(rect.width, width - 16)}px`;
      menu.style.maxHeight = `${Math.max(0, Math.min(max, flip ? above : below))}px`;
      menu.style.left = `${Math.max(left + 8, Math.min(rect.left, left + width - menu.offsetWidth - 8))}px`;
      menu.style.top = `${flip ? Math.max(top + 8, rect.top - menu.offsetHeight - 12) : rect.bottom + 12}px`;
    }
    function close() {
      if (!opened) return;
      opened = false; button.setAttribute("aria-expanded", "false"); button.removeAttribute("aria-activedescendant");
      if (typeof menu.hidePopover === "function" && menu.matches(":popover-open")) menu.hidePopover();
      menu.hidden = true; buffer = "";
    }
    function refresh() {
      if (destroyed) return;
      ensureStyle();
      if (!eligible(select)) { api.destroy(); return; }
      button.disabled = select.matches(":disabled"); button.tabIndex = original.tabindex == null ? 0 : Number(original.tabindex);
      button.setAttribute("aria-required", String(select.required));
      button.setAttribute("aria-invalid", String(select.getAttribute("aria-invalid") === "true" || (!error.hidden && !select.validity.valid)));
      if (select.validity.valid) { error.hidden = true; error.textContent = ""; }
      value.textContent = select.selectedOptions[0]?.label || "Choose an option";
      theme(); label(); rows = []; menu.replaceChildren();
      let group = null, container = menu;
      [...select.options].forEach((option, index) => {
        const parent = option.parentElement;
        if (option.hidden || parent?.hidden) { rows[index] = null; return; }
        if (parent?.tagName === "OPTGROUP") {
          if (group !== parent) { group = parent; container = element("div", "shaughv-dropdown-group"); container.setAttribute("role", "group"); container.setAttribute("aria-label", parent.label); container.append(element("div", "shaughv-dropdown-group-label", parent.label)); menu.append(container); }
        } else { group = null; container = menu; }
        const row = element("div", "shaughv-dropdown-option", option.label); row.id = `${id}-option-${index}`; row.dataset.index = index;
        row.setAttribute("role", "option"); row.setAttribute("aria-selected", String(option.selected)); row.setAttribute("aria-disabled", String(!!disabled(option)));
        const check = element("span", "shaughv-dropdown-check", "✓"); check.setAttribute("aria-hidden", "true"); row.append(check); container.append(row); rows[index] = row;
      });
      setActive(opened ? active : select.selectedIndex, false);
      if (button.disabled || wrapper.hidden) close(); else position();
    }
    function open() {
      if (opened || button.disabled) return;
      buffer = ""; typedAt = 0;
      refresh(); if (destroyed) return;
      const parent = select.closest("dialog") || document.body; parent.append(menu);
      menu.hidden = false; opened = true; button.setAttribute("aria-expanded", "true");
      if (typeof menu.showPopover === "function") { menu.popover = "manual"; menu.showPopover(); }
      position(); setActive(select.selectedIndex); button.focus({ preventScroll: true });
    }
    function choose(index) {
      if (!available(index)) return;
      const changed = select.selectedIndex !== index; select.selectedIndex = index; close(); refresh();
      if (changed) { select.dispatchEvent(new Event("input", { bubbles: true })); select.dispatchEvent(new Event("change", { bubbles: true })); }
      queueMicrotask(refresh); // Read a controlled framework's accepted value after its handlers.
    }
    function step(delta) {
      const indices = rows.map((_, i) => i).filter(available);
      const next = Math.min(indices.length - 1, Math.max(0, indices.indexOf(active) + delta));
      setActive(indices[next]);
    }
    on(button, "click", () => opened ? close() : open());
    on(button, "keydown", event => {
      const { key } = event;
      if (key === "Tab") { if (opened) choose(active); return; }
      if (key === "Escape") { if (opened) { event.preventDefault(); event.stopPropagation(); close(); } return; }
      if (["ArrowDown", "ArrowUp", "Home", "End", "Enter", " "].includes(key)) {
        event.preventDefault(); const wasOpen = opened; open();
        if (key === "Home") setActive(rows.findIndex((_, i) => available(i)));
        else if (key === "End") setActive(rows.findLastIndex((_, i) => available(i)));
        else if (key.startsWith("Arrow") && wasOpen) step(key === "ArrowDown" ? 1 : -1);
        else if ((key === "Enter" || key === " ") && wasOpen) choose(active);
      } else if (key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
        event.preventDefault(); const now = performance.now(); buffer = now - typedAt > 700 ? key : buffer + key; typedAt = now;
        const repeated = [...buffer].every(char => char.toLocaleLowerCase() === key.toLocaleLowerCase());
        const query = (repeated ? key : buffer).toLocaleLowerCase();
        const start = repeated ? active + 1 : active;
        for (let offset = 0; offset < select.options.length; offset++) {
          const index = (Math.max(start, 0) + offset) % select.options.length;
          if (available(index) && select.options[index].label.trim().toLocaleLowerCase().startsWith(query)) { if (opened) setActive(index); else choose(index); break; }
        }
      }
    });
    on(menu, "pointerdown", event => { if (event.pointerType === "mouse") event.preventDefault(); });
    on(menu, "pointermove", event => { const row = event.target.closest("[role=option]"); if (row && available(Number(row.dataset.index))) setActive(Number(row.dataset.index), false); });
    on(menu, "click", event => { const row = event.target.closest("[role=option]"); if (row) { choose(Number(row.dataset.index)); button.focus({ preventScroll: true }); } });
    on(document, "pointerdown", event => { if (opened && !wrapper.contains(event.target) && !menu.contains(event.target)) close(); }, { capture: true });
    on(document, "focusin", event => { if (opened && !wrapper.contains(event.target) && !menu.contains(event.target)) close(); });
    on(select, "focus", () => button.focus()); on(select, "input", refresh); on(select, "change", refresh);
    on(select, "invalid", event => { event.preventDefault(); error.hidden = false; error.textContent = select.validationMessage; refresh(); button.focus(); });
    on(document, "reset", event => { if (event.target === select.form) { clearTimeout(resetTimer); resetTimer = setTimeout(() => { error.hidden = true; close(); refresh(); }, 0); } }, { capture: true });
    on(document, "scroll", event => { if (opened && !menu.contains(event.target)) position(); }, { capture: true, passive: true });
    on(window, "resize", position); on(window, "blur", close);
    if (window.visualViewport) { on(visualViewport, "resize", position); on(visualViewport, "scroll", position); }
    const resize = new ResizeObserver(position); resize.observe(button);
    const changes = new MutationObserver(refresh); changes.observe(select, { attributes: true, subtree: true, childList: true, characterData: true });
    const updateTheme = () => { theme(); if (opened) position(); };
    const themeChanges = new MutationObserver(updateTheme);
    for (let ancestor = select.parentElement; ancestor; ancestor = ancestor.parentElement) {
      themeChanges.observe(ancestor, { attributes: true, attributeFilter: ["class", "style", "data-theme", "data-color-scheme"] });
    }
    on(matchMedia("(prefers-color-scheme: dark)"), "change", updateTheme);
    const api = { refresh, destroy() {
      if (destroyed) return; destroyed = true; close(); clearTimeout(resetTimer); abort.abort(); changes.disconnect(); themeChanges.disconnect(); resize.disconnect(); wrapper.remove(); menu.remove();
      if (!original.class) select.classList.remove("shaughv-dropdown-native");
      for (const [name, saved] of [["tabindex", original.tabindex], ["aria-hidden", original.hidden]]) if (saved == null) select.removeAttribute(name); else select.setAttribute(name, saved);
      generatedLabels.forEach(([node, labelId]) => { if (node.id === labelId) node.removeAttribute("id"); }); instances.delete(select);
    } };
    instances.set(select, api); refresh(); return api;
  }
  function mount({ root = document } = {}) {
    ensureStyle();
    const owned = new Map(); let destroyed = false;
    const scan = () => {
      if (destroyed) return;
      const selects = [...root.querySelectorAll("select")]; if (root instanceof HTMLSelectElement) selects.unshift(root);
      for (const select of selects) if (eligible(select) && !instances.has(select)) owned.set(select, enhance(select));
      for (const [select, api] of owned) if (!root.contains(select) || !eligible(select) || instances.get(select) !== api) { api.destroy(); owned.delete(select); }
    };
    scan();
    const observer = new MutationObserver(records => { scan(); for (const record of records) if (record.type === "attributes") for (const [select, api] of owned) if (record.target.contains(select)) api.refresh(); });
    observer.observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ["disabled", "multiple", "size", "data-dropdown"] });
    return { refresh() { scan(); owned.forEach(api => api.refresh()); }, destroy() { destroyed = true; observer.disconnect(); owned.forEach(api => api.destroy()); owned.clear(); } };
  }
  window.ShaughvDropdown = Object.freeze({ enhance, mount });
  if (document.currentScript?.hasAttribute("data-auto")) {
    if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", () => mount(), { once: true }); else mount();
  }
})();
