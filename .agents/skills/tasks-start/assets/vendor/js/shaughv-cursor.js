/* SHAUGHV cursor — adapted from emmetts.dev's CustomCursor.
 * Shared MCP interaction: spring 1400/35/.4, control outlines, modal layering
 * and checkbox/radio snapping. Difference blending is the default.
 * All native fallbacks retained; only the decoration moves, never the hit target.
 * Dependency-free shared site component; color is customizable.
 */
(function () {
  "use strict";
  if (window.ShaughvCursor) return;
  const interactiveSelector = 'a[href],button,summary,select,input[type="button"],input[type="submit"],input[type="reset"],[role="button"],[role="link"],[role="combobox"],[role="option"],[role="tab"],[role="menuitem"],[role="menuitemcheckbox"],[role="menuitemradio"],[role="checkbox"],[role="radio"],[role="switch"],[data-magnetic]';
  const simpleControlSelector = 'input,video[controls],audio[controls],[role="slider"],[role="spinbutton"],[tabindex]:not([tabindex="-1"])';
  const parentOf = element => element.assignedSlot || element.parentElement || element.getRootNode().host;
  const within = (container, element) => {
    for (let node = element; node; node = parentOf(node)) if (node === container) return true;
    return false;
  };
  const closestComposed = (element, selector) => {
    for (let node = element; node; node = parentOf(node)) if (node.matches(selector)) return node;
    return null;
  };
  const textInputTypes = new Set(["text", "search", "email", "url", "tel", "password", "number"]);
  function textFieldFor(element) {
    const input = element.closest("input,textarea");
    if (input) return input instanceof HTMLTextAreaElement || textInputTypes.has(input.type) ? input : null;
    if (element instanceof HTMLElement && element.isContentEditable) {
      let field = element;
      while (field.parentElement?.isContentEditable) field = field.parentElement;
      return field;
    }
    return element.closest('[role="textbox"],[role="searchbox"]');
  }
  const corners = ["TopLeft", "TopRight", "BottomRight", "BottomLeft"];
  const roundCorners = radius => Object.fromEntries(corners.flatMap(corner => [[`${corner}X`, radius], [`${corner}Y`, radius]]));
  function isIconOnly(control) {
    if (control.matches('[data-cursor="icon"]')) return true;
    if (control.matches('input,select,[role="combobox"]')) return false;
    const text = document.createTreeWalker(control, NodeFilter.SHOW_TEXT);
    while (text.nextNode()) {
      if (!/[\p{L}\p{N}]/u.test(text.currentNode.textContent)) continue;
      let visible = true;
      for (let parent = text.currentNode.parentElement; parent && parent !== control; parent = parent.parentElement) {
        const css = getComputedStyle(parent), rect = parent.getBoundingClientRect();
        if (parent.matches('svg,[aria-hidden="true"],[data-icon],[class*="material-symbols"],[class*="material-icons"]') ||
            css.display === "none" || css.visibility === "hidden" || css.clipPath === "inset(50%)" ||
            (rect.width <= 1 && rect.height <= 1)) { visible = false; break; }
      }
      if (visible) return false;
    }
    return true;
  }
  const colors = Object.freeze({ orange: "#FF5E1A", sage: "#5B8A5B", black: "#000000", white: "#FFFFFF" });
  let active;
  let serial = 0;
  const defaultColor = "var(--shaughv-cursor-color, #ff5e1a)";
  function mount({ target = document.documentElement, color = defaultColor, blend = "difference" } = {}) {
    if (!(target instanceof HTMLElement)) throw new TypeError("Cursor target must be an HTMLElement");
    active?.destroy();
    const id = `shaughv-cursor-${++serial}`;
    const host = document.createElement("div");
    host.setAttribute("aria-hidden", "true");
    host.dataset.shaughvCursor = "";
    // A body-level shadow host avoids transformed demo containers and CSS collisions.
    host.style.cssText = "all:initial;position:fixed;inset:0;pointer-events:none;z-index:2147483647;";
    host.style.mixBlendMode = blend === "difference" ? "difference" : "normal";
    const shadow = host.attachShadow({ mode: "open" });
    shadow.innerHTML = `<style>
      .position{position:absolute;top:0;left:0;display:none;pointer-events:none}
      .dot{width:16px;height:16px;border-radius:8px;opacity:.9;pointer-events:none;
        transform:translate(-50%,-50%);--outline:0}
      .dot::before,.dot::after{content:"";position:absolute;inset:0;border-radius:inherit;pointer-events:none;color:var(--ink,currentColor)}
      .dot::before{background:currentColor;opacity:calc(1 - var(--outline))}
      .dot::after{box-sizing:border-box;border:2px solid currentColor;opacity:var(--outline)}
      .field-wave{display:none;position:absolute;inset:0;width:100%;height:100%;overflow:visible;pointer-events:none;
        color:var(--ink,currentColor);fill:none;stroke:currentColor;stroke-width:2;stroke-linejoin:round}
      .dot.textbox::after{opacity:0}
      .dot.textbox::before{opacity:0}
      .dot.textbox .field-wave{display:block}
      .text-position{display:none;position:absolute;top:0;left:0;pointer-events:none}
      .text-pointer{position:absolute;width:16px;height:16px;border-radius:8px;opacity:0;
        transform:translate(-50%,-50%);background:var(--ink,currentColor);pointer-events:none;
        transition:width 140ms ease-out,height 140ms ease-out,border-radius 140ms ease-out,opacity 100ms ease-out}
      .text-position.active .text-pointer{opacity:.9}
      .text-position.suppressed .text-pointer{opacity:0}
      .text-position.typing .text-pointer{width:2px;height:var(--caret-height,18px);border-radius:.5px}
      .text-position.typing.idle .text-pointer{animation:caret-blink 1.1s steps(1,end) infinite}
      @keyframes caret-blink{0%,55%{opacity:.9}56%,100%{opacity:0}}
      @media(prefers-reduced-motion:reduce){.dot.textbox .field-wave{display:none!important}
        .dot.textbox::after{opacity:var(--outline)}
        .text-pointer,.text-pointer::before,.text-pointer::after{transition:none;animation:none!important}}
    </style><div class="position"><div class="dot"><svg class="field-wave" aria-hidden="true"><path /></svg></div></div>
      <div class="text-position"><div class="text-pointer"></div></div>`;
    const position = shadow.querySelector(".position");
    const dot = shadow.querySelector(".dot");
    const wavePath = shadow.querySelector(".field-wave path");
    const textPosition = shadow.querySelector(".text-position");
    const textPointer = shadow.querySelector(".text-pointer");
    const style = document.createElement("style");
    // The impossible ID branch raises specificity without touching site IDs.
    // Component-level !important rules must not expose a hand on pseudo-elements.
    const pointerSelector = selector => `:is(#${id}-a#${id}-b,${selector})`;
    const pointerCSS = selector => `${selector},${selector}::before,${selector}::after{cursor:none!important}
      ${selector}::file-selector-button{cursor:none!important}
      ${selector}::-webkit-color-swatch-wrapper{cursor:none!important}
      ${selector}::-webkit-color-swatch{cursor:none!important}
      ${selector}::-webkit-slider-thumb{cursor:none!important}
      ${selector}::-webkit-slider-runnable-track{cursor:none!important}
      ${selector}::-webkit-inner-spin-button{cursor:none!important}
      ${selector}::-webkit-search-cancel-button{cursor:none!important}
      ${selector}::-webkit-resizer{cursor:none!important}
      ${selector}::-webkit-scrollbar{cursor:none!important}`;
    style.textContent = `${pointerCSS(pointerSelector(`.${id}`))}${pointerCSS(`${pointerSelector(`.${id}`)} *`)}
      .${id}-typing,.${id}-typing *{caret-color:transparent!important}
      [data-shaughv-cursor]::backdrop{background:transparent;pointer-events:none}`;
    document.head.append(style);
    document.body.append(host);
    const fine = matchMedia("(hover: hover) and (pointer: fine)");
    const reduced = matchMedia("(prefers-reduced-motion: reduce)");
    const forcedColors = matchMedia("(forced-colors: active)");
    const supportsOpen = CSS.supports("selector(select:open)");
    const abort = new AbortController();
    const listen = (object, type, fn, capture = false) => object.addEventListener(type, fn, { signal: abort.signal, capture });
    let visible = false, destroyed = false, frame = 0, last = 0;
    let pointerActive = false, scrolling = false, scrollIdle = 0;
    const shadowStyles = new Map(), overriddenCursors = new Map();
    function suppressPointer(element) {
      // Routing can replace the document head while preserving the script API.
      if (!style.isConnected) document.head.append(style);
      if (!target.classList.contains(id)) target.classList.add(id);
      for (let node = element; node;) {
        const root = node.getRootNode();
        if (!(root instanceof ShadowRoot)) break;
        let sheet = shadowStyles.get(root);
        if (!sheet) { sheet = document.createElement("style"); sheet.textContent = pointerCSS(pointerSelector("*")); shadowStyles.set(root, sheet); }
        if (!sheet.isConnected) root.append(sheet);
        node = root.host;
      }
      // A component's inline !important cursor can beat the universal rule.
      // Override only that property and restore it when tracking ends.
      if (getComputedStyle(element).cursor !== "none" && element.style) {
        overriddenCursors.set(element, [element.style.getPropertyValue("cursor"), element.style.getPropertyPriority("cursor")]);
        element.style.setProperty("cursor", "none", "important");
      }
      return getComputedStyle(element).cursor === "none";
    }
    function restorePointers() {
      target.classList.remove(id);
      for (const sheet of shadowStyles.values()) sheet.remove();
      shadowStyles.clear();
      for (const [element, [value, priority]] of overriddenCursors) {
        if (element.style.getPropertyValue("cursor") !== "none" || element.style.getPropertyPriority("cursor") !== "important") continue;
        if (value) element.style.setProperty("cursor", value, priority); else element.style.removeProperty("cursor");
      }
      overriddenCursors.clear();
    }
    let snappedCheckbox = null;
    let textField = null;
    let selectingField = null, textEntryAnimation = null;
    let typingField = null, caretFrame = 0, caretIdle = 0, caretTravel = null, caretSquash = null, composing = false;
    const mirror = document.createElement("div");
    mirror.setAttribute("aria-hidden", "true");
    shadow.append(mirror);
    let boundedElement = null, pointerX = 0, pointerY = 0;
    let modals = [], layerReady = true;
    let x = 0, y = 0, tx = 0, ty = 0, vx = 0, vy = 0;
    const shape = { width: 16, height: 16, ...roundCorners(8), outline: 0, wave: 0 };
    const shapeTarget = { ...shape };
    const shapeKeys = Object.keys(shape);
    const shapeVelocity = Object.fromEntries(shapeKeys.map(key => [key, 0]));
    // Solve the difference blend against the local CSS surface, retaining the
    // chosen visible hue instead of its complement on light backgrounds.
    // Background images/gradients still blend with their actual varying pixels.
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    const colorCache = new Map();
    const rgba = value => {
      if (colorCache.has(value)) return colorCache.get(value);
      context.clearRect(0, 0, 1, 1);
      context.fillStyle = value;
      context.fillRect(0, 0, 1, 1);
      const pixel = Array.from(context.getImageData(0, 0, 1, 1).data);
      if (colorCache.size >= 64) colorCache.clear();
      colorCache.set(value, pixel);
      return pixel;
    };
    let surface = document.body, textSurface = null;
    function calibrateColor() {
      if (host.style.mixBlendMode !== "difference" || !context) {
        dot.style.removeProperty("--ink");
        textPointer.style.removeProperty("--ink");
        return;
      }
      const chosen = rgba(getComputedStyle(dot).color);
      const alpha = .9 * chosen[3] / 255;
      for (const [decoration, localSurface] of [[dot, surface], [textPointer, textSurface]]) {
        if (!localSurface) continue;
        const chain = [];
        for (let element = localSurface; element; element = parentOf(element)) chain.push(element);
        let background = [255, 255, 255];
        for (const element of chain.reverse()) {
          const pixel = rgba(getComputedStyle(element).backgroundColor), opacity = pixel[3] / 255;
          background = background.map((value, i) => value * (1 - opacity) + pixel[i] * opacity);
        }
        const ink = background.map((value, i) => {
          if (!alpha) return 0;
          const difference = Math.max(0, Math.min(Math.max(value, 255 - value), (chosen[i] - (1 - alpha) * value) / alpha));
          return Math.round(value >= difference ? value - difference : value + difference);
        });
        decoration.style.setProperty("--ink", `rgba(${ink.join(",")},${chosen[3] / 255})`);
      }
    }
    const colorChanges = new MutationObserver(calibrateColor);
    function trackSurface(element, innerSurface) {
      if (surface !== element || textSurface !== innerSurface) {
        surface = element; textSurface = innerSurface;
        colorChanges.disconnect();
        const ancestors = new Set();
        for (const localSurface of [surface, textSurface]) {
          for (let ancestor = localSurface; ancestor; ancestor = parentOf(ancestor)) ancestors.add(ancestor);
        }
        for (const ancestor of ancestors) colorChanges.observe(ancestor, { attributes: true, attributeFilter: ["class", "style", "data-theme", "data-color-scheme"] });
      }
      calibrateColor();
    }
    const waving = () => !!textField && !reduced.matches && !dot.classList.contains("editing");
    function paintWave() {
      // Trace the rounded rectangle, then move each point along its outward normal.
      // Two gentle waves travel around the perimeter; maximum movement is 2 px.
      const width = Math.max(2, shape.width) - 2, height = Math.max(2, shape.height) - 2;
      const radii = corners.map(corner => [Math.max(0, shape[`${corner}X`] - 1), Math.max(0, shape[`${corner}Y`] - 1)]);
      const scale = Math.min(1, width / (radii[0][0] + radii[1][0] || 1), width / (radii[3][0] + radii[2][0] || 1), height / (radii[0][1] + radii[3][1] || 1), height / (radii[1][1] + radii[2][1] || 1));
      for (const radius of radii) { radius[0] *= scale; radius[1] *= scale; }
      const points = [];
      const line = (ax, ay, bx, by, nx, ny) => {
        const steps = Math.max(1, Math.ceil(Math.hypot(bx - ax, by - ay) / 12));
        for (let i = 0; i < steps; i++) points.push([ax + (bx - ax) * i / steps, ay + (by - ay) * i / steps, nx, ny]);
      };
      const arc = (cx, cy, rx, ry, angle) => {
        if (!rx || !ry) return;
        const steps = Math.max(6, Math.ceil(Math.max(rx, ry) / 4));
        for (let i = 0; i < steps; i++) {
          const a = angle + Math.PI / 2 * i / steps, cosine = Math.cos(a), sine = Math.sin(a);
          const normal = Math.hypot(cosine / rx, sine / ry);
          points.push([cx + rx * cosine, cy + ry * sine, cosine / rx / normal, sine / ry / normal]);
        }
      };
      const [tl, tr, br, bl] = radii;
      line(tl[0], 0, width - tr[0], 0, 0, -1);
      arc(width - tr[0], tr[1], tr[0], tr[1], -Math.PI / 2);
      line(width, tr[1], width, height - br[1], 1, 0);
      arc(width - br[0], height - br[1], br[0], br[1], 0);
      line(width - br[0], height, bl[0], height, 0, 1);
      arc(bl[0], height - bl[1], bl[0], bl[1], Math.PI / 2);
      line(0, height - bl[1], 0, tl[1], -1, 0);
      arc(tl[0], tl[1], tl[0], tl[1], Math.PI);
      let perimeter = 0;
      const distances = points.map((point, i) => {
        const distance = perimeter, next = points[(i + 1) % points.length];
        perimeter += Math.hypot(next[0] - point[0], next[1] - point[1]);
        return distance;
      });
      const phase = performance.now() / 5000;
      wavePath.setAttribute("d", points.map(([px, py, nx, ny], i) => {
        const offset = 2 * Math.max(0, Math.min(1, shape.wave)) * Math.sin(Math.PI * 2 * (distances[i] / perimeter * 2 - phase));
        return `${i ? "L" : "M"}${(px + 1 + nx * offset).toFixed(2)},${(py + 1 + ny * offset).toFixed(2)}`;
      }).join(" ") + " Z");
      wavePath.style.opacity = Math.max(0, Math.min(1, shape.outline));
    }
    const paint = () => {
      position.style.transform = `translate3d(${x}px,${y}px,0)`;
      dot.style.width = `${Math.max(2, shape.width)}px`;
      dot.style.height = `${Math.max(2, shape.height)}px`;
      dot.style.borderRadius = ["X", "Y"].map(axis => corners.map(corner => `${Math.max(0, shape[`${corner}${axis}`])}px`).join(" ")).join(" / ");
      dot.style.setProperty("--outline", Math.max(0, Math.min(1, shape.outline)));
      if (textField) paintWave();
    };
    function hide({ retainPointer = false } = {}) {
      if (!retainPointer) {
        pointerActive = false;
        scrolling = false;
        clearTimeout(scrollIdle);
      }
      stopTyping();
      visible = false;
      snappedCheckbox = null;
      textField = null;
      boundedElement = null;
      boundsChanges.disconnect();
      position.style.display = "none";
      textPosition.style.display = "none";
      textPosition.classList.remove("active", "suppressed");
      textEntryAnimation?.cancel();
      restorePointers();
      cancelAnimationFrame(frame);
      frame = 0; vx = 0; vy = 0;
    }
    function measureBounds() {
      if (!boundedElement?.isConnected) return false;
      const rect = boundedElement.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return false;
      const css = getComputedStyle(boundedElement);
      tx = rect.left + rect.width / 2;
      ty = rect.top + rect.height / 2;
      // Give text links breathing room without changing layout or the click target.
      const link = !textField && boundedElement.matches('a[href],[role="link"]');
      const paddingX = link ? 9 : 5, paddingY = link ? 7 : 5;
      Object.assign(shapeTarget, { width: rect.width + paddingX * 2, height: rect.height + paddingY * 2, outline: 1 });
      for (const corner of corners) {
        const values = css[`border${corner}Radius`].split(/\s+/);
        for (const [axis, index, length, layout] of [["X", 0, rect.width, boundedElement.offsetWidth], ["Y", 1, rect.height, boundedElement.offsetHeight]]) {
          const value = values[index] || values[0];
          shapeTarget[`${corner}${axis}`] = (value.endsWith("%") ? parseFloat(value) * length / 100 : (parseFloat(value) || 0) * length / (layout || length)) + (axis === "X" ? paddingX : paddingY);
        }
      }
      return true;
    }
    function animate() {
      if (reduced.matches) {
        x = tx; y = ty; vx = 0; vy = 0;
        Object.assign(shape, shapeTarget);
        for (const key of shapeKeys) shapeVelocity[key] = 0;
        paint();
      } else if (!frame) { last = performance.now(); frame = requestAnimationFrame(tick); }
    }
    const boundsChanges = new ResizeObserver(() => {
      if (!visible || !boundedElement) return;
      if (!measureBounds()) return hide();
      animate();
      if (typingField) queueCaret();
    });
    function setBounds(element) {
      if (boundedElement === element) return;
      boundedElement = element;
      boundsChanges.disconnect();
      if (element) boundsChanges.observe(element);
    }
    const syncEditing = () => {
      dot.classList.toggle("editing", !!textField && (textField === document.activeElement || textField.contains(document.activeElement)));
      shapeTarget.wave = textField && !dot.classList.contains("editing") ? 1 : 0;
      if (visible && textField && measureBounds()) animate();
      if (typingField && !dot.classList.contains("editing")) stopTyping(true);
    };
    function stopTyping(suppress = false) {
      typingField?.classList.remove(`${id}-typing`);
      typingField = null;
      cancelAnimationFrame(caretFrame); caretFrame = 0;
      clearTimeout(caretIdle);
      caretTravel?.cancel(); caretSquash?.cancel();
      textPosition.classList.remove("typing", "idle");
      textPointer.style.removeProperty("--caret-height");
      if (suppress) textPosition.classList.add("suppressed");
    }
    function caretBounds(field) {
      const css = getComputedStyle(field), box = field.getBoundingClientRect();
      if (composing || forcedColors.matches || css.writingMode !== "horizontal-tb" || css.direction !== "ltr" || field.readOnly || field.matches(":disabled")) return null;
      // Rotated/perspective editing surfaces need the browser's native caret.
      for (let node = field; node; node = node.parentElement) {
        const style = getComputedStyle(node);
        if (style.perspective !== "none" || !["none", "0deg"].includes(style.rotate)) return null;
        if (style.transform !== "none") { const matrix = new DOMMatrix(style.transform); if (!matrix.is2D || matrix.b || matrix.c || matrix.a <= 0 || matrix.d <= 0) return null; }
      }
      let point;
      if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
        // Password masking and number/email selection APIs vary across browsers.
        if (field instanceof HTMLInputElement && !["text", "search", "url", "tel"].includes(field.type)) return null;
        if (field.selectionStart == null || field.selectionStart !== field.selectionEnd) return null;
        mirror.style.cssText = "all:initial;position:fixed;left:0;top:0;visibility:hidden;pointer-events:none;box-sizing:border-box;border:0;overflow:hidden;";
        for (const property of ["fontFamily", "fontSize", "fontWeight", "fontStyle", "fontStretch", "fontVariant", "fontKerning", "fontFeatureSettings", "fontVariationSettings", "letterSpacing", "wordSpacing", "textIndent", "textAlign", "textTransform", "tabSize", "lineHeight", "paddingTop", "paddingRight", "paddingBottom", "paddingLeft"]) mirror.style[property] = css[property];
        mirror.style.width = `${field.clientWidth}px`;
        const multiline = field instanceof HTMLTextAreaElement;
        mirror.style.whiteSpace = multiline && field.wrap !== "off" ? "pre-wrap" : "pre";
        mirror.style.overflowWrap = multiline ? "break-word" : "normal";
        if (!multiline) mirror.style.lineHeight = `${Math.max(1, field.clientHeight - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom))}px`;
        // A zero-width final glyph gives empty and trailing-newline carets a box.
        const text = document.createTextNode(field.value + "\u200b"); mirror.replaceChildren(text);
        const range = document.createRange(); range.setStart(text, field.selectionStart); range.collapse(true);
        const rect = range.getClientRects()[0], origin = mirror.getBoundingClientRect();
        const scaleX = box.width / field.offsetWidth, scaleY = box.height / field.offsetHeight;
        if (rect?.height) point = { x: box.left + (field.clientLeft + rect.left - origin.left - field.scrollLeft) * scaleX, y: box.top + (field.clientTop + rect.top - origin.top - field.scrollTop + rect.height / 2) * scaleY, height: rect.height * scaleY };
        mirror.replaceChildren(); // Never retain or export an editor's contents.
      } else if (field.isContentEditable) {
        const selection = document.getSelection();
        if (!selection?.isCollapsed || !selection.focusNode || !field.contains(selection.focusNode)) return null;
        const range = document.createRange(); range.setStart(selection.focusNode, selection.focusOffset); range.collapse(true);
        const rect = range.getClientRects()[0];
        if (rect?.height) point = { x: rect.left, y: rect.top + rect.height / 2, height: rect.height };
      }
      if (!point || !Number.isFinite(point.x) || !Number.isFinite(point.y) || point.x < box.left + field.clientLeft - 1 || point.x > box.right - 1 || point.y - point.height / 2 < box.top - 1 || point.y + point.height / 2 > box.bottom + 1 || point.x < 0 || point.x > innerWidth || point.y < 0 || point.y > innerHeight) return null;
      return point;
    }
    function updateCaret() {
      caretFrame = 0;
      const field = textField;
      if (!field?.isConnected || !(field === document.activeElement || field.contains(document.activeElement)) || !fine.matches || !layerReady) return stopTyping(true);
      const point = caretBounds(field);
      if (!point) return stopTyping(true);
      target.classList.add(id);
      const entering = typingField !== field;
      const previous = textPointer.getBoundingClientRect();
      const fromX = previous.width ? previous.left + previous.width / 2 : pointerX, fromY = previous.height ? previous.top + previous.height / 2 : pointerY;
      caretTravel?.cancel(); caretSquash?.cancel(); textEntryAnimation?.cancel();
      typingField?.classList.remove(`${id}-typing`); typingField = field;
      field.classList.add(`${id}-typing`);
      textPosition.style.display = "block"; textPosition.classList.add("active", "typing"); textPosition.classList.remove("suppressed", "idle");
      textPointer.style.rotate = "0deg"; textPointer.style.setProperty("--caret-height", `${point.height}px`);
      textPosition.style.transform = `translate3d(${point.x}px,${point.y}px,0)`;
      if (!reduced.matches && Math.hypot(fromX - point.x, fromY - point.y) > .5) {
        const duration = entering ? 220 : 85;
        caretTravel = textPosition.animate([{ translate: `${fromX - point.x}px ${fromY - point.y}px` }, { translate: "0 0" }], { duration, easing: "cubic-bezier(.22,1,.36,1)" });
        caretSquash = textPointer.animate(entering ? [
          { transform: "translate(-50%,-50%) scale(1.35,.6)" },
          { transform: "translate(-50%,-50%) scale(.7,1.3)", offset: .55 },
          { transform: "translate(-50%,-50%) scale(1,1)" }
        ] : [{ transform: "translate(-50%,-50%) scale(1.15,.9)" }, { transform: "translate(-50%,-50%) scale(1,1)" }], { duration, easing: "ease-out" });
      }
      clearTimeout(caretIdle); caretIdle = setTimeout(() => { if (typingField) textPosition.classList.add("idle"); }, 550);
    }
    function queueCaret(field = textField) {
      if (!field || !fine.matches || !layerReady || composing) return;
      // Typing may resume after a tab switch, scrolling, or keyboard focus moved
      // to another editor. Its insertion point must not depend on a fresh hover.
      if (field && field !== textField) {
        if (!target.contains(field) || field.closest('[data-cursor="native"],[disabled],[aria-disabled="true"],[inert]')) return;
        textField = field;
        setBounds(field);
        if (!measureBounds()) return hide();
        trackSurface(field.parentElement, field);
        dot.classList.remove("checkbox", "icon"); dot.classList.add("bounds", "textbox", "editing");
        shapeTarget.wave = 0; visible = true; position.style.display = "block";
        animate();
      }
      if (!caretFrame && textField && !composing) caretFrame = requestAnimationFrame(updateCaret);
    }
    function syncLayer() {
      const next = Array.from(document.querySelectorAll("dialog:modal,[popover]:popover-open")).filter(element => element !== host);
      if (next.length === modals.length && next.every((dialog, i) => dialog === modals[i])) return;
      modals = next;
      if (!modals.length) {
        host.removeAttribute("popover");
        layerReady = true;
        return;
      }
      // z-index cannot escape a modal's top layer. A non-interactive manual
      // popover joins that layer after the dialog without changing focus or layout.
      try {
        host.popover = "manual";
        if (host.matches(":popover-open")) host.hidePopover();
        host.showPopover();
        layerReady = host.matches(":popover-open");
      } catch { layerReady = false; }
      // Older browsers must never lose both the decoration and the native pointer.
      if (!layerReady) hide();
    }
    const layers = new MutationObserver(() => {
      syncLayer();
      // DOM updates (including editor decorations and password-manager UI) are
      // not mouse movement. Keep a typing caret at the focused insertion point.
      if (typingField || caretFrame) {
        if (!textField?.isConnected) hide();
        return;
      }
      // Navigation can insert submenus beneath a stationary pointer. Re-evaluate
      // the actual hit target instead of leaving an outline on a displaced item.
      if (pointerActive) refreshPointer();
    });
    layers.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["open"] });
    document.addEventListener("toggle", event => { if (event.target !== host) syncLayer(); }, { capture: true, signal: abort.signal });
    syncLayer();
    function tick(now) {
      frame = 0;
      // Faster spring: mass .4, damping 35, stiffness 1400. Small substeps
      // keep it stable across refresh rates and after a delayed frame.
      let remaining = Math.min((now - last) / 1000, .064);
      last = now;
      while (remaining > 0) {
        const dt = Math.min(remaining, 1 / 240);
        vx += ((tx - x) * 1400 - vx * 35) / .4 * dt;
        vy += ((ty - y) * 1400 - vy * 35) / .4 * dt;
        x += vx * dt; y += vy * dt;
        for (const key of shapeKeys) {
          shapeVelocity[key] += ((shapeTarget[key] - shape[key]) * 1400 - shapeVelocity[key] * 35) / .4 * dt;
          shape[key] += shapeVelocity[key] * dt;
        }
        remaining -= dt;
      }
      let settled = true;
      if (Math.hypot(tx - x, ty - y) < .05 && Math.hypot(vx, vy) < .1) {
        x = tx; y = ty; vx = 0; vy = 0;
      } else settled = false;
      for (const key of shapeKeys) {
        const epsilon = key === "outline" ? .0005 : .05;
        if (Math.abs(shapeTarget[key] - shape[key]) < epsilon && Math.abs(shapeVelocity[key]) < epsilon * 2) {
          shape[key] = shapeTarget[key]; shapeVelocity[key] = 0;
        } else settled = false;
      }
      if (!settled || waving()) frame = requestAnimationFrame(tick);
      paint();
    }
    function move(event) {
      if (event.pointerType !== "mouse" || !fine.matches || !layerReady) return hide();
      if (typingField) {
        if (event.clientX === pointerX && event.clientY === pointerY && typingField.contains(event.target)) return;
        stopTyping();
      }
      const element = event.composedPath?.()[0] || event.target;
      if (!(element instanceof Element)) return hide();
      pointerActive = true;
      pointerX = event.clientX; pointerY = event.clientY;
      if (!within(target, element)) return hide({ retainPointer: true });
      // Native option popups keep their own pointer and selection behavior.
      if (supportsOpen && element.closest("select")?.matches(":open")) return hide();
      const control = element instanceof HTMLInputElement ? element : element.closest("label")?.control;
      let checkbox = null, snap = null;
      // Snap only within the checkbox's actual clickable control or label, so
      // the decoration never promises a selection that a click would not make.
      if (!scrolling && control instanceof HTMLInputElement && ["checkbox", "radio"].includes(control.type) && !control.matches(":disabled") &&
          !closestComposed(element, 'a,button,[role="button"],[role="link"],[data-cursor="native"],[aria-disabled="true"]')) {
        const rect = control.getBoundingClientRect();
        const center = { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 };
        // A wider release radius prevents jitter at the edge of the attraction.
        if (rect.width > 0 && rect.height > 0 && Math.hypot(event.clientX - center.x, event.clientY - center.y) <= (snappedCheckbox === control ? 32 : 24)) {
          checkbox = control; snap = center;
        }
      }
      const disabled = closestComposed(element, '[disabled],[aria-disabled="true"],[inert]') || element.matches(":disabled");
      const interactive = disabled || scrolling ? null : closestComposed(element, interactiveSelector);
      const simpleControl = disabled || scrolling || interactive ? null : closestComposed(element, simpleControlSelector);
      let field = scrolling ? null : textFieldFor(element);
      if (disabled || (selectingField && event.buttons && field !== selectingField)) field = null;
      // Rich-text editors may contain real buttons/links: those keep their own interaction.
      if (field && interactive && interactive !== field && field.contains(interactive)) field = null;
      if (closestComposed(element, '[data-cursor="native"],iframe,object,embed')) return hide({ retainPointer: true });
      // Shadow editors keep native caret mechanics; their pointer still stays custom.
      if (field && field.getRootNode() !== document) field = null;
      snappedCheckbox = checkbox;
      // Unknown elements are ordinary circle targets. Never remove suppression
      // just to inspect their previous cursor: that briefly exposes the OS arrow.
      if (!suppressPointer(element)) return hide();
      const previousField = textField;
      textField = field;
      if (!field) {
        if (previousField) textPosition.style.display = "block";
        textPosition.classList.remove("active", "suppressed");
        textPosition.style.transform = `translate3d(${event.clientX}px,${event.clientY}px,0)`;
      }
      if (field) {
        textPosition.style.transform = `translate3d(${event.clientX}px,${event.clientY}px,0)`;
        textPointer.style.rotate = "0deg";
        textPosition.style.display = "block";
        textPosition.classList.remove("suppressed");
        if (!textPosition.classList.contains("active")) {
          // Hover and focus keep the circle; only typing morphs it into a bar.
          textPosition.classList.add("active");
          textEntryAnimation?.cancel();
          if (!previousField && !reduced.matches && visible) {
            // Animate only the entry offset; pointer tracking itself stays exact.
            textEntryAnimation = textPosition.animate([{ translate: `${x - event.clientX}px ${y - event.clientY}px` }, { translate: "0 0" }], { duration: 140, easing: "cubic-bezier(.2,.8,.2,1)" });
          }
        }
      }
      tx = pointerX; ty = pointerY;
      const icon = !field && (interactive ? isIconOnly(interactive) : !!simpleControl);
      setBounds(field || (checkbox || icon ? null : interactive));
      const size = checkbox ? 6 : icon ? 24 : 16;
      Object.assign(shapeTarget, { width: size, height: size, ...roundCorners(size / 2), outline: 0, wave: field && !(field === document.activeElement || field.contains(document.activeElement)) ? 1 : 0 });
      if (boundedElement) {
        if (!measureBounds()) return hide();
      } else if (snap) {
        tx = snap.x; ty = snap.y;
      }
      // Outlines sit outside the control, on its parent's surface.
      trackSurface((boundedElement && parentOf(boundedElement)) || element, field ? element : null);
      if (!visible || reduced.matches) {
        x = tx; y = ty; vx = 0; vy = 0;
        Object.assign(shape, shapeTarget);
        for (const key of shapeKeys) shapeVelocity[key] = 0;
        paint();
      }
      visible = true;
      position.style.display = "block";
      dot.classList.toggle("checkbox", !!checkbox);
      dot.classList.toggle("bounds", !!boundedElement);
      dot.classList.toggle("icon", !!icon);
      dot.classList.toggle("textbox", !!field);
      syncEditing();
      animate();
    }
    function refreshPointer() {
      if (!pointerActive || destroyed) return;
      let element = document.elementFromPoint(pointerX, pointerY);
      // Hit testing the document alone stops at a shadow host. Follow open
      // roots so scrolling has the same coverage as a composed pointer event.
      while (element?.shadowRoot) {
        const inner = element.shadowRoot.elementFromPoint(pointerX, pointerY);
        if (!inner || inner === element) break;
        element = inner;
      }
      move({ pointerType: "mouse", target: element, clientX: pointerX, clientY: pointerY });
    }
    function scrollPointer(event) {
      // Scrolling inside an editor leaves its outer border in place and may
      // need to reposition the typing caret without ending text entry.
      if (textField && (event.target === textField || textField.contains(event.target))) { if (typingField) queueCaret(); return; }
      if (!pointerActive) {
        if (typingField) { if (measureBounds()) animate(); queueCaret(); }
        return;
      }
      scrolling = true;
      stopTyping();
      refreshPointer();
      clearTimeout(scrollIdle);
      scrollIdle = setTimeout(() => {
        scrolling = false;
        refreshPointer();
      }, 140);
    }
    listen(document, "pointermove", move, true);
    listen(document, "pointerover", move, true);
    listen(document, "pointerout", event => { if (!event.relatedTarget) hide(); });
    listen(window, "blur", () => { selectingField = null; hide(); });
    listen(window, "resize", () => { if (typingField) { if (measureBounds()) animate(); queueCaret(); } else refreshPointer(); });
    listen(document, "visibilitychange", hide);
    document.addEventListener("wheel", event => {
      if (event.ctrlKey || !fine.matches || !layerReady) return;
      // A wheel gesture also supplies a pointer position after a fresh mount,
      // even if the user has not moved the mouse on this view yet.
      pointerActive = true;
      pointerX = event.clientX; pointerY = event.clientY;
      scrollPointer(event);
    }, { capture: true, passive: true, signal: abort.signal });
    listen(document, "scroll", scrollPointer, true);
    listen(document, "focusin", syncEditing);
    listen(document, "focusout", syncEditing);
    listen(document, "pointerdown", event => {
      if (event.pointerType !== "mouse" || event.target instanceof Element && event.target.closest("select")) hide();
      else if (textField?.contains(event.target)) { stopTyping(); selectingField = textField; textEntryAnimation?.cancel(); }
    });
    listen(document, "pointerup", () => { selectingField = null; });
    listen(document, "pointercancel", () => { selectingField = null; });
    listen(document, "keydown", event => {
      if (event.key === "Tab" || event.key === "Escape" || document.activeElement instanceof HTMLSelectElement) hide();
      else if (!event.isComposing && ((!event.ctrlKey && !event.metaKey && !event.altKey && event.key.length === 1) || ["Backspace", "Delete", "Enter", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key))) queueCaret(textFieldFor(document.activeElement));
    });
    listen(document, "input", event => { if (!event.isComposing && event.target instanceof Element) queueCaret(textFieldFor(event.target)); });
    listen(document, "selectionchange", () => { if (typingField) queueCaret(); });
    listen(document, "compositionstart", () => { composing = true; stopTyping(true); });
    listen(document, "compositionend", () => { composing = false; queueCaret(); });
    listen(fine, "change", hide);
    listen(reduced, "change", hide);
    listen(forcedColors, "change", hide);
    const instance = {
      setColor(value) {
        const resolved = colors[value] || value;
        if (typeof resolved !== "string" || !CSS.supports("color", resolved)) throw new TypeError("Use a cursor preset or valid CSS color");
        dot.style.color = resolved;
        textPointer.style.color = resolved;
        calibrateColor();
      },
      setBlend(value) {
        if (value !== "normal" && value !== "difference") throw new TypeError("Blend must be normal or difference");
        host.style.mixBlendMode = value;
        calibrateColor();
      },
      destroy() {
        if (destroyed) return;
        destroyed = true; layers.disconnect(); colorChanges.disconnect(); boundsChanges.disconnect(); hide(); abort.abort(); host.remove(); style.remove();
        if (active === instance) active = undefined;
      }
    };
    try { instance.setColor(color); instance.setBlend(blend); }
    catch (error) { instance.destroy(); throw error; }
    active = instance;
    return instance;
  }
  window.ShaughvCursor = Object.freeze({ mount, colors, getActive: () => active });
  class ShaughvCursorElement extends HTMLElement {
    static observedAttributes = ["color", "blend"];
    connectedCallback() {
      this.instance = mount({ color: this.getAttribute("color") || defaultColor, blend: this.getAttribute("blend") || "difference" });
    }
    attributeChangedCallback() {
      this.instance?.setColor(this.getAttribute("color") || defaultColor);
      this.instance?.setBlend(this.getAttribute("blend") || "difference");
    }
    disconnectedCallback() { this.instance?.destroy(); this.instance = undefined; }
  }
  customElements.define("shaughv-cursor", ShaughvCursorElement);
})();
