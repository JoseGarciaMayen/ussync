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

type Tab = "library" | "downloads" | "settings";

function messageOf(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return JSON.stringify(error);
}

export default function App() {
  const [status, setStatus] = useState<StatusDto | null>(null);
  const [tab, setTab] = useState<Tab>("library");
  const [busy, setBusy] = useState<string | null>(null);
  const [toast, setToast] = useState<{ text: string; error?: boolean } | null>(null);

  const notify = useCallback((text: string, error = false) => {
    setToast({ text, error });
    window.setTimeout(() => setToast(null), 5000);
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

  return (
    <div className="app">
      <header className="topbar">
        <div className="brand">
          <span className="dot" />
          USSync
        </div>
        <div className="account-chip">
          {status?.account ? (
            <>
              <span>{status.account.displayName}</span>
              <span className={`pill ${status.sessionOk ? "ok" : "off"}`}>
                {status.sessionOk ? "Sesión activa" : "Sin sesión"}
              </span>
            </>
          ) : (
            <span className="muted">Sin cuenta configurada</span>
          )}
        </div>
        <div className="spacer" />
        <button className="ghost" onClick={handleReconcile} disabled={!!busy}>
          Reconciliar
        </button>
        <button className="ghost" onClick={handleScan} disabled={!!busy}>
          Escanear
        </button>
        <button className="primary" onClick={handleLogin} disabled={!!busy}>
          {status?.sessionOk ? "Renovar sesión" : "Iniciar sesión"}
        </button>
      </header>

      <div className="tabs">
        <button className={`tab ${tab === "library" ? "active" : ""}`} onClick={() => setTab("library")}>
          Biblioteca
        </button>
        <button className={`tab ${tab === "downloads" ? "active" : ""}`} onClick={() => setTab("downloads")}>
          Descargas
        </button>
        <button className={`tab ${tab === "settings" ? "active" : ""}`} onClick={() => setTab("settings")}>
          Ajustes
        </button>
      </div>

      <main className="main">
        {tab === "library" && (
          <LibraryView
            status={status}
            busy={busy}
            notify={notify}
            run={run}
            refreshStatus={refreshStatus}
          />
        )}
        {tab === "downloads" && (
          <DownloadsView busy={busy} notify={notify} run={run} refreshStatus={refreshStatus} />
        )}
        {tab === "settings" && (
          <SettingsView status={status} busy={busy} notify={notify} run={run} refreshStatus={refreshStatus} />
        )}
      </main>

      {busy && <div className="toast">{busy}</div>}
      {!busy && toast && <div className={`toast ${toast.error ? "error" : ""}`}>{toast.text}</div>}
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
}: CommonProps & { status: StatusDto | null }) {
  const [tree, setTree] = useState<TreeDirDto | null>(null);
  const [courses, setCourses] = useState<CourseDto[]>([]);
  const [plan, setPlan] = useState<PlanItemDto[]>([]);
  const [filter, setFilter] = useState("");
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
  }, [load, refreshStatus]);

  const visible = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return plan.filter((item) => {
      if (selected) {
        const folder = selected.toLowerCase();
        const path = `${item.courseName}/${item.relativePath}`.toLowerCase();
        if (!path.includes(folder)) return false;
      }
      if (needle && !`${item.courseName} ${item.relativePath}`.toLowerCase().includes(needle)) {
        return false;
      }
      return true;
    });
  }, [plan, filter, selected]);

  const downloadOne = async (key: string) => {
    const result = await run("Descargando documento…", () => api.downloadOne(key));
    if (result !== null) {
      notify("Documento descargado.");
      await load();
      await refreshStatus();
    }
  };

  return (
    <div className="split">
      <aside className="sidebar">
        <h3>Asignaturas</h3>
        <div
          className={`tree-node ${selected === null ? "selected" : ""}`}
          onClick={() => setSelected(null)}
        >
          <span>Biblioteca completa</span>
          <span className="tree-count">{plan.length}</span>
        </div>
        {tree ? (
          <TreeDir node={tree} selected={selected} onSelect={setSelected} />
        ) : (
          <p className="muted" style={{ padding: "8px 6px" }}>
            {status?.libraryRoot
              ? "La biblioteca está vacía."
              : "Elige una carpeta de biblioteca en Ajustes."}
          </p>
        )}
        {courses.length > 0 && (
          <>
            <h3 style={{ marginTop: 18 }}>Cursos de EV</h3>
            {courses.map((course) => (
              <div
                key={course.id}
                className={`tree-node ${selected === course.name ? "selected" : ""}`}
                onClick={() => setSelected(course.name)}
                title={course.folder ?? course.name}
              >
                <span>{course.folder ?? course.name}</span>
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
            placeholder="Buscar documento…"
            value={filter}
            onChange={(event) => setFilter(event.target.value)}
            style={{ minWidth: 260 }}
          />
          <span className="muted">
            {visible.length} documentos
          </span>
          <div className="spacer" />
          <button className="ghost" onClick={() => void load()} disabled={!!busy}>
            Recargar
          </button>
        </div>

        {visible.length === 0 ? (
          <div className="empty">
            No hay documentos todavía.
            <br />
            Inicia sesión y pulsa Escanear para descubrir la biblioteca.
          </div>
        ) : (
          <table className="table">
            <thead>
              <tr>
                <th>Documento</th>
                <th>Asignatura</th>
                <th>Estado</th>
                <th />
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
                  <td>
                    <span className={`status ${item.action}`}>{labelFor(item.action)}</span>
                  </td>
                  <td style={{ textAlign: "right" }}>
                    {(item.action === "NEW" || item.action === "UPDATE" || item.action === "MISSING") && (
                      <button
                        className="primary"
                        onClick={() => void downloadOne(item.key)}
                        disabled={!!busy}
                      >
                        Descargar
                      </button>
                    )}
                    {item.action === "PRESENT" && (
                      <span className="badge">En el PC</span>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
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
        {hasChildren && <span>{open ? "▾" : "▸"}</span>}
        <span>{node.name || "raíz"}</span>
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

function DownloadsView({ busy, notify, run, refreshStatus }: CommonProps) {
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
  }, [load]);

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

  return (
    <section className="content">
      <div className="toolbar">
        <h2 style={{ margin: 0, fontSize: 16 }}>Pendientes ({pending.length})</h2>
        <div className="spacer" />
        <button className="ghost" onClick={() => void load()} disabled={!!busy}>
          Recargar
        </button>
        <button className="primary" onClick={downloadAll} disabled={!!busy || pending.length === 0}>
          Descargar todo
        </button>
      </div>
      {pending.length === 0 ? (
        <div className="empty">No hay descargas pendientes. Todo está al día.</div>
      ) : (
        <table className="table">
          <thead>
            <tr>
              <th>Documento</th>
              <th>Asignatura</th>
              <th>Motivo</th>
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
              </tr>
            ))}
          </tbody>
        </table>
      )}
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
  busy,
  notify,
  run,
  refreshStatus,
}: CommonProps & { status: StatusDto | null }) {
  const [template, setTemplate] = useState(status?.layout.template ?? "{asignatura}/{ruta}");
  const [preview, setPreview] = useState<string[]>([]);
  const [reorganize, setReorganize] = useState<ReorganizeSummaryDto | null>(null);

  useEffect(() => {
    if (status) setTemplate(status.layout.template);
  }, [status]);

  const updatePreview = useCallback(
    async (value: string) => {
      try {
        setPreview(await api.previewLayout(value));
      } catch {
        setPreview([]);
      }
    },
    [],
  );

  useEffect(() => {
    void updatePreview(template);
  }, [template, updatePreview]);

  const saveLayout = async () => {
    const layout: LayoutDto = {
      template,
      ignoreSegments: status?.layout.ignoreSegments ?? [],
      maxDepth: status?.layout.maxDepth ?? null,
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
      <div className="card">
        <h2>Biblioteca</h2>
        <p className="hint">Carpeta raíz donde USSync publica los documentos.</p>
        <div className="row">
          <span className="mono">{status?.libraryRoot ?? "Sin configurar"}</span>
          <div className="spacer" style={{ flex: 1 }} />
          <button onClick={pickFolder} disabled={!!busy}>
            Elegir carpeta
          </button>
        </div>
      </div>

      <div className="card">
        <h2>Estructura de carpetas</h2>
        <p className="hint">
          Se aplica a las descargas nuevas. Los archivos existentes se actualizan donde estén,
          aunque los muevas o los sincronices desde otro dispositivo.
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
        <div className="field">
          <label>Vista previa</label>
          <div className="preview">
            {preview.length > 0 ? preview.join("\n") : "Escribe una plantilla válida."}
          </div>
        </div>
        <div className="row">
          <button className="primary" onClick={saveLayout} disabled={!!busy}>
            Guardar estructura
          </button>
          <button onClick={() => void previewReorganize(false)} disabled={!!busy}>
            Simular reorganización
          </button>
          <button onClick={() => void previewReorganize(true)} disabled={!!busy}>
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
      )}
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
