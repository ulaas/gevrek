// A small gevrek to try: windows that are opened and closed take their
// places by the layout that is chosen, as the real one places them.
(function () {
  "use strict";
  var display = document.getElementById("display");
  if (!display) return;
  var layoutName = document.getElementById("layout-name");
  var still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  // The programs that are opened, in turn.
  var PROGRAMS = [
    { name: "Terminal", says: "A place to type", tint: "#F4E2BC" },
    { name: "Soyuz", says: "Files", tint: "#E58A3C" },
    { name: "gitem", says: "Git", tint: "#D9701F" },
    { name: "Peek", says: "Another machine", tint: "#9CC4B2" },
    { name: "Corrent", says: "Films and music", tint: "#E0B15C" },
    { name: "walle", says: "Wallpapers", tint: "#C98BA6" }
  ];
  var MOST = PROGRAMS.length;
  var GAP = 0.016;

  // Each layout: where n windows lie, as parts of the display.
  function inset(rect) {
    return [rect[0] + GAP / 2, rect[1] + GAP / 2 * 1.6, rect[2] - GAP, rect[3] - GAP * 1.6];
  }
  var LAYOUTS = [
    {
      name: "Dwindle",
      place: function (n) {
        var rects = [], area = [0, 0, 1, 1];
        for (var i = 0; i < n; i++) {
          if (i === n - 1) { rects.push(area); break; }
          if (i % 2 === 0) {
            rects.push([area[0], area[1], area[2] / 2, area[3]]);
            area = [area[0] + area[2] / 2, area[1], area[2] / 2, area[3]];
          } else {
            rects.push([area[0], area[1], area[2], area[3] / 2]);
            area = [area[0], area[1] + area[3] / 2, area[2], area[3] / 2];
          }
        }
        return rects;
      }
    },
    {
      name: "Main and stack",
      place: function (n) {
        if (n === 1) return [[0, 0, 1, 1]];
        var rects = [[0, 0, 0.58, 1]];
        for (var i = 1; i < n; i++) rects.push([0.58, (i - 1) / (n - 1), 0.42, 1 / (n - 1)]);
        return rects;
      }
    },
    {
      name: "Columns",
      place: function (n) {
        var rects = [];
        for (var i = 0; i < n; i++) rects.push([i / n, 0, 1 / n, 1]);
        return rects;
      }
    },
    {
      name: "Grid",
      place: function (n) {
        var columns = Math.ceil(Math.sqrt(n)), rows = Math.ceil(n / columns), rects = [];
        for (var i = 0; i < n; i++) {
          var row = Math.floor(i / columns);
          var inRow = row === rows - 1 ? n - row * columns : columns;
          rects.push([(i % columns) / inRow, row / rows, 1 / inRow, 1 / rows]);
        }
        return rects;
      }
    },
    {
      name: "Monocle",
      place: function (n) {
        var rects = [];
        for (var i = 0; i < n; i++) rects.push([0, 0, 1, 1]);
        return rects;
      }
    },
    {
      name: "Floating",
      loose: true,
      place: function (n) {
        var rects = [];
        for (var i = 0; i < n; i++) rects.push([0.05 + i * 0.085, 0.07 + ((i * 37) % 5) * 0.065, 0.46, 0.56]);
        return rects;
      }
    }
  ];

  var windows = [];   // { el, program }
  var focused = 0;
  var layout = 5;     // floating first: the page begins as any desktop does
  var opened = 0;

  function make(program) {
    var el = document.createElement("button");
    el.type = "button";
    el.className = "win coming";
    el.style.setProperty("--tint", program.tint);
    var html = '<span class="title">' + program.name + '</span><span class="says">' + program.says + "</span>";
    for (var i = 0; i < 9; i++) html += '<i style="width:' + (38 + ((i * 53 + program.name.length * 17) % 55)) + '%"></i>';
    el.innerHTML = html;
    el.addEventListener("click", function () {
      for (var i = 0; i < windows.length; i++) if (windows[i].el === el) focused = i;
      draw();
    });
    display.appendChild(el);
    return el;
  }

  function draw() {
    var now = LAYOUTS[layout];
    var rects = now.place(windows.length);
    layoutName.textContent = now.name;
    windows.forEach(function (one, index) {
      var rect = now.loose ? rects[index] : inset(rects[index]);
      one.el.style.left = rect[0] * 100 + "%";
      one.el.style.top = rect[1] * 100 + "%";
      one.el.style.width = rect[2] * 100 + "%";
      one.el.style.height = rect[3] * 100 + "%";
      one.el.classList.toggle("focused", index === focused);
      one.el.classList.toggle("hidden", now.name === "Monocle" && index !== focused);
      one.el.style.zIndex = index === focused ? 3 : now.loose ? 1 : "";
      one.el.setAttribute("aria-label", one.program.name + (index === focused ? ", has the keyboard" : ""));
    });
    document.querySelectorAll("#demo [data-do]").forEach(function (button) {
      var what = button.getAttribute("data-do");
      button.disabled = (what === "open" && windows.length >= MOST) || (what === "close" && windows.length <= 1)
        || (what === "swap" && (focused === 0 || windows.length < 2));
    });
  }

  function open() {
    if (windows.length >= MOST) return;
    var taken = windows.map(function (one) { return one.program; });
    var program = PROGRAMS[opened % MOST];
    for (var i = 0; i < MOST && taken.indexOf(program) >= 0; i++) program = PROGRAMS[(opened + i + 1) % MOST];
    opened++;
    var el = make(program);
    windows.push({ el: el, program: program });
    focused = windows.length - 1;
    draw();
    // (Placed first, then shown: it comes in where it will be.)
    requestAnimationFrame(function () { requestAnimationFrame(function () { el.classList.remove("coming"); }); });
  }

  function close() {
    if (windows.length <= 1) return;
    var gone = windows.splice(focused, 1)[0];
    gone.el.remove();
    focused = Math.min(focused, windows.length - 1);
    draw();
  }

  function next() {
    layout = (layout + 1) % LAYOUTS.length;
    draw();
  }

  function first() {
    if (focused === 0 || windows.length < 2) return;
    windows.unshift(windows.splice(focused, 1)[0]);
    focused = 0;
    draw();
  }

  var DO = { open: open, close: close, layout: next, swap: first };
  document.querySelectorAll("#demo [data-do]").forEach(function (button) {
    button.addEventListener("click", function () { DO[button.getAttribute("data-do")](); });
  });
  document.addEventListener("keydown", function (event) {
    if (event.ctrlKey || event.altKey || event.metaKey) return;
    var tag = event.target && event.target.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    var key = event.key.toLowerCase();
    var what = { n: open, q: close, l: next, m: first }[key];
    if (what) { what(); event.preventDefault(); }
  });

  // The beginning: four windows lie as on any desktop, then gevrek
  // places them. Once.
  for (var i = 0; i < 4; i++) open();
  focused = 0;
  if (still) {
    layout = 0;
    draw();
  } else {
    draw();
    setTimeout(function () { layout = 0; draw(); }, 1100);
  }
})();

// A small Space: windows on a canvas larger than the display. From far
// away they are dragged; a press on one goes to it at full size.
(function () {
  "use strict";
  var canvas = document.getElementById("canvas");
  if (!canvas) return;
  var map = document.getElementById("map");
  var zoom = document.getElementById("zoom");
  var hint = document.getElementById("canvas-hint");

  // Where each lies on the canvas, in its own measure.
  var windows = [
    { name: "Terminal", says: "cargo test", tint: "#F4E2BC", x: 0, y: 0, w: 460, h: 300 },
    { name: "Editor", says: "main.rs", tint: "#E58A3C", x: 480, y: -60, w: 560, h: 380 },
    { name: "Browser", says: "The docs", tint: "#9CC4B2", x: 1060, y: 20, w: 480, h: 340 },
    { name: "Chat", says: "Lunch?", tint: "#C98BA6", x: 120, y: 320, w: 340, h: 260 },
    { name: "Music", says: "So What", tint: "#E0B15C", x: 560, y: 340, w: 380, h: 220 }
  ];
  var EDGE = 24;
  var focused = 1;
  var far = true;
  var view = { x: 0, y: 0, scale: 1 };   // the canvas' point at the top left

  function bounds() {
    var left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity;
    windows.forEach(function (one) {
      left = Math.min(left, one.x); top = Math.min(top, one.y);
      right = Math.max(right, one.x + one.w); bottom = Math.max(bottom, one.y + one.h);
    });
    return { x: left, y: top, w: right - left, h: bottom - top };
  }
  function look() {
    var width = canvas.clientWidth, height = canvas.clientHeight;
    var on = windows[focused], all = bounds();
    var scale = far ? Math.min((width - 2 * EDGE) / all.w, (height - 2 * EDGE) / all.h, 1)
      : Math.min(1, (width - 2 * EDGE) / on.w, (height - 2 * EDGE) / on.h);
    var what = far ? all : on;
    view = { scale: scale, x: what.x + what.w / 2 - width / scale / 2, y: what.y + what.h / 2 - height / scale / 2 };
  }
  function draw() {
    windows.forEach(function (one, index) {
      var style = one.el.style;
      style.left = (one.x - view.x) * view.scale + "px";
      style.top = (one.y - view.y) * view.scale + "px";
      style.width = one.w * view.scale + "px";
      style.height = one.h * view.scale + "px";
      one.el.classList.toggle("focused", index === focused);
    });
    drawMap();
    zoom.lastElementChild.textContent = far ? "Full size" : "Zoom out";
    hint.textContent = far ? "Drag a window or the ground. Press a window to go to it."
      : "Full size. Drag the ground to look around.";
  }
  function drawMap() {
    map.classList.toggle("away", far);
    map.textContent = "";
    var all = bounds();
    var seen = { x: view.x, y: view.y, w: canvas.clientWidth / view.scale, h: canvas.clientHeight / view.scale };
    var left = Math.min(all.x, seen.x), top = Math.min(all.y, seen.y);
    var wide = Math.max(all.x + all.w, seen.x + seen.w) - left, high = Math.max(all.y + all.h, seen.y + seen.h) - top;
    var by = Math.min(118 / wide, 70 / high);
    windows.concat([seen]).forEach(function (one, index) {
      var mark = document.createElement("span");
      mark.className = one === seen ? "view" : index === focused ? "on" : "";
      mark.style.cssText = "left:" + (6 + (one.x - left) * by) + "px;top:" + (6 + (one.y - top) * by)
        + "px;width:" + one.w * by + "px;height:" + one.h * by + "px";
      map.appendChild(mark);
    });
  }
  function goTo(index) { focused = index; far = false; look(); draw(); }
  function toggle() { far = !far; look(); draw(); }

  windows.forEach(function (one, index) {
    var el = one.el = document.createElement("button");
    el.type = "button";
    el.className = "win";
    el.style.setProperty("--tint", one.tint);
    var html = '<span class="title">' + one.name + '</span><span class="says">' + one.says + "</span>";
    for (var i = 0; i < 12; i++) html += '<i style="width:' + (34 + ((i * 47 + one.name.length * 19) % 58)) + '%"></i>';
    el.innerHTML = html;
    // (By the keyboard. The pointer's press is told from a drag below.)
    el.addEventListener("click", function (event) { if (event.detail === 0) goTo(index); });
    canvas.appendChild(el);
  });

  var held = null;
  canvas.addEventListener("pointerdown", function (event) {
    if (event.button) return;
    var index = windows.findIndex(function (one) { return one.el.contains(event.target); });
    // (A finger on the ground scrolls the page.)
    if (index < 0 && event.pointerType === "touch") return;
    var what = index >= 0 && far ? windows[index] : view;
    held = { index: index, what: what, x: event.clientX, y: event.clientY, fromX: what.x, fromY: what.y, moved: false };
    canvas.setPointerCapture(event.pointerId);
  });
  canvas.addEventListener("pointermove", function (event) {
    if (!held) return;
    var x = event.clientX - held.x, y = event.clientY - held.y;
    if (!held.moved && Math.hypot(x, y) < 5) return;
    held.moved = true;
    canvas.classList.add("held");
    var way = held.what === view ? -1 : 1;
    held.what.x = held.fromX + way * x / view.scale;
    held.what.y = held.fromY + way * y / view.scale;
    if (held.index >= 0 && far) focused = held.index;
    draw();
  });
  function letGo(event) {
    if (!held) return;
    var was = held;
    held = null;
    canvas.classList.remove("held");
    if (event.type === "pointerup" && !was.moved && was.index >= 0) goTo(was.index);
  }
  canvas.addEventListener("pointerup", letGo);
  canvas.addEventListener("pointercancel", letGo);
  zoom.addEventListener("click", toggle);
  document.addEventListener("keydown", function (event) {
    if (event.ctrlKey || event.altKey || event.metaKey || event.key.toLowerCase() !== "o") return;
    var at = canvas.getBoundingClientRect();
    if (at.bottom > 0 && at.top < window.innerHeight) toggle();
  });
  window.addEventListener("resize", function () { look(); draw(); });
  look();
  draw();
})();

// What is typed into the launcher, and the picture of what comes.
(function () {
  "use strict";
  var tabs = Array.prototype.slice.call(document.querySelectorAll("#asks [role=tab]"));
  var picture = document.querySelector("#answer img");
  function choose(tab) {
    tabs.forEach(function (one) {
      one.setAttribute("aria-selected", one === tab);
      one.tabIndex = one === tab ? 0 : -1;
    });
    picture.src = tab.dataset.img;
    picture.alt = tab.dataset.alt;
  }
  tabs.forEach(function (tab, index) {
    tab.tabIndex = index ? -1 : 0;
    tab.addEventListener("click", function () { choose(tab); });
    tab.addEventListener("keydown", function (event) {
      var by = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
      if (!by) return;
      event.preventDefault();
      var next = tabs[(index + by + tabs.length) % tabs.length];
      choose(next);
      next.focus();
    });
  });
})();

// The panel's workspaces: the one in view is lit.
(function () {
  "use strict";
  var links = Array.prototype.slice.call(document.querySelectorAll(".bar nav a"));
  var parts = links.map(function (link) { return document.querySelector(link.getAttribute("href")); });
  function light() {
    var on = -1;
    parts.forEach(function (part, index) { if (part.getBoundingClientRect().top < window.innerHeight * 0.4) on = index; });
    links.forEach(function (link, index) {
      if (index === on) link.setAttribute("aria-current", "true"); else link.removeAttribute("aria-current");
    });
  }
  window.addEventListener("scroll", light, { passive: true });
  light();
})();
