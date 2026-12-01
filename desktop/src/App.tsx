import { useCallback, useEffect, useMemo, useState } from "react";
import {
  api,
  type CourseDto,
  type LayoutDto,
  type PlanItemDto,
  type ReorganizeSummaryDto,
  type StatusDto,
  type TreeDirDto,
  type TreeFileDto,
} from "./api";

type Tab = "library" | "ev" | "downloads" | "courses" | "settings";
type ThemeMode = "system" | "light" | "dark";
type LibraryFilter = "all" | "pending" | "present";

const THEME_STORAGE_KEY = "ussync-theme";

function loadTheme(): ThemeMode {
  const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
  if (saved === "light" || saved === "dark" || saved === "system") return saved;
  return "system";
}

function applyTheme(mode: ThemeMode) {
  const root = document.documentElement;
  if (mode === "system") {
    root.removeAttribute("data-theme");
  } else {
    root.setAttribute("data-theme", mode);
  }
  window.localStorage.setItem(THEME_STORAGE_KEY, mode);
}

function messageOf(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return JSON.stringify(error);
}

function formatBytes(bytes: number | null): string {
  if (bytes === null || bytes <= 0) return "—";
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function joinPath(root: string, relative: string): string {
  const sep = root.includes("\\") ? "\\" : "/";
  const cleanRoot = root.replace(/[\\/]+$/, "");
  const cleanRel = relative.replace(/^[\\/]+/, "").replace(/\//g, sep);
  return cleanRel ? `${cleanRoot}${sep}${cleanRel}` : cleanRoot;
}

function FolderSvg() {
  return (
    <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M10 4H4a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-8l-2-2z" />
    </svg>
  );
}

function HomeSvg() {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M12 3 3 10.5V21h6v-6h6v6h6V10.5L12 3z" />
    </svg>
  );
}

function fileCategory(filename: string): "pdf" | "archive" | "doc" | "other" {
  const ext = filename.split(".").pop()?.toLowerCase() ?? "";
  if (ext === "pdf") return "pdf";
  if (["zip", "rar", "7z", "tar", "gz"].includes(ext)) return "archive";
  if (["doc", "docx", "odt", "ppt", "pptx", "xls", "xlsx", "txt", "md"].includes(ext)) return "doc";
  return "other";
}

function fileTypeLabel(filename: string): string {
  const ext = filename.split(".").pop()?.toLowerCase() ?? "";
  if (ext === "pdf") return "Documento PDF";
  if (["zip", "rar", "7z", "tar", "gz"].includes(ext)) return `Archivo ${ext.toUpperCase()}`;
  if (ext) return `Documento ${ext.toUpperCase()}`;
  return "Documento";
}

function FileSvg({ filename }: { filename: string }) {
  const cat = fileCategory(filename);
  return (
    <span className={`entry-icon ${cat}`} aria-hidden="true">
      <svg width="19" height="19" viewBox="0 0 24 24" fill="currentColor">
        <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8l-6-6zm1 7V3.5L18.5 7H15z" />
      </svg>
    </span>
  );
}

function formatAvailableDate(iso: string | null): string | null {
  if (!iso) return null;
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString("es-ES", {
    day: "2-digit",
    month: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export default function App() {
  const [status, setStatus] = useState<StatusDto | null>(null);
  const [tab, setTab] = useState<Tab>("library");
  const [theme, setTheme] = useState<ThemeMode>(() => loadTheme());
  const [busy, setBusy] = useState<string | null>(null);
  const [toast, setToast] = useState<{ text: string; error?: boolean } | null>(null);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  const notify = useCallback((text: string, error = false) => {
    setToast({ text, error });
    window.setTimeout(() => {
      setToast((current) => (current?.text === text ? null : current));
    }, 5000);
  }, []);

  const refreshStatus = useCallback(async () => {
    try {
      setStatus(await api.status());
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    void refreshStatus();
  }, [refreshStatus]);

  const run = useCallback(
    async <T,>(label: string, action: () => Promise<T>): Promise<T | undefined> => {
      setBusy(label);
      try {
        return await action();
      } catch (error) {
        notify(messageOf(error), true);
        return undefined;
      } finally {
        setBusy(null);
      }
    },
    [notify],
  );

  const runBackground = useCallback(
    (action: () => Promise<void>) => {
      void (async () => {
        try {
          await action();
        } catch (error) {
          notify(messageOf(error), true);
        }
      })();
    },
    [notify],
  );

  const handleLogin = async () => {
    const next = await run("Abriendo el navegador para iniciar sesión…", () => api.login());
    if (next) {
      setStatus(next);
      notify(`Sesión iniciada como ${next.account?.displayName ?? "tu cuenta"}.`);
    }
  };

  const handlePickLibrary = async () => {
    const path = await run("Eligiendo carpeta…", () => api.pickLibraryRoot());
    if (path) {
      const next = await run("Configurando biblioteca…", () => api.setLibraryRoot(path));
      if (next) {
        setStatus(next);
        notify("Biblioteca configurada.");
      }
    }
  };

  const handleScan = async () => {
    const result = await run("Escaneando Enseñanza Virtual…", () => api.scan());
    if (result) {
      notify(`Escaneo completado: ${result.documents} documentos en ${result.courses} asignaturas.`);
      await refreshStatus();
    }
  };

  const handleReconcile = async () => {
    const summary = await run("Reconciliando la biblioteca…", () => api.reconcile());
    if (summary) {
      notify(
        `Reconciliación: ${summary.present} presentes, ${summary.relinked} reenlazados, ${summary.missing} sin encontrar.`,
      );
      await refreshStatus();
    }
  };

  const needsSetup = status !== null && (!status.libraryRoot || !status.account);

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="brand-mark">U</span>
          <span>USSync</span>
        </div>

        <nav className="nav-pills" aria-label="Navegación principal">
          <button
            className={`nav-pill ${tab === "library" ? "active" : ""}`}
            onClick={() => setTab("library")}
          >
            Biblioteca
          </button>
          <button
            className={`nav-pill ${tab === "ev" ? "active" : ""}`}
            onClick={() => setTab("ev")}
          >
            Enseñanza Virtual
          </button>
          <button
            className={`nav-pill ${tab === "downloads" ? "active" : ""}`}
            onClick={() => setTab("downloads")}
          >
            Descargas
            {(status?.pending ?? 0) > 0 && <span className="count-badge">{status?.pending}</span>}
          </button>
          <button
            className={`nav-pill ${tab === "courses" ? "active" : ""}`}
            onClick={() => setTab("courses")}
          >
            Asignaturas
          </button>
          <button
            className={`nav-pill ${tab === "settings" ? "active" : ""}`}
            onClick={() => setTab("settings")}
          >
            Ajustes
          </button>
        </nav>

        <div className="spacer" />

        <div className="account-chip" title={status?.account?.displayName ?? "Sin cuenta"}>
          <span className={`status-dot ${status?.sessionOk ? "ok" : "off"}`} />
          <span className="account-name">
            {status?.account ? status.account.displayName : "Sin cuenta"}
          </span>
        </div>

        <button
          className="ghost sm"
          onClick={handleReconcile}
          disabled={!!busy || !status?.libraryRoot || !status?.account}
          title="Detectar archivos movidos o renombrados sin volver a descargar"
        >
          Reconciliar
        </button>
        <button
          className="ghost sm"
          onClick={handleScan}
          disabled={!!busy || !status?.sessionOk}
          title="Buscar novedades en Enseñanza Virtual"
        >
          Escanear
        </button>
        <button className="primary sm" onClick={handleLogin} disabled={!!busy}>
          {status?.sessionOk ? "Renovar sesión" : "Iniciar sesión"}
        </button>
      </header>

      <main className="main">
        {needsSetup && (
          <div className="onboarding-banner">
            <strong>Primeros pasos:</strong>
            {!status?.libraryRoot && (
              <span>1. Elige dónde guardar tu biblioteca.</span>
            )}
            {!status?.account && (
              <span>{!status?.libraryRoot ? "2." : "1."} Inicia sesión con tu cuenta US.</span>
            )}
            <div className="spacer" />
            {!status?.libraryRoot && (
              <button className="sm" onClick={handlePickLibrary} disabled={!!busy}>
                Elegir carpeta
              </button>
            )}
            {!status?.account && (
              <button className="primary sm" onClick={handleLogin} disabled={!!busy}>
                Iniciar sesión
              </button>
            )}
          </div>
        )}

        {tab === "library" && (
          <LibraryView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            runBackground={runBackground}
            refreshStatus={refreshStatus}
            onPickLibrary={handlePickLibrary}
            onGoSettings={() => setTab("settings")}
          />
        )}
        {tab === "ev" && (
          <EvExplorerView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            runBackground={runBackground}
            refreshStatus={refreshStatus}
            onScan={handleScan}
          />
        )}
        {tab === "downloads" && (
          <DownloadsView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            runBackground={runBackground}
            refreshStatus={refreshStatus}
          />
        )}
        {tab === "courses" && (
          <CoursesView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            runBackground={runBackground}
            refreshStatus={refreshStatus}
          />
        )}
        {tab === "settings" && (
          <SettingsView
            status={status}
            theme={theme}
            onChangeTheme={setTheme}
            busy={busy}
            notify={notify}
            run={run}
            runBackground={runBackground}
            refreshStatus={refreshStatus}
          />
        )}
      </main>

      {busy && <div className="toast">{busy}</div>}
      {!busy && toast && (
        <div className={`toast ${toast.error ? "error" : ""}`}>
          <span>{toast.text}</span>
          <button className="ghost sm" onClick={() => setToast(null)}>
            ✕
          </button>
        </div>
      )}
    </div>
  );
}

interface CommonProps {
  busy: string | null;
  notify: (text: string, error?: boolean) => void;
  run: <T>(label: string, action: () => Promise<T>) => Promise<T | undefined>;
  runBackground: (action: () => Promise<void>) => void;
  refreshStatus: () => Promise<void>;
}

function LibraryView({
  status,
  busy,
  notify,
  run,
  refreshStatus,
  onPickLibrary,
  onGoSettings,
}: CommonProps & {
  status: StatusDto | null;
  onPickLibrary: () => Promise<void>;
  onGoSettings: () => void;
}) {
  const [tree, setTree] = useState<TreeDirDto | null>(null);
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [plan, setPlan] = useState<PlanItemDto[]>([]);
  const [filter, setFilter] = useState("");
  const [statusFilter, setStatusFilter] = useState<LibraryFilter>("all");
  const [history, setHistory] = useState<string[]>([""]);
  const [historyIndex, setHistoryIndex] = useState(0);
  const currentDir = history[historyIndex] ?? "";
  const [showStructure, setShowStructure] = useState(false);
  const [dragPath, setDragPath] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<{
    path: string;
    name: string;
    isDir: boolean;
  } | null>(null);
  const [clipboard, setClipboard] = useState<{
    path: string;
    name: string;
    mode: "copy" | "cut";
  } | null>(null);
  const [actionModal, setActionModal] = useState<
    | { kind: "mkdir" }
    | { kind: "rename"; path: string; currentName: string }
    | { kind: "move"; path: string; currentName: string }
    | {
        kind: "flatten";
        options: string[];
        selected: string[];
        removeEmpty: boolean;
        tagMode: "none" | "prefix" | "suffix";
      }
    | {
        kind: "link";
        options: string[];
        selectedSources: string[];
        targetDir: string;
        removeEmpty: boolean;
      }
    | null
  >(null);
  const [contextMenu, setContextMenu] = useState<{
    x: number;
    y: number;
    entry: { path: string; name: string; isDir: boolean } | null;
  } | null>(null);
  const [modalInput, setModalInput] = useState("");

  const navigateTo = useCallback(
    (dir: string) => {
      setHistory((prev) => {
        const current = prev[historyIndex] ?? "";
        if (current === dir) return prev;
        const next = prev.slice(0, historyIndex + 1);
        next.push(dir);
        setHistoryIndex(next.length - 1);
        return next;
      });
    },
    [historyIndex],
  );

  const canGoBack = historyIndex > 0;
  const canGoForward = historyIndex < history.length - 1;
  const goBack = () => {
    if (canGoBack) setHistoryIndex((i) => i - 1);
  };
  const goForward = () => {
    if (canGoForward) setHistoryIndex((i) => i + 1);
  };

  const [template, setTemplate] = useState(status?.layout.template ?? "{asignatura}/{ruta}");
  const [ignoreText, setIgnoreText] = useState(
    (status?.layout.ignoreSegments ?? []).join(", "),
  );
  const [courseFolderDraft, setCourseFolderDraft] = useState("");

  useEffect(() => {
    if (status) {
      setTemplate(status.layout.template);
      setIgnoreText(status.layout.ignoreSegments.join(", "));
    }
  }, [status]);

  const load = useCallback(async () => {
    try {
      const nextTree = await api.tree();
      setTree(nextTree);
      const [nextCourses, nextPlan] = await Promise.all([api.listCourses(), api.plan()]);
      setCourses(nextCourses);
      setPlan(nextPlan);
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    if (!status?.libraryRoot) {
      setTree(null);
      setPlan([]);
      return;
    }
    let inFlight = false;
    const syncView = async (withStatus: boolean) => {
      if (inFlight) return;
      inFlight = true;
      try {
        await load();
        if (withStatus) {
          await refreshStatus();
        }
      } finally {
        inFlight = false;
      }
    };
    void syncView(false);
    const onFocus = () => void syncView(false);
    window.addEventListener("focus", onFocus);
    const timer = window.setInterval(() => {
      void syncView(true);
    }, 5000);
    return () => {
      window.removeEventListener("focus", onFocus);
      window.clearInterval(timer);
    };
  }, [load, refreshStatus, status?.libraryRoot, status?.documents]);

  const activeCourse = useMemo(() => {
    if (!currentDir) return null;
    const topSegment = currentDir.split("/")[0]?.toLowerCase() ?? "";
    const fromPlan = plan.find(
      (item) =>
        item.relativePath.toLowerCase() === currentDir.toLowerCase() ||
        item.relativePath.toLowerCase().startsWith(`${currentDir.toLowerCase()}/`),
    );
    if (fromPlan) {
      return courses.find((course) => course.id === fromPlan.courseId) ?? null;
    }
    return (
      courses.find((course) => (course.folder ?? course.name).toLowerCase() === topSegment) ??
      null
    );
  }, [currentDir, courses, plan]);

  useEffect(() => {
    setCourseFolderDraft(activeCourse?.folder ?? activeCourse?.name ?? "");
  }, [activeCourse]);

  const breadcrumbs = useMemo(
    () => (currentDir ? currentDir.split("/").filter(Boolean) : []),
    [currentDir],
  );

  const isSearching = filter.trim().length > 0 || statusFilter !== "all";

  type ExplorerFile =
    | { kind: "plan"; item: PlanItemDto }
    | { kind: "disk"; file: TreeFileDto };

  const { subfolders, files } = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    const prefix = currentDir ? `${currentDir}/` : "";
    const folderMap = new Map<string, { name: string; path: string; count: number }>();

    const matchesStatus = (item: PlanItemDto) => {
      if (item.action === "IGNORED") return false;
      if (
        statusFilter === "pending" &&
        item.action !== "NEW" &&
        item.action !== "UPDATE" &&
        item.action !== "MISSING"
      ) {
        return false;
      }
      if (statusFilter === "present" && item.action !== "PRESENT") {
        return false;
      }
      return true;
    };

    const findTreeNode = (node: TreeDirDto | null, target: string): TreeDirDto | null => {
      if (!node) return null;
      if (node.path.toLowerCase() === target.toLowerCase()) return node;
      for (const child of node.directories) {
        const hit = findTreeNode(child, target);
        if (hit) return hit;
      }
      return null;
    };

    const collectDiskFiles = (node: TreeDirDto | null, out: TreeFileDto[] = []): TreeFileDto[] => {
      if (!node) return out;
      out.push(...node.fileItems);
      for (const child of node.directories) {
        collectDiskFiles(child, out);
      }
      return out;
    };

    const currentNode = findTreeNode(tree, currentDir);

    if (!isSearching && currentNode) {
      for (const child of currentNode.directories) {
        folderMap.set(child.path, {
          name: child.name,
          path: child.path,
          count: child.files,
        });
      }
    }

    const directFiles: ExplorerFile[] = [];
    const seenRelPaths = new Set<string>();

    for (const item of plan) {
      if (!matchesStatus(item)) continue;
      if (
        needle &&
        !`${item.courseName} ${item.relativePath} ${item.filename}`.toLowerCase().includes(needle)
      ) {
        continue;
      }
      const normRel = item.relativePath.replace(/^\/+|\/+$/g, "");
      if (currentDir && normRel !== currentDir && !normRel.startsWith(prefix)) {
        continue;
      }
      if (isSearching) {
        seenRelPaths.add(normRel.toLowerCase());
        directFiles.push({ kind: "plan", item });
        continue;
      }
      const rest = currentDir ? normRel.slice(prefix.length) : normRel;
      const slashIdx = rest.indexOf("/");
      if (slashIdx === -1) {
        if (item.present) {
          seenRelPaths.add(normRel.toLowerCase());
          directFiles.push({ kind: "plan", item });
        }
      }
    }

    if (statusFilter !== "pending") {
      const diskCandidates = isSearching
        ? collectDiskFiles(currentNode ?? tree)
        : (currentNode?.fileItems ?? []);
      for (const diskFile of diskCandidates) {
        const normRel = diskFile.relativePath.replace(/^\/+|\/+$/g, "");
        if (seenRelPaths.has(normRel.toLowerCase())) continue;
        if (needle && !`${diskFile.relativePath} ${diskFile.name}`.toLowerCase().includes(needle)) {
          continue;
        }
        seenRelPaths.add(normRel.toLowerCase());
        directFiles.push({ kind: "disk", file: diskFile });
      }
    }

    const sortedFolders = Array.from(folderMap.values()).sort((a, b) =>
      a.name.localeCompare(b.name, "es"),
    );
    directFiles.sort((a, b) => {
      const nameA = a.kind === "plan" ? a.item.filename : a.file.name;
      const nameB = b.kind === "plan" ? b.item.filename : b.file.name;
      return nameA.localeCompare(nameB, "es");
    });
    return { subfolders: sortedFolders, files: directFiles };
  }, [plan, tree, currentDir, filter, statusFilter, isSearching]);

  const downloadOne = async (key: string) => {
    const result = await run("Descargando documento…", () => api.downloadOne(key));
    if (result !== undefined) {
      notify("Documento descargado.");
      await load();
      await refreshStatus();
    }
  };

  const openFile = async (relativePath: string, reveal: boolean) => {
    if (!status?.libraryRoot) return;
    const full = joinPath(status.libraryRoot, relativePath);
    try {
      if (reveal) {
        await api.revealPath(full);
      } else {
        await api.openPath(full);
      }
    } catch (error) {
      notify(messageOf(error), true);
    }
  };

  const saveAndReorganize = async (applyNow: boolean) => {
    const parsedIgnore = ignoreText
      .split(",")
      .map((segment) => segment.trim())
      .filter((segment) => segment.length > 0);
    const layout: LayoutDto = {
      template,
      ignoreSegments: parsedIgnore,
      maxDepth: status?.layout.maxDepth ?? null,
      flattenPrefixes: status?.layout.flattenPrefixes ?? [],
      folderLinks: status?.layout.folderLinks ?? [],
    };
    const saved = await run("Guardando estructura…", () => api.setLayout(layout));
    if (saved === undefined) return;
    if (applyNow) {
      const summary = await run("Reorganizando biblioteca…", () => api.reorganize(true));
      if (summary) {
        notify(`Estructura guardada. Movidos ${summary.moved} archivos (${summary.skipped} omitidos).`);
      }
    } else {
      notify("Estructura guardada para las próximas descargas.");
    }
    await load();
    await refreshStatus();
  };

  const saveActiveCourseFolder = async () => {
    if (!activeCourse) return;
    const trimmed = courseFolderDraft.trim();
    const res = await run("Actualizando carpeta de asignatura…", () =>
      api.setCourseFolder(activeCourse.id, trimmed.length > 0 ? trimmed : null),
    );
    if (res !== undefined) {
      notify(`Destino actualizado para ${activeCourse.name}.`);
      await load();
      await refreshStatus();
    }
  };

  const handleMove = useCallback(
    async (fromPath: string, toDir: string) => {
      const res = await run("Moviendo elemento…", () => api.moveLibraryEntry(fromPath, toDir));
      if (res !== undefined) {
        notify("Elemento movido y enlaces actualizados.");
        await load();
        await refreshStatus();
      }
    },
    [run, notify, load, refreshStatus],
  );

  const handleCopy = useCallback(
    async (fromPath: string, toDir: string) => {
      const res = await run("Copiando elemento…", () => api.copyLibraryEntry(fromPath, toDir));
      if (res !== undefined) {
        notify("Elemento copiado.");
        await load();
        await refreshStatus();
      }
    },
    [run, notify, load, refreshStatus],
  );

  const handleDelete = useCallback(
    async (path: string, name: string) => {
      const res = await run("Moviendo a la Papelera…", () => api.deleteLibraryEntry(path));
      if (res !== undefined) {
        notify(`Movido a la Papelera: «${name}».`);
        setSelectedEntry((prev) => (prev?.path === path ? null : prev));
        await load();
        await refreshStatus();
      }
    },
    [run, notify, load, refreshStatus],
  );

  useEffect(() => {
    const closeMenu = () => setContextMenu(null);
    window.addEventListener("click", closeMenu);
    return () => window.removeEventListener("click", closeMenu);
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" || target.tagName === "TEXTAREA" || target.isContentEditable)
      ) {
        return;
      }
      const mod = event.ctrlKey || event.metaKey;
      if (mod && event.key.toLowerCase() === "c" && selectedEntry) {
        event.preventDefault();
        setClipboard({ path: selectedEntry.path, name: selectedEntry.name, mode: "copy" });
        notify(`Copiado «${selectedEntry.name}» (Ctrl+V para pegar).`);
      } else if (mod && event.key.toLowerCase() === "x" && selectedEntry) {
        event.preventDefault();
        setClipboard({ path: selectedEntry.path, name: selectedEntry.name, mode: "cut" });
        notify(`Cortado «${selectedEntry.name}» (Ctrl+V para mover).`);
      } else if (mod && event.key.toLowerCase() === "v" && clipboard) {
        event.preventDefault();
        if (clipboard.mode === "cut") {
          const src = clipboard.path;
          setClipboard(null);
          void handleMove(src, currentDir);
        } else {
          void handleCopy(clipboard.path, currentDir);
        }
      } else if (event.key === "F2" && selectedEntry) {
        event.preventDefault();
        setModalInput(selectedEntry.name);
        setActionModal({
          kind: "rename",
          path: selectedEntry.path,
          currentName: selectedEntry.name,
        });
      } else if (event.key === "Delete" && selectedEntry) {
        event.preventDefault();
        void handleDelete(selectedEntry.path, selectedEntry.name);
      } else if (event.key === "Escape") {
        setClipboard(null);
        setSelectedEntry(null);
        setActionModal(null);
        setContextMenu(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectedEntry, clipboard, currentDir, handleMove, handleCopy, handleDelete, notify]);

  const openFlattenSelector = () => {
    if (!currentDir || subfolders.length === 0) return;
    const options = subfolders.map((folder) => folder.name);
    setActionModal({
      kind: "flatten",
      options,
      selected: options.filter(
        (name) => !name.toLowerCase().includes("exámen") && !name.toLowerCase().includes("examen"),
      ),
      removeEmpty: true,
      tagMode: "none",
    });
  };

  const openLinkSelector = (prefillSource?: string) => {
    const options = subfolders.map((folder) => folder.path);
    const initialSources = prefillSource
      ? [prefillSource]
      : currentDir
        ? [currentDir]
        : options.slice(0, 1);
    const parentPrefix = currentDir.split("/")[0] ?? "";
    setActionModal({
      kind: "link",
      options: prefillSource && !options.includes(prefillSource) ? [prefillSource, ...options] : options,
      selectedSources: initialSources,
      targetDir: parentPrefix ? `${parentPrefix}/Teoria` : "Teoria",
      removeEmpty: true,
    });
  };

  const submitActionModal = async () => {
    if (!actionModal) return;
    if (actionModal.kind === "flatten") {
      if (actionModal.selected.length === 0) {
        notify("Selecciona al menos una subcarpeta.", true);
        return;
      }
      const moved = await run("Aplanando subcarpetas…", () =>
        api.flattenLibraryDir(
          currentDir,
          actionModal.selected,
          actionModal.removeEmpty,
          actionModal.tagMode,
        ),
      );
      if (moved !== undefined) {
        notify(
          `Aplanadas ${actionModal.selected.length} subcarpetas (${moved} archivos movidos). Las próximas descargas seguirán esta regla.`,
        );
        setActionModal(null);
        await load();
        await refreshStatus();
      }
      return;
    }
    if (actionModal.kind === "link") {
      const target = actionModal.targetDir.trim();
      if (actionModal.selectedSources.length === 0 || !target) {
        notify("Elige al menos una carpeta origen y un destino.", true);
        return;
      }
      const moved = await run("Enlazando carpetas…", () =>
        api.linkLibraryDirs(actionModal.selectedSources, target, actionModal.removeEmpty),
      );
      if (moved !== undefined) {
        notify(
          `Enlazadas ${actionModal.selectedSources.length} carpetas hacia «${target}» (${moved} archivos movidos).`,
        );
        setActionModal(null);
        await load();
        await refreshStatus();
      }
      return;
    }
    const val = modalInput.trim();
    if (!val && actionModal.kind !== "move") return;
    if (actionModal.kind === "mkdir") {
      const res = await run("Creando carpeta…", () => api.createLibraryDir(currentDir, val));
      if (res !== undefined) {
        notify(`Carpeta «${val}» creada.`);
        setActionModal(null);
        await load();
      }
    } else if (actionModal.kind === "rename") {
      const res = await run("Renombrando…", () => api.renameLibraryEntry(actionModal.path, val));
      if (res !== undefined) {
        notify("Renombrado correctamente.");
        setActionModal(null);
        await load();
        await refreshStatus();
      }
    } else if (actionModal.kind === "move") {
      setActionModal(null);
      await handleMove(actionModal.path, val);
    }
  };

  return (
    <div className="split">
      <aside className="sidebar">
        <h3>Explorador</h3>
        <div
          className={`tree-node ${currentDir === "" ? "selected" : ""}`}
          style={dropTarget === "" ? { outline: "2px solid var(--accent)" } : undefined}
          onClick={() => navigateTo("")}
          onDragOver={(e) => {
            if (dragPath) {
              e.preventDefault();
              e.dataTransfer.dropEffect = "move";
              setDropTarget("");
            }
          }}
          onDragLeave={() => setDropTarget(null)}
          onDrop={(e) => {
            e.preventDefault();
            setDropTarget(null);
            const src = e.dataTransfer.getData("text/plain") || dragPath;
            if (src) void handleMove(src, "");
            setDragPath(null);
          }}
        >
          <span className="tree-label">Biblioteca</span>
          <span className="tree-count">{Math.max(plan.length, tree?.files ?? 0)}</span>
        </div>
        {tree ? (
          <TreeDir
            node={tree}
            selected={currentDir}
            onSelect={navigateTo}
            dragPath={dragPath}
            dropTarget={dropTarget}
            setDropTarget={setDropTarget}
            onDropMove={(from, to) => {
              setDragPath(null);
              void handleMove(from, to);
            }}
          />
        ) : (
          <p className="muted" style={{ padding: "8px", fontSize: 12.5 }}>
            {status?.libraryRoot
              ? "La carpeta de biblioteca está vacía."
              : "Aún no has elegido carpeta de biblioteca."}
          </p>
        )}
      </aside>

      <section
        className="content"
        onContextMenu={(e) => {
          if (!status?.libraryRoot) return;
          e.preventDefault();
          setContextMenu({ x: e.clientX, y: e.clientY, entry: null });
        }}
      >
        <div className="breadcrumbs">
          <div className="nav-arrows">
            <button
              className="nav-arrow"
              onClick={goBack}
              disabled={!canGoBack}
              title="Atrás"
            >
              ‹
            </button>
            <button
              className="nav-arrow"
              onClick={goForward}
              disabled={!canGoForward}
              title="Adelante"
            >
              ›
            </button>
          </div>
          <div className="pathbar">
            <button
              className={`crumb ${currentDir === "" ? "active" : ""}`}
              style={dropTarget === "" ? { outline: "2px solid var(--accent)" } : undefined}
              onClick={() => navigateTo("")}
              onDragOver={(e) => {
                if (dragPath) {
                  e.preventDefault();
                  e.dataTransfer.dropEffect = "move";
                  setDropTarget("");
                }
              }}
              onDragLeave={() => setDropTarget(null)}
              onDrop={(e) => {
                e.preventDefault();
                setDropTarget(null);
                const src = e.dataTransfer.getData("text/plain") || dragPath;
                if (src) void handleMove(src, "");
                setDragPath(null);
              }}
            >
              <HomeSvg />
              <span>Biblioteca</span>
            </button>
            {breadcrumbs.map((segment, index) => {
              const path = breadcrumbs.slice(0, index + 1).join("/");
              const isLast = index === breadcrumbs.length - 1;
              return (
                <span key={path} style={{ display: "inline-flex", alignItems: "center", gap: 2 }}>
                  <span className="crumb-sep">/</span>
                  <button
                    className={`crumb ${isLast ? "active" : ""}`}
                    style={dropTarget === path ? { outline: "2px solid var(--accent)" } : undefined}
                    onClick={() => navigateTo(path)}
                    onDragOver={(e) => {
                      if (dragPath && dragPath !== path) {
                        e.preventDefault();
                        e.dataTransfer.dropEffect = "move";
                        setDropTarget(path);
                      }
                    }}
                    onDragLeave={() => setDropTarget(null)}
                    onDrop={(e) => {
                      e.preventDefault();
                      setDropTarget(null);
                      const src = e.dataTransfer.getData("text/plain") || dragPath;
                      if (src && src !== path) void handleMove(src, path);
                      setDragPath(null);
                    }}
                  >
                    {segment}
                  </button>
                </span>
              );
            })}
          </div>
          {currentDir && subfolders.length > 0 && (
            <button
              className="sm"
              onClick={openFlattenSelector}
              disabled={!!busy}
              title="Elige qué subcarpetas quieres vaciar directamente aquí y recordar para futuras descargas"
            >
              Aplanar…
            </button>
          )}
          {status?.libraryRoot && (
            <button
              className="sm"
              onClick={() => openLinkSelector()}
              disabled={!!busy}
              title="Redirige los documentos de una o más carpetas hacia otra carpeta destino"
            >
              Enlazar…
            </button>
          )}
          {status?.libraryRoot && (
            <button
              className="ghost sm"
              onClick={() => {
                setModalInput("");
                setActionModal({ kind: "mkdir" });
              }}
              disabled={!!busy}
              title="Crear nueva carpeta aquí"
            >
              + Carpeta
            </button>
          )}
          {status?.libraryRoot && (
            <button
              className="ghost sm"
              onClick={() => void api.openPath(joinPath(status.libraryRoot!, currentDir))}
              title="Abrir esta carpeta en el explorador del sistema"
            >
              Abrir carpeta
            </button>
          )}
          <button
            className={`sm ${showStructure ? "primary" : ""}`}
            onClick={() => setShowStructure((value) => !value)}
          >
            {showStructure ? "Ocultar estructura" : "Estructura y destino"}
          </button>
        </div>

        {actionModal && actionModal.kind === "flatten" && (
          <div className="explorer-panel">
            <div className="explorer-panel-head">
              <strong style={{ fontSize: 13 }}>
                Elige qué subcarpetas quieres aplanar dentro de «{currentDir}»:
              </strong>
              <div className="spacer" />
              <button
                className="ghost sm"
                onClick={() =>
                  setActionModal({ ...actionModal, selected: [...actionModal.options] })
                }
              >
                Todas
              </button>
              <button
                className="ghost sm"
                onClick={() => setActionModal({ ...actionModal, selected: [] })}
              >
                Ninguna
              </button>
            </div>
            <div className="explorer-panel-body">
              <div className="chips">
                {actionModal.options.map((name) => {
                  const checked = actionModal.selected.includes(name);
                  return (
                    <button
                      key={name}
                      className={`chip ${checked ? "active" : ""}`}
                      onClick={() => {
                        const next = checked
                          ? actionModal.selected.filter((item) => item !== name)
                          : [...actionModal.selected, name];
                        setActionModal({ ...actionModal, selected: next });
                      }}
                    >
                      {checked ? "✓ " : ""}
                      {name}
                    </button>
                  );
                })}
              </div>
              <div className="row" style={{ gap: 8, alignItems: "center", flexWrap: "wrap" }}>
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Identificador de carpeta:</span>
                <div className="chips">
                  {(
                    [
                      ["none", "Sin cambiar nombre"],
                      ["suffix", "Al final (archivo - carpeta)"],
                      ["prefix", "Al principio (carpeta - archivo)"],
                    ] as const
                  ).map(([mode, label]) => (
                    <button
                      key={mode}
                      className={`chip ${actionModal.tagMode === mode ? "active" : ""}`}
                      onClick={() => setActionModal({ ...actionModal, tagMode: mode })}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>
              <div className="row" style={{ justifyContent: "space-between" }}>
                <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5 }}>
                  <input
                    type="checkbox"
                    checked={actionModal.removeEmpty}
                    onChange={(e) =>
                      setActionModal({ ...actionModal, removeEmpty: e.target.checked })
                    }
                  />
                  Eliminar carpetas vacías al terminar
                </label>
                <div className="row">
                  <button
                    className="primary sm"
                    onClick={() => void submitActionModal()}
                    disabled={!!busy || actionModal.selected.length === 0}
                  >
                    Aplanar seleccionadas ({actionModal.selected.length})
                  </button>
                  <button className="ghost sm" onClick={() => setActionModal(null)}>
                    Cancelar
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
        {actionModal && actionModal.kind === "link" && (
          <div className="explorer-panel">
            <div className="explorer-panel-head">
              <strong style={{ fontSize: 13 }}>
                Enlazar carpetas (guardar sus documentos en otra carpeta):
              </strong>
            </div>
            <div className="explorer-panel-body">
              {actionModal.options.length > 0 && (
                <div className="chips">
                  {actionModal.options.map((path) => {
                    const checked = actionModal.selectedSources.includes(path);
                    return (
                      <button
                        key={path}
                        className={`chip ${checked ? "active" : ""}`}
                        onClick={() => {
                          const next = checked
                            ? actionModal.selectedSources.filter((item) => item !== path)
                            : [...actionModal.selectedSources, path];
                          setActionModal({ ...actionModal, selectedSources: next });
                        }}
                      >
                        {checked ? "✓ " : ""}
                        {path}
                      </button>
                    );
                  })}
                </div>
              )}
              <div className="row">
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Guardar todo en:</span>
                <input
                  value={actionModal.targetDir}
                  onChange={(e) => setActionModal({ ...actionModal, targetDir: e.target.value })}
                  placeholder="Ej: TAI/Teoria"
                  style={{ flex: "1 1 240px" }}
                />
              </div>
              <div className="row" style={{ justifyContent: "space-between" }}>
                <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5 }}>
                  <input
                    type="checkbox"
                    checked={actionModal.removeEmpty}
                    onChange={(e) =>
                      setActionModal({ ...actionModal, removeEmpty: e.target.checked })
                    }
                  />
                  Eliminar carpetas vacías al terminar
                </label>
                <div className="row">
                  <button
                    className="primary sm"
                    onClick={() => void submitActionModal()}
                    disabled={
                      !!busy ||
                      actionModal.selectedSources.length === 0 ||
                      !actionModal.targetDir.trim()
                    }
                  >
                    Enlazar y mover
                  </button>
                  <button className="ghost sm" onClick={() => setActionModal(null)}>
                    Cancelar
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}
        {actionModal && actionModal.kind !== "flatten" && actionModal.kind !== "link" && (
          <div className="explorer-panel">
            <div className="row">
              <strong style={{ fontSize: 13 }}>
                {actionModal.kind === "mkdir" && "Nueva carpeta:"}
                {actionModal.kind === "rename" && `Renombrar «${actionModal.currentName}»:`}
                {actionModal.kind === "move" &&
                  `Mover «${actionModal.currentName}» a carpeta (relativa a la biblioteca, vacío = raíz):`}
              </strong>
              <input
                autoFocus
                value={modalInput}
                onChange={(e) => setModalInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void submitActionModal();
                  if (e.key === "Escape") setActionModal(null);
                }}
                placeholder={actionModal.kind === "move" ? "Ej: TAI/Material de Teoría" : "Nombre"}
                style={{ flex: "1 1 240px" }}
              />
              <button
                className="primary sm"
                onClick={() => void submitActionModal()}
                disabled={!!busy}
              >
                Aceptar
              </button>
              <button className="ghost sm" onClick={() => setActionModal(null)}>
                Cancelar
              </button>
            </div>
          </div>
        )}

        {showStructure && (
          <div className="explorer-panel">
            <div className="explorer-panel-head">
              <div style={{ minWidth: 0, flex: 1 }}>
                <div style={{ fontWeight: 600, fontSize: 13 }}>Destino de descarga</div>
                <div className="mono muted" style={{ overflow: "hidden", textOverflow: "ellipsis" }}>
                  {status?.libraryRoot ?? "Sin carpeta configurada"}
                </div>
              </div>
              <button className="sm" onClick={() => void onPickLibrary()} disabled={!!busy}>
                Cambiar carpeta
              </button>
            </div>

            <div className="explorer-panel-body">
              {activeCourse && (
                <div className="row">
                  <span style={{ fontSize: 12.5, fontWeight: 600 }}>
                    Carpeta de «{activeCourse.name}»:
                  </span>
                  <input
                    value={courseFolderDraft}
                    onChange={(event) => setCourseFolderDraft(event.target.value)}
                    style={{ flex: "1 1 220px" }}
                  />
                  <button
                    className="sm"
                    onClick={() => void saveActiveCourseFolder()}
                    disabled={!!busy}
                  >
                    Guardar nombre
                  </button>
                </div>
              )}

              <div className="row">
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Plantilla:</span>
                <div className="chips">
                  {PRESETS.map((preset) => (
                    <button
                      key={preset.template}
                      className={`chip ${template === preset.template ? "active" : ""}`}
                      onClick={() => setTemplate(preset.template)}
                    >
                      {preset.label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="row">
                <input
                  value={template}
                  onChange={(event) => setTemplate(event.target.value)}
                  placeholder="{asignatura}/{ruta}"
                  style={{ flex: "1 1 220px" }}
                />
                <input
                  value={ignoreText}
                  onChange={(event) => setIgnoreText(event.target.value)}
                  placeholder="Aplanar carpetas (ej: Tema *, Bloque *)"
                  style={{ flex: "1 1 220px" }}
                />
                <button
                  className="chip"
                  onClick={() =>
                    setIgnoreText((prev) =>
                      prev.toLowerCase().includes("tema *")
                        ? prev
                        : prev.trim()
                          ? `${prev.trim()}, Tema *`
                          : "Tema *",
                    )
                  }
                  title="Quita las subcarpetas tipo Tema 1, Tema 2 y junta los archivos en la carpeta padre"
                >
                  + Aplanar Tema *
                </button>
              </div>

              <div className="row">
                <button
                  className="sm"
                  onClick={() => void saveAndReorganize(false)}
                  disabled={!!busy || !status?.libraryRoot || !status?.account}
                >
                  Guardar para nuevas descargas
                </button>
                <button
                  className="primary sm"
                  onClick={() => void saveAndReorganize(true)}
                  disabled={!!busy || !status?.libraryRoot || !status?.account}
                >
                  Guardar y reorganizar ahora
                </button>
              </div>
            </div>
          </div>
        )}

        <div className="toolbar">
          <input
            placeholder="Buscar en la biblioteca…"
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            style={{ minWidth: 240, flex: "0 1 300px" }}
          />
          <div className="filter-pills">
            <button
              className={`filter-pill ${statusFilter === "all" ? "active" : ""}`}
              onClick={() => setStatusFilter("all")}
            >
              Todos
            </button>
            <button
              className={`filter-pill ${statusFilter === "pending" ? "active" : ""}`}
              onClick={() => setStatusFilter("pending")}
            >
              Pendientes
            </button>
            <button
              className={`filter-pill ${statusFilter === "present" ? "active" : ""}`}
              onClick={() => setStatusFilter("present")}
            >
              En el PC
            </button>
          </div>
          <span className="muted" style={{ fontSize: 12.5 }}>
            {subfolders.length > 0 && `${subfolders.length} carpetas · `}
            {files.length} {files.length === 1 ? "archivo" : "archivos"}
          </span>
          {clipboard && (
            <button
              className="primary sm"
              onClick={() => {
                if (clipboard.mode === "cut") {
                  const src = clipboard.path;
                  setClipboard(null);
                  void handleMove(src, currentDir);
                } else {
                  void handleCopy(clipboard.path, currentDir);
                }
              }}
              disabled={!!busy}
            >
              Pegar «{clipboard.name}» (Ctrl+V)
            </button>
          )}
          <div className="spacer" />
          <button className="ghost sm" onClick={() => void load()} disabled={!!busy}>
            Recargar
          </button>
        </div>

        {files.length === 0 && subfolders.length === 0 ? (
          <div className="empty">
            <h3>{plan.length === 0 ? "Tu biblioteca está lista para empezar" : "Carpeta vacía"}</h3>
            <p>
              {plan.length === 0
                ? "Elige una carpeta en Ajustes, inicia sesión y pulsa Escanear para ver tus apuntes."
                : "No hay archivos que coincidan en esta ubicación."}
            </p>
            {plan.length === 0 && !status?.libraryRoot && (
              <button className="primary" onClick={onGoSettings}>
                Ir a Ajustes
              </button>
            )}
          </div>
        ) : (
          <div className="explorer-list">
            <table className="explorer-table">
              <thead>
                <tr>
                  <th>Nombre</th>
                  <th style={{ width: 120 }}>Tamaño</th>
                  <th style={{ width: 150 }}>Tipo</th>
                  <th style={{ width: 140 }}>Estado</th>
                  <th style={{ textAlign: "right", width: 170 }} />
                </tr>
              </thead>
              <tbody>
                {subfolders.map((folder) => {
                  const isSelected = selectedEntry?.path === folder.path;
                  const isCut = clipboard?.mode === "cut" && clipboard.path === folder.path;
                  return (
                    <tr
                      key={`dir:${folder.path}`}
                      className={`explorer-row clickable ${isSelected ? "selected" : ""} ${isCut ? "cut" : ""}`}
                      style={
                        dropTarget === folder.path
                          ? { outline: "2px solid var(--accent)", borderRadius: 8 }
                          : undefined
                      }
                      draggable
                      onDragStart={(e) => {
                        e.dataTransfer.setData("text/plain", folder.path);
                        e.dataTransfer.effectAllowed = "move";
                        setDragPath(folder.path);
                      }}
                      onDragEnd={() => {
                        setDragPath(null);
                        setDropTarget(null);
                      }}
                      onDragOver={(e) => {
                        if (dragPath && dragPath !== folder.path) {
                          e.preventDefault();
                          e.dataTransfer.dropEffect = "move";
                          setDropTarget(folder.path);
                        }
                      }}
                      onDragLeave={() => setDropTarget(null)}
                      onDrop={(e) => {
                        e.preventDefault();
                        setDropTarget(null);
                        const src = e.dataTransfer.getData("text/plain") || dragPath;
                        if (src && src !== folder.path) {
                          void handleMove(src, folder.path);
                        }
                        setDragPath(null);
                      }}
                      onClick={() =>
                        setSelectedEntry({ path: folder.path, name: folder.name, isDir: true })
                      }
                      onContextMenu={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        const entry = { path: folder.path, name: folder.name, isDir: true };
                        setSelectedEntry(entry);
                        setContextMenu({ x: e.clientX, y: e.clientY, entry });
                      }}
                      onDoubleClick={() => navigateTo(folder.path)}
                    >
                      <td>
                        <div className="entry-name-cell">
                          <span className="entry-icon folder">
                            <FolderSvg />
                          </span>
                          <span className="entry-title">{folder.name}</span>
                        </div>
                      </td>
                      <td className="muted">
                        {folder.count} {folder.count === 1 ? "elemento" : "elementos"}
                      </td>
                      <td className="muted">Carpeta</td>
                      <td />
                      <td>
                        <div className="row-actions" onClick={(e) => e.stopPropagation()}>
                          <button className="sm" onClick={() => navigateTo(folder.path)}>
                            Abrir
                          </button>
                          <button
                            className="ghost sm"
                            onClick={() => {
                              setModalInput(currentDir);
                              setActionModal({
                                kind: "move",
                                path: folder.path,
                                currentName: folder.name,
                              });
                            }}
                          >
                            Mover
                          </button>
                          <button
                            className="ghost sm"
                            onClick={() => {
                              setModalInput(folder.name);
                              setActionModal({
                                kind: "rename",
                                path: folder.path,
                                currentName: folder.name,
                              });
                            }}
                          >
                            Renombrar
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
                {files.map((entry) => {
                  if (entry.kind === "disk") {
                    const file = entry.file;
                    const isSelected = selectedEntry?.path === file.relativePath;
                    const isCut = clipboard?.mode === "cut" && clipboard.path === file.relativePath;
                    return (
                      <tr
                        key={`disk:${file.relativePath}`}
                        className={`explorer-row clickable ${isSelected ? "selected" : ""} ${isCut ? "cut" : ""}`}
                        draggable
                        onDragStart={(e) => {
                          e.dataTransfer.setData("text/plain", file.relativePath);
                          e.dataTransfer.effectAllowed = "move";
                          setDragPath(file.relativePath);
                        }}
                        onDragEnd={() => {
                          setDragPath(null);
                          setDropTarget(null);
                        }}
                        onClick={() =>
                          setSelectedEntry({
                            path: file.relativePath,
                            name: file.name,
                            isDir: false,
                          })
                        }
                        onContextMenu={(e) => {
                          e.preventDefault();
                          e.stopPropagation();
                          const entry = {
                            path: file.relativePath,
                            name: file.name,
                            isDir: false,
                          };
                          setSelectedEntry(entry);
                          setContextMenu({ x: e.clientX, y: e.clientY, entry });
                        }}
                        onDoubleClick={() => {
                          if (status?.libraryRoot) {
                            void openFile(file.relativePath, false);
                          }
                        }}
                      >
                        <td>
                          <div className="entry-name-cell">
                            <FileSvg filename={file.name} />
                            <div style={{ minWidth: 0 }}>
                              <div className="entry-title">{file.name}</div>
                              {isSearching && <div className="subpath">{file.relativePath}</div>}
                            </div>
                          </div>
                        </td>
                        <td className="muted mono">{formatBytes(file.size)}</td>
                        <td className="muted">{fileTypeLabel(file.name)}</td>
                        <td>
                          <span className="status PRESENT">Local</span>
                        </td>
                        <td>
                          <div className="row-actions">
                            {status?.libraryRoot && (
                              <>
                                <button
                                  className="sm"
                                  onClick={() => void openFile(file.relativePath, false)}
                                >
                                  Abrir
                                </button>
                                <button
                                  className="ghost sm"
                                  onClick={() => {
                                    setModalInput(currentDir);
                                    setActionModal({
                                      kind: "move",
                                      path: file.relativePath,
                                      currentName: file.name,
                                    });
                                  }}
                                >
                                  Mover
                                </button>
                                <button
                                  className="ghost sm"
                                  onClick={() => {
                                    setModalInput(file.name);
                                    setActionModal({
                                      kind: "rename",
                                      path: file.relativePath,
                                      currentName: file.name,
                                    });
                                  }}
                                >
                                  Renombrar
                                </button>
                              </>
                            )}
                          </div>
                        </td>
                      </tr>
                    );
                  }
                  const item = entry.item;
                  const availableLabel =
                    item.action === "UNAVAILABLE" && item.availableFrom
                      ? `Disponible ${formatAvailableDate(item.availableFrom)}`
                      : labelFor(item.action);
                  const isSelected = selectedEntry?.path === item.relativePath;
                  const isCut = clipboard?.mode === "cut" && clipboard.path === item.relativePath;
                  return (
                    <tr
                      key={item.key}
                      className={`explorer-row ${item.action === "PRESENT" ? "clickable" : ""} ${isSelected ? "selected" : ""} ${isCut ? "cut" : ""}`}
                      draggable={item.action === "PRESENT"}
                      onDragStart={(e) => {
                        if (item.action === "PRESENT") {
                          e.dataTransfer.setData("text/plain", item.relativePath);
                          e.dataTransfer.effectAllowed = "move";
                          setDragPath(item.relativePath);
                        }
                      }}
                      onDragEnd={() => {
                        setDragPath(null);
                        setDropTarget(null);
                      }}
                      onClick={() => {
                        if (item.action === "PRESENT") {
                          setSelectedEntry({
                            path: item.relativePath,
                            name: item.filename,
                            isDir: false,
                          });
                        }
                      }}
                      onContextMenu={(e) => {
                        if (item.action === "PRESENT") {
                          e.preventDefault();
                          e.stopPropagation();
                          const entry = {
                            path: item.relativePath,
                            name: item.filename,
                            isDir: false,
                          };
                          setSelectedEntry(entry);
                          setContextMenu({ x: e.clientX, y: e.clientY, entry });
                        }
                      }}
                      onDoubleClick={() => {
                        if (item.action === "PRESENT" && status?.libraryRoot) {
                          void openFile(item.relativePath, false);
                        }
                      }}
                    >
                      <td>
                        <div className="entry-name-cell">
                          <FileSvg filename={item.filename} />
                          <div style={{ minWidth: 0 }}>
                            <div className="entry-title">{item.filename}</div>
                            {isSearching && <div className="subpath">{item.relativePath}</div>}
                          </div>
                        </div>
                      </td>
                      <td className="muted mono">{formatBytes(item.size)}</td>
                      <td className="muted">{fileTypeLabel(item.filename)}</td>
                      <td>
                        <span className={`status ${item.action}`}>{availableLabel}</span>
                      </td>
                      <td>
                        <div className="row-actions">
                          {(item.action === "NEW" ||
                            item.action === "UPDATE" ||
                            item.action === "MISSING") && (
                            <button
                              className="primary sm"
                              onClick={() => void downloadOne(item.key)}
                              disabled={!!busy}
                            >
                              Descargar
                            </button>
                          )}
                          {item.action === "PRESENT" && status?.libraryRoot && (
                            <>
                              <button
                                className="sm"
                                onClick={() => void openFile(item.relativePath, false)}
                              >
                                Abrir
                              </button>
                              <button
                                className="ghost sm"
                                onClick={() => {
                                  setModalInput(currentDir);
                                  setActionModal({
                                    kind: "move",
                                    path: item.relativePath,
                                    currentName: item.filename,
                                  });
                                }}
                              >
                                Mover
                              </button>
                              <button
                                className="ghost sm"
                                onClick={() => {
                                  setModalInput(item.filename);
                                  setActionModal({
                                    kind: "rename",
                                    path: item.relativePath,
                                    currentName: item.filename,
                                  });
                                }}
                              >
                                Renombrar
                              </button>
                            </>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      {contextMenu && (
        <div
          className="context-menu"
          style={{
            left: Math.min(contextMenu.x, window.innerWidth - 240),
            top: Math.min(contextMenu.y, window.innerHeight - 280),
          }}
          onClick={(e) => e.stopPropagation()}
        >
          {contextMenu.entry ? (
            <>
              <button
                className="context-item"
                onClick={() => {
                  const entry = contextMenu.entry!;
                  setContextMenu(null);
                  if (entry.isDir) {
                    navigateTo(entry.path);
                  } else if (status?.libraryRoot) {
                    void openFile(entry.path, false);
                  }
                }}
              >
                <span>Abrir</span>
              </button>
              {contextMenu.entry.isDir && (
                <button
                  className="context-item"
                  onClick={() => {
                    const entry = contextMenu.entry!;
                    setContextMenu(null);
                    openLinkSelector(entry.path);
                  }}
                >
                  <span>Enlazar a otra carpeta…</span>
                </button>
              )}
              <div className="context-sep" />
              <button
                className="context-item"
                onClick={() => {
                  const entry = contextMenu.entry!;
                  setClipboard({ path: entry.path, name: entry.name, mode: "cut" });
                  setContextMenu(null);
                  notify(`Cortado «${entry.name}» (Ctrl+V para mover).`);
                }}
              >
                <span>Cortar</span>
                <span className="context-shortcut">Ctrl+X</span>
              </button>
              <button
                className="context-item"
                onClick={() => {
                  const entry = contextMenu.entry!;
                  setClipboard({ path: entry.path, name: entry.name, mode: "copy" });
                  setContextMenu(null);
                  notify(`Copiado «${entry.name}» (Ctrl+V para pegar).`);
                }}
              >
                <span>Copiar</span>
                <span className="context-shortcut">Ctrl+C</span>
              </button>
              <button
                className="context-item"
                onClick={() => {
                  const entry = contextMenu.entry!;
                  setContextMenu(null);
                  setModalInput(entry.name);
                  setActionModal({ kind: "rename", path: entry.path, currentName: entry.name });
                }}
              >
                <span>Renombrar</span>
                <span className="context-shortcut">F2</span>
              </button>
              <div className="context-sep" />
              <button
                className="context-item danger"
                onClick={() => {
                  const entry = contextMenu.entry!;
                  setContextMenu(null);
                  void handleDelete(entry.path, entry.name);
                }}
              >
                <span>Mover a la Papelera</span>
                <span className="context-shortcut">Supr</span>
              </button>
            </>
          ) : (
            <>
              <button
                className="context-item"
                onClick={() => {
                  setContextMenu(null);
                  setModalInput("");
                  setActionModal({ kind: "mkdir" });
                }}
              >
                <span>Nueva carpeta</span>
              </button>
              {clipboard && (
                <button
                  className="context-item"
                  onClick={() => {
                    setContextMenu(null);
                    if (clipboard.mode === "cut") {
                      const src = clipboard.path;
                      setClipboard(null);
                      void handleMove(src, currentDir);
                    } else {
                      void handleCopy(clipboard.path, currentDir);
                    }
                  }}
                >
                  <span>Pegar «{clipboard.name}»</span>
                  <span className="context-shortcut">Ctrl+V</span>
                </button>
              )}
              {currentDir && subfolders.length > 0 && (
                <button
                  className="context-item"
                  onClick={() => {
                    setContextMenu(null);
                    openFlattenSelector();
                  }}
                >
                  <span>Aplanar subcarpetas…</span>
                </button>
              )}
              <button
                className="context-item"
                onClick={() => {
                  setContextMenu(null);
                  openLinkSelector();
                }}
              >
                <span>Enlazar carpetas…</span>
              </button>
            </>
          )}
        </div>
      )}
      </section>
    </div>
  );
}

function TreeDir({
  node,
  selected,
  onSelect,
  dragPath,
  dropTarget,
  setDropTarget,
  onDropMove,
}: {
  node: TreeDirDto;
  selected: string | null;
  onSelect: (path: string) => void;
  dragPath: string | null;
  dropTarget: string | null;
  setDropTarget: (path: string | null) => void;
  onDropMove: (from: string, to: string) => void;
}) {
  const [open, setOpen] = useState(false);
  const hasChildren = node.directories.length > 0;
  return (
    <div>
      <div
        className={`tree-node ${selected === node.path ? "selected" : ""}`}
        style={dropTarget === node.path ? { outline: "2px solid var(--accent)" } : undefined}
        onClick={() => {
          setOpen((value) => !value);
          onSelect(node.path);
        }}
        onDragOver={(e) => {
          if (dragPath && dragPath !== node.path) {
            e.preventDefault();
            e.dataTransfer.dropEffect = "move";
            setDropTarget(node.path);
          }
        }}
        onDragLeave={() => setDropTarget(null)}
        onDrop={(e) => {
          e.preventDefault();
          setDropTarget(null);
          const src = e.dataTransfer.getData("text/plain") || dragPath;
          if (src && src !== node.path) onDropMove(src, node.path);
        }}
      >
        <span className="muted" style={{ width: 12, textAlign: "center", flexShrink: 0 }}>
          {hasChildren ? (open ? "▾" : "▸") : "·"}
        </span>
        <span className="tree-label">{node.name || "Raíz"}</span>
        <span className="tree-count">{node.files}</span>
      </div>
      {open && hasChildren && (
        <div className="tree-children">
          {node.directories.map((child) => (
            <TreeDir
              key={child.path}
              node={child}
              selected={selected}
              onSelect={onSelect}
              dragPath={dragPath}
              dropTarget={dropTarget}
              setDropTarget={setDropTarget}
              onDropMove={onDropMove}
            />
          ))}
        </div>
      )}
    </div>
  );
}

type EvTreeNode = {
  courseId: string | null;
  path: string;
  name: string;
  count: number;
  children: EvTreeNode[];
};

function EvTreeDir({
  node,
  selectedCourseId,
  selectedEvDir,
  onSelect,
}: {
  node: EvTreeNode;
  selectedCourseId: string | null;
  selectedEvDir: string;
  onSelect: (courseId: string | null, evDir: string) => void;
}) {
  const [open, setOpen] = useState(node.courseId === null);
  const hasChildren = node.children.length > 0;
  const isSelected = selectedCourseId === node.courseId && selectedEvDir === node.path;

  return (
    <div>
      <div
        className={`tree-node ${isSelected ? "selected" : ""}`}
        onClick={() => onSelect(node.courseId, node.path)}
        title={node.name}
      >
        <span
          className="muted"
          style={{ width: 12, textAlign: "center", flexShrink: 0 }}
          onClick={(e) => {
            if (!hasChildren) return;
            e.stopPropagation();
            setOpen((prev) => !prev);
          }}
        >
          {hasChildren ? (open ? "▾" : "▸") : "·"}
        </span>
        <span className="tree-label">{node.name}</span>
        <span className="tree-count">{node.count}</span>
      </div>
      {open && hasChildren && (
        <div className="tree-children">
          {node.children.map((child) => (
            <EvTreeDir
              key={`${child.courseId ?? "root"}:${child.path}`}
              node={child}
              selectedCourseId={selectedCourseId}
              selectedEvDir={selectedEvDir}
              onSelect={onSelect}
            />
          ))}
        </div>
      )}
    </div>
  );
}

function EvExplorerView({
  status,
  busy,
  notify,
  run,
  runBackground,
  refreshStatus,
  onScan,
}: CommonProps & { status: StatusDto | null; onScan: () => Promise<void> }) {
  const [plan, setPlan] = useState<PlanItemDto[]>([]);
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [selectedCourseId, setSelectedCourseId] = useState<string | null>(null);
  const [evDir, setEvDir] = useState<string>("");
  const [navHistory, setNavHistory] = useState<Array<{ courseId: string | null; evDir: string }>>([
    { courseId: null, evDir: "" },
  ]);
  const [navIndex, setNavIndex] = useState(0);
  const [selectedRow, setSelectedRow] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [statusFilter, setStatusFilter] = useState<
    "all" | "ignored_local" | "present" | "ignored"
  >("all");
  const [linkModal, setLinkModal] = useState<{
    sourceRel: string;
    targetDir: string;
    removeEmpty: boolean;
  } | null>(null);

  const navigateEv = useCallback(
    (courseId: string | null, nextDir: string) => {
      if (courseId === selectedCourseId && nextDir === evDir) return;
      setNavHistory((prev) => [...prev.slice(0, navIndex + 1), { courseId, evDir: nextDir }]);
      setNavIndex((prev) => prev + 1);
      setSelectedCourseId(courseId);
      setEvDir(nextDir);
      setSelectedRow(null);
    },
    [selectedCourseId, evDir, navIndex],
  );

  const goBack = () => {
    if (navIndex <= 0) return;
    const nextIdx = navIndex - 1;
    const target = navHistory[nextIdx] ?? { courseId: null, evDir: "" };
    setNavIndex(nextIdx);
    setSelectedCourseId(target.courseId);
    setEvDir(target.evDir);
    setSelectedRow(null);
  };

  const goForward = () => {
    if (navIndex >= navHistory.length - 1) return;
    const nextIdx = navIndex + 1;
    const target = navHistory[nextIdx] ?? { courseId: null, evDir: "" };
    setNavIndex(nextIdx);
    setSelectedCourseId(target.courseId);
    setEvDir(target.evDir);
    setSelectedRow(null);
  };

  const load = useCallback(async () => {
    try {
      const [nextPlan, nextCourses] = await Promise.all([api.plan(), api.listCourses()]);
      setPlan(nextPlan);
      setCourses(nextCourses);
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    void load();
  }, [load, status?.documents, status?.courses]);

  const courseList = useMemo(() => {
    const map = new Map<string, { id: string; name: string; total: number; pending: number }>();
    for (const course of courses) {
      if (!course.selected) continue;
      map.set(course.id, {
        id: course.id,
        name: course.folder ?? course.name,
        total: 0,
        pending: 0,
      });
    }
    for (const item of plan) {
      const entry = map.get(item.courseId) ?? {
        id: item.courseId,
        name: item.courseName,
        total: 0,
        pending: 0,
      };
      entry.total += 1;
      if (item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING") {
        entry.pending += 1;
      }
      map.set(item.courseId, entry);
    }
    return Array.from(map.values()).sort((a, b) => a.name.localeCompare(b.name, "es"));
  }, [plan, courses]);

  const evTree = useMemo<EvTreeNode>(() => {
    const courseChildren: EvTreeNode[] = courseList.map((course) => {
      const rootChildren = new Map<string, EvTreeNode>();
      for (const item of plan) {
        if (item.courseId !== course.id) continue;
        const segments = item.evPath.split("/").filter(Boolean);
        let currentMap = rootChildren;
        let built = "";
        for (const seg of segments) {
          built = built ? `${built}/${seg}` : seg;
          let node = currentMap.get(seg);
          if (!node) {
            node = {
              courseId: course.id,
              path: built,
              name: seg,
              count: 0,
              children: [],
            };
            currentMap.set(seg, node);
          }
          node.count += 1;
          const nextMap = new Map<string, EvTreeNode>();
          for (const ch of node.children) nextMap.set(ch.name, ch);
          currentMap = nextMap;
        }
      }
      const finalize = (map: Map<string, EvTreeNode>): EvTreeNode[] =>
        Array.from(map.values())
          .sort((a, b) => a.name.localeCompare(b.name, "es"))
          .map((n) => ({ ...n }));
      // Build recursive tree cleanly from items
      const buildSubtree = (prefix: string): EvTreeNode[] => {
        const prefixSlash = prefix ? `${prefix}/` : "";
        const map = new Map<string, number>();
        for (const item of plan) {
          if (item.courseId !== course.id) continue;
          const norm = item.evPath.replace(/^\/+|\/+$/g, "");
          if (prefix && norm !== prefix && !norm.startsWith(prefixSlash)) continue;
          const rest = prefix ? norm.slice(prefixSlash.length) : norm;
          const seg = rest.split("/")[0];
          if (!seg) continue;
          map.set(seg, (map.get(seg) ?? 0) + 1);
        }
        return Array.from(map.entries())
          .sort((a, b) => a[0].localeCompare(b[0], "es"))
          .map(([seg, count]) => {
            const path = prefix ? `${prefix}/${seg}` : seg;
            return {
              courseId: course.id,
              path,
              name: seg,
              count,
              children: buildSubtree(path),
            };
          });
      };
      void finalize;
      return {
        courseId: course.id,
        path: "",
        name: course.name,
        count: course.total,
        children: buildSubtree(""),
      };
    });
    return {
      courseId: null,
      path: "",
      name: "Enseñanza Virtual",
      count: plan.length,
      children: courseChildren,
    };
  }, [courseList, plan]);

  const activeCourseName = useMemo(() => {
    if (!selectedCourseId) return null;
    return (
      courseList.find((c) => c.id === selectedCourseId)?.name ??
      courses.find((c) => c.id === selectedCourseId)?.name ??
      null
    );
  }, [selectedCourseId, courseList, courses]);

  const isSearching = filter.trim().length > 0 || statusFilter !== "all";

  const { subfolders, files } = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    const folderMap = new Map<
      string,
      {
        courseId: string;
        name: string;
        path: string;
        count: number;
        ignoredCount: number;
        pendingCount: number;
        localSample: string;
      }
    >();
    const directFiles: PlanItemDto[] = [];
    const prefix = evDir ? `${evDir}/` : "";

    if (!selectedCourseId && !isSearching) {
      for (const course of courseList) {
        if (course.total === 0) continue;
        let ignoredCount = 0;
        for (const item of plan) {
          if (item.courseId === course.id && item.action === "IGNORED") {
            ignoredCount += 1;
          }
        }
        folderMap.set(course.id, {
          courseId: course.id,
          name: course.name,
          path: "",
          count: course.total,
          ignoredCount,
          pendingCount: course.pending,
          localSample: course.name,
        });
      }
      const sortedCourses = Array.from(folderMap.values()).sort((a, b) =>
        a.name.localeCompare(b.name, "es"),
      );
      return { subfolders: sortedCourses, files: [] };
    }

    for (const item of plan) {
      if (selectedCourseId && item.courseId !== selectedCourseId) continue;
      if (statusFilter === "ignored_local" && !(item.action === "IGNORED" && item.present)) {
        continue;
      }
      if (statusFilter === "present" && item.action !== "PRESENT") continue;
      if (statusFilter === "ignored" && item.action !== "IGNORED") continue;
      if (
        needle &&
        !`${item.courseName} ${item.evPath} ${item.relativePath} ${item.filename}`
          .toLowerCase()
          .includes(needle)
      ) {
        continue;
      }

      if (!selectedCourseId || isSearching) {
        directFiles.push(item);
        continue;
      }

      const normEv = item.evPath.replace(/^\/+|\/+$/g, "");
      if (evDir && normEv !== evDir && !normEv.startsWith(prefix)) continue;

      if (normEv === evDir) {
        directFiles.push(item);
      } else {
        const rest = evDir ? normEv.slice(prefix.length) : normEv;
        const nextSeg = rest.split("/")[0] ?? "";
        if (!nextSeg) {
          directFiles.push(item);
        } else {
          const childPath = evDir ? `${evDir}/${nextSeg}` : nextSeg;
          const localDir = item.relativePath.includes("/")
            ? item.relativePath.slice(0, item.relativePath.lastIndexOf("/"))
            : "";
          const isPend =
            item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING";
          const isIgn = item.action === "IGNORED";
          const existing = folderMap.get(childPath);
          if (existing) {
            existing.count += 1;
            if (isIgn) existing.ignoredCount += 1;
            if (isPend) existing.pendingCount += 1;
          } else {
            folderMap.set(childPath, {
              courseId: item.courseId,
              name: nextSeg,
              path: childPath,
              count: 1,
              ignoredCount: isIgn ? 1 : 0,
              pendingCount: isPend ? 1 : 0,
              localSample: localDir,
            });
          }
        }
      }
    }

    const sortedFolders = Array.from(folderMap.values()).sort((a, b) =>
      a.name.localeCompare(b.name, "es"),
    );
    directFiles.sort((a, b) => a.filename.localeCompare(b.filename, "es"));
    return { subfolders: sortedFolders, files: directFiles };
  }, [plan, courseList, selectedCourseId, evDir, filter, statusFilter, isSearching]);

  const toggleIgnore = (
    courseId: string,
    pathPrefix: string | null,
    filename: string | null,
    ignored: boolean,
  ) => {
    const normPrefix = pathPrefix?.trim().toLowerCase() || null;
    const normName = filename?.trim().toLowerCase() || null;
    setPlan((prev) =>
      prev.map((item) => {
        if (item.courseId !== courseId) return item;
        if (normPrefix && !item.evPath.toLowerCase().startsWith(normPrefix)) return item;
        if (normName && !item.filename.toLowerCase().includes(normName)) return item;
        return {
          ...item,
          action: ignored ? "IGNORED" : item.present ? "PRESENT" : "NEW",
        };
      }),
    );
    runBackground(async () => {
      await api.setEvIgnore(courseId, pathPrefix, filename, ignored);
      await load();
      await refreshStatus();
    });
  };

  const downloadOne = (key: string) => {
    setPlan((prev) =>
      prev.map((item) =>
        item.key === key ? { ...item, action: "PRESENT", present: true } : item,
      ),
    );
    runBackground(async () => {
      await api.downloadOne(key);
      notify("Documento descargado.");
      await load();
      await refreshStatus();
    });
  };

  const applyLink = async () => {
    if (!linkModal) return;
    const target = linkModal.targetDir.trim();
    if (!linkModal.sourceRel || !target) return;
    const moved = await run("Enlazando carpeta…", () =>
      api.linkLibraryDirs([linkModal.sourceRel], target, linkModal.removeEmpty),
    );
    if (moved !== undefined) {
      notify(`Enlazado «${linkModal.sourceRel}» → «${target}» (${moved} archivos movidos).`);
      setLinkModal(null);
      await load();
      await refreshStatus();
    }
  };

  const deleteLocalFile = (item: PlanItemDto) => {
    setPlan((prev) =>
      prev.map((it) => (it.key === item.key ? { ...it, present: false } : it)),
    );
    runBackground(async () => {
      await api.deleteLibraryEntry(item.relativePath);
      notify(`Movido a la Papelera: «${item.filename}».`);
      await load();
      await refreshStatus();
    });
  };

  const breadcrumbs = evDir ? evDir.split("/").filter(Boolean) : [];

  return (
    <div className="split">
      <aside className="sidebar">
        <h3>Enseñanza Virtual</h3>
        {courseList.length === 0 ? (
          <div className="muted" style={{ fontSize: 12.5 }}>
            No hay asignaturas seleccionadas.
          </div>
        ) : (
          <EvTreeDir
            node={evTree}
            selectedCourseId={selectedCourseId}
            selectedEvDir={evDir}
            onSelect={navigateEv}
          />
        )}
      </aside>

      <section className="content">
        <div className="breadcrumbs">
          <div className="nav-arrows">
            <button
              className="ghost sm icon-btn"
              onClick={goBack}
              disabled={navIndex <= 0}
              title="Atrás"
            >
              ‹
            </button>
            <button
              className="ghost sm icon-btn"
              onClick={goForward}
              disabled={navIndex >= navHistory.length - 1}
              title="Adelante"
            >
              ›
            </button>
          </div>
          <div className="pathbar">
            <button
              className={`crumb ${selectedCourseId === null ? "active" : ""}`}
              onClick={() => navigateEv(null, "")}
            >
              <HomeSvg />
              Enseñanza Virtual
            </button>
            {activeCourseName && (
              <>
                <span className="crumb-sep">/</span>
                <button
                  className={`crumb ${evDir === "" ? "active" : ""}`}
                  onClick={() => navigateEv(selectedCourseId, "")}
                >
                  {activeCourseName}
                </button>
              </>
            )}
            {breadcrumbs.map((segment, index) => {
              const path = breadcrumbs.slice(0, index + 1).join("/");
              const isLast = index === breadcrumbs.length - 1;
              return (
                <span key={path} style={{ display: "inline-flex", alignItems: "center", gap: 2 }}>
                  <span className="crumb-sep">/</span>
                  <button
                    className={`crumb ${isLast ? "active" : ""}`}
                    onClick={() => navigateEv(selectedCourseId, path)}
                  >
                    {segment}
                  </button>
                </span>
              );
            })}
          </div>
          {selectedCourseId && evDir && (
            <button
              className="ghost sm"
              onClick={() => void toggleIgnore(selectedCourseId, evDir, null, true)}
              disabled={!!busy}
            >
              Ignorar esta carpeta
            </button>
          )}
        </div>

        {linkModal && (
          <div className="explorer-panel">
            <div className="explorer-panel-head">
              <strong style={{ fontSize: 13 }}>
                Enlazar «{linkModal.sourceRel}» a otra carpeta de tu biblioteca:
              </strong>
            </div>
            <div className="explorer-panel-body">
              <div className="row">
                <span style={{ fontSize: 12.5, fontWeight: 600 }}>Guardar todo en:</span>
                <input
                  autoFocus
                  value={linkModal.targetDir}
                  onChange={(e) => setLinkModal({ ...linkModal, targetDir: e.target.value })}
                  placeholder="Ej: TAI/Teoria"
                  style={{ flex: "1 1 240px" }}
                />
              </div>
              <div className="row" style={{ justifyContent: "space-between" }}>
                <label style={{ display: "inline-flex", alignItems: "center", gap: 6, fontSize: 12.5 }}>
                  <input
                    type="checkbox"
                    checked={linkModal.removeEmpty}
                    onChange={(e) => setLinkModal({ ...linkModal, removeEmpty: e.target.checked })}
                  />
                  Eliminar carpetas vacías al terminar
                </label>
                <div className="row">
                  <button className="primary sm" onClick={() => void applyLink()} disabled={!!busy}>
                    Enlazar y mover
                  </button>
                  <button className="ghost sm" onClick={() => setLinkModal(null)}>
                    Cancelar
                  </button>
                </div>
              </div>
            </div>
          </div>
        )}

        <div className="toolbar">
          <input
            placeholder="Buscar en Enseñanza Virtual…"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            style={{ minWidth: 240, flex: "0 1 300px" }}
          />
          <div className="filter-pills">
            <button
              className={`filter-pill ${statusFilter === "all" ? "active" : ""}`}
              onClick={() => setStatusFilter("all")}
            >
              Todos
            </button>
            <button
              className={`filter-pill ${statusFilter === "ignored_local" ? "active" : ""}`}
              onClick={() => setStatusFilter("ignored_local")}
              title="Ignorados en EV que todavía tienes guardados en tu PC"
            >
              Ignorados en PC
            </button>
            <button
              className={`filter-pill ${statusFilter === "present" ? "active" : ""}`}
              onClick={() => setStatusFilter("present")}
            >
              En tu PC
            </button>
            <button
              className={`filter-pill ${statusFilter === "ignored" ? "active" : ""}`}
              onClick={() => setStatusFilter("ignored")}
            >
              Ignorados
            </button>
          </div>
          <span className="muted" style={{ fontSize: 12.5 }}>
            {subfolders.length > 0 && `${subfolders.length} carpetas · `}
            {files.length} {files.length === 1 ? "archivo" : "archivos"}
          </span>
          <div className="spacer" />
          <button className="ghost sm" onClick={() => void load()} disabled={!!busy}>
            Recargar
          </button>
        </div>

        {files.length === 0 && subfolders.length === 0 ? (
          <div className="empty">
            <h3>
              {plan.length === 0
                ? "Todavía no has escaneado Enseñanza Virtual"
                : "No hay elementos en esta carpeta"}
            </h3>
            <p>
              {plan.length === 0
                ? "Pulsa «Escanear ahora» para consultar tus asignaturas seleccionadas y compararlas con tu biblioteca."
                : "Prueba con otro filtro o limpia la búsqueda."}
            </p>
            {plan.length === 0 && status?.sessionOk && (
              <button className="primary" onClick={() => void onScan()} disabled={!!busy}>
                Escanear ahora
              </button>
            )}
          </div>
        ) : (
          <div className="explorer-list">
            <table className="explorer-table">
              <thead>
                <tr>
                  <th style={{ width: "32%" }}>Nombre en EV</th>
                  <th>Destino en tu PC</th>
                  <th style={{ width: 96 }}>Tamaño</th>
                  <th style={{ width: 120 }}>Comparación</th>
                  <th style={{ textAlign: "right", width: 220 }} />
                </tr>
              </thead>
              <tbody>
                {subfolders.map((folder) => {
                  const rowKey = `evdir:${folder.courseId}:${folder.path}`;
                  return (
                    <tr
                      key={rowKey}
                      className={`explorer-row clickable ${selectedRow === rowKey ? "selected" : ""}`}
                      onClick={() => setSelectedRow(rowKey)}
                      onDoubleClick={() => navigateEv(folder.courseId, folder.path)}
                    >
                      <td>
                        <div className="entry-name-cell" title={folder.name}>
                          <span className="entry-icon folder">
                            <FolderSvg />
                          </span>
                          <span className="entry-title truncate-cell">{folder.name}</span>
                        </div>
                      </td>
                      <td className="muted mono truncate-cell" title={folder.localSample || ""}>
                        {folder.localSample || "—"}
                      </td>
                      <td className="muted" style={{ whiteSpace: "nowrap" }}>
                        {folder.count} {folder.count === 1 ? "archivo" : "archivos"}
                      </td>
                      <td>
                        {folder.ignoredCount === folder.count && folder.count > 0 ? (
                          <span className="status IGNORED">Ignorado</span>
                        ) : folder.ignoredCount > 0 ? (
                          <span className="status IGNORED">
                            {folder.ignoredCount} ignorados
                          </span>
                        ) : folder.pendingCount > 0 ? (
                          <span className="status NEW">
                            {folder.pendingCount} pendientes
                          </span>
                        ) : (
                          <span className="status PRESENT">En tu PC</span>
                        )}
                      </td>
                      <td>
                        <div className="row-actions">
                          <button
                            className="sm"
                            onClick={() => navigateEv(folder.courseId, folder.path)}
                          >
                            Abrir
                          </button>
                          {selectedCourseId && folder.localSample && (
                            <button
                              className="ghost sm"
                              onClick={() =>
                                setLinkModal({
                                  sourceRel: folder.localSample,
                                  targetDir: folder.localSample,
                                  removeEmpty: true,
                                })
                              }
                            >
                              Enlazar…
                            </button>
                          )}
                          {selectedCourseId && folder.path && (
                            folder.ignoredCount === folder.count && folder.count > 0 ? (
                              <button
                                className="sm"
                                onClick={() =>
                                  void toggleIgnore(selectedCourseId, folder.path, null, false)
                                }
                                disabled={!!busy}
                              >
                                Restaurar
                              </button>
                            ) : (
                              <button
                                className="ghost sm"
                                onClick={() =>
                                  void toggleIgnore(selectedCourseId, folder.path, null, true)
                                }
                                disabled={!!busy}
                              >
                                Ignorar
                              </button>
                            )
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
                {files.map((item) => {
                  const availableLabel =
                    item.action === "UNAVAILABLE" && item.availableFrom
                      ? `Disponible ${formatAvailableDate(item.availableFrom)}`
                      : labelFor(item.action);
                  return (
                    <tr
                      key={item.key}
                      className={`explorer-row ${selectedRow === item.key ? "selected" : ""}`}
                      onClick={() => setSelectedRow(item.key)}
                    >
                      <td>
                        <div className="entry-name-cell" title={item.filename}>
                          <FileSvg filename={item.filename} />
                          <div style={{ minWidth: 0 }}>
                            <div className="entry-title truncate-cell">{item.filename}</div>
                            {(!selectedCourseId || isSearching) && (
                              <div className="subpath truncate-cell">
                                {item.courseName}
                                {item.evPath ? ` / ${item.evPath}` : ""}
                              </div>
                            )}
                          </div>
                        </div>
                      </td>
                      <td className="muted mono truncate-cell" title={item.relativePath}>
                        {item.relativePath}
                      </td>
                      <td className="muted mono" style={{ whiteSpace: "nowrap" }}>
                        {formatBytes(item.size)}
                      </td>
                      <td>
                        <span className={`status ${item.action}`}>{availableLabel}</span>
                      </td>
                      <td>
                        <div className="row-actions">
                          {(item.action === "NEW" ||
                            item.action === "UPDATE" ||
                            item.action === "MISSING") && (
                            <button
                              className="primary sm"
                              onClick={() => void downloadOne(item.key)}
                              disabled={!!busy}
                            >
                              Descargar
                            </button>
                          )}
                          {item.action === "IGNORED" ? (
                            <>
                              {item.present && (
                                <button
                                  className="danger sm"
                                  onClick={() => deleteLocalFile(item)}
                                  disabled={!!busy}
                                  title="Mover copia local a la Papelera"
                                >
                                  Borrar de PC
                                </button>
                              )}
                              <button
                                className="sm"
                                onClick={() =>
                                  void toggleIgnore(item.courseId, null, item.filename, false)
                                }
                                disabled={!!busy}
                              >
                                Restaurar
                              </button>
                            </>
                          ) : (
                            <button
                              className="ghost sm"
                              onClick={() =>
                                void toggleIgnore(item.courseId, null, item.filename, true)
                              }
                              disabled={!!busy}
                            >
                              Ignorar
                            </button>
                          )}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}

function DownloadsView({
  status,
  busy,
  notify,
  run,
  runBackground,
  refreshStatus,
}: CommonProps & { status: StatusDto | null }) {
  const [items, setItems] = useState<PlanItemDto[]>([]);

  const load = useCallback(async () => {
    try {
      setItems(await api.plan());
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    void load();
  }, [load, status?.libraryRoot, status?.documents]);

  const pending = useMemo(
    () =>
      items.filter(
        (item) => item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING",
      ),
    [items],
  );

  interface PendingFolderNode {
    name: string;
    path: string;
    children: PendingFolderNode[];
    files: PlanItemDto[];
    totalCount: number;
    items: PlanItemDto[];
  }

  const { rootTree, allFolderPaths } = useMemo(() => {
    const build = (
      list: PlanItemDto[],
      depth: number,
      prefix: string,
    ): { children: PendingFolderNode[]; files: PlanItemDto[] } => {
      const byDir = new Map<string, PlanItemDto[]>();
      const direct: PlanItemDto[] = [];
      for (const item of list) {
        const parts = item.relativePath.split("/").filter(Boolean);
        if (parts.length - 1 <= depth) {
          direct.push(item);
        } else {
          const seg = parts[depth]!;
          const bucket = byDir.get(seg);
          if (bucket) bucket.push(item);
          else byDir.set(seg, [item]);
        }
      }
      const children: PendingFolderNode[] = Array.from(byDir.entries())
        .sort(([a], [b]) => a.localeCompare(b, "es"))
        .map(([name, subItems]) => {
          const path = prefix ? `${prefix}/${name}` : name;
          const sub = build(subItems, depth + 1, path);
          return {
            name,
            path,
            children: sub.children,
            files: sub.files.sort((a, b) => a.filename.localeCompare(b.filename, "es")),
            totalCount: subItems.length,
            items: subItems,
          };
        });
      return { children, files: direct };
    };
    const tree = build(pending, 0, "");
    const paths: string[] = [];
    const collect = (nodes: PendingFolderNode[]) => {
      for (const node of nodes) {
        paths.push(node.path);
        collect(node.children);
      }
    };
    collect(tree.children);
    return { rootTree: tree, allFolderPaths: paths };
  }, [pending]);

  const [openDirs, setOpenDirs] = useState<Set<string>>(() => new Set());

  const toggleDir = (path: string) => {
    setOpenDirs((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  };

  const downloadAll = async () => {
    const count = await run("Descargando pendientes…", () => api.downloadPending());
    if (count !== undefined) {
      notify(`Descargados ${count} documentos.`);
      await load();
      await refreshStatus();
    }
  };

  const downloadOne = (key: string) => {
    setItems((prev) => prev.filter((item) => item.key !== key));
    runBackground(async () => {
      await api.downloadOne(key);
      notify("Documento descargado.");
      await load();
      await refreshStatus();
    });
  };

  const ignoreFolder = (node: PendingFolderNode, depth: number) => {
    const keys = new Set(node.items.map((item) => item.key));
    setItems((prev) => prev.filter((item) => !keys.has(item.key)));
    runBackground(async () => {
      const byCourse = new Map<string, PlanItemDto[]>();
      for (const item of node.items) {
        const list = byCourse.get(item.courseId);
        if (list) list.push(item);
        else byCourse.set(item.courseId, [item]);
      }
      for (const [courseId, courseItems] of byCourse.entries()) {
        if (depth === 0) {
          await api.setEvIgnore(courseId, null, null, true);
          continue;
        }
        const splitPaths = courseItems.map((i) => i.evPath.split("/").filter(Boolean));
        let common = splitPaths[0] ?? [];
        for (let i = 1; i < splitPaths.length; i++) {
          const cur = splitPaths[i]!;
          let k = 0;
          while (k < common.length && k < cur.length && common[k] === cur[k]) k++;
          common = common.slice(0, k);
        }
        if (common.length > 0) {
          await api.setEvIgnore(courseId, common.join("/"), null, true);
        } else {
          const seen = new Set<string>();
          for (const item of courseItems) {
            const ev = item.evPath.trim();
            const key = ev ? `p:${ev}` : `f:${item.filename}`;
            if (seen.has(key)) continue;
            seen.add(key);
            if (ev) await api.setEvIgnore(courseId, ev, null, true);
            else await api.setEvIgnore(courseId, null, item.filename, true);
          }
        }
      }
      await load();
      await refreshStatus();
    });
  };

  const downloadFolder = (node: PendingFolderNode) => {
    const keys = new Set(node.items.map((item) => item.key));
    setItems((prev) => prev.filter((item) => !keys.has(item.key)));
    runBackground(async () => {
      for (const item of node.items) {
        await api.downloadOne(item.key);
      }
      notify(`Descargados ${node.items.length} documentos de «${node.name}».`);
      await load();
      await refreshStatus();
    });
  };

  const renderFolder = (node: PendingFolderNode, depth: number): JSX.Element => {
    const isOpen = openDirs.has(node.path);
    return (
      <div key={node.path}>
        <div
          className="tree-node"
          style={{ paddingLeft: 8 + depth * 18, paddingTop: 7, paddingBottom: 7 }}
          onClick={() => toggleDir(node.path)}
        >
          <span className="muted" style={{ width: 14, textAlign: "center", flexShrink: 0 }}>
            {isOpen ? "▾" : "▸"}
          </span>
          <span className="entry-icon folder">
            <FolderSvg />
          </span>
          <span className="entry-title">{node.name}</span>
          <span className="tree-count">{node.totalCount}</span>
          <button
            className="ghost sm"
            onClick={(e) => {
              e.stopPropagation();
              void ignoreFolder(node, depth);
            }}
            disabled={!!busy}
            title="Ignorar toda esta carpeta"
          >
            Ignorar
          </button>
          <button
            className="primary sm"
            onClick={(e) => {
              e.stopPropagation();
              void downloadFolder(node);
            }}
            disabled={!!busy}
            title="Descargar toda esta carpeta"
          >
            Descargar
          </button>
        </div>
        {isOpen && (
          <div>
            {node.children.map((child) => renderFolder(child, depth + 1))}
            {node.files.map((item) => (
              <div
                key={item.key}
                className="row"
                style={{
                  padding: "6px 12px",
                  paddingLeft: 28 + (depth + 1) * 18,
                  borderTop: "1px solid var(--border)",
                }}
              >
                <FileSvg filename={item.filename} />
                <span className="entry-title" style={{ flex: 1, minWidth: 0 }}>
                  {item.filename}
                </span>
                <span className={`status ${item.action}`}>{labelFor(item.action)}</span>
                <button
                  className="ghost sm"
                  onClick={() => {
                    setItems((prev) => prev.filter((it) => it.key !== item.key));
                    runBackground(async () => {
                      await api.setEvIgnore(item.courseId, null, item.filename, true);
                      await load();
                      await refreshStatus();
                    });
                  }}
                  disabled={!!busy}
                >
                  Ignorar
                </button>
                <button
                  className="primary sm"
                  onClick={() => void downloadOne(item.key)}
                  disabled={!!busy}
                >
                  Descargar
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    );
  };

  return (
    <section className="content">
      <div className="content-narrow">
        <div className="toolbar">
          <h2 style={{ margin: 0, fontSize: 17 }}>Descargas pendientes ({pending.length})</h2>
          {allFolderPaths.length > 0 && (
            <>
              <button
                className="ghost sm"
                onClick={() => setOpenDirs(new Set(allFolderPaths))}
              >
                Expandir todo
              </button>
              <button className="ghost sm" onClick={() => setOpenDirs(new Set())}>
                Colapsar todo
              </button>
            </>
          )}
          <div className="spacer" />
          <button className="ghost sm" onClick={() => void load()} disabled={!!busy}>
            Recargar
          </button>
          <button className="primary" onClick={downloadAll} disabled={!!busy || pending.length === 0}>
            Descargar todo
          </button>
        </div>

        {pending.length === 0 ? (
          <div className="empty">
            <h3>Todo está al día</h3>
            <p>No hay descargas pendientes en este momento.</p>
          </div>
        ) : (
          <div className="explorer-list">
            {rootTree.children.map((node) => renderFolder(node, 0))}
            {rootTree.files.map((item) => (
              <div
                key={item.key}
                className="row"
                style={{ padding: "6px 12px", borderTop: "1px solid var(--border)" }}
              >
                <FileSvg filename={item.filename} />
                <span className="entry-title" style={{ flex: 1, minWidth: 0 }}>
                  {item.filename}
                </span>
                <span className={`status ${item.action}`}>{labelFor(item.action)}</span>
                <button
                  className="ghost sm"
                  onClick={() => {
                    setItems((prev) => prev.filter((it) => it.key !== item.key));
                    runBackground(async () => {
                      await api.setEvIgnore(item.courseId, null, item.filename, true);
                      await load();
                      await refreshStatus();
                    });
                  }}
                  disabled={!!busy}
                >
                  Ignorar
                </button>
                <button
                  className="primary sm"
                  onClick={() => void downloadOne(item.key)}
                  disabled={!!busy}
                >
                  Descargar
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}

function CoursesView({
  status,
  busy,
  notify,
  run,
  runBackground,
  refreshStatus,
}: CommonProps & { status: StatusDto | null }) {
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [folders, setFolders] = useState<Record<string, string>>({});
  const [showPrevious, setShowPrevious] = useState(false);
  const [query, setQuery] = useState("");

  const load = useCallback(async () => {
    try {
      const list = await api.listCourses();
      setCourses(list);
      const nextFolders: Record<string, string> = {};
      for (const course of list) {
        nextFolders[course.id] = course.folder ?? "";
      }
      setFolders(nextFolders);
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    void load();
  }, [load, status?.courses]);

  const visibleCourses = useMemo(() => {
    const needle = query.trim().toLowerCase();
    return courses
      .filter((course) => showPrevious || course.isCurrentAcademic || course.selected)
      .filter((course) => !needle || course.name.toLowerCase().includes(needle))
      .sort((a, b) => {
        if (a.selected !== b.selected) return a.selected ? -1 : 1;
        const yearDiff = (b.academicStart ?? -1) - (a.academicStart ?? -1);
        if (yearDiff !== 0) return yearDiff;
        return a.name.localeCompare(b.name, "es");
      });
  }, [courses, showPrevious, query]);

  const handleRefresh = async () => {
    const list = await run("Obteniendo asignaturas de EV…", () => api.refreshCourses());
    if (list) {
      setCourses(list);
      const nextFolders: Record<string, string> = {};
      for (const course of list) {
        nextFolders[course.id] = course.folder ?? "";
      }
      setFolders(nextFolders);
      notify(`Actualizadas ${list.length} asignaturas.`);
      await refreshStatus();
    }
  };

  const toggleSelected = (course: CourseDto) => {
    const nextSelected = !course.selected;
    setCourses((prev) =>
      prev.map((item) => (item.id === course.id ? { ...item, selected: nextSelected } : item)),
    );
    runBackground(async () => {
      await api.setCourseSelected(course.id, nextSelected);
      await refreshStatus();
    });
  };

  const saveFolder = (course: CourseDto, silent = false) => {
    const raw = (folders[course.id] ?? "").trim();
    const nextFolder = raw.length > 0 ? raw : null;
    if (nextFolder === (course.folder ?? null)) return;
    setCourses((prev) =>
      prev.map((item) => (item.id === course.id ? { ...item, folder: nextFolder } : item)),
    );
    runBackground(async () => {
      await api.setCourseFolder(course.id, nextFolder);
      if (!silent) notify(`Carpeta actualizada para ${course.name}.`);
    });
  };

  return (
    <section className="content">
      <div className="content-narrow">
        <div className="toolbar">
          <h2 style={{ margin: 0, fontSize: 17 }}>
            Asignaturas ({visibleCourses.length}
            {visibleCourses.length !== courses.length ? ` de ${courses.length}` : ""})
          </h2>
          <input
            placeholder="Filtrar asignatura…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            style={{ minWidth: 200 }}
          />
          <button
            className={`sm ${showPrevious ? "primary" : ""}`}
            onClick={() => setShowPrevious((value) => !value)}
          >
            {showPrevious ? "Solo actuales" : "Ver anteriores"}
          </button>
          <div className="spacer" />
          <button
            className="primary"
            onClick={handleRefresh}
            disabled={!!busy || !status?.sessionOk}
          >
            Actualizar desde EV
          </button>
        </div>

        {visibleCourses.length === 0 ? (
          <div className="empty">
            <h3>{courses.length === 0 ? "Sin asignaturas todavía" : "No hay asignaturas del curso actual"}</h3>
            <p>
              {courses.length === 0
                ? "Inicia sesión y pulsa «Actualizar desde EV» para listar tus cursos."
                : "Pulsa «Ver anteriores» para mostrar asignaturas de cursos pasados."}
            </p>
          </div>
        ) : (
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th style={{ width: 52 }}>Sync</th>
                  <th>Asignatura</th>
                  <th>Carpeta personalizada (opcional)</th>
                  <th style={{ textAlign: "right", width: 110 }}>Guardar</th>
                </tr>
              </thead>
              <tbody>
                {visibleCourses.map((course) => (
                  <tr key={course.id}>
                    <td>
                      <input
                        type="checkbox"
                        checked={course.selected}
                        onChange={() => void toggleSelected(course)}
                        disabled={!!busy}
                      />
                    </td>
                    <td>
                      <div className="filename">{course.name}</div>
                    </td>
                    <td>
                      <input
                        value={folders[course.id] ?? ""}
                        placeholder={course.name}
                        onChange={(event) =>
                          setFolders((prev) => ({ ...prev, [course.id]: event.target.value }))
                        }
                        onBlur={() => void saveFolder(course, true)}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") void saveFolder(course);
                        }}
                        style={{ width: "100%" }}
                      />
                    </td>
                    <td style={{ textAlign: "right" }}>
                      <button
                        className="sm"
                        onClick={() => void saveFolder(course)}
                        disabled={!!busy}
                      >
                        Guardar
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </section>
  );
}

const PRESETS: { label: string; template: string }[] = [
  { label: "Asignatura / ruta", template: "{asignatura}/{ruta}" },
  { label: "Asignatura / primer nivel", template: "{asignatura}/{ruta:1}" },
  { label: "Curso / asignatura", template: "{curso}/{asignatura}/{ruta}" },
  { label: "Plana", template: "{asignatura}" },
  { label: "Con origen", template: "{origen}/{asignatura}/{ruta}" },
];

const TOKENS = [
  "{asignatura}",
  "{curso}",
  "{ruta}",
  "{ruta:1}",
  "{extension}",
  "{origen}",
];

function SettingsView({
  status,
  theme,
  onChangeTheme,
  busy,
  notify,
  run,
  refreshStatus,
}: CommonProps & {
  status: StatusDto | null;
  theme: ThemeMode;
  onChangeTheme: (mode: ThemeMode) => void;
}) {
  const [template, setTemplate] = useState(status?.layout.template ?? "{asignatura}/{ruta}");
  const [ignoreText, setIgnoreText] = useState(
    (status?.layout.ignoreSegments ?? []).join(", "),
  );
  const [maxDepthText, setMaxDepthText] = useState(
    status?.layout.maxDepth ? String(status.layout.maxDepth) : "",
  );
  const [preview, setPreview] = useState<string[]>([]);
  const [reorganize, setReorganize] = useState<ReorganizeSummaryDto | null>(null);

  useEffect(() => {
    if (status) {
      setTemplate(status.layout.template);
      setIgnoreText(status.layout.ignoreSegments.join(", "));
      setMaxDepthText(status.layout.maxDepth ? String(status.layout.maxDepth) : "");
    }
  }, [status]);

  const parsedIgnore = useMemo(
    () =>
      ignoreText
        .split(",")
        .map((segment) => segment.trim())
        .filter((segment) => segment.length > 0),
    [ignoreText],
  );

  const parsedMaxDepth = useMemo(() => {
    const n = Number.parseInt(maxDepthText.trim(), 10);
    return Number.isFinite(n) && n > 0 ? n : null;
  }, [maxDepthText]);

  useEffect(() => {
    let active = true;
    void api
      .previewLayout(template, parsedIgnore, parsedMaxDepth)
      .then((paths) => {
        if (active) setPreview(paths);
      })
      .catch(() => {
        if (active) setPreview([]);
      });
    return () => {
      active = false;
    };
  }, [template, parsedIgnore, parsedMaxDepth]);

  const saveLayout = async () => {
    const layout: LayoutDto = {
      template,
      ignoreSegments: parsedIgnore,
      maxDepth: parsedMaxDepth,
      flattenPrefixes: status?.layout.flattenPrefixes ?? [],
      folderLinks: status?.layout.folderLinks ?? [],
    };
    const result = await run("Guardando estructura…", () => api.setLayout(layout));
    if (result !== undefined) {
      notify("Estructura guardada.");
      await refreshStatus();
    }
  };

  const pickFolder = async () => {
    const path = await run("Eligiendo carpeta…", () => api.pickLibraryRoot());
    if (path) {
      const next = await run("Configurando biblioteca…", () => api.setLibraryRoot(path));
      if (next) {
        notify("Biblioteca configurada.");
        await refreshStatus();
      }
    }
  };

  const previewReorganize = async (apply: boolean) => {
    const summary = await run(
      apply ? "Reorganizando…" : "Calculando reorganización…",
      () => api.reorganize(apply),
    );
    if (summary) {
      setReorganize(summary);
      if (apply) {
        notify(`Movidos ${summary.moved} archivos.`);
        await refreshStatus();
      }
    }
  };

  return (
    <section className="content">
      <div className="content-narrow">
        <div className="card">
          <h2>Apariencia</h2>
          <p className="hint">Por defecto sigue el tema claro/oscuro de tu sistema operativo.</p>
          <div className="chips">
            <button
              className={`chip ${theme === "system" ? "active" : ""}`}
              onClick={() => onChangeTheme("system")}
            >
              Sistema (por defecto)
            </button>
            <button
              className={`chip ${theme === "light" ? "active" : ""}`}
              onClick={() => onChangeTheme("light")}
            >
              Claro
            </button>
            <button
              className={`chip ${theme === "dark" ? "active" : ""}`}
              onClick={() => onChangeTheme("dark")}
            >
              Oscuro
            </button>
          </div>
        </div>

        <div className="card">
          <h2>Biblioteca</h2>
          <p className="hint">Carpeta raíz donde USSync publica los documentos (ideal para Syncthing).</p>
          <div className="row">
            <span className="mono">{status?.libraryRoot ?? "Sin configurar"}</span>
            <div className="spacer" />
            {status?.libraryRoot && (
              <button
                className="ghost sm"
                onClick={() => void api.openPath(status.libraryRoot!)}
              >
                Abrir carpeta
              </button>
            )}
            <button onClick={pickFolder} disabled={!!busy}>
              Elegir carpeta
            </button>
          </div>
        </div>

        <div className="card">
          <h2>Estructura de carpetas</h2>
          <p className="hint">
            Personaliza cómo se organizan las descargas nuevas y aplana subcarpetas repetitivas.
            Los archivos existentes se actualizan donde los dejes, aunque los muevas.
          </p>
          <div className="chips" style={{ marginBottom: 12 }}>
            {PRESETS.map((preset) => (
              <button
                key={preset.template}
                className={`chip ${template === preset.template ? "active" : ""}`}
                onClick={() => setTemplate(preset.template)}
              >
                {preset.label}
              </button>
            ))}
          </div>

          <div className="field">
            <label>Plantilla</label>
            <input value={template} onChange={(event) => setTemplate(event.target.value)} />
          </div>

          <div className="chips" style={{ marginBottom: 12 }}>
            {TOKENS.map((token) => (
              <button
                key={token}
                className="chip"
                onClick={() => setTemplate((value) => `${value}${token}`)}
              >
                {token}
              </button>
            ))}
          </div>

          <div className="field-grid">
            <div className="field">
              <label>Carpetas a omitir / aplanar (separadas por coma, admite *)</label>
              <input
                value={ignoreText}
                placeholder="Ej: Tema *, Bloque *"
                onChange={(event) => setIgnoreText(event.target.value)}
              />
            </div>
            <div className="field">
              <label>Profundidad máx.</label>
              <input
                type="number"
                min={1}
                max={12}
                placeholder="Sin límite"
                value={maxDepthText}
                onChange={(event) => setMaxDepthText(event.target.value)}
              />
            </div>
          </div>

          <div className="field">
            <label>Vista previa</label>
            <div className="preview">
              {preview.length > 0 ? preview.join("\n") : "Escribe una plantilla válida."}
            </div>
          </div>

          <div className="row">
            <button
              className="primary"
              onClick={saveLayout}
              disabled={!!busy || !status?.libraryRoot || !status?.account}
            >
              Guardar estructura
            </button>
            <button
              onClick={() => void previewReorganize(false)}
              disabled={!!busy || !status?.libraryRoot || !status?.account}
            >
              Simular reorganización
            </button>
            <button
              onClick={() => void previewReorganize(true)}
              disabled={!!busy || !status?.libraryRoot || !status?.account}
            >
              Aplicar reorganización
            </button>
          </div>
        </div>

        {reorganize && (
          <div className="card">
            <h2>Reorganización</h2>
            <p className="hint">
              {reorganize.planned} planificados · {reorganize.moved} movidos · {reorganize.skipped} omitidos
              (modificados por ti).
            </p>
            <div className="table-wrap">
              <table className="table">
                <thead>
                  <tr>
                    <th>Desde</th>
                    <th>Hacia</th>
                  </tr>
                </thead>
                <tbody>
                  {reorganize.entries.slice(0, 200).map((entry) => (
                    <tr key={entry.key}>
                      <td className="mono">{entry.from}</td>
                      <td className="mono">{entry.to}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}

function labelFor(action: PlanItemDto["action"]): string {
  switch (action) {
    case "NEW":
      return "Nuevo";
    case "UPDATE":
      return "Actualizar";
    case "PRESENT":
      return "Presente";
    case "MISSING":
      return "Falta";
    case "UNAVAILABLE":
      return "No disponible";
    case "IGNORED":
      return "Ignorado";
  }
}
