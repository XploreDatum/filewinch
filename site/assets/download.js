/* Filewinch downloads: resolve the latest GitHub Release and point each button at its file.
   Every button already links to the releases page, so with JS off, a failed request or no
   release yet, the page still works. The visitor's own system gets one big button at the top;
   the list under it carries every file for every system. */
(function () {
  "use strict";
  var cfg = window.FILEWINCH || {};
  var repo = cfg.REPO || "XploreDatum/filewinch";
  var releasesUrl = "https://github.com/" + repo + "/releases";
  var api = "https://api.github.com/repos/" + repo + "/releases/latest";
  var cacheKey = "filewinch-release-v1";
  var cacheMs = 10 * 60 * 1000;   // the API allows 60 unauthenticated calls an hour per IP
  var storeUrl = cfg.MS_STORE_URL || "https://apps.microsoft.com/detail/9pf91h3rn97z";

  var status = document.getElementById("dl-status");
  var os = window.FILEWINCH_OS || "";
  var names = { macos: "macOS", windows: "Windows", linux: "Linux" };
  var short = { macos: "Mac", windows: "Windows", linux: "Linux" };

  // Formats per OS; `test` matches release asset names (lower-cased). A format with a fixed
  // `url` (the Microsoft Store) is not a release file: it is always offered, release or not.
  var formats = {
    macos: [{ id: "dmg", label: ".dmg", note: "Universal: Apple silicon and Intel", test: /\.dmg$/ }],
    windows: [
      { id: "store", label: "Microsoft Store", note: "Installs and updates automatically", url: storeUrl },
      { id: "msi", label: ".msi installer", note: "Installs for your account", test: /\.msi$/ },
      { id: "zip", label: ".zip", note: "Portable folder, no installer", test: /windows.*\.zip$/ }
    ],
    linux: [
      { id: "appimage", label: ".AppImage", note: "Runs without installing", test: /\.appimage$/ },
      { id: "tar", label: ".tar.gz", note: "Includes install.sh for ~/.local", test: /linux.*\.tar\.gz$/ }
    ]
  };

  // Which Linux build goes on the big button. x64 unless the browser says 64-bit ARM.
  var wantArch = /aarch64|arm64/i.test((navigator.userAgent || "") + " " + (navigator.platform || "")) ? "ARM64" : "x64";

  function arch(name) {
    if (/aarch64|arm64/.test(name)) return "ARM64";
    if (/x86_64|amd64|x64/.test(name)) return "x64";
    if (/universal/.test(name)) return "Universal";
    return "";
  }
  function size(bytes) {
    if (!bytes) return "";
    var mb = bytes / 1048576;
    return mb >= 10 ? Math.round(mb) + " MB" : mb.toFixed(1) + " MB";
  }
  function date(iso) {
    try {
      return new Date(iso).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric" });
    } catch (e) { return ""; }
  }
  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text) n.textContent = text;
    return n;
  }
  function join(parts) { return parts.filter(Boolean).join(" · "); }
  var arrow = '<svg aria-hidden="true" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3v10M5.5 8.5 10 13l4.5-4.5M4 16.5h12"/></svg>';
  var bag = '<svg aria-hidden="true" viewBox="0 0 20 20" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 7h13l-1 9.5h-11zM7 7V5.5a3 3 0 0 1 6 0V7"/></svg>';

  // A two-line button: icon, title, and a quieter line under (or beside) it.
  // `hidden` is read out before the title but not shown. `icon` is "" for none.
  function button(cls, href, hidden, title, sub, icon) {
    var a = el("a", "btn " + cls);
    a.href = href;
    if (icon) a.insertAdjacentHTML("beforeend", icon);
    var t = el("span", "dl-label");
    if (hidden) t.appendChild(el("span", "visually-hidden", hidden));
    t.appendChild(document.createTextNode(title));
    a.appendChild(t);
    if (sub) { a.appendChild(document.createTextNode(" ")); a.appendChild(el("span", "sub", sub)); }
    return a;
  }

  function setStatus(state, text, retry) {
    status.setAttribute("data-state", state);
    status.textContent = text;
    if (retry) {
      var b = el("button", "btn btn-secondary btn-small", "Try again");
      b.type = "button";
      b.addEventListener("click", function () { load(true); });
      status.appendChild(b);
    }
  }

  // What each system offers right now. `files` have a real or fallback link; when a system
  // has nothing to offer, `empty` is the one link shown in its place.
  //   before the release is known: one entry per format, linking to the latest release page
  //   release found: one entry per matching file, with its architecture and size
  //   no release yet: "Coming soon"
  var view = {};
  function showStatic() {
    Object.keys(formats).forEach(function (key) {
      view[key] = { files: formats[key].map(function (f) {
        return { url: f.url || releasesUrl + "/latest", label: f.label, note: f.note, arch: "", size: "", first: f === formats[key][0], store: !!f.url };
      }) };
    });
    paint();
  }

  // The quiet line of a file: its architecture and size once the release is known, its note before.
  // On the big button the Mac build's note ("Universal: Apple silicon and Intel") is spelled out.
  function fileSub(file, full) {
    return join([file.arch && !(full && file.arch === "Universal") ? file.arch : file.note, file.size]);
  }

  function paintRow(key) {
    var row = document.querySelector('.dl-row[data-os="' + key + '"]');
    var list = row && row.querySelector(".dl-files");
    if (!list) return;
    row.classList.toggle("is-yours", key === os);
    list.textContent = "";
    var v = view[key];
    (v.files.length ? v.files : [v.empty]).forEach(function (file) {
      var li = el("li");
      li.appendChild(!v.files.length
        ? button("btn-secondary dl-file", file.url, names[key] + ": ", file.title, file.sub, "")
        : file.store
          ? button("btn-secondary dl-file", file.url, "Get Filewinch for " + names[key] + " from the ", file.label, fileSub(file), bag)
          : button("btn-secondary dl-file", file.url, "Download for " + names[key] + ": ", file.label, fileSub(file), arrow));
      list.appendChild(li);
    });
  }

  // The big button for the visitor's own system, with its other files beside and under it.
  function paintHero() {
    var cta = document.getElementById("dl-cta");
    var other = document.getElementById("dl-other");
    var any = document.getElementById("dl-any");
    var req = document.getElementById("dl-hero-req");
    var v = view[os];
    if (!cta || !v) return;
    cta.textContent = "";
    other.textContent = "";
    if (!v.files.length) {
      cta.appendChild(button("btn-secondary dl-main", v.empty.url, names[os] + ": ", v.empty.title, v.empty.sub, ""));
    } else {
      // The Store, when a system has it, is the big button: it installs and updates for you.
      var main = v.files.filter(function (f) { return f.store; })[0]
        || v.files.filter(function (f) { return f.first && f.arch === wantArch; })[0] || v.files[0];
      cta.appendChild(main.store
        ? button("btn-primary dl-main", main.url, "", "Get it from the " + main.label, main.note, bag)
        : button("btn-primary dl-main", main.url, "", "Download for " + names[os], join([main.label, fileSub(main, true)]), arrow));
      var mainArch = main.store ? wantArch : main.arch;
      v.files.forEach(function (f) {
        if (f === main) return;
        if (f.arch === mainArch || !f.arch) {
          cta.appendChild(button("btn-secondary dl-main", f.url, "", "Download " + f.label, fileSub(f), arrow));
        } else {
          if (!other.firstChild) other.appendChild(document.createTextNode("Also for " + f.arch + ": "));
          else other.appendChild(document.createTextNode(" · "));
          var a = el("a", "", f.label);
          a.href = f.url;
          a.setAttribute("aria-label", "Download " + f.label + " for " + names[os] + ", " + join([f.arch, f.size]));
          other.appendChild(a);
          if (f.size) other.appendChild(document.createTextNode(" (" + f.size + ")"));
        }
      });
    }
    cta.hidden = false;
    other.hidden = !other.firstChild;
    if (any) any.hidden = true;
    var rowReq = document.querySelector('.dl-row[data-os="' + os + '"] .dl-req');
    if (req && rowReq) { req.innerHTML = rowReq.innerHTML; req.hidden = false; }
  }

  function paint() {
    Object.keys(formats).forEach(paintRow);
    if (os) paintHero();
  }

  function render(rel) {
    var assets = (rel.assets || []).map(function (a) {
      return { name: a.name, lname: a.name.toLowerCase(), url: a.browser_download_url, size: a.size };
    });
    var page = rel.html_url || releasesUrl + "/latest";
    var version = (rel.tag_name || rel.name || "").replace(/^v/i, "");
    var used = {};

    Object.keys(formats).forEach(function (key) {
      var files = [];
      formats[key].forEach(function (f, fi) {
        if (f.url) { files.push({ url: f.url, label: f.label, note: f.note, arch: "", size: "", first: fi === 0, store: true }); return; }
        var matches = assets.filter(function (a) {
          return !used[a.name] && f.test.test(a.lname) && !/\.(sha256|sig|asc|minisig)$/.test(a.lname);
        });
        matches.sort(function (a, b) { return arch(a.lname) === "x64" ? -1 : arch(b.lname) === "x64" ? 1 : 0; });
        matches.forEach(function (a) {
          used[a.name] = true;
          files.push({ url: a.url, label: f.label, note: f.note, arch: arch(a.lname) || (key === "macos" ? "Universal" : ""), size: size(a.size), first: fi === 0 });
        });
      });
      view[key] = {
        files: files,
        empty: { url: page, title: "See the release page", sub: "No " + short[key] + " build in " + (version ? "version " + version : "the latest release") + " yet" }
      };
    });
    paint();

    var sums = assets.filter(function (a) { return /sha256|checksum/.test(a.lname); })[0];
    var sumLink = document.getElementById("dl-checksums");
    if (sumLink) {
      sumLink.href = sums ? sums.url : page;
      sumLink.textContent = sums ? sums.name : "Checksums on the release page";
    }
    var notes = document.getElementById("dl-notes");
    if (notes) notes.href = page;

    var when = rel.published_at ? date(rel.published_at) : "";
    setStatus("ok", (version ? "Version " + version : "Latest release") + (when ? ", released " + when : "") + ".");
  }

  function comingSoon() {
    Object.keys(formats).forEach(function (key) {
      var fixed = formats[key].filter(function (f) { return f.url; }).map(function (f) {
        return { url: f.url, label: f.label, note: f.note, arch: "", size: "", first: true, store: true };
      });
      view[key] = { files: fixed, empty: { url: releasesUrl, title: "Coming soon", sub: "Watch the releases page on GitHub" } };
    });
    paint();
    setStatus("none", "The first release is on its way. Builds will appear here the moment it's published.");
  }

  function readCache() {
    try {
      var c = JSON.parse(sessionStorage.getItem(cacheKey) || "null");
      if (c && Date.now() - c.at < cacheMs) return c;
    } catch (e) { /* storage blocked: fetch instead */ }
    return null;
  }
  function writeCache(kind, rel) {
    try { sessionStorage.setItem(cacheKey, JSON.stringify({ at: Date.now(), kind: kind, rel: rel })); } catch (e) { /* ignore */ }
  }

  function load(force) {
    var c = !force && readCache();
    if (c) { c.kind === "none" ? comingSoon() : render(c.rel); return; }
    setStatus("loading", "Checking GitHub for the latest release…");
    var ctl = "AbortController" in window ? new AbortController() : null;
    var timer = setTimeout(function () { if (ctl) ctl.abort(); }, 8000);
    fetch(api, { headers: { Accept: "application/vnd.github+json" }, signal: ctl ? ctl.signal : undefined })
      .then(function (r) {
        clearTimeout(timer);
        if (r.status === 404) { writeCache("none", null); comingSoon(); return null; }
        if (!r.ok) throw new Error(r.status === 403 || r.status === 429 ? "rate" : "http " + r.status);
        return r.json();
      })
      .then(function (rel) {
        if (!rel) return;
        if (!rel.assets || !rel.assets.length) { comingSoon(); return; }
        writeCache("ok", rel);
        render(rel);
      })
      .catch(function (err) {
        clearTimeout(timer);
        var why = err && err.message === "rate"
          ? "GitHub is limiting requests from your network right now."
          : "Couldn't reach GitHub just now.";
        setStatus("error", why + " The buttons on this page open the releases page, where every build is listed.", true);
      });
  }

  if (!status) return;
  showStatic();
  if (window.fetch) load(false);

  // Chromium hides the processor in its user-agent string; ask it directly, for Linux only.
  var uad = navigator.userAgentData;
  if (os === "linux" && uad && uad.getHighEntropyValues) {
    uad.getHighEntropyValues(["architecture", "bitness"]).then(function (v) {
      var a = v.architecture === "arm" && v.bitness === "64" ? "ARM64" : v.architecture === "x86" && v.bitness === "64" ? "x64" : "";
      if (a && a !== wantArch) { wantArch = a; paintHero(); }
    }).catch(function () { /* keep the first guess */ });
  }
})();
