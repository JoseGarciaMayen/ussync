import { useCallback, useEffect, useMemo, useState } from "react";
import {
  api,
  type CourseDto,
  type LayoutDto,
  type PlanItemDto,
  type ReorganizeSummaryDto,
  type StatusDto,
  type TreeDirDto,
} from "./api";

type Tab = "library" | "downloads" | "courses" | "settings";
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
  return `${cleanRoot}${sep}${cleanRel}`;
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
    async <T,>(label: string, action: () => Promise<T>): Promise<T | null> => {
      setBusy(label);
      try {
        return await action();
      } catch (error) {
        notify(messageOf(error), true);
        return null;
      } finally {
        setBusy(null);
      }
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

  const needsSetup = !status?.libraryRoot || !status?.account;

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
            refreshStatus={refreshStatus}
            onGoSettings={() => setTab("settings")}
          />
        )}
        {tab === "downloads" && (
          <DownloadsView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            refreshStatus={refreshStatus}
          />
        )}
        {tab === "courses" && (
          <CoursesView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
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
  run: <T>(label: string, action: () => Promise<T>) => Promise<T | null>;
  refreshStatus: () => Promise<void>;
}

function LibraryView({
  status,
  busy,
  notify,
  run,
  refreshStatus,
  onGoSettings,
}: CommonProps & { status: StatusDto | null; onGoSettings: () => void }) {
  const [tree, setTree] = useState<TreeDirDto | null>(null);
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [plan, setPlan] = useState<PlanItemDto[]>([]);
  const [filter, setFilter] = useState("");
  const [statusFilter, setStatusFilter] = useState<LibraryFilter>("all");
  const [selected, setSelected] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [nextTree, nextCourses, nextPlan] = await Promise.all([
        api.tree(),
        api.listCourses(),
        api.plan(),
      ]);
      setTree(nextTree);
      setCourses(nextCourses);
      setPlan(nextPlan);
    } catch (error) {
      notify(messageOf(error), true);
    }
  }, [notify]);

  useEffect(() => {
    void load();
    const timer = window.setInterval(() => void refreshStatus(), 15000);
    return () => window.clearInterval(timer);
  }, [load, refreshStatus, status?.libraryRoot, status?.documents]);

  const visible = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return plan.filter((item) => {
      if (statusFilter === "pending" && item.action !== "NEW" && item.action !== "UPDATE" && item.action !== "MISSING") {
        return false;
      }
      if (statusFilter === "present" && item.action !== "PRESENT") {
        return false;
      }
      if (selected) {
        const folder = selected.toLowerCase();
        const path = `${item.courseName}/${item.relativePath}`.toLowerCase();
        if (!path.includes(folder)) return false;
      }
      if (needle && !`${item.courseName} ${item.relativePath} ${item.filename}`.toLowerCase().includes(needle)) {
        return false;
      }
      return true;
    });
  }, [plan, filter, statusFilter, selected]);

  const downloadOne = async (key: string) => {
    const result = await run("Descargando documento…", () => api.downloadOne(key));
    if (result !== null) {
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

  return (
    <div className="split">
      <aside className="sidebar">
        <h3>Biblioteca</h3>
        <div
          className={`tree-node ${selected === null ? "selected" : ""}`}
          onClick={() => setSelected(null)}
        >
          <span className="tree-label">Todos los documentos</span>
          <span className="tree-count">{plan.length}</span>
        </div>
        {tree ? (
          <TreeDir node={tree} selected={selected} onSelect={setSelected} />
        ) : (
          <p className="muted" style={{ padding: "8px", fontSize: 12.5 }}>
            {status?.libraryRoot
              ? "La carpeta de biblioteca está vacía."
              : "Aún no has elegido carpeta de biblioteca."}
          </p>
        )}
        {courses.length > 0 && (
          <>
            <h3 style={{ marginTop: 18 }}>Asignaturas</h3>
            {courses.map((course) => (
              <div
                key={course.id}
                className={`tree-node ${selected === course.name ? "selected" : ""}`}
                onClick={() => setSelected(course.name)}
                title={course.folder ?? course.name}
              >
                <span className="tree-label">{course.folder ?? course.name}</span>
                <span className="tree-count">
                  {plan.filter((item) => item.courseId === course.id).length}
                </span>
              </div>
            ))}
          </>
        )}
      </aside>

      <section className="content">
        <div className="toolbar">
          <input
            placeholder="Buscar documento o ruta…"
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            style={{ minWidth: 260, flex: "0 1 320px" }}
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
            {visible.length} {visible.length === 1 ? "elemento" : "elementos"}
          </span>
          <div className="spacer" />
          <button className="ghost sm" onClick={() => void load()} disabled={!!busy}>
            Recargar
          </button>
        </div>

        {visible.length === 0 ? (
          <div className="empty">
            <h3>{plan.length === 0 ? "Tu biblioteca está lista para empezar" : "Sin resultados"}</h3>
            <p>
              {plan.length === 0
                ? "Elige una carpeta en Ajustes, inicia sesión y pulsa Escanear para ver tus apuntes."
                : "Prueba con otro filtro o limpia la búsqueda."}
            </p>
            {plan.length === 0 && !status?.libraryRoot && (
              <button className="primary" onClick={onGoSettings}>
                Ir a Ajustes
              </button>
            )}
          </div>
        ) : (
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Documento</th>
                  <th>Asignatura</th>
                  <th>Tamaño</th>
                  <th>Estado</th>
                  <th style={{ textAlign: "right" }}>Acción</th>
                </tr>
              </thead>
              <tbody>
                {visible.map((item) => (
                  <tr key={item.key}>
                    <td>
                      <div className="filename">{item.filename}</div>
                      <div className="subpath">{item.relativePath}</div>
                    </td>
                    <td className="muted">{item.courseName}</td>
                    <td className="muted mono">{formatBytes(item.size)}</td>
                    <td>
                      <span className={`status ${item.action}`}>{labelFor(item.action)}</span>
                    </td>
                    <td>
                      <div className="row-actions">
                        {(item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING") && (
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
                              onClick={() => void openFile(item.relativePath, true)}
                              title="Mostrar en el explorador de archivos"
                            >
                              Carpeta
                            </button>
                          </>
                        )}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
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
}: {
  node: TreeDirDto;
  selected: string | null;
  onSelect: (path: string) => void;
}) {
  const [open, setOpen] = useState(true);
  const hasChildren = node.directories.length > 0;
  return (
    <div>
      <div
        className={`tree-node ${selected === node.path ? "selected" : ""}`}
        onClick={() => {
          setOpen((value) => !value);
          onSelect(node.path);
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
            <TreeDir key={child.path} node={child} selected={selected} onSelect={onSelect} />
          ))}
        </div>
      )}
    </div>
  );
}

function DownloadsView({
  status,
  busy,
  notify,
  run,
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

  const pending = items.filter(
    (item) => item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING",
  );

  const downloadAll = async () => {
    const count = await run("Descargando pendientes…", () => api.downloadPending());
    if (count !== null) {
      notify(`Descargados ${count} documentos.`);
      await load();
      await refreshStatus();
    }
  };

  const downloadOne = async (key: string) => {
    const result = await run("Descargando documento…", () => api.downloadOne(key));
    if (result !== null) {
      notify("Documento descargado.");
      await load();
      await refreshStatus();
    }
  };

  return (
    <section className="content">
      <div className="content-narrow">
        <div className="toolbar">
          <h2 style={{ margin: 0, fontSize: 17 }}>Descargas pendientes ({pending.length})</h2>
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
          <div className="table-wrap">
            <table className="table">
              <thead>
                <tr>
                  <th>Documento</th>
                  <th>Asignatura</th>
                  <th>Motivo</th>
                  <th style={{ textAlign: "right" }}>Acción</th>
                </tr>
              </thead>
              <tbody>
                {pending.map((item) => (
                  <tr key={item.key}>
                    <td>
                      <div className="filename">{item.filename}</div>
                      <div className="subpath">{item.relativePath}</div>
                    </td>
                    <td className="muted">{item.courseName}</td>
                    <td>
                      <span className={`status ${item.action}`}>{labelFor(item.action)}</span>
                    </td>
                    <td style={{ textAlign: "right" }}>
                      <button
                        className="primary sm"
                        onClick={() => void downloadOne(item.key)}
                        disabled={!!busy}
                      >
                        Descargar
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

function CoursesView({
  status,
  busy,
  notify,
  run,
  refreshStatus,
}: CommonProps & { status: StatusDto | null }) {
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [folders, setFolders] = useState<Record<string, string>>({});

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

  const toggleSelected = async (course: CourseDto) => {
    const result = await run("Actualizando selección…", () =>
      api.setCourseSelected(course.id, !course.selected),
    );
    if (result !== null) {
      await load();
    }
  };

  const saveFolder = async (course: CourseDto) => {
    const raw = (folders[course.id] ?? "").trim();
    const result = await run("Guardando carpeta de asignatura…", () =>
      api.setCourseFolder(course.id, raw.length > 0 ? raw : null),
    );
    if (result !== null) {
      notify(`Carpeta actualizada para ${course.name}.`);
      await load();
    }
  };

  return (
    <section className="content">
      <div className="content-narrow">
        <div className="toolbar">
          <h2 style={{ margin: 0, fontSize: 17 }}>Asignaturas ({courses.length})</h2>
          <div className="spacer" />
          <button
            className="primary"
            onClick={handleRefresh}
            disabled={!!busy || !status?.sessionOk}
          >
            Actualizar desde EV
          </button>
        </div>

        {courses.length === 0 ? (
          <div className="empty">
            <h3>Sin asignaturas todavía</h3>
            <p>Inicia sesión y pulsa «Actualizar desde EV» para listar tus cursos.</p>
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
                {courses.map((course) => (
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
    };
    const result = await run("Guardando estructura…", () => api.setLayout(layout));
    if (result !== null) {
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
  }
}
