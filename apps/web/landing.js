(() => {
  "use strict";

  const AUTH_KEY = "maham.github";
  const AUTH_HOST = "https://api.github.com";
  const LOAD_TIMEOUT_MS = 60000;

  const doc = document;
  doc.documentElement.classList.add("js");

  const state = {
    token: "",
    login: "",
    avatar: "",
    repos: [],
    remember: false,
    loadingRepos: false,
    loadTimer: null,
    toastTimer: null,
    syncTimer: null,
  };

  let els = {};

  /* ---------------------------------------------------------------------
     Global hooks used by the WebAssembly shell.
     These are defined immediately so the module can call them as soon as
     Trunk starts it.
     --------------------------------------------------------------------- */

  window.mahamShowLoading = (detail) => {
    showLoading(detail || "Fetching tasks from GitHub…");
  };

  window.mahamLoadingDetail = (detail) => {
    const el = doc.getElementById("loading-detail");
    if (el && detail) el.textContent = detail;
  };

  window.mahamAppReady = () => {
    clearTimeout(state.loadTimer);
    doc.body.classList.remove("app-loading");
    doc.body.classList.add("app-running");
    const overlay = doc.getElementById("app-loading");
    if (overlay) overlay.hidden = true;

    const canvas = doc.getElementById("maham_canvas");
    if (canvas) {
      canvas.removeAttribute("aria-hidden");
      canvas.setAttribute("tabindex", "0");
      canvas.focus({ preventScroll: true });
    }
  };

  window.mahamAuthError = (message) => {
    showAppError(message || "Maham could not open that repository.");
  };

  window.mahamSyncStatus = (status, message) => {
    showSyncStatus(status, message);
  };

  /* ---------------------------------------------------------------------
     Boot
     --------------------------------------------------------------------- */

  if (doc.readyState === "loading") {
    doc.addEventListener("DOMContentLoaded", init, { once: true });
  } else {
    init();
  }

  function init() {
    cacheElements();
    setupHeader();
    setupReveal();
    setupPlatform();
    setupAuthModal();
    setupLoading();
    handleHash();
  }

  function ensureElements() {
    if (!els.loading) cacheElements();
  }

  function cacheElements() {
    els = {
      modal: doc.getElementById("auth-modal"),
      tokenStep: doc.getElementById("auth-token-step"),
      repoStep: doc.getElementById("auth-repo-step"),
      token: doc.getElementById("github-token"),
      remember: doc.getElementById("remember-token"),
      connect: doc.getElementById("auth-connect"),
      authError: doc.getElementById("auth-error"),
      repoError: doc.getElementById("repo-error"),
      repoSearch: doc.getElementById("repo-search"),
      repoList: doc.getElementById("repo-list"),
      avatar: doc.getElementById("auth-avatar"),
      login: doc.getElementById("auth-login"),
      switch: doc.getElementById("auth-switch"),
      loading: doc.getElementById("app-loading"),
      loadingTitle: doc.getElementById("loading-title"),
      loadingDetail: doc.getElementById("loading-detail"),
      loadingCancel: doc.getElementById("loading-cancel"),
      syncChip: doc.getElementById("sync-chip"),
      syncChipText: doc.getElementById("sync-chip-text"),
      toast: doc.getElementById("toast"),
      heroDownload: doc.getElementById("hero-download"),
      heroDownloadLabel: doc.getElementById("hero-download-label"),
      heroDownloadIcon: doc.getElementById("hero-download-icon"),
    };
  }

  function handleHash() {
    if (window.location.hash !== "#app") return;
    if (doc.body.classList.contains("app-running")) return;

    const auth = readAuth();
    if (!auth) {
      history.replaceState(null, "", window.location.pathname + window.location.search);
      showToast("Sign in with GitHub to open the web app.");
      openAuth();
      return;
    }

    showLoading("Fetching tasks from GitHub…");
  }

  /* ---------------------------------------------------------------------
     Header and page chrome
     --------------------------------------------------------------------- */

  function setupHeader() {
    const header = doc.querySelector(".site-header");
    if (!header) return;

    const update = () => {
      header.classList.toggle("is-scrolled", window.scrollY > 8);
    };

    update();
    window.addEventListener("scroll", update, { passive: true });
  }

  function setupReveal() {
    const items = Array.from(doc.querySelectorAll(".reveal"));
    if (!items.length) return;

    if (!("IntersectionObserver" in window)) {
      items.forEach((item) => item.classList.add("is-visible"));
      return;
    }

    const observer = new IntersectionObserver(
      (entries) => {
        entries.forEach((entry) => {
          if (!entry.isIntersecting) return;
          entry.target.classList.add("is-visible");
          observer.unobserve(entry.target);
        });
      },
      { rootMargin: "0px 0px -8% 0px", threshold: 0.08 },
    );

    items.forEach((item) => observer.observe(item));
  }

  function setupPlatform() {
    const os = detectOs();
    if (!os) return;

    const labels = { windows: "Windows", macos: "macOS", linux: "Linux" };
    const icons = { windows: "#i-windows", macos: "#i-apple", linux: "#i-linux" };

    if (els.heroDownloadLabel) {
      els.heroDownloadLabel.textContent = `Download for ${labels[os]}`;
    }

    if (els.heroDownloadIcon) {
      const use = els.heroDownloadIcon.querySelector("use");
      if (use) use.setAttribute("href", icons[os]);
    }

    const card = doc.querySelector(`.platform[data-os="${os}"]`);
    if (card) card.classList.add("is-current");
  }

  function detectOs() {
    if (/android|iphone|ipad|ipod/i.test(navigator.userAgent || "")) return null;

    const platform =
      (navigator.userAgentData && navigator.userAgentData.platform) ||
      navigator.platform ||
      navigator.userAgent ||
      "";

    if (/win/i.test(platform)) return "windows";
    if (/mac/i.test(platform)) return "macos";
    if (/linux|x11/i.test(platform)) return "linux";
    return null;
  }

  /* ---------------------------------------------------------------------
     Authentication
     --------------------------------------------------------------------- */

  function setupAuthModal() {
    const modal = els.modal;
    if (!modal) return;

    doc.querySelectorAll("[data-auth-open]").forEach((button) => {
      button.addEventListener("click", () => openAuth());
    });

    doc.querySelectorAll("[data-auth-close]").forEach((button) => {
      button.addEventListener("click", closeAuth);
    });

    modal.addEventListener("click", (event) => {
      if (event.target === modal) closeAuth();
    });

    doc.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !modal.hidden) closeAuth();
    });

    if (els.connect) {
      els.connect.addEventListener("click", connectWithToken);
    }

    if (els.token) {
      els.token.addEventListener("keydown", (event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          connectWithToken();
        }
      });
    }

    const toggle = doc.querySelector("[data-toggle-token]");
    if (toggle && els.token) {
      toggle.addEventListener("click", () => {
        const showing = els.token.type === "text";
        els.token.type = showing ? "password" : "text";
        toggle.setAttribute("aria-label", showing ? "Show token" : "Hide token");
        const use = toggle.querySelector("use");
        if (use) use.setAttribute("href", showing ? "#i-eye" : "#i-eye-off");
        els.token.focus({ preventScroll: true });
      });
    }

    if (els.repoSearch) {
      els.repoSearch.addEventListener("input", () => {
        renderRepos(els.repoSearch.value.trim());
      });
    }

    if (els.switch) {
      els.switch.addEventListener("click", () => {
        state.token = "";
        state.login = "";
        state.avatar = "";
        state.repos = [];
        state.remember = false;
        clearAuth();
        showTokenStep();
        if (els.token) {
          els.token.value = "";
          els.token.focus({ preventScroll: true });
        }
      });
    }

    const stored = readAuth();
    if (stored) {
      state.token = stored.token;
      state.login = stored.login || "";
      state.avatar = stored.avatar || "";
    }
  }

  function openAuth() {
    if (!els.modal) return;

    els.modal.hidden = false;
    doc.body.classList.add("modal-open");

    if (state.token) {
      showRepoStep();
      if (!state.repos.length) loadRepos();
      return;
    }

    const stored = readAuth();
    if (stored) {
      state.token = stored.token;
      state.login = stored.login || "";
      state.avatar = stored.avatar || "";
      showRepoStep();
      loadRepos();
      return;
    }

    showTokenStep();
    if (els.token) {
      setTimeout(() => els.token.focus({ preventScroll: true }), 80);
    }
  }

  function closeAuth() {
    if (!els.modal) return;
    els.modal.hidden = true;
    doc.body.classList.remove("modal-open");
  }

  function showTokenStep() {
    if (els.tokenStep) els.tokenStep.hidden = false;
    if (els.repoStep) els.repoStep.hidden = true;
    if (els.remember) els.remember.checked = state.remember;
    setError(els.authError, "");
    setError(els.repoError, "");
  }

  function showRepoStep() {
    if (els.tokenStep) els.tokenStep.hidden = true;
    if (els.repoStep) els.repoStep.hidden = false;
    setError(els.authError, "");
    setError(els.repoError, "");

    if (els.login) els.login.textContent = state.login ? `@${state.login}` : "GitHub";
    if (els.avatar) {
      if (state.avatar) {
        els.avatar.src = state.avatar;
        els.avatar.alt = state.login ? `@${state.login}` : "";
        els.avatar.style.display = "";
      } else {
        els.avatar.removeAttribute("src");
        els.avatar.style.display = "none";
      }
    }

    if (els.repoSearch) {
      els.repoSearch.value = "";
      setTimeout(() => els.repoSearch.focus({ preventScroll: true }), 80);
    }
  }

  async function connectWithToken() {
    if (!els.token || !els.connect) return;

    const token = els.token.value.trim();
    if (!token) {
      setError(els.authError, "Paste a GitHub token to continue.");
      els.token.focus({ preventScroll: true });
      return;
    }

    state.remember = Boolean(els.remember && els.remember.checked);
    setError(els.authError, "");
    setError(els.repoError, "");
    setBusy(els.connect, true, "Checking token…");

    try {
      const response = await githubFetch("/user", token);
      if (!response.ok) {
        throw new Error(await describeError(response));
      }

      const user = await response.json();
      state.token = token;
      state.login = user.login || "";
      state.avatar = user.avatar_url || "";
      state.repos = [];
      showRepoStep();
      await loadRepos();
    } catch (error) {
      showTokenStep();
      setError(els.authError, friendlyError(error));
    } finally {
      setBusy(els.connect, false, "Connect GitHub");
    }
  }

  async function loadRepos() {
    if (!state.token || state.loadingRepos) return;

    state.loadingRepos = true;
    setError(els.repoError, "");
    renderRepoLoading();

    try {
      const response = await githubFetch(
        "/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member",
        state.token,
      );

      if (!response.ok) {
        throw new Error(await describeError(response));
      }

      const repos = await response.json();
      if (!Array.isArray(repos)) {
        throw new Error("GitHub returned an unexpected repository list.");
      }

      state.repos = repos
        .filter(
          (repo) =>
            !repo.archived &&
            (!repo.permissions || repo.permissions.push !== false),
        )
        .sort((a, b) => String(b.updated_at || "").localeCompare(String(a.updated_at || "")));

      renderRepos("");
    } catch (error) {
      state.repos = [];
      setError(els.repoError, friendlyError(error));
      if (/token|401|403/i.test(String(error))) {
        // The token may have expired; keep the message visible so the user can
        // choose "Use a different token".
      }
      renderRepoEmpty("Could not load repositories.");
    } finally {
      state.loadingRepos = false;
    }
  }

  function renderRepoLoading() {
    if (!els.repoList) return;
    els.repoList.innerHTML =
      '<div class="loading-repos" aria-label="Loading repositories"><span></span><span></span><span></span></div>';
  }

  function renderRepoEmpty(message) {
    if (!els.repoList) return;
    els.repoList.innerHTML = `<div class="repo-empty">${escapeHtml(message)}<br /><a href="https://github.com/new" target="_blank" rel="noreferrer">Create a repository on GitHub</a></div>`;
  }

  function renderRepos(filter) {
    if (!els.repoList) return;

    const query = String(filter || "").toLowerCase();
    const repos = state.repos.filter((repo) => {
      if (!query) return true;
      return String(repo.full_name || "").toLowerCase().includes(query);
    });

    if (!repos.length) {
      if (!state.repos.length) {
        renderRepoEmpty("No repositories with write access were found.");
      } else {
        renderRepoEmpty("No repositories match that search.");
      }
      return;
    }

    els.repoList.innerHTML = "";

    repos.forEach((repo) => {
      const button = doc.createElement("button");
      button.type = "button";
      button.className = "repo-row";
      button.setAttribute("role", "option");

      const updated = repo.updated_at
        ? new Date(repo.updated_at).toLocaleDateString(undefined, {
            month: "short",
            day: "numeric",
          })
        : "";

      button.innerHTML = `
        <svg class="icon" aria-hidden="true"><use href="#i-repo"></use></svg>
        <span class="repo-row-main">
          <span class="repo-row-name">${escapeHtml(repo.full_name || `${repo.owner.login}/${repo.name}`)}</span>
          <span class="repo-row-meta">${
            updated ? `Updated ${escapeHtml(updated)}` : "Repository"
          }${repo.default_branch ? ` · ${escapeHtml(repo.default_branch)}` : ""}</span>
        </span>
        <span class="repo-row-badge">${repo.private ? "Private" : "Public"}</span>
        <svg class="icon" aria-hidden="true"><use href="#i-arrow-right"></use></svg>
      `;

      button.addEventListener("click", () => chooseRepo(repo));
      els.repoList.appendChild(button);
    });
  }

  function chooseRepo(repo) {
    const auth = {
      token: state.token,
      login: state.login,
      avatar: state.avatar,
      owner: repo.owner.login,
      repo: repo.name,
      branch: repo.default_branch || "main",
    };

    writeAuth(auth, state.remember);
    closeAuth();
    showLoading("Fetching tasks from GitHub…");

    if (window.location.hash === "#app") {
      window.location.reload();
    } else {
      window.location.hash = "#app";
      window.location.reload();
    }
  }

  function readAuth() {
    const parse = (raw) => {
      if (!raw) return null;
      try {
        const auth = JSON.parse(raw);
        if (auth && auth.token && auth.owner && auth.repo) return auth;
      } catch {
        // Ignore broken storage.
      }
      return null;
    };

    let sessionRaw = null;
    let localRaw = null;
    try {
      sessionRaw = sessionStorage.getItem(AUTH_KEY);
    } catch {
      // Storage can be blocked in private or sandboxed contexts.
    }
    try {
      localRaw = localStorage.getItem(AUTH_KEY);
    } catch {
      // Storage can be blocked in private or sandboxed contexts.
    }

    const session = parse(sessionRaw);
    if (session) return session;

    const local = parse(localRaw);
    if (local) {
      state.remember = true;
      return local;
    }

    return null;
  }

  function writeAuth(auth, remember) {
    const raw = JSON.stringify(auth);
    try {
      sessionStorage.setItem(AUTH_KEY, raw);
      if (remember) localStorage.setItem(AUTH_KEY, raw);
      else localStorage.removeItem(AUTH_KEY);
    } catch {
      showToast("This browser blocked local storage. The session will last until you close the tab.");
    }
  }

  function clearAuth() {
    try {
      sessionStorage.removeItem(AUTH_KEY);
    } catch {
      // Storage can be unavailable in private modes.
    }
    try {
      localStorage.removeItem(AUTH_KEY);
    } catch {
      // Storage can be unavailable in private modes.
    }
  }

  async function githubFetch(path, token, options = {}) {
    return fetch(`${AUTH_HOST}${path}`, {
      ...options,
      headers: {
        Accept: "application/vnd.github+json",
        Authorization: `Bearer ${token}`,
        "X-GitHub-Api-Version": "2022-11-28",
        ...(options.headers || {}),
      },
    });
  }

  async function describeError(response) {
    let detail = "";
    try {
      const body = await response.json();
      if (body && body.message) detail = body.message;
    } catch {
      // The response was not JSON.
    }

    if (response.status === 401) {
      return "GitHub rejected that token. Check that it is valid and has access to the repository.";
    }

    if (response.status === 403) {
      return `GitHub denied the request. The token may be missing Contents: Read and write, or the API rate limit was reached.${detail ? ` ${detail}` : ""}`;
    }

    if (response.status === 404) {
      return "GitHub could not find that repository. Check that the token can access it.";
    }

    return `GitHub request failed (${response.status}).${detail ? ` ${detail}` : ""}`;
  }

  function friendlyError(error) {
    const message = error && error.message ? error.message : String(error || "Something went wrong.");
    if (/Failed to fetch|NetworkError|Load failed/i.test(message)) {
      return "Could not reach GitHub. Check your connection and try again.";
    }
    return message;
  }

  function setError(element, message) {
    if (!element) return;
    element.textContent = message || "";
    element.hidden = !message;
  }

  function setBusy(button, busy, label) {
    if (!button) return;
    button.disabled = busy;
    button.classList.toggle("is-busy", busy);
    const span = button.querySelector("span");
    if (span) span.textContent = label;
  }

  /* ---------------------------------------------------------------------
     Loading, sync status, and toasts
     --------------------------------------------------------------------- */

  function setupLoading() {
    if (els.loadingCancel) {
      els.loadingCancel.addEventListener("click", () => {
        clearAuth();
        history.replaceState(null, "", window.location.pathname + window.location.search);
        window.location.reload();
      });
    }
  }

  function showLoading(detail) {
    clearTimeout(state.loadTimer);
    ensureElements();
    if (!els.loading || doc.body.classList.contains("app-running")) return;

    doc.body.classList.remove("app-running");
    doc.body.classList.add("app-loading");
    els.loading.hidden = false;
    els.loading.classList.remove("is-error");
    if (els.loadingTitle) els.loadingTitle.textContent = "Opening your workspace";
    if (els.loadingDetail) els.loadingDetail.textContent = detail || "Fetching tasks from GitHub…";
    if (els.loadingCancel) els.loadingCancel.textContent = "Back to sign in";

    state.loadTimer = setTimeout(() => {
      if (!doc.body.classList.contains("app-running")) {
        showAppError(
          "The web app is taking longer than expected to load. Check your connection and try again.",
        );
      }
    }, LOAD_TIMEOUT_MS);
  }

  function showAppError(message) {
    clearTimeout(state.loadTimer);
    ensureElements();
    if (!els.loading) return;

    els.loading.hidden = false;
    els.loading.classList.add("is-error");
    if (els.loadingTitle) els.loadingTitle.textContent = "Could not open workspace";
    if (els.loadingDetail) els.loadingDetail.textContent = message;
    if (els.loadingCancel) els.loadingCancel.textContent = "Back to sign in";
  }

  function showSyncStatus(status, message) {
    ensureElements();
    if (!els.syncChip || !els.syncChipText) return;
    if (!doc.body.classList.contains("app-running") && status !== "error") return;

    clearTimeout(state.syncTimer);
    els.syncChip.hidden = false;
    els.syncChip.dataset.state = status;
    els.syncChipText.textContent =
      message ||
      (status === "syncing"
        ? "Syncing to GitHub…"
        : status === "error"
          ? "GitHub sync failed"
          : "Synced to GitHub");

    if (status === "synced") {
      state.syncTimer = setTimeout(() => {
        els.syncChip.hidden = true;
      }, 4200);
    }
  }

  function showToast(message, duration = 4200) {
    ensureElements();
    if (!els.toast) return;
    clearTimeout(state.toastTimer);
    els.toast.textContent = message;
    els.toast.hidden = false;
    state.toastTimer = setTimeout(() => {
      els.toast.hidden = true;
    }, duration);
  }

  function escapeHtml(value) {
    return String(value)
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }
})();
